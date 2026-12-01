//! The application starting itself: `Opai::initialize`, the reports it makes on the way, and the [`Ready`] handle it
//! leaves behind.
//!
//! `opai` calls its `on_plan` and `on_progress` callbacks on whichever tokio thread is doing the work. They send their
//! reports into one channel, and a GPUI task on the [`Setup`] entity drains it in batches - everything already queued
//! is applied together and redrawn once. One channel keeps the plan ahead of every progress report.
//!
//! This replaces `gui_tauri`'s IPC channel, its serialized wire types and its progress thinning: there is no boundary
//! to cross, and a burst of reports is one redraw.

pub mod dialog;
#[cfg(debug_assertions)]
mod script;
pub mod state;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_channel::{Receiver, Sender};
use gpui_kit::{App, Context, Global, Task};
use opai::{InitError, InitOptions, Opai, PlannedDependency, Progress, SupportedProviders};

use self::state::{RowState, SetupRow, Status};
use crate::runtime;

/// One row of the plan, before it has reported anything.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanRow {
    /// `Dependency::as_str()`: the key and the label, untranslated. Nothing in this crate matches on `Dependency`.
    pub name: String,
    /// The published size in bytes.
    pub size: u64,
}

impl From<&PlannedDependency> for PlanRow {
    fn from(planned: &PlannedDependency) -> Self {
        Self { name: planned.dependency.as_str().to_string(), size: planned.size }
    }
}

/// One report about one component.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressRow {
    /// Matches the [`PlanRow::name`] of its row.
    pub name: String,
    pub state: RowState,
    /// How far through this component's whole install, in `0..=1`.
    pub fraction: f64,
}

impl From<&Progress> for ProgressRow {
    fn from(progress: &Progress) -> Self {
        Self {
            name: progress.dependency.as_str().to_string(),
            state: RowState::of(progress.phase),
            fraction: progress.fraction,
        }
    }
}

/// What crosses from `opai`'s callbacks to the GPUI thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Report {
    /// Every component this machine needs, in install order. Sent once per attempt, before anything moves.
    Plan(Vec<PlanRow>),
    /// One component's position.
    Progress(ProgressRow),
}

/// The ready application, kept for the life of the process: where later slices find the `Opai` handle and what this
/// machine can run on.
///
/// Set once, on the first success, and never replaced - a retry happens only after a failure, when none exists. Holding
/// the `Opai` holds its single-instance claim for exactly as long as the application runs.
pub struct Ready {
    #[allow(dead_code, reason = "read by the slices that run enhancements through it")]
    pub opai: Opai,
    pub providers: SupportedProviders,
}

impl Global for Ready {}

/// Why an attempt did not finish.
#[derive(Debug)]
pub enum SetupError {
    /// `Opai::initialize` failed. Kept whole, so the failure state can tell its kinds apart.
    Initialize(InitError),
    /// The attempt never reached `opai`: the async runtime is missing, failed to build, or has been shut down. Every
    /// retry would meet the same missing runtime at once.
    Unavailable(String),
    /// The attempt's task did not finish: it panicked or was cancelled.
    Lost(String),
}

impl SetupError {
    /// How the failure dialog draws this failure. The one place a failure is classified.
    pub fn failure(&self) -> Failure {
        match self {
            Self::Initialize(error) => Failure::of(error),
            Self::Unavailable(_) => Failure::Unrecoverable,
            Self::Lost(_) => Failure::Other,
        }
    }
}

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Initialize(error) => error.fmt(f),
            Self::Unavailable(reason) | Self::Lost(reason) => f.write_str(reason),
        }
    }
}

/// The three ways the failure dialog draws a failure: whether it gives the throttling advice and whether it offers Try
/// again.
///
/// | Kind                         | Advice | Try again |
/// |------------------------------|--------|-----------|
/// | [`Failure::Transfer`]        | shown  | offered   |
/// | [`Failure::Unrecoverable`]   | hidden | withheld  |
/// | [`Failure::Other`]           | hidden | offered   |
///
/// Here rather than in `opai` because it is a decision about a dialog: which failures get a paragraph of advice and
/// which get a button. `InitError` names its variants so that "a front end reports each differently"; `cli` prints the
/// message and exits, with no button to withhold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Getting the files did not work: a transfer that did not complete, or files that did not match what was
    /// published.
    Transfer,
    /// A second attempt produces the same answer.
    Unrecoverable,
    /// Everything else, and every variant added after this was written.
    Other,
}

