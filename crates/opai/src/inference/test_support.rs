//! The fixtures the drivers' tests share: a sink for a chain run's reports, and the one property every report
//! sequence must have.
//!
//! The pictures those tests run are `imaging::test_support`'s, and the backends they run them through are
//! `pipeline::test_support`'s; what is left here is about orchestration alone.

use std::sync::{Arc, Mutex};

use crate::inference::process::ProcessOptions;
use crate::inference::progress::InferenceProgress;
use crate::pipeline::test_support::stub_backend_runs;
use crate::task::lock;

/// A sink collecting every report a chain run makes, and the options that route the run into it.
///
/// The same decision [`crate::progress::recording`] makes one layer down, and for the same reason: the
/// `Arc<Mutex<Vec<_>>>` plus the closure that pushes into it plus the `ProcessOptions` around it was written out four
/// times across the chain's tests, so a change to `OnInference`'s shape was four edits. The collector is handed back
/// alongside the options because a caller that also drives a fake backend needs to share it.
pub(crate) fn recording() -> (Arc<Mutex<Vec<InferenceProgress>>>, ProcessOptions) {
    let reports: Arc<Mutex<Vec<InferenceProgress>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&reports);

    let options = ProcessOptions {
        on_progress: Some(Arc::new(move |report: &InferenceProgress| lock(&sink).push(report.clone()))),
        ..Default::default()
    };

    (reports, options)
}

/// Fails unless the chain fraction never goes backwards across `reports`.
///
/// The one property every progress test shares, and the one a front end actually depends on: a bar that retreats is
/// worse than one that jumps. `context` names which handover is being checked, so a failure says which of them moved.
pub(crate) fn assert_never_decreases(reports: &[InferenceProgress], context: &str) {
    for pair in reports.windows(2) {
        assert!(
            pair[1].chain_fraction >= pair[0].chain_fraction,
            "the bar went backwards {context}: {} then {}",
            pair[0].chain_fraction,
            pair[1].chain_fraction
        );
    }
}

/// What a [`SamFake`]'s graphs were asked, so a test can count encodes and decodes.
#[derive(Default)]
pub(crate) struct SamLog {
    encodes: std::sync::atomic::AtomicUsize,
    decodes: std::sync::atomic::AtomicUsize,
    /// Whether the encoder takes long enough for a second caller to arrive while it runs.
    slow: std::sync::atomic::AtomicBool,
}

/// A session of a [`SamFake`]: what it records into.
pub(crate) struct SamSession {
    log: Arc<SamLog>,
}

/// A backend standing in for Los Angeles's two graphs (and opening New York's without running it), with a store of
/// its own, an install that happens once per artifact, and a token it can cancel while a session is being opened.
///
/// The graphs answer through `losangeles::answer_encoder` and `answer_decoder`: synthetic shapes, not a selection.
pub(crate) struct SamFake {
    log: Arc<SamLog>,
    retained: Arc<crate::pipeline::Retained>,
    installed: Mutex<std::collections::HashSet<String>>,
    acquired: Mutex<Vec<String>>,
    cancels: Mutex<Option<tokio_util::sync::CancellationToken>>,
}

impl SamFake {
    pub(crate) fn new() -> Self {
        Self {
            log: Arc::default(),
            retained: Arc::default(),
            installed: Mutex::default(),
            acquired: Mutex::default(),
            cancels: Mutex::default(),
        }
    }

    /// A 400 × 300 photograph with an identity.
    pub(crate) fn picture() -> crate::image::Picture {
        crate::image::Picture::new(
            "/pictures/street.jpg",
            Arc::new(image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(400, 300, image::Rgb([40, 90, 160])))),
            "0123456789abcdef",
        )
    }

    /// Cancels `token` the next time a session is opened.
    pub(crate) fn cancel_on_acquire(&self, token: tokio_util::sync::CancellationToken) {
        *lock(&self.cancels) = Some(token);
    }

    /// Makes every encode take 150 ms, so a concurrent caller arrives while one is running.
    pub(crate) fn slow_encoder(&self) {
        self.log.slow.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn encodes(&self) -> usize {
        self.log.encodes.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(crate) fn decodes(&self) -> usize {
        self.log.decodes.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// How many values the store keeps.
    pub(crate) fn kept(&self) -> usize {
        self.retained.len()
    }

    /// Every artifact a session was opened for, in order.
    pub(crate) fn acquired(&self) -> Vec<String> {
        lock(&self.acquired).clone()
    }
}

impl crate::pipeline::Backend for SamFake {
    type Session = SamSession;
    type Error = std::io::Error;

    async fn acquire(
        &self,
        artifact: &crate::models::ArtifactId,
        _profile: &rust_sak::ai::Tuning,
        _requested: crate::providers::ExecutionProvider,
        interest: &crate::sessions::Interest,
    ) -> Result<crate::sessions::SessionHandle<Self::Session>, crate::error::SessionError> {
        use crate::progress::{Dependency, Phase, Progress};

        lock(&self.acquired).push(artifact.as_str().to_string());

        if let Some(token) = lock(&self.cancels).take() {
            token.cancel();
        }

        if lock(&self.installed).insert(artifact.as_str().to_string())
            && let Some(report) = &interest.on_progress
        {
            for fraction in [0.5, 1.0] {
                report(&Progress {
                    dependency: Dependency::Model(artifact.clone()),
                    phase: Phase::Downloading,
                    bytes: 0,
                    total: None,
                    fraction,
                });
            }
        }

        Ok(crate::sessions::SessionHandle::held(
            SamSession { log: Arc::clone(&self.log) },
            crate::providers::ExecutionProvider::Cpu,
        ))
    }

    fn run_named_outputs(
        handle: &crate::sessions::SessionHandle<Self::Session>,
        _input: &[f32],
        _input_shape: crate::pipeline::session::GraphShape,
        outputs: &mut [crate::pipeline::session::NamedOutput<'_>],
    ) -> Result<(), Self::Error> {
        // New York's graph is the other one taking this seam; it is answered with no face.
        if outputs.iter().any(|output| output.name == "loc") {
            crate::models::detection::newyork::answer_graph(outputs, None);
            return Ok(());
        }

        let log = &handle.session().log;
        log.encodes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

        if log.slow.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }

        crate::models::detection::losangeles::answer_encoder(outputs);
        Ok(())
    }

    fn run_named(
        handle: &crate::sessions::SessionHandle<Self::Session>,
        inputs: &[crate::pipeline::session::NamedInput<'_>],
        outputs: &mut [crate::pipeline::session::NamedOutput<'_>],
    ) -> Result<(), Self::Error> {
        handle.session().log.decodes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        crate::models::detection::losangeles::answer_decoder(inputs, outputs);
        Ok(())
    }

    fn retained(&self) -> &Arc<crate::pipeline::Retained> {
        &self.retained
    }

    stub_backend_runs!("Los Angeles takes the two named seams"; run_tile, run_graph, run_weighted);
}
