//! The application starting itself: `Opai::initialize`, the reports it makes on the way, and the [`Ready`] handle it
//! leaves behind.
//!
//! `opai` calls its `on_plan` and `on_progress` callbacks on whichever tokio thread is doing the work. They send their
//! reports into one channel, and a GPUI task on the [`Setup`] entity drains it in batches - everything already queued
//! is applied together and redrawn once. One channel keeps the plan ahead of every progress report, and a burst of
//! reports is one redraw.
//!
//! Before it, the application needs a storage location: see [`choosing`].

pub mod choosing;
pub mod dialog;
#[cfg(test)]
pub mod fixtures;
pub mod location;
mod location_screen;
#[cfg(debug_assertions)]
mod script;
pub mod state;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_channel::{Receiver, Sender};
use gpui_kit::{App, Context, Global, SharedString, Task};
use opai::{InitError, InitOptions, Opai, PlannedDependency, Progress, SupportedProviders};

use self::choosing::{Choosing, Why};
use self::state::{RowState, SetupRow, Status};
use crate::runtime;

impl From<&PlannedDependency> for SetupRow {
    /// A plan row before it has reported anything. `Dependency::as_str()` is both the key and the label, untranslated:
    /// nothing in this crate matches on `Dependency`.
    fn from(planned: &PlannedDependency) -> Self {
        Self::queued(planned.dependency.as_str(), planned.size)
    }
}

/// One report about one component.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressRow {
    /// Matches the [`SetupRow::name`] of its row.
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
    /// Every component this machine needs, in install order, each queued. Sent once per attempt, before anything moves.
    Plan(Vec<SetupRow>),
    /// One component's position.
    Progress(ProgressRow),
}

/// The ready application, kept for the life of the process: where later slices find the `Opai` handle and what this
/// machine can run on.
///
/// Set once, on the first success, and never replaced - a retry happens only after a failure, when none exists. Holding
/// the `Opai` holds its single-instance claim for exactly as long as the application runs.
pub struct Ready {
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
    /// How `error` is drawn. A variant this crate does not name is [`Failure::Other`].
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

/// A failed attempt: the error, and its message rendered once for the dialog to draw and copy.
#[derive(Debug)]
pub struct Fault {
    pub error: SetupError,
    pub message: SharedString,
}

impl From<SetupError> for Fault {
    fn from(error: SetupError) -> Self {
        let message = error.to_string().into();
        Self { error, message }
    }
}

/// Where the start-up has got to, with what each stage carries. [`Status`] is its `Copy` view.
#[derive(Debug, Default)]
enum Phase {
    /// No attempt yet.
    #[default]
    Idle,
    /// Where the storage location stands is being read: the status is still `Idle`.
    Locating,
    /// The location screen is up. Still this once the user continued, until the attempt reports work or succeeds.
    Choosing(Choosing),
    /// An attempt is in flight and has reported no work: the status is still `Idle`.
    Checking,
    Running,
    Failed(Fault),
    /// What the ready application offers: a copy of [`Ready::providers`], which the shell's dialogs are derived from
    /// and which a test can replay without a real `Opai`.
    Ready(SupportedProviders),
}

/// The application's start-up: the plan's rows and the phase.
///
/// The phase is also the single-flight guard: [`Setup::start`] does nothing while the location is being asked for, while
/// an attempt is in flight, while running or once ready. Everything here runs on the GPUI main thread, so there is no
/// lock.
#[derive(Default)]
pub struct Setup {
    /// The plan's rows, in install order. Empty until the plan arrives, and replaced by each attempt's plan.
    rows: Vec<SetupRow>,
    phase: Phase,
    /// The task draining the current attempt's reports.
    drain: Option<Task<()>>,
    /// What this machine's components come to, once looked up.
    download_size: Option<u64>,
    /// How many times the location's selection was acted on, which tells a late check of a folder from the last one.
    picks: usize,
    /// What a test runs in place of the real initialization.
    #[cfg(test)]
    attempts: Option<tests::Attempts>,
}

impl Setup {
    pub fn rows(&self) -> &[SetupRow] {
        &self.rows
    }

    pub fn status(&self) -> Status {
        match self.phase {
            Phase::Idle | Phase::Locating | Phase::Checking => Status::Idle,
            Phase::Choosing(_) => Status::Choosing,
            Phase::Running => Status::Running,
            Phase::Failed(_) => Status::Failed,
            Phase::Ready(_) => Status::Ready,
        }
    }

    /// What this machine offers, once the status is [`Status::Ready`].
    pub fn providers(&self) -> Option<&SupportedProviders> {
        match &self.phase {
            Phase::Ready(providers) => Some(providers),
            _ => None,
        }
    }

    /// The last attempt's failure, while the status is [`Status::Failed`].
    pub fn failure(&self) -> Option<&Fault> {
        match &self.phase {
            Phase::Failed(fault) => Some(fault),
            _ => None,
        }
    }