impl Failure {
    /// How `error` is drawn: `gui_tauri`'s `Failure::of`. A variant this crate does not name is [`Failure::Other`].
    pub fn of(error: &InitError) -> Self {
        match error {
            // `HashMismatch` is a transfer failure rather than a verification one: an archive that arrived and hashed
            // wrong is most often a truncated response from the host that throttles them - the same story and advice.
            InitError::Download { .. } | InitError::HashMismatch { .. } | InitError::Transfer { .. } => Self::Transfer,
            // `RuntimeUnavailable` says so itself: it "failed to load earlier in this process and cannot be retried".
            InitError::InvalidName { .. }
            | InitError::InvalidApp { .. }
            | InitError::UnsupportedPlatform { .. }
            | InitError::UnknownProvider { .. }
            | InitError::RuntimeUnavailable { .. } => Self::Unrecoverable,
            // `InitError` is `#[non_exhaustive]`, and `Other` is the safe direction: no advice that might be false, and
            // the button kept, since a retry that fails again costs a click while a missing one costs a restart.
            _ => Self::Other,
        }
    }
}

impl From<InitError> for SetupError {
    fn from(error: InitError) -> Self {
        Self::Initialize(error)
    }
}

/// What an initialization attempt resolves to.
type Outcome = Result<Ready, SetupError>;

/// An attempt's future, run on the tokio runtime.
type Attempt = Pin<Box<dyn Future<Output = Outcome> + Send>>;

/// The application's start-up: the plan's rows, the status and the last failure.
///
/// The status is also the single-flight guard: [`Setup::start`] does nothing while an attempt is in flight, while
/// running or once ready. Everything here runs on the GPUI main thread, so there is no lock - `gui_tauri`'s async
/// mutex guarded against React's double mount and webview reloads, which do not exist here.
#[derive(Default)]
pub struct Setup {
    /// The plan's rows, in install order. Empty until the plan arrives, and replaced by each attempt's plan.
    rows: Vec<SetupRow>,
    status: Status,
    /// The last attempt's failure, set while the status is [`Status::Failed`] and only then.
    failure: Option<SetupError>,
    /// Whether an attempt has started and not resolved. While `Idle` this is what tells an attempt with nothing to
    /// install yet from no attempt at all.
    in_flight: bool,
    /// The task draining the current attempt's reports.
    drain: Option<Task<()>>,
}

impl Setup {
    pub fn rows(&self) -> &[SetupRow] {
        &self.rows
    }

    pub fn status(&self) -> Status {
        self.status
    }

    /// The last attempt's failure, while the status is [`Status::Failed`].
    pub fn failure(&self) -> Option<&SetupError> {
        self.failure.as_ref()
    }

