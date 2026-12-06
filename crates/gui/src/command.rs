//! The span every user action that starts `opai` work runs inside: the root of that action's trace.
//!
//! Each action runs inside a span under the `gui::command` target, and that span is the root of its trace. The target
//! and the span names are fixed so the existing Tempo queries and dashboards keep working, and `opai`'s unit spans,
//! which take the current span as their parent, are beneath it. The span carries `outcome` (`finished`, `failed` or
//! `stopped`) and, on a failure, `error`, and nothing else: no path, no file name, no other argument of the action.
//!
//! `error` is a fixed reason, never the failure's own text: `opai`'s errors name the files they failed on ("failed to
//! read /Users/…/a.jpg: …"), and a span may not carry a path. The full text stays in the log's records.
//!
//! A span does not follow work onto another thread by itself, so the action's work is put on the tokio runtime through
//! [`spawn`] or [`spawn_blocking`], which run it inside the span there. Recording the analytics choice has no span: see
//! [`crate::analytics`].

use std::future::Future;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use tracing::instrument::WithSubscriber;
use tracing::{Instrument, Span};

/// The target every action's span is opened under.
pub const TARGET: &str = "gui::command";

/// An action that starts `opai` work. Its span's name is fixed, so the Tempo dashboards keep working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Images chosen with the picker, described.
    OpenImages,
    /// Images dropped on the canvas, described.
    DescribeImages,
    Enhance,
    /// An Autopilot analysis.
    Suggest,
    DetectFaces,
    /// One file of an export batch.
    Export,
    RevealExport,
    RevealImage,
    /// Automatic selection made ready when the Object Removal dialog opens.
    PrepareSelection,
    /// A click of the Auto tool, selecting an object.
    SelectObject,
}

impl Command {
    /// Every action, for the test that pins their names.
    #[cfg(test)]
    pub const ALL: [Self; 10] = [
        Self::OpenImages,
        Self::DescribeImages,
        Self::Enhance,
        Self::Suggest,
        Self::DetectFaces,
        Self::Export,
        Self::RevealExport,
        Self::RevealImage,
        Self::PrepareSelection,
        Self::SelectObject,
    ];

    /// Opens the action's span: named after it, at `info`, under [`TARGET`], with `outcome` and `error` left for
    /// [`end`] to record. Opened where it is called, so an action started from the window roots a trace of its own.
    pub fn span(self) -> Span {
        // A span's name is part of its static metadata, so each one is written out.
        macro_rules! span {
            ($name:literal) => {
                tracing::info_span!(
                    target: TARGET,
                    $name,
                    outcome = tracing::field::Empty,
                    error = tracing::field::Empty
                )
            };
        }

        match self {
            Self::OpenImages => span!("open_images"),
            Self::DescribeImages => span!("describe_images"),
            Self::Enhance => span!("enhance"),
            Self::Suggest => span!("suggest"),
            Self::DetectFaces => span!("detect_faces"),
            Self::Export => span!("export"),
            Self::RevealExport => span!("reveal_export"),
            Self::RevealImage => span!("reveal_image"),
            Self::PrepareSelection => span!("prepare_selection"),
            Self::SelectObject => span!("select_object"),
        }
    }
}

/// How an action ended.
pub enum Ended {
    /// It did what was asked.
    Finished,
    /// It was withdrawn: by the user, by newer work displacing it, or by the application shutting down. Never failed.
    Stopped,
    /// It failed, for this fixed reason, which names no file: the full text is the log's, never the span's.
    Failed(&'static str),
}

/// What an action answers, read for how it ended.
pub trait Outcome {
    fn ended(&self) -> Ended;
}

/// Records on `span` how its action ended. `error` is what the collector's bridge turns into a failed status.
pub fn end(span: &Span, ended: Ended) {
    match ended {
        Ended::Finished => {
            span.record("outcome", "finished");
        }
        Ended::Stopped => {
            span.record("outcome", "stopped");
        }
        Ended::Failed(error) => {
            span.record("error", error);
            span.record("outcome", "failed");
        }
    }
}

/// Runs `work` on the runtime `handle` names, inside `command`'s span, and records how it ended when it does.
pub fn spawn<T, F>(command: Command, handle: &Handle, work: F) -> JoinHandle<T>
where
    T: Outcome + Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let span = command.span();
    // With the subscriber this thread records to, which is the global one in the application and a test's own
    // recorder under test, so the work's records and spans go where the action's span does.
    handle.spawn(
        async move {
            let answer = work.instrument(span.clone()).await;
            end(&span, answer.ended());

            answer
        }
        .with_current_subscriber(),
    )
}