    /// Starts the application: asks for a storage location if there is none to use, and begins `Opai::initialize`.
    ///
    /// The one entry point: the shell calls it once when the window opens, and the failure state's Try again calls it
    /// again. Only `Idle` or `Failed` begin anything.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        match self.phase {
            Phase::Idle => self.locate(cx),
            // The location was settled before the attempt that failed, and one that has gone since is reported by the
            // next.
            Phase::Failed(_) => self.launch(cx),
            _ => {}
        }
    }

    /// Begins `Opai::initialize` on the tokio runtime.
    fn launch(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        if let Some(attempts) = &self.attempts {
            let (receiver, outcome) = attempts.begin();
            self.begin(receiver, outcome, cx);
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

    /// Starts draining `receiver` and awaits `outcome`. The seam [`Setup::launch`] and the tests share.
    fn begin(
        &mut self,
        receiver: Receiver<Report>,
        outcome: impl Future<Output = Outcome> + 'static,
        cx: &mut Context<Self>,
    ) {
        // A retry keeps the dialog up: the previous attempt's rows stay until this attempt's plan replaces them, and
        // the failure goes away with the phase that drew it.
        match self.phase {
            Phase::Failed(_) => {
                self.phase = Phase::Running;
                cx.notify();
            }
            // The location screen stays until there is something else to show.
            Phase::Choosing(_) => {}
            _ => self.phase = Phase::Checking,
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

    /// Applies `reports` and then puts the status at `status`, for a test of what draws it. `Failed` gets a placeholder
    /// error; [`Setup::fail`] sets a real one. `Ready` offers no NVIDIA provider; [`Setup::ready`] chooses.
    #[cfg(test)]
    pub fn replay(&mut self, status: Status, reports: Vec<Report>) {
        self.apply(reports);
        self.phase = match status {
            Status::Idle => Phase::Idle,
            Status::Choosing => Phase::Choosing(Choosing::new(Why::New, location::scripted::default_folder())),
            Status::Running => Phase::Running,
            Status::Ready => Phase::Ready(SupportedProviders::detect(false, false)),
            Status::Failed => Phase::Failed(SetupError::Lost("replayed".into()).into()),
        };
    }

    /// Ends the attempt in success with `providers` offered, as `finish` does, for a test of what is drawn once ready.
    #[cfg(test)]
    pub fn ready(&mut self, providers: SupportedProviders) {
        self.drain = None;
        self.phase = Phase::Ready(providers);
    }

    /// Ends the attempt with `error`, as `finish` does, for a test of the failure state.
    #[cfg(test)]
    pub fn fail(&mut self, error: SetupError) {
        self.phase = Phase::Failed(error.into());
    }

    /// What a success does once the [`Ready`] global is set: the phase that draws it, and the sweep of models unused
    /// for too long, which runs at most once per process because only `Idle` or `Failed` begin an attempt.
    fn succeed(&mut self, providers: SupportedProviders, cx: &mut App) {
        self.phase = Phase::Ready(providers);
        crate::settings::storage::sweep_after_setup(cx);
    }

    /// Applies one batch of reports.
    fn apply(&mut self, batch: Vec<Report>) {
        for report in batch {
            match report {
                // Replaces rather than merges: the plan is the authority on what this attempt will do.
                Report::Plan(rows) => self.rows = rows,
                Report::Progress(progress) => {
                    if let Some(row) = self.rows.iter_mut().find(|row| row.name == progress.name) {
                        row.state = progress.state;
                        row.fraction = progress.fraction;
                    }
                    // Running on the first report of *work*, so a launch with nothing to install never shows the
                    // dialog. Only ever forward from Idle, or from the location screen the user continued from: a late
                    // report must not reopen a dialog already left.
                    let waiting = match &self.phase {
                        Phase::Idle | Phase::Checking => true,
                        Phase::Choosing(choosing) => choosing.busy,
                        _ => false,
                    };
                    if waiting && progress.state != RowState::Installed {
                        self.phase = Phase::Running;
                    }
                }
            }
        }
    }

    /// Records how the attempt ended.
    fn finish(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        self.drain = None;

        match outcome {
            Ok(ready) => {
                tracing::debug!(providers = ?ready.providers, "initialization succeeded; the application is ready");
                let providers = ready.providers;
                cx.set_global(ready);
                self.succeed(providers, cx);
            }
            // Not a failed setup: the user can choose another location, or bring this one back.
            Err(SetupError::Initialize(InitError::LocationUnavailable { path })) => {
                tracing::warn!("the storage location is not available");
                let failure = InitError::LocationUnavailable { path: path.clone() };
                self.ask(Why::Missing(path), Some(failure.into()), cx);
            }
            Err(error) => {
                tracing::error!(%error, "initialization failed");
                tracing::debug!(
                    failure = ?error.failure(),
                    shape = ?state::stopped_shape(&self.rows, state::stopped_row(&self.rows)),
                    "the failure dialog draws this failure"
                );
                self.phase = Phase::Failed(error.into());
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
        send(&plan, Report::Plan(rows.iter().map(SetupRow::from).collect()));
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
pub(super) mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use async_channel::{Receiver, Sender};
    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Entity, TestAppContext};

    use opai::SupportedProviders;

    use super::{Failure, Outcome, Phase, Report, Setup, SetupError};
    use crate::settings::storage::test_sweeps;
    use crate::setup::fixtures::{plan, progress};
    use crate::setup::state::{RowState, SetupRow, Status};

    /// A test attempt: its reports and its outcome are sent by hand.
    struct Harness {
        setup: Entity<Setup>,
        reports: Sender<Report>,
        outcome: Sender<Outcome>,
    }

    /// Where one attempt's reports and its outcome are sent.
    type Ends = (Sender<Report>, Sender<Outcome>);

    /// The attempts a [`Setup`] begins on its own, each with its reports and its outcome sent by hand.
    #[derive(Clone, Default)]
    pub struct Attempts(Rc<RefCell<Vec<Ends>>>);

    impl Attempts {
        /// The reports and the outcome of one more attempt, for [`Setup::begin`].
        pub fn begin(&self) -> (Receiver<Report>, impl Future<Output = Outcome> + 'static) {
            let (reports, receiver) = async_channel::unbounded();
            let (outcome, answer) = async_channel::bounded::<Outcome>(1);
            self.0.borrow_mut().push((reports, outcome));
            (receiver, async move {
                match answer.recv().await {
                    Ok(outcome) => outcome,
                    Err(_) => std::future::pending().await,
                }
            })
        }

        pub fn count(&self) -> usize {
            self.0.borrow().len()
        }

        /// Sends `report` from the last attempt.
        pub fn report(&self, report: Report) {
            self.0.borrow().last().expect("an attempt began").0.try_send(report).unwrap();
        }

        /// Ends the last attempt with `error`.
        pub fn fail(&self, error: opai::InitError) {
            self.0.borrow().last().expect("an attempt began").1.try_send(Err(error.into())).unwrap();
        }
    }

    impl Setup {
        /// One whose attempts are `attempts`'s.
        pub fn scripted(attempts: &Attempts) -> Self {
            Self { attempts: Some(attempts.clone()), ..Self::default() }
        }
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
            if matches!(setup.phase, Phase::Idle | Phase::Failed(_)) {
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
        assert_eq!(harness.setup.read_with(cx, |setup, _| setup.rows().len()), 4);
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
            assert_eq!(names, ["ONNX Runtime", "NVIDIA CUDA", "NVIDIA cuDNN", "NVIDIA TensorRT"]);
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
            let failure = setup.failure().map(|fault| fault.message.to_string());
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
        reports.try_send(Report::Plan(vec![SetupRow::queued("ONNX Runtime", 1)])).unwrap();
        cx.run_until_parked();
        assert_eq!(harness.setup.read_with(cx, |setup, _| setup.rows().len()), 1);
    }

    /// The settings with auto-delete as given, for this session only, and the sweep counter at zero.
    fn auto_delete(on: bool, cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::settings::init_in(cx, None);
            crate::settings::update(cx, |settings| settings.auto_delete = on);
        });
        test_sweeps::reset();
    }

    /// Ends the attempt in success, as `finish(Ok)` does once the `Ready` global is set: a test cannot build the `Opai`
    /// a real `Ready` holds, so the success is driven from the step after it.
    pub fn succeed(setup: &Entity<Setup>, cx: &mut TestAppContext) {
        setup.update(cx, |setup, cx| {
            setup.drain = None;
            setup.succeed(SupportedProviders::detect(false, false), cx);
        });
    }

    #[gpui::test]
    fn with_auto_delete_off_a_success_sweeps_nothing(cx: &mut TestAppContext) {
        auto_delete(false, cx);
        let (harness, _) = harness(cx);

        succeed(&harness.setup, cx);

        assert_eq!(status(&harness, cx), Status::Ready);
        assert_eq!(test_sweeps::count(), 0);
    }

    #[gpui::test]
    fn with_auto_delete_on_a_success_sweeps_once(cx: &mut TestAppContext) {
        auto_delete(true, cx);
        let (harness, _) = harness(cx);

        succeed(&harness.setup, cx);

        assert_eq!(test_sweeps::count(), 1);
    }

    #[gpui::test]
    fn a_failure_then_a_successful_retry_sweeps_once(cx: &mut TestAppContext) {
        auto_delete(true, cx);
        let (harness, begun) = harness(cx);
        harness.outcome.try_send(transfer_failure()).unwrap();
        cx.run_until_parked();
        assert_eq!(status(&harness, cx), Status::Failed);
        assert_eq!(test_sweeps::count(), 0, "a failure swept");

        let _retry = begin_attempt(&harness.setup, &begun, cx);
        assert_eq!(*begun.borrow(), 2);
        succeed(&harness.setup, cx);
        assert_eq!(test_sweeps::count(), 1);

        // And no attempt begins after it, so no second success can sweep again.
        let _third = begin_attempt(&harness.setup, &begun, cx);
        assert_eq!(*begun.borrow(), 2);
        assert_eq!(test_sweeps::count(), 1);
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
