//! Preparing a detection variant for a photograph before its first run: install, open, and whatever the model can
//! compute ahead of its parameters.

// `execute`'s sibling, sharing its acquisition through `acquire` and nothing else. It takes a variant rather than an
// operation because no point exists yet when the dialog that will ask for one opens.
//
// Nothing is pinned. The handles are dropped when this returns, and the sessions stay resident under the cache's own
// fifteen-minute rule, as the encoding stays in the backend's store under the same rule. A point after that window
// rebuilds and re-encodes, which is correct and only slower; a pin would need a release that a dialog closing by any
// route would have to remember.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::acquire;
use super::execute::ExecuteOptions;
use super::process::ProviderReport;
use super::progress::ChainProgress;
use crate::error::InferenceError;
use crate::image::Picture;
use crate::models::DetectionVariant;
use crate::pipeline::{self, Backend};
use crate::sessions::SessionHandle;
use crate::task::spawn_blocking;

/// Prepares `variant` for `source`: installs its graphs with progress, opens their sessions, and runs the pipeline's
/// `prepare` hook — for Los Angeles, the encoding of the photograph.
///
/// The body of [`Opai::prepare`](crate::Opai::prepare).
///
/// # Errors
///
/// [`InferenceError`], and then nothing the hook computed is kept.
pub(crate) async fn prepare<B: Backend>(
    backend: &B,
    source: &Picture,
    variant: DetectionVariant,
    options: Option<ExecuteOptions>,
) -> Result<ProviderReport, InferenceError> {
    let options = options.unwrap_or_default();
    let (preparation, subject) = variant.preparation::<B>();

    tracing::info!(model = %subject.display_name(), identity = source.identity(), provider = %options.provider, "preparation started");

    let started = std::time::Instant::now();
    let outcome = run(backend, source, preparation, subject.clone(), &options).await;
    let duration = started.elapsed();

    match &outcome {
        Ok(_) => tracing::info!(model = %subject.display_name(), ?duration, "preparation finished"),
        Err(error) => match error.stop_reason() {
            Some(reason) => tracing::info!(model = %subject.display_name(), reason, ?duration, "preparation stopped"),
            None => tracing::warn!(model = %subject.display_name(), %error, ?duration, "preparation failed"),
        },
    }

    outcome
}

/// [`prepare`]'s body, once the log bracket is open.
async fn run<B: Backend>(
    backend: &B,
    source: &Picture,
    preparation: pipeline::SharedPrepare<B>,
    subject: crate::models::Subject,
    options: &ExecuteOptions,
) -> Result<ProviderReport, InferenceError> {
    // A one-operation chain, as `execute` is: the install takes the head of the bar when one happens, opening and
    // the hook take the rest, and the bar ends on exactly 1.
    let progress = ChainProgress::new(options.on_progress.clone(), 1);
    let reporter = Arc::new(progress.operation(0, subject));
    let cancel: &CancellationToken = &options.cancel;

    if cancel.is_cancelled() {
        return Err(InferenceError::Cancelled);
    }

    let (held, prepared) =
        acquire::run_declining(backend, preparation.as_ref(), &reporter, options.provider, cancel, |sessions| {
            let preparing = Arc::clone(&preparation);
            let input = source.shared_pixels();
            let retained = Arc::clone(backend.retained());
            let identity = source.identity().to_string();
            let cancelled = cancel.clone();
            let reported = Arc::clone(&reporter);

            spawn_blocking::<_, InferenceError, _>(move || {
                let keep = pipeline::Keep { store: &retained, identity: &identity };
                let prepared = preparing.prepare(&input, &sessions, keep, &|| cancelled.is_cancelled());

                if prepared.is_ok() {
                    reported.running(1.0);
                }

                (sessions, prepared)
            })
        })
        .await?;

    prepared?;

    Ok(ProviderReport::new(options.provider, held.iter().map(SessionHandle::provider)))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::inference::execute::{Executed, execute};
    use crate::inference::progress::{InferenceProgress, Stage};
    use crate::inference::test_support::{SamFake, assert_never_decreases};
    use crate::models::{Detection, FloatPrecision, Point};
    use crate::task::lock;

    fn recording() -> (Arc<std::sync::Mutex<Vec<InferenceProgress>>>, ExecuteOptions) {
        let reports: Arc<std::sync::Mutex<Vec<InferenceProgress>>> = Arc::default();
        let sink = Arc::clone(&reports);

        let options = ExecuteOptions {
            on_progress: Some(Arc::new(move |report: &InferenceProgress| lock(&sink).push(report.clone()))),
            ..Default::default()
        };

        (reports, options)
    }

    const LOS_ANGELES: DetectionVariant = DetectionVariant::LosAngeles(FloatPrecision::Fp16);

    #[tokio::test]
    async fn preparing_reports_the_install_at_the_head_and_ends_at_the_maximum() {
        let backend = SamFake::new();
        let (reports, options) = recording();

        prepare(&backend, &SamFake::picture(), LOS_ANGELES, Some(options)).await.expect("prepared");

        let reports = lock(&reports);
        assert!(
            matches!(reports[0].stage, Stage::Installing(_)),
            "the install was not at the head: {:?}",
            reports[0]
        );
        assert_never_decreases(&reports, "across a preparation");
        assert_eq!(reports.last().expect("reported").chain_fraction, 1.0);
        assert_eq!(backend.encodes(), 1);
    }

    #[tokio::test]
    async fn a_click_after_preparing_installs_and_encodes_nothing() {
        let backend = SamFake::new();
        let picture = SamFake::picture();

        prepare(&backend, &picture, LOS_ANGELES, None).await.expect("prepared");

        let (reports, options) = recording();
        let selection = Detection::losangeles(FloatPrecision::Fp16, Point::new(100.0, 80.0));
        let Executed { value, .. } = execute(&backend, None, &picture, &selection, Some(options)).await.expect("ran");

        assert!(!value.is_empty());
        assert_eq!(backend.encodes(), 1, "the click encoded again");
        assert_eq!(backend.decodes(), 1);
        assert!(
            lock(&reports).iter().all(|report| !matches!(report.stage, Stage::Installing(_))),
            "the click installed something"
        );
    }

    #[tokio::test]
    async fn a_cancelled_preparation_keeps_no_encoding() {
        let backend = SamFake::new();
        let options = ExecuteOptions::default();
        // Cancelled while the sessions are being opened, so the hook sees it.
        backend.cancel_on_acquire(options.cancel.clone());

        let outcome = prepare(&backend, &SamFake::picture(), LOS_ANGELES, Some(options)).await;

        assert!(matches!(outcome, Err(InferenceError::Cancelled)), "{outcome:?}");
        assert_eq!(backend.kept(), 0, "a cancelled preparation kept an encoding");
        assert_eq!(backend.encodes(), 0);
    }

    #[tokio::test]
    async fn new_york_prepares_by_opening_its_session() {
        let backend = SamFake::new();

        let report = prepare(&backend, &SamFake::picture(), DetectionVariant::NewYork(FloatPrecision::Fp32), None)
            .await
            .expect("prepared");

        assert_eq!(backend.acquired(), vec!["dt_newyork_fp32".to_string()]);
        assert_eq!(report.actual.len(), 1, "the opened session was not reported");
        assert_eq!(backend.kept(), 0, "New York kept something");
    }
}