    /// Begins `Opai::initialize` on the tokio runtime, unless an attempt is already running or one has succeeded.
    ///
    /// The one entry point: the shell calls it once when the window opens, and the failure state's Try again calls it
    /// again. Only `Idle` or `Failed` begin an attempt.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if !self.can_start() {
            return;
        }

        let (sender, receiver) = async_channel::unbounded();
        let outcome: Pin<Box<dyn Future<Output = Outcome>>> = match runtime::handle(cx) {
            Ok(handle) => {
                let join = handle.spawn(attempt(sender));
                Box::pin(async move {
                    join.await.unwrap_or_else(|error| {
                        Err(SetupError::Lost(format!("the initialization task did not finish: {error}")))
                    })
                })
            }
            Err(reason) => {
                drop(sender);
                let reason = SetupError::Unavailable(reason.to_string());
                Box::pin(async move { Err(reason) })
            }
        };

        self.begin(receiver, outcome, cx);
    }

    fn can_start(&self) -> bool {
        !self.in_flight && matches!(self.status, Status::Idle | Status::Failed)
    }

    /// Starts draining `receiver` and awaits `outcome`. The seam [`Setup::start`] and the tests share.
    fn begin(
        &mut self,
        receiver: Receiver<Report>,
        outcome: impl Future<Output = Outcome> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.in_flight = true;
        // A retry keeps the dialog up: the previous attempt's rows stay until this attempt's plan replaces them, and
        // the failure goes away with the status that drew it.
        if self.status == Status::Failed {
            self.status = Status::Running;
            self.failure = None;
            cx.notify();
        }

        let reports = receiver.clone();
        self.drain = Some(cx.spawn(async move |this, cx| {
            while let Ok(first) = reports.recv().await {
                let batch: Vec<Report> =
                    std::iter::once(first).chain(std::iter::from_fn(|| reports.try_recv().ok())).collect();
                let applied = this.update(cx, |setup, cx| {
                    setup.apply(batch);
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        }));

        cx.spawn(async move |this, cx| {
            let outcome = outcome.await;
            // Whatever was sent before the attempt resolved is applied first, so a failure is drawn over the rows as
            // they stood when it happened.
            let _ = this.update(cx, |setup, cx| {
                setup.apply(std::iter::from_fn(|| receiver.try_recv().ok()).collect());
                setup.finish(outcome, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Applies `reports` and then puts the status at `status`, for a test of what draws it.
    #[cfg(test)]
    pub fn replay(&mut self, status: Status, reports: Vec<Report>) {
        self.apply(reports);
        self.status = status;
    }

    /// Ends the attempt with `error`, as `finish` does, for a test of the failure state.
    #[cfg(test)]
    pub fn fail(&mut self, error: SetupError) {
        self.status = Status::Failed;
        self.failure = Some(error);
    }

    /// Applies one batch of reports.
    fn apply(&mut self, batch: Vec<Report>) {
        for report in batch {
            match report {
                // Replaces rather than merges: the plan is the authority on what this attempt will do.
                Report::Plan(rows) => {
                    self.rows = rows.into_iter().map(|row| SetupRow::queued(row.name, row.size)).collect();
                }
                Report::Progress(progress) => {
                    if let Some(row) = self.rows.iter_mut().find(|row| row.name == progress.name) {
                        row.state = progress.state;
                        row.fraction = progress.fraction;
                    }
                    // Running on the first report of *work*, so a launch with nothing to install never shows the
                    // dialog. Only ever forward from Idle: a late report must not reopen a dialog already left.
                    if self.status == Status::Idle && progress.state != RowState::Installed {
                        self.status = Status::Running;
                    }
                }
            }
        }
    }

    /// Records how the attempt ended.
    fn finish(&mut self, outcome: Outcome, cx: &mut App) {
        self.in_flight = false;
        self.drain = None;

        match outcome {
            Ok(ready) => {
                tracing::debug!(providers = ?ready.providers, "initialization succeeded; the application is ready");
                self.status = Status::Ready;
                cx.set_global(ready);
            }
            Err(error) => {
                tracing::error!(%error, "initialization failed");
                tracing::debug!(
                    failure = ?error.failure(),
                    shape = ?state::stopped_shape(&self.rows),
                    "the failure dialog draws this failure"
                );
                self.status = Status::Failed;
                self.failure = Some(error);
            }
        }
    }
}

/// The attempt to run: the real initialization, or in a debug build the script `OPAI_GUI_SETUP_SCRIPT` names.
fn attempt(sender: Sender<Report>) -> Attempt {
    #[cfg(debug_assertions)]
    if let Some(script) = script::Script::from_env() {
        return Box::pin(script.play(sender));
    }

    Box::pin(initialize(sender))
}

/// `Opai::initialize`, with both callbacks sending into the channel.
async fn initialize(sender: Sender<Report>) -> Outcome {
    let plan = sender.clone();
    let on_plan: opai::OnPlan = Arc::new(move |rows: &[PlannedDependency]| {
        send(&plan, Report::Plan(rows.iter().map(PlanRow::from).collect()));
    });

    let on_progress: opai::OnProgress = Arc::new(move |progress: &Progress| {
        send(&sender, Report::Progress(ProgressRow::from(progress)));
    });

    let options = InitOptions {
        app: Some(opai::GUI.to_string()),
        on_plan: Some(on_plan),
        on_progress: Some(on_progress),
        ..Default::default()
    };

    let opai = Opai::initialize(opai::APP_NAME, Some(options)).await?;
    let providers = opai.providers();
    Ok(Ready { opai, providers })
}

/// Sends one report. A closed channel means the window went away, which must not fail the install.
fn send(sender: &Sender<Report>, report: Report) {
    if sender.try_send(report).is_err() {
        tracing::debug!("the setup channel is closed; a report was dropped");
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use async_channel::Sender;
    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Entity, TestAppContext};

    use super::{Failure, Outcome, PlanRow, ProgressRow, Report, Setup, SetupError};
    use crate::setup::state::{RowState, Status};

    /// A test attempt: its reports and its outcome are sent by hand.
    struct Harness {
        setup: Entity<Setup>,
        reports: Sender<Report>,
        outcome: Sender<Outcome>,
    }

    /// How many attempts `begin_attempt` actually began.
    type Begun = Rc<RefCell<usize>>;

    fn begin_attempt(
        setup: &Entity<Setup>,
        begun: &Begun,
        cx: &mut TestAppContext,
    ) -> (Sender<Report>, Sender<Outcome>) {
        let (reports, receiver) = async_channel::unbounded();
        let (outcome, outcome_receiver) = async_channel::bounded::<Outcome>(1);
        let begun = begun.clone();
        setup.update(cx, |setup, cx| {
            // `start`'s guard, then `begin` with this test's channels in place of the runtime's.
            if setup.can_start() {
                *begun.borrow_mut() += 1;
                setup.begin(
                    receiver,
                    async move {
                        // A test that never resolves its attempt drops the sender at its end: still in flight.
                        match outcome_receiver.recv().await {
                            Ok(outcome) => outcome,
                            Err(_) => std::future::pending().await,
                        }
                    },
                    cx,
                );
            }
        });
        (reports, outcome)
    }

    fn harness(cx: &mut TestAppContext) -> (Harness, Begun) {
        let setup = cx.new(|_| Setup::default());
        let begun = Begun::default();
        let (reports, outcome) = begin_attempt(&setup, &begun, cx);
        (Harness { setup, reports, outcome }, begun)
    }

    fn plan() -> Report {
        Report::Plan(vec![
            PlanRow { name: "ONNX Runtime".into(), size: 184_000_000 },
            PlanRow { name: "NVIDIA CUDA".into(), size: 612_000_000 },
        ])
    }

    fn progress(name: &str, state: RowState, fraction: f64) -> Report {
        Report::Progress(ProgressRow { name: name.into(), state, fraction })
    }

    fn transfer_failure() -> Outcome {
        Err(opai::InitError::Transfer { dependency: "NVIDIA CUDA", reason: "connection reset".into() }.into())
    }

    fn status(harness: &Harness, cx: &mut TestAppContext) -> Status {
        harness.setup.read_with(cx, |setup, _| setup.status())
    }

    #[gpui::test]
    fn reports_that_are_all_already_installed_leave_the_status_idle(cx: &mut TestAppContext) {
        let (harness, _) = harness(cx);
        harness.reports.try_send(plan()).unwrap();
        harness.reports.try_send(progress("ONNX Runtime", RowState::Installed, 1.0)).unwrap();
        harness.reports.try_send(progress("NVIDIA CUDA", RowState::Installed, 1.0)).unwrap();
        cx.run_until_parked();

        assert_eq!(status(&harness, cx), Status::Idle);
        assert_eq!(harness.setup.read_with(cx, |setup, _| setup.rows().len()), 2);
    }

    #[gpui::test]
    fn the_first_download_moves_the_status_to_running(cx: &mut TestAppContext) {
        let (harness, _) = harness(cx);
        harness.reports.try_send(plan()).unwrap();
        harness.reports.try_send(progress("ONNX Runtime", RowState::Installed, 1.0)).unwrap();
        cx.run_until_parked();
        assert_eq!(status(&harness, cx), Status::Idle);

        harness.reports.try_send(progress("NVIDIA CUDA", RowState::Downloading, 0.0)).unwrap();
        cx.run_until_parked();
        assert_eq!(status(&harness, cx), Status::Running);
    }

    #[gpui::test]
    fn repeated_reports_for_one_component_occupy_one_row(cx: &mut TestAppContext) {
        let (harness, _) = harness(cx);
        harness.reports.try_send(plan()).unwrap();
        for fraction in [0.1, 0.2, 0.3] {
            harness.reports.try_send(progress("NVIDIA CUDA", RowState::Downloading, fraction)).unwrap();
        }
        cx.run_until_parked();

        harness.setup.read_with(cx, |setup, _| {
            let names: Vec<&str> = setup.rows().iter().map(|row| row.name.as_str()).collect();
            assert_eq!(names, ["ONNX Runtime", "NVIDIA CUDA"]);
            assert_eq!(setup.rows()[1].fraction, 0.3);
        });
    }

    #[gpui::test]
    fn a_second_start_while_running_begins_nothing(cx: &mut TestAppContext) {
        let (harness, begun) = harness(cx);
        harness.reports.try_send(plan()).unwrap();
        harness.reports.try_send(progress("NVIDIA CUDA", RowState::Downloading, 0.1)).unwrap();
        cx.run_until_parked();
        assert_eq!(status(&harness, cx), Status::Running);

        let _second = begin_attempt(&harness.setup, &begun, cx);
        assert_eq!(*begun.borrow(), 1);

        // Nor while idle with the first attempt still in flight.
        let (idle, begun) = self::harness(cx);
        let _second = begin_attempt(&idle.setup, &begun, cx);
        assert_eq!(*begun.borrow(), 1);
    }

    #[gpui::test]
    fn a_failure_is_kept_and_allows_a_new_start(cx: &mut TestAppContext) {
        let (harness, begun) = harness(cx);
        harness.reports.try_send(plan()).unwrap();
        harness.reports.try_send(progress("NVIDIA CUDA", RowState::Downloading, 0.4)).unwrap();
        harness.outcome.try_send(transfer_failure()).unwrap();
        cx.run_until_parked();

        assert_eq!(status(&harness, cx), Status::Failed);
        harness.setup.read_with(cx, |setup, _| {
            let failure = setup.failure().map(ToString::to_string);
            assert_eq!(failure.as_deref(), Some("could not install NVIDIA CUDA: connection reset"));
            // The rows as they stood when the failure arrived.
            assert_eq!(setup.rows()[1].fraction, 0.4);
        });

        let (reports, _outcome) = begin_attempt(&harness.setup, &begun, cx);
        assert_eq!(*begun.borrow(), 2);
        harness.setup.read_with(cx, |setup, _| {
            // The dialog stays up through a retry, and the failure goes with the status that drew it.
            assert_eq!(setup.status(), Status::Running);
            assert!(setup.failure().is_none());
        });

        // The retry's plan replaces the rows.
        reports.try_send(Report::Plan(vec![PlanRow { name: "ONNX Runtime".into(), size: 1 }])).unwrap();
        cx.run_until_parked();
        assert_eq!(harness.setup.read_with(cx, |setup, _| setup.rows().len()), 1);
    }

    #[test]
    fn transfer_failures_are_classified_as_transfers() {
        let mismatch = opai::InitError::HashMismatch {
            url: "https://example.invalid/a.7z".into(),
            expected: "aa".into(),
            actual: "bb".into(),
        };
        let transfer = opai::InitError::Transfer { dependency: "NVIDIA CUDA", reason: "connection reset".into() };

        assert_eq!(Failure::of(&mismatch), Failure::Transfer);
        assert_eq!(Failure::of(&transfer), Failure::Transfer);
    }

    #[test]
    fn an_unsupported_platform_is_unrecoverable() {
        let error = opai::InitError::UnsupportedPlatform { dependency: "ONNX Runtime", os: "plan9", arch: "mips" };
        assert_eq!(SetupError::from(error).failure(), Failure::Unrecoverable);
    }

    #[test]
    fn a_variant_without_an_arm_is_other() {
        let error = opai::InitError::AlreadyRunning { holder: None };
        assert_eq!(Failure::of(&error), Failure::Other);
    }

    #[test]
    fn failures_that_never_reached_opai_are_classified_too() {
        assert_eq!(SetupError::Unavailable("no runtime".into()).failure(), Failure::Unrecoverable);
        assert_eq!(SetupError::Lost("panicked".into()).failure(), Failure::Other);
    }

    #[test]
    fn the_message_is_the_library_sentence_alone() {
        let error = SetupError::from(opai::InitError::Transfer { dependency: "NVIDIA CUDA", reason: "reset".into() });
        assert_eq!(error.to_string(), "could not install NVIDIA CUDA: reset");
        assert_eq!(
            SetupError::Unavailable("the async runtime was shut down".into()).to_string(),
            "the async runtime was shut down"
        );
    }
}