/// [`spawn`], for blocking work on the runtime's blocking pool.
pub fn spawn_blocking<T, F>(command: Command, handle: &Handle, work: F) -> JoinHandle<T>
where
    T: Outcome + Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let span = command.span();
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    handle.spawn_blocking(move || {
        tracing::dispatcher::with_default(&dispatch, || {
            let answer = span.in_scope(work);
            end(&span, answer.ended());

            answer
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_log::{Recorded, Recording};

    /// An action's answer that ends as the test says.
    #[derive(Debug)]
    enum Probe {
        Stopped,
        Failed,
    }

    impl Outcome for Result<(), Probe> {
        fn ended(&self) -> Ended {
            match self {
                Ok(()) => Ended::Finished,
                Err(Probe::Stopped) => Ended::Stopped,
                Err(Probe::Failed) => Ended::Failed("the probe failed"),
            }
        }
    }

    /// `answer`, from an `enhance` action that opens a unit span the way `opai` does, on a runtime on this thread.
    fn run(answer: Result<(), Probe>, blocking: bool) -> Recorded {
        let recording = Recording::start();
        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("a runtime");

        let unit = || tracing::info_span!(target: "opai::unit", "enhancement").in_scope(|| ());
        let ran = if blocking {
            runtime.block_on(spawn_blocking(Command::Enhance, runtime.handle(), move || {
                unit();
                answer
            }))
        } else {
            runtime.block_on(spawn(Command::Enhance, runtime.handle(), async move {
                tokio::task::yield_now().await;
                unit();
                answer
            }))
        };
        let _answer = ran.expect("the action ran");

        recording.recorded()
    }

    #[test]
    fn the_librarys_work_is_beneath_the_actions_span_across_the_runtime() {
        for blocking in [false, true] {
            let seen = run(Ok(()), blocking);

            let action = seen.spans.iter().find(|span| span.target == TARGET).expect("the action's span");
            assert_eq!(action.name, "enhance");
            assert_eq!(action.parent, None, "the action is not the root of its trace");
            let unit = seen.spans.iter().find(|span| span.target == "opai::unit").expect("the unit's span");
            assert_eq!(unit.parent, Some(action.id), "the unit is not beneath the action (blocking: {blocking})");
            assert_eq!(action.field("outcome"), Some("finished"));
            assert_eq!(action.field("error"), None);
        }
    }

    #[test]
    fn a_failure_records_failed_and_its_reason_and_a_stop_records_stopped_alone() {
        let seen = run(Err(Probe::Failed), false);
        let action = seen.spans.iter().find(|span| span.target == TARGET).expect("the action's span");
        assert_eq!((action.field("outcome"), action.field("error")), (Some("failed"), Some("the probe failed")));

        let seen = run(Err(Probe::Stopped), false);
        let action = seen.spans.iter().find(|span| span.target == TARGET).expect("the action's span");
        assert_eq!((action.field("outcome"), action.field("error")), (Some("stopped"), None));
    }

    #[test]
    fn every_action_has_its_fixed_span_name_and_carries_nothing_else() {
        let recording = Recording::start();
        for command in Command::ALL {
            drop(command.span());
        }
        let seen = recording.recorded();

        let names: Vec<&str> = seen.spans.iter().map(|span| span.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "open_images",
                "describe_images",
                "enhance",
                "suggest",
                "detect_faces",
                "export",
                "reveal_export",
                "reveal_image",
                "prepare_selection",
                "select_object"
            ]
        );
        for span in &seen.spans {
            assert_eq!(span.target, TARGET);
            assert_eq!(span.declared, ["outcome", "error"], "`{}` declares more than how it ended", span.name);
            assert!(span.fields.is_empty(), "`{}` was opened with a value: {:?}", span.name, span.fields);
        }
    }

    /// Every action is started somewhere, through this module: nothing else stops a new call into `opai` from skipping
    /// its span, so the call sites are read from the sources.
    #[test]
    fn every_action_is_started_through_its_span() {
        let sources = [
            include_str!("images/backend.rs"),
            include_str!("images/opening.rs"),
            include_str!("images/reveal.rs"),
            include_str!("export/written.rs"),
            include_str!("reveal.rs"),
        ]
        .concat();

        for command in Command::ALL {
            let named = format!("Command::{command:?}");
            assert!(sources.contains(&named), "`{named}` is never started");
        }
        // The backend reaches `opai` only through this module's spawns.
        let backend = include_str!("images/backend.rs");
        let code = &backend[..backend.find("#[cfg(test)]").unwrap_or(backend.len())];
        for direct in [
            "handle.spawn(run_chain",
            "handle.spawn(export_file",
            "handle.spawn(detect_faces",
            "handle.spawn(analyse",
        ] {
            assert!(!code.contains(direct), "`{direct}` starts `opai` work outside an action's span");
        }
    }
}
