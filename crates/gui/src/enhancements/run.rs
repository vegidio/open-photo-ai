//! Running the current image's enhancements: when a run starts, which run the window is drawing, and the one result it
//! holds.
//!
//! - **What starts a run** is decided in one place: [`Run`] observes the window's [`Files`], its
//!   [`Enhancements`](super::Enhancements), its [`Faces`](crate::faces::Faces), its
//!   [`Framings`](crate::images::framings::Framings), its [`Masks`](crate::removal::store::Masks), the settings and the
//!   setup, and on every notification works out the run it wants. An image's mask counts among its enhancements: one
//!   whose only change is a mask is run, its objects removed. A different one stops the run in flight and starts it; none stops
//!   the run in flight and starts nothing; the same one does nothing, so picking a file or folding the drawer re-runs
//!   nothing.
//! - **One run at a time.** The window holds the run's [`CancellationToken`] rather than a run id, and each run has a
//!   generation number: an outcome is applied only while its generation is the current one, so a displaced run that
//!   answers anyway, because stopping is cooperative, is dropped like a stop.
//! - **One result held.** The latest result that landed, as an `opai::Picture` (shared pixels), until a newer one lands
//!   or its photograph stops being the current one with enhancements, which includes closing it. Releasing it also lets
//!   go of its renditions and their sprites.
//! - **What a run says.** Progress reaches the chip through a [`progress`](super::progress) mailbox, drawn at most once
//!   a frame. A failure is announced as a [`RunEvent`] for the shell to raise as a notice; a stop says nothing.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{App, AppContext, Context, Entity, EventEmitter, Global, Subscription, Task};
use opai::{CancellationToken, ExecutionProvider, Family, Operation, Picture, SupportedProviders, TileCount};

use super::Enhancement;
use super::progress::{self, Indicator};
use crate::faces::{self, FaceChoice};
use crate::images::backend::{self, RunOutcome, RunRequest};
use crate::images::crop::Crop;
use crate::images::{Files, files, framings};
use crate::removal::store as masks;
use crate::settings;
use crate::settings::performance;
use crate::setup::Setup;

/// The run the window wants: the current image's chain on the saved processor. Two equal values are the same run.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub path: PathBuf,
    /// The identity of the photograph's bytes when it was opened.
    pub identity: String,
    /// The image's removal, made before the framing: a mask recorded, changed or discarded is a new run. Compared by
    /// its mask's digest, so an evaluation never walks a mask.
    pub removal: Option<Operation>,
    /// The image's framing, which the chain runs over: a new framing is a new run.
    pub crop: Option<Crop>,
    /// The image's list, in apply order.
    pub operations: Vec<Enhancement>,
    pub provider: ExecutionProvider,
    /// The image's choice among its faces, only while the list holds a face recovery: a choice applied to an image
    /// whose list restores no face is not a different run.
    pub choice: Option<FaceChoice>,
}

/// The result on hold: what the enhanced pane draws while it belongs to the current image.
#[derive(Debug, Clone)]
pub struct Held {
    /// The photograph it was made from, that photograph's identity, and the framing it was made at: a result from
    /// another framing is let go as one from other bytes is.
    pub path: PathBuf,
    pub source_identity: String,
    pub crop: Option<Crop>,
    /// The removal it was made with, which says whether its skip marks still describe the rows: a removal runs before
    /// every one of them.
    pub removal: Option<Operation>,
    /// The enhanced pixels, shared rather than copied.
    pub picture: Picture,
    /// The list it was made with, in apply order, which says which rows its report still describes.
    pub operations: Vec<Enhancement>,
    /// What each of those steps reported about its tiles, in the same order: which rows are marked skipped
    /// ([`skipped::marked`](super::skipped::marked)).
    pub tiles: Vec<Option<TileCount>>,
}

/// What a run that ended has to say to the user. A stop has nothing to say, so it is not one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEvent {
    /// The run failed, and the pane keeps what it showed.
    Failed,
    /// The run landed, but its face detection failed, so no face was restored.
    FacesFailed,
}

/// The run in flight.
struct Flight {
    wanted: Wanted,
    generation: u64,
    cancel: CancellationToken,
    /// What the chip draws: waiting until the first report, then the latest one.
    indicator: Indicator,
    /// Awaits the outcome. `None` once it is being applied.
    landing: Option<Task<()>>,
    /// Draws the reports. Dropped with the flight, so a displaced run's reports reach nothing.
    _drain: Task<()>,
}

impl Drop for Flight {
    /// A flight the window lets go of is stopped, whatever the reason: displaced, emptied or closed.
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// The window's run of the current image's enhancements.
#[derive(Default)]
pub struct Run {
    /// What this machine offers, once setup is ready. Until then nothing runs.
    providers: Option<SupportedProviders>,
    /// The generation of the newest run started.
    generation: u64,
    flight: Option<Flight>,
    /// The run that last ended, landed or not: wanting it again starts nothing.
    settled: Option<Wanted>,
    held: Option<Rc<Held>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RunEvent> for Run {}

impl Run {
    /// What the chip draws, while a run is in flight.
    pub fn indicator(&self) -> Option<Indicator> {
        self.flight.as_ref().map(|flight| flight.indicator)
    }

    /// The result on hold, if any.
    pub fn held(&self) -> Option<&Held> {
        self.held.as_deref()
    }

    /// The result on hold, if any, as a handle a caller can keep while it updates other entities: a reference count,
    /// not a copy of its lists.
    pub fn held_shared(&self) -> Option<Rc<Held>> {
        self.held.clone()
    }

    /// The processor a run starts on now: the saved one, as the Settings page shows it against what this machine
    /// offers. `None` until setup is ready, when nothing runs.
    pub fn provider(&self, cx: &App) -> Option<ExecutionProvider> {
        // A stored choice this machine no longer offers runs as Auto.
        performance::effective(|| settings::get(cx).processor, self.providers.as_ref())
    }

    /// The run the window wants now, or `None`: no current image, one whose bytes could not be read, an empty list and
    /// no mask, or setup not ready.
    fn wanted(&self, cx: &App) -> Option<Wanted> {
        let provider = self.provider(cx)?;
        let files = files::files(cx);
        let record = files.read(cx).current()?;
        let identity = record.identity.clone()?;
        let operations = super::enhancements(cx).read(cx).get(&record.path).to_vec();
        let removal = masks::removal(&record.path, cx);
        if operations.is_empty() && removal.is_none() {
            return None;
        }
        let restores_faces = operations.iter().any(|enhancement| enhancement.family == Family::FaceRecovery);
        let choice = restores_faces.then(|| faces::faces(cx).read(cx).choice(&record.path));
        let crop = framings::get(&record.path, cx);
        Some(Wanted { path: record.path.clone(), identity, removal, crop, operations, provider, choice })
    }

    /// Works out the run wanted now, and starts, replaces or stops runs to match. Releases the held result once it no
    /// longer belongs to the current image's run.
    fn evaluate(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted(cx);
        let mut changed = false;

        // A result belongs to the photograph it was made from, and is drawn only while that photograph is current with
        // enhancements on it: moving away, emptying its list and closing it all let it go.
        let belongs = |held: &Held| {
            wanted.as_ref().is_some_and(|wanted| {
                wanted.path == held.path && wanted.identity == held.source_identity && wanted.crop == held.crop
            })
        };
        if self.held.as_ref().is_some_and(|held| !belongs(held)) {
            self.release(cx);
            changed = true;
        }

        let current = self.flight.as_ref().map(|flight| &flight.wanted).or(self.settled.as_ref());
        if wanted.as_ref() != current {
            self.flight = None;
            self.settled = None;
            if let Some(wanted) = wanted {
                self.start(wanted, cx);
            }
            changed = true;
        }

        if changed {
            cx.notify();
        }
    }

    /// Starts `wanted` as the run in flight, under a new generation.
    fn start(&mut self, wanted: Wanted, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let cancel = CancellationToken::new();
        let (mailbox, inbox) = progress::mailbox();

        // The list only holds entries whose operation builds, so a refusal here is a catalogue that changed under it.
        let operations: Result<Vec<_>, _> = wanted.operations.iter().map(Enhancement::operation).collect();
        let running = match operations {
            Ok(operations) => {
                let request = RunRequest {
                    path: wanted.path.clone(),
                    identity: wanted.identity.clone(),
                    removal: wanted.removal.clone(),
                    crop: wanted.crop,
                    operations,
                    provider: wanted.provider,
                    choice: wanted.choice.clone().unwrap_or_default(),
                };
                backend::backend(cx).enhance(request, mailbox, cancel.clone(), cx)
            }
            Err(error) => Task::ready(RunOutcome::Failed(error.to_string())),
        };

        let landing = cx.spawn(async move |this, cx| {
            let outcome = running.await;
            let _ = this.update(cx, |this, cx| this.land(generation, outcome, cx));
        });
        let drain = super::progress::drain(inbox, cx, move |this: &mut Self, report, cx| {
            this.report(generation, Indicator::of(&report), cx);
        });

        tracing::debug!(path = %wanted.path.display(), generation, "an enhancement run was started");
        self.flight = Some(Flight {
            wanted,
            generation,
            cancel,
            indicator: Indicator::WAITING,
            landing: Some(landing),
            _drain: drain,
        });
    }

    /// Draws `indicator` if it is about the run in flight.
    fn report(&mut self, generation: u64, indicator: Indicator, cx: &mut Context<Self>) {
        if let Some(flight) = self.flight.as_mut().filter(|flight| flight.generation == generation)
            && flight.indicator != indicator
        {
            flight.indicator = indicator;
            cx.notify();
        }
    }

    /// Applies the outcome of the run of `generation`, if it is still the run in flight. Anything else was displaced,
    /// and is dropped like a stop whatever it answered.
    fn land(&mut self, generation: u64, outcome: RunOutcome, cx: &mut Context<Self>) {
        let Some(mut flight) = self.flight.take_if(|flight| flight.generation == generation) else {
            tracing::debug!(generation, "a displaced run ended; its outcome is dropped");
            return;
        };
        // This task is the one applying the outcome: let it finish rather than drop it from inside itself.
        if let Some(landing) = flight.landing.take() {
            landing.detach();
        }
        self.settled = Some(flight.wanted.clone());
        let path = flight.wanted.path.clone();

        match outcome {
            RunOutcome::Enhanced { picture, faces_failed, found, tiles } => {
                tracing::debug!(path = %path.display(), result = picture.identity(), "an enhancement run landed");
                // Before the picture: the faces it found are what its row counts. Recording them leaves the choice as
                // it is, so the run wanted afterwards is this one and nothing starts.
                // Under the key of the removed, framed photograph the run was made for: the faces are in it, and
                // `record` refuses them once the mask or the framing has moved on.
                if let Some(found) = found {
                    let wanted = &flight.wanted;
                    let framed = faces::key(&wanted.identity, wanted.removal.as_ref(), wanted.crop);
                    faces::record(&path, &framed, found.iter().copied().collect(), cx);
                }
                // The previous result goes with its renditions and their sprites: nothing can draw them again, and left
                // to age out they would be the most recently used entries, so live thumbnails would be evicted first.
                // Kept where the new result is the same picture, which would only be rendered again.
                if self.held.as_ref().is_some_and(|held| held.picture.identity() != picture.identity()) {
                    self.release(cx);
                }
                self.held = Some(Rc::new(Held {
                    path: path.clone(),
                    source_identity: flight.wanted.identity.clone(),
                    crop: flight.wanted.crop,
                    removal: flight.wanted.removal.clone(),
                    picture,
                    operations: flight.wanted.operations.clone(),
                    tiles,
                }));
                if faces_failed {
                    tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), "the faces could not be detected; none was restored");
                    cx.emit(RunEvent::FacesFailed);
                }
            }
            RunOutcome::Failed(reason) => {
                tracing::error!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %reason, "the enhancements could not be run");
                cx.emit(RunEvent::Failed);
            }
            RunOutcome::Stopped => tracing::debug!(path = %path.display(), "an enhancement run was stopped"),
        }
        drop(flight);
        cx.notify();
    }

    /// Lets go of the held result: its pixels, its renditions and their sprites.
    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(held) = self.held.take() {
            let identity = held.picture.identity().to_string();
            drop(held);
            backend::backend(cx).forget(&identity, cx);
        }
    }
}

/// The window's [`Run`], as a global handle.
struct WindowRun(Entity<Run>);

impl Global for WindowRun {}

/// Creates the window's [`Run`], following [`Files`], the framings, the masks, the enhancement lists, the faces and the
/// settings. Nothing runs until [`follow_setup`] reports a ready setup. Needs [`files::init`], [`framings::init`],
/// [`crate::removal::init`], [`super::init`] and [`faces::init`].
pub fn init(cx: &mut App) {
    let files: Entity<Files> = files::files(cx);
    let enhancements = super::enhancements(cx);
    let faces = faces::faces(cx);
    let framings = framings::framings(cx);
    let masks = masks::masks(cx);
    let run = cx.new(|cx| Run {
        _subscriptions: vec![
            // A mask recorded with Apply, changed or discarded is a new run; painting records nothing until Apply.
            cx.observe(&masks, |run: &mut Run, _, cx| run.evaluate(cx)),
            // A new framing is a new run of the same list, and lets go of the result made at the previous one.
            cx.observe(&framings, |run: &mut Run, _, cx| run.evaluate(cx)),
            cx.observe(&files, |run: &mut Run, _, cx| run.evaluate(cx)),
            cx.observe(&enhancements, |run: &mut Run, _, cx| run.evaluate(cx)),
            // An applied choice; recorded faces leave the choice as it was, so they want the same run.
            cx.observe(&faces, |run: &mut Run, _, cx| run.evaluate(cx)),
            // Only the saved processor: the Settings dialog's draft is not in the settings until it is saved.
            settings::observe_with(cx, Run::evaluate),
        ],
        ..Run::default()
    });
    cx.set_global(WindowRun(run));
}

/// Follows `setup`: once it is ready, runs may start, on the processors it found.
pub fn follow_setup(setup: &Entity<Setup>, cx: &mut App) {
    let run = run(cx);
    run.update(cx, |run, cx| {
        let follows = cx.observe(setup, |run: &mut Run, setup, cx| {
            run.providers = setup.read(cx).providers().copied();
            run.evaluate(cx);
        });
        run._subscriptions.push(follows);
        run.providers = setup.read(cx).providers().copied();
        run.evaluate(cx);
    });
}

/// The window's [`Run`]. Panics if [`init`] has not run.
pub fn run(cx: &App) -> Entity<Run> {
    cx.global::<WindowRun>().0.clone()
}

/// The window's [`Run`], or `None` before [`init`] has run: for a view that draws what a run left and may be drawn
/// without one.
pub fn try_run(cx: &App) -> Option<Entity<Run>> {
    cx.try_global::<WindowRun>().map(|run| run.0.clone())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Entity, TestAppContext};
    use opai::{ExecutionProvider, Family, SupportedProviders};

    use super::{RunEvent, run};
    use crate::enhancements::new_enhancement;
    use crate::images::backend::RunOutcome;
    use crate::images::backend::scripted::{Scripted, enhanced};
    use crate::images::{Files, files, test_record};
    use crate::settings::enhancements::model_options;
    use crate::settings::{self, Settings};
    use crate::setup::Setup;

    const A: &str = "/photos/a.jpg";
    const B: &str = "/photos/b.jpg";

    /// The window's models with a scripted backend and a ready setup, `paths` open and the first current.
    fn ready(paths: &[&str], cx: &mut TestAppContext) -> (Scripted, Entity<Setup>) {
        let scripted = cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
            crate::images::test_init(cx)
        });
        let setup = cx.new(|_| Setup::default());
        cx.update(|cx| {
            super::follow_setup(&setup, cx);
            setup.update(cx, |setup, cx| {
                setup.ready(SupportedProviders::detect(false, false));
                cx.notify();
            });
        });
        update_files(cx, |files| {
            files.admit(paths.iter().map(|path| test_record(path, 40, 30)).collect());
        });
        (scripted, setup)
    }

    fn update_files(cx: &mut TestAppContext, write: impl FnOnce(&mut Files)) {
        cx.update(|cx| {
            files::files(cx).update(cx, |files, cx| {
                write(files);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    fn add(path: &str, family: Family, cx: &mut TestAppContext) {
        cx.update(|cx| {
            let enhancement = new_enhancement(family, &test_record(path, 40, 30), &Settings::default()).unwrap();
            crate::enhancements::update(cx, |list| list.add(Path::new(path), enhancement).unwrap());
        });
        cx.run_until_parked();
    }

    fn remove(path: &str, family: Family, cx: &mut TestAppContext) {
        cx.update(|cx| crate::enhancements::update(cx, |list| list.remove(Path::new(path), family)));
        cx.run_until_parked();
    }

    fn select(path: &str, cx: &mut TestAppContext) {
        update_files(cx, |files| {
            let index = files.records().iter().position(|record| record.path == Path::new(path)).unwrap();
            files.set_current(index);
        });
    }

    fn token_cancelled(scripted: &Scripted, index: usize) -> bool {
        scripted.state().runs.borrow()[index].cancel.is_cancelled()
    }

    fn held_identity(cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| run(cx).read(cx).held().map(|held| held.picture.identity().to_string()))
    }

    fn land(scripted: &Scripted, outcome: RunOutcome, cx: &mut TestAppContext) {
        scripted.answer_last(outcome);
        cx.run_until_parked();
    }

    // ── What starts a run ───────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn adding_an_enhancement_asks_for_one_run_of_the_current_image(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        assert_eq!(scripted.run_count(), 0, "an image with no enhancements was run");

        add(A, Family::Upscale, cx);

        assert_eq!(scripted.run_count(), 1);
        scripted.last_run(|run| {
            assert_eq!(run.request.path, Path::new(A));
            assert_eq!(run.request.operations.len(), 1);
            assert_eq!(run.request.provider, ExecutionProvider::Auto);
        });
    }

    #[gpui::test]
    fn nothing_runs_until_setup_is_ready(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
        });
        let scripted = cx.update(crate::images::test_init);
        let setup = cx.new(|_| Setup::default());
        cx.update(|cx| super::follow_setup(&setup, cx));
        update_files(cx, |files| {
            files.admit(vec![test_record(A, 40, 30)]);
        });
        add(A, Family::Upscale, cx);
        assert_eq!(scripted.run_count(), 0, "a run started before setup was ready");

        cx.update(|cx| {
            setup.update(cx, |setup, cx| {
                setup.ready(SupportedProviders::detect(false, false));
                cx.notify();
            })
        });
        cx.run_until_parked();

        assert_eq!(scripted.run_count(), 1, "readiness did not start the run already wanted");
    }

    #[gpui::test]
    fn a_second_edit_while_one_runs_cancels_it_and_asks_again(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);

        add(A, Family::Denoise, cx);

        assert_eq!(scripted.run_count(), 2);
        assert!(token_cancelled(&scripted, 0), "the displaced run's token was not cancelled");
        assert!(!token_cancelled(&scripted, 1));
        scripted.last_run(|run| assert_eq!(run.request.operations.len(), 2));
    }

    #[gpui::test]
    fn changing_a_model_replaces_the_run_in_flight_and_an_identical_edit_asks_nothing(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);
        assert_eq!(scripted.run_count(), 1);
        let current = |cx: &mut TestAppContext| {
            cx.update(|cx| crate::enhancements::enhancements(cx).read(cx).get(Path::new(A))[0])
        };

        let before = current(cx);
        let other = model_options(Family::Upscale)
            .into_iter()
            .map(|option| option.choice)
            .find(|choice| choice.codename != before.model.codename)
            .unwrap();
        let switched = before.with_model(other);
        cx.update(|cx| crate::enhancements::replace(Path::new(A), switched, cx));
        cx.run_until_parked();

        assert_eq!(scripted.run_count(), 2, "a changed model did not start exactly one run");
        assert!(token_cancelled(&scripted, 0), "the displaced run's token was not cancelled");
        scripted.last_run(|run| assert_eq!(run.request.operations, [switched.operation().unwrap()]));

        let same = current(cx);
        cx.update(|cx| crate::enhancements::replace(Path::new(A), same, cx));
        cx.run_until_parked();
        assert_eq!(scripted.run_count(), 2, "an identical replace started a run");
        assert!(!token_cancelled(&scripted, 1));
    }

    #[gpui::test]
    fn removing_the_last_enhancement_cancels_and_asks_nothing(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);

        remove(A, Family::Upscale, cx);

        assert_eq!(scripted.run_count(), 1);
        assert!(token_cancelled(&scripted, 0));
        assert!(cx.update(|cx| run(cx).read(cx).indicator().is_none()), "the chip outlived its run");
    }

    #[gpui::test]
    fn moving_between_images_cancels_and_asks_for_the_new_images_run_if_it_has_one(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A, B], cx);
        add(B, Family::Denoise, cx);
        select(A, cx);
        add(A, Family::Upscale, cx);
        assert_eq!(scripted.run_count(), 1, "an image that is not current was run");

        select(B, cx);
        assert_eq!(scripted.run_count(), 2);
        assert!(token_cancelled(&scripted, 0));
        scripted.last_run(|run| assert_eq!(run.request.path, Path::new(B)));

        remove(B, Family::Denoise, cx);
        select(A, cx);
        select(B, cx);
        assert!(token_cancelled(&scripted, 2), "moving to an image with none did not stop the run");
        assert_eq!(scripted.run_count(), 3, "an image with no enhancements was run");
    }

    #[gpui::test]
    fn changing_the_saved_processor_asks_again_on_the_new_one(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);

        cx.update(|cx| settings::update(cx, |settings| settings.processor = ExecutionProvider::Cpu));
        cx.run_until_parked();

        assert_eq!(scripted.run_count(), 2);
        assert!(token_cancelled(&scripted, 0));
        scripted.last_run(|run| assert_eq!(run.request.provider, ExecutionProvider::Cpu));
    }

    #[gpui::test]
    fn a_notify_that_changes_nothing_asks_nothing(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A, B], cx);
        select(A, cx);
        add(A, Family::Upscale, cx);

        update_files(cx, |files| files.toggle_picked(Path::new(B)));
        cx.update(|cx| settings::update(cx, |settings| settings.preview_mode = crate::preview::PreviewMode::Split));
        cx.run_until_parked();
        assert_eq!(scripted.run_count(), 1, "a pick or another setting re-ran");

        land(&scripted, enhanced("r1", (80, 60)), cx);
        update_files(cx, |files| files.toggle_picked(Path::new(B)));
        assert_eq!(scripted.run_count(), 1, "a settled run was asked for again");
    }

    // ── The mask ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A 40×30 mask, the test records' size, with its first `rows` rows covered.
    fn mask(rows: u32) -> opai::Mask {
        let mut mask = opai::Mask::new(40, 30);
        for y in 0..rows {
            for x in 0..40 {
                mask.coverage_mut().put_pixel(x, y, image::Luma([255]));
            }
        }
        mask
    }

    /// Applies `rows` of mask to the image at `path`, as the dialog's Apply does.
    fn apply_mask(path: &str, rows: u32, cx: &mut TestAppContext) {
        cx.update(|cx| crate::removal::store::set(Path::new(path), mask(rows), cx));
        cx.run_until_parked();
    }

    fn discard_mask(path: &str, cx: &mut TestAppContext) {
        cx.update(|cx| crate::removal::store::remove(Path::new(path), cx));
        cx.run_until_parked();
    }

    fn stored_removal(path: &str, cx: &mut TestAppContext) -> Option<opai::Operation> {
        cx.update(|cx| crate::removal::store::removal(Path::new(path), cx))
    }

    #[gpui::test]
    fn applying_a_mask_to_an_image_with_no_list_starts_one_run_that_carries_the_removal(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);

        apply_mask(A, 10, cx);

        assert_eq!(scripted.run_count(), 1, "a mask alone did not start exactly one run");
        let removal = stored_removal(A, cx).expect("the mask was recorded");
        scripted.last_run(|run| {
            assert_eq!(run.request.removal.as_ref(), Some(&removal));
            assert!(run.request.operations.is_empty());
        });
        land(&scripted, enhanced("removed", (40, 30)), cx);
        assert_eq!(held_identity(cx).as_deref(), Some("removed"), "the removal's result is not drawn");
    }

    #[gpui::test]
    fn applying_an_identical_mask_starts_nothing(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        apply_mask(A, 10, cx);

        apply_mask(A, 10, cx);

        assert_eq!(scripted.run_count(), 1, "the same mask applied again started a run");
        assert!(!token_cancelled(&scripted, 0), "the same mask applied again stopped the run");
    }

    #[gpui::test]
    fn a_changed_mask_cancels_the_run_in_flight_and_starts_one(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Denoise, cx);
        apply_mask(A, 10, cx);
        assert_eq!(scripted.run_count(), 2);

        apply_mask(A, 20, cx);

        assert_eq!(scripted.run_count(), 3);
        assert!(token_cancelled(&scripted, 1), "the run with the previous mask was not stopped");
        let removal = stored_removal(A, cx);
        scripted.last_run(|run| {
            assert_eq!(run.request.removal, removal, "the new run does not carry the new mask");
            assert_eq!(run.request.operations.len(), 1, "the denoise was lost");
        });
    }

    #[gpui::test]
    fn removing_the_row_of_an_image_with_an_upscale_runs_it_without_a_removal(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);
        apply_mask(A, 10, cx);
        land(&scripted, enhanced("r1", (80, 60)), cx);

        discard_mask(A, cx);

        assert_eq!(scripted.run_count(), 3);
        scripted.last_run(|run| {
            assert_eq!(run.request.removal, None);
            assert_eq!(run.request.operations.len(), 1);
        });
        assert_eq!(held_identity(cx).as_deref(), Some("r1"), "the result went before the next one landed");
    }

    #[gpui::test]
    fn removing_the_row_of_an_image_with_only_a_mask_stops_the_run_and_lets_the_result_go(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        apply_mask(A, 10, cx);
        land(&scripted, enhanced("removed", (40, 30)), cx);
        apply_mask(A, 20, cx);
        assert_eq!(scripted.run_count(), 2);

        discard_mask(A, cx);

        assert!(token_cancelled(&scripted, 1), "the run in flight was not stopped");
        assert_eq!(scripted.run_count(), 2, "an image with nothing left was run");
        assert_eq!(held_identity(cx), None, "the removal's result is still drawn");
        assert_eq!(*scripted.state().forgotten.borrow(), ["removed"]);
    }

    #[gpui::test]
    fn a_mask_set_on_an_image_that_is_not_current_starts_nothing(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A, B], cx);
        select(A, cx);

        apply_mask(B, 10, cx);

        assert_eq!(scripted.run_count(), 0, "masking an image that is not current ran something");
        select(B, cx);
        assert_eq!(scripted.run_count(), 1);
        scripted.last_run(|run| assert!(run.request.removal.is_some()));
    }

    #[gpui::test]
    fn a_mask_change_clears_the_skip_marks(cx: &mut TestAppContext) {
        use crate::images::backend::scripted::enhanced_with_tiles;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Denoise, cx);
        add(A, Family::Upscale, cx);
        land(&scripted, enhanced_with_tiles("r1", (80, 60), vec![kept(6, 6), None]), cx);
        assert!(marked(A, 0, cx));

        apply_mask(A, 10, cx);

        assert!(!marked(A, 0, cx), "a mask change kept a mark the removal may have changed");
        land(&scripted, enhanced_with_tiles("r2", (80, 60), vec![kept(6, 6), None]), cx);
        assert!(marked(A, 0, cx), "the result made with the mask does not mark its skipped step");
    }

    #[gpui::test]
    fn a_runs_faces_are_recorded_under_the_key_of_the_removal_it_was_made_with(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::backend::scripted::enhanced_with_faces;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::FaceRecovery, cx);
        apply_mask(A, 10, cx);
        let identity = test_record(A, 40, 30).identity.unwrap();
        let removal = stored_removal(A, cx);

        land(&scripted, enhanced_with_faces("r1", (40, 30), vec![face(1.0, 1.0, 9.0)]), cx);

        let recorded =
            cx.update(|cx| crate::faces::faces(cx).read(cx).get(Path::new(A)).map(|image| image.identity.clone()));
        assert_eq!(recorded, Some(crate::faces::key(&identity, removal.as_ref(), None)));
        assert_eq!(found(cx, A), Some(vec![face(1.0, 1.0, 9.0)]));
    }

    // ── The held result ─────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn a_displaced_run_that_answers_anyway_is_not_held(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);
        add(A, Family::Denoise, cx);

        scripted.state().runs.borrow()[0].answer(enhanced("stale", (80, 60)));
        cx.run_until_parked();

        assert_eq!(held_identity(cx), None, "a displaced result was held");
        assert!(
            cx.update(|cx| run(cx).read(cx).indicator().is_some()),
            "the newer run's chip went with the old run"
        );
    }

    #[gpui::test]
    fn a_newer_result_replaces_the_older_one(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);
        land(&scripted, enhanced("r1", (80, 60)), cx);
        assert_eq!(held_identity(cx).as_deref(), Some("r1"));

        add(A, Family::Denoise, cx);
        assert_eq!(held_identity(cx).as_deref(), Some("r1"), "the result went while the next run was in flight");
        land(&scripted, enhanced("r2", (80, 60)), cx);

        assert_eq!(held_identity(cx).as_deref(), Some("r2"));
        assert!(cx.update(|cx| run(cx).read(cx).indicator().is_none()));
    }

    #[gpui::test]
    fn a_stopped_or_failed_run_leaves_the_held_result_and_only_a_failure_is_announced(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A], cx);
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let _subscription = cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&run(cx), move |_, event: &RunEvent, _| events.borrow_mut().push(*event))
        });
        add(A, Family::Upscale, cx);
        land(&scripted, enhanced("r1", (80, 60)), cx);

        add(A, Family::Denoise, cx);
        land(&scripted, RunOutcome::Stopped, cx);
        assert_eq!(held_identity(cx).as_deref(), Some("r1"));
        assert!(events.borrow().is_empty(), "a stop was announced");

        add(A, Family::Sharpen, cx);
        land(&scripted, RunOutcome::Failed("boom".into()), cx);
        assert_eq!(held_identity(cx).as_deref(), Some("r1"));
        assert_eq!(*events.borrow(), [RunEvent::Failed]);
        assert_eq!(scripted.run_count(), 3, "a failed run was retried");
    }

    /// Lands a result for A, then closes with `close`: nothing is held afterwards and A's result is forgotten.
    fn closing_releases(close: fn(&mut Files), cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A, B], cx);
        select(A, cx);
        add(A, Family::Upscale, cx);
        land(&scripted, enhanced("r1", (80, 60)), cx);

        update_files(cx, close);

        assert_eq!(held_identity(cx), None);
        assert_eq!(*scripted.state().forgotten.borrow(), ["r1"]);
    }

    #[gpui::test]
    fn closing_the_enhanced_image_leaves_nothing_held_and_forgets_its_renditions(cx: &mut TestAppContext) {
        closing_releases(|files| files.close(Path::new(A)), cx);
    }

    #[gpui::test]
    fn closing_all_leaves_nothing_held_and_forgets_its_renditions(cx: &mut TestAppContext) {
        closing_releases(Files::close_all, cx);
    }

    #[gpui::test]
    fn closing_another_image_keeps_the_held_result(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A, B], cx);
        select(A, cx);
        add(A, Family::Upscale, cx);
        land(&scripted, enhanced("r1", (80, 60)), cx);

        update_files(cx, |files| files.close(Path::new(B)));

        assert_eq!(held_identity(cx).as_deref(), Some("r1"));
        assert!(scripted.state().forgotten.borrow().is_empty());
    }

    #[gpui::test]
    fn a_run_landing_after_its_image_was_closed_is_not_held(cx: &mut TestAppContext) {
        let (scripted, _setup) = ready(&[A, B], cx);
        select(A, cx);
        add(A, Family::Upscale, cx);

        update_files(cx, |files| files.close(Path::new(A)));
        assert!(token_cancelled(&scripted, 0), "closing the image did not stop its run");
        land(&scripted, enhanced("late", (80, 60)), cx);

        assert_eq!(held_identity(cx), None);
    }

    // ── Faces ───────────────────────────────────────────────────────────────────────────────────────────────────────

    fn found(cx: &mut TestAppContext, path: &str) -> Option<Vec<opai::Face>> {
        cx.update(|cx| crate::faces::faces(cx).read(cx).get(Path::new(path)).and_then(|image| image.found.clone()))
    }

    /// Writes `choice` for the image at `path`, as the dialog's Apply does.
    fn apply(path: &str, choice: crate::faces::FaceChoice, cx: &mut TestAppContext) {
        cx.update(|cx| crate::faces::update(cx, |faces| faces.set_choice(Path::new(path), choice)));
        cx.run_until_parked();
    }

    /// A choice that skips `face`, a small one.
    fn skipping(face: opai::Face) -> crate::faces::FaceChoice {
        crate::faces::FaceChoice::default().after(&[face], &[face.bounding_box()].into()).unwrap()
    }

    #[gpui::test]
    fn a_landed_face_recovery_records_its_faces_and_starts_no_run(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::backend::scripted::enhanced_with_faces;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::FaceRecovery, cx);
        scripted.last_run(|run| assert_eq!(run.request.choice, crate::faces::FaceChoice::default()));
        let faces = vec![face(10.0, 10.0, 50.0), face(100.0, 10.0, 50.0)];

        land(&scripted, enhanced_with_faces("r1", (80, 60), faces.clone()), cx);

        assert_eq!(found(cx, A), Some(faces));
        assert_eq!(held_identity(cx).as_deref(), Some("r1"));
        assert_eq!(scripted.run_count(), 1, "recording the faces started a run");
    }

    #[gpui::test]
    fn applying_a_different_choice_starts_exactly_one_run_that_carries_it(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::backend::scripted::enhanced_with_faces;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::FaceRecovery, cx);
        let (first, second) = (face(10.0, 10.0, 50.0), face(100.0, 10.0, 50.0));
        land(&scripted, enhanced_with_faces("r1", (80, 60), vec![first, second]), cx);

        apply(A, skipping(first), cx);

        assert_eq!(scripted.run_count(), 2);
        scripted.last_run(|run| {
            assert_eq!(run.request.choice, skipping(first));
            assert!(!run.request.choice.keeps(&first) && run.request.choice.keeps(&second));
        });

        apply(A, skipping(first), cx);
        assert_eq!(scripted.run_count(), 2, "the same choice applied again started a run");
    }

    #[gpui::test]
    fn a_choice_changed_on_an_image_with_only_an_upscale_starts_no_run(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;

        let (scripted, _setup) = ready(&[A], cx);
        let small = face(10.0, 10.0, 50.0);
        cx.update(|cx| crate::faces::record(Path::new(A), &test_record(A, 40, 30).identity.unwrap(), vec![small], cx));
        add(A, Family::Upscale, cx);
        assert_eq!(scripted.run_count(), 1);

        apply(A, skipping(small), cx);

        assert_eq!(scripted.run_count(), 1, "a choice re-ran a list that restores no face");
    }

    #[gpui::test]
    fn a_displaced_runs_faces_are_not_recorded(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::backend::scripted::enhanced_with_faces;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::FaceRecovery, cx);
        add(A, Family::Upscale, cx);

        scripted.state().runs.borrow()[0].answer(enhanced_with_faces("stale", (80, 60), vec![face(0.0, 0.0, 9.0)]));
        cx.run_until_parked();

        assert_eq!(found(cx, A), None, "a displaced run's faces were recorded");
    }

    #[gpui::test]
    fn a_run_landing_after_its_image_was_closed_records_nothing(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::backend::scripted::enhanced_with_faces;

        let (scripted, _setup) = ready(&[A, B], cx);
        select(A, cx);
        add(A, Family::FaceRecovery, cx);

        update_files(cx, |files| files.close(Path::new(A)));
        land(&scripted, enhanced_with_faces("late", (80, 60), vec![face(0.0, 0.0, 9.0)]), cx);

        assert_eq!(found(cx, A), None);
    }

    #[gpui::test]
    fn reports_are_drawn_once_a_frame_and_only_for_the_run_in_flight(cx: &mut TestAppContext) {
        use crate::enhancements::progress::tests::report;
        use crate::enhancements::progress::{Indicator, Label};

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Upscale, cx);
        let indicator = |cx: &mut TestAppContext| cx.update(|cx| run(cx).read(cx).indicator());
        assert_eq!(indicator(cx), Some(Indicator::WAITING));

        scripted.report_last(&report(Family::Upscale, opai::Stage::Running, 0.25));
        cx.run_until_parked();
        assert_eq!(indicator(cx), Some(Indicator { label: Label::Named(Family::Upscale), fraction: 0.25 }));

        // Within the same frame: held back, and the latest one drawn once the frame is over.
        scripted.report_last(&report(Family::Upscale, opai::Stage::Running, 0.5));
        scripted.report_last(&report(Family::Upscale, opai::Stage::Running, 0.75));
        cx.run_until_parked();
        assert_eq!(indicator(cx).map(|indicator| indicator.fraction), Some(0.25), "a report was drawn mid-frame");
        cx.executor().advance_clock(super::super::progress::FRAME);
        cx.run_until_parked();
        assert_eq!(indicator(cx).map(|indicator| indicator.fraction), Some(0.75));

        let displaced = scripted.state().runs.borrow()[0].reports.clone();
        add(A, Family::Denoise, cx);
        displaced.post(&report(Family::Upscale, opai::Stage::Running, 0.9));
        cx.executor().advance_clock(super::super::progress::FRAME);
        cx.run_until_parked();
        assert_eq!(indicator(cx), Some(Indicator::WAITING), "a displaced run's report reached the chip");
    }

    // ── Skipped marks ───────────────────────────────────────────────────────────────────────────────────────────────

    /// Whether the row at `index` of `path`'s list is marked skipped by the held result, as the sidebar asks it.
    fn marked(path: &str, index: usize, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| {
            let list = crate::enhancements::enhancements(cx).read(cx).get(Path::new(path)).to_vec();
            let crop = crate::images::framings::get(Path::new(path), cx);
            let removal = crate::removal::store::removal(Path::new(path), cx);
            run(cx).read(cx).held().is_some_and(|held| {
                crate::enhancements::skipped::marked(held, Path::new(path), removal.as_ref(), crop, &list, index)
            })
        })
    }

    fn kept(run: u32, kept: u32) -> Option<opai::TileCount> {
        Some(opai::TileCount { run, kept })
    }

    /// The entry at `index` of `path`'s list.
    fn entry(path: &str, index: usize, cx: &mut TestAppContext) -> crate::enhancements::Enhancement {
        cx.update(|cx| crate::enhancements::enhancements(cx).read(cx).get(Path::new(path))[index])
    }

    fn replace(path: &str, enhancement: crate::enhancements::Enhancement, cx: &mut TestAppContext) {
        cx.update(|cx| crate::enhancements::replace(Path::new(path), enhancement, cx));
        cx.run_until_parked();
    }

    /// A model of `family` other than the one `enhancement` runs.
    fn other_model(enhancement: crate::enhancements::Enhancement) -> crate::enhancements::Enhancement {
        let other = model_options(enhancement.family)
            .into_iter()
            .map(|option| option.choice)
            .find(|choice| choice.codename != enhancement.model.codename)
            .unwrap();
        enhancement.with_model(other)
    }

    #[gpui::test]
    fn a_skipped_step_stays_marked_while_a_later_one_changes(cx: &mut TestAppContext) {
        use crate::images::backend::scripted::enhanced_with_tiles;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Denoise, cx);
        add(A, Family::Upscale, cx);
        assert_eq!(families(A, cx), [Family::Denoise, Family::Upscale]);
        land(&scripted, enhanced_with_tiles("r1", (80, 60), vec![kept(6, 6), None]), cx);
        assert!(marked(A, 0, cx), "a step that kept every tile was not marked");
        assert!(!marked(A, 1, cx), "a step that reports no counts was marked");

        // The upscale's scale changes: a new run is in flight, and the denoise stays marked meanwhile.
        let upscale = entry(A, 1, cx);
        replace(A, upscale.with_scale(4.0), cx);
        assert_eq!(scripted.run_count(), 2, "the change started no run");
        assert!(marked(A, 0, cx), "a later change cleared the mark");
    }

    #[gpui::test]
    fn a_change_to_the_skipped_step_or_to_one_before_it_clears_its_mark(cx: &mut TestAppContext) {
        use crate::images::backend::scripted::enhanced_with_tiles;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Denoise, cx);
        add(A, Family::Sharpen, cx);
        assert_eq!(families(A, cx), [Family::Denoise, Family::Sharpen]);

        // The denoise itself changes model: its mark goes until a result for the new list lands.
        land(&scripted, enhanced_with_tiles("r1", (40, 30), vec![kept(6, 6), None]), cx);
        assert!(marked(A, 0, cx));
        replace(A, other_model(entry(A, 0, cx)), cx);
        assert!(!marked(A, 0, cx), "the changed step kept its mark");

        // The sharpen is the skipped one, and the denoise before it changes.
        land(&scripted, enhanced_with_tiles("r2", (40, 30), vec![None, kept(6, 6)]), cx);
        assert!(marked(A, 1, cx));
        replace(A, other_model(entry(A, 0, cx)), cx);
        assert!(!marked(A, 1, cx), "a change before the skipped step kept its mark");
    }

    #[gpui::test]
    fn a_step_that_kept_only_some_of_its_tiles_is_never_marked(cx: &mut TestAppContext) {
        use crate::images::backend::scripted::enhanced_with_tiles;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Denoise, cx);
        land(&scripted, enhanced_with_tiles("r1", (40, 30), vec![kept(40, 39)]), cx);

        assert!(!marked(A, 0, cx), "a partial keep was marked");
    }

    // ── Framing ─────────────────────────────────────────────────────────────────────────────────────────────────────

    fn frame(path: &str, framing: Option<crate::images::crop::Crop>, cx: &mut TestAppContext) {
        cx.update(|cx| crate::images::framings::set(Path::new(path), framing, cx));
        cx.run_until_parked();
    }

    fn families(path: &str, cx: &mut TestAppContext) -> Vec<Family> {
        cx.update(|cx| {
            crate::enhancements::enhancements(cx)
                .read(cx)
                .get(Path::new(path))
                .iter()
                .map(|entry| entry.family)
                .collect()
        })
    }

    #[gpui::test]
    fn a_new_framing_starts_one_run_of_the_same_list_over_it_and_lets_the_old_result_go(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Denoise, cx);
        land(&scripted, enhanced("r1", (40, 30)), cx);
        assert_eq!(scripted.last_run(|run| run.request.crop), None, "an unframed image was run with a framing");
        let framing = crop(5, 5, 20, 10, 4_000, false, true);

        frame(A, Some(framing), cx);

        assert_eq!(scripted.run_count(), 2, "a new framing did not start exactly one run");
        assert_eq!(
            scripted.last_run(|run| run.request.crop),
            Some(framing),
            "the run was not asked over the framing"
        );
        assert_eq!(families(A, cx), [Family::Denoise], "the list changed with the framing");
        assert_eq!(held_identity(cx), None, "the result made at the previous framing is still held");
        assert_eq!(*scripted.state().forgotten.borrow(), ["r1"], "the previous result was not let go");

        // The same framing again wants the same run.
        frame(A, Some(framing), cx);
        assert_eq!(scripted.run_count(), 2, "setting the same framing again started a run");

        land(&scripted, enhanced("r2", (20, 10)), cx);
        assert_eq!(held_identity(cx).as_deref(), Some("r2"));
        assert_eq!(cx.update(|cx| run(cx).read(cx).held().map(|held| held.crop)), Some(Some(framing)));
    }

    #[gpui::test]
    fn an_answer_for_the_previous_framing_is_not_held(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::Denoise, cx);
        frame(A, Some(crop(5, 5, 20, 10, 0, true, false)), cx);
        assert!(token_cancelled(&scripted, 0), "the run at the previous framing was not stopped");

        scripted.state().runs.borrow()[0].answer(enhanced("stale", (40, 30)));
        cx.run_until_parked();

        assert_eq!(held_identity(cx), None, "a result for the previous framing was held");
    }

    #[gpui::test]
    fn a_framing_set_on_an_image_that_is_not_current_starts_no_run(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;

        let (scripted, _setup) = ready(&[A, B], cx);
        add(A, Family::Denoise, cx);
        add(B, Family::Denoise, cx);
        select(A, cx);
        let before = scripted.run_count();

        frame(B, Some(crop(5, 5, 20, 10, 0, true, false)), cx);

        assert_eq!(scripted.run_count(), before, "framing an image that is not current ran something");
        select(B, cx);
        assert_eq!(scripted.last_run(|run| run.request.crop), Some(crop(5, 5, 20, 10, 0, true, false)));
    }

    #[gpui::test]
    fn a_face_recovery_rerun_at_a_new_framing_records_its_faces_there(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::backend::scripted::enhanced_with_faces;
        use crate::images::crop::tests::crop;

        let (scripted, _setup) = ready(&[A], cx);
        add(A, Family::FaceRecovery, cx);
        land(&scripted, enhanced_with_faces("r1", (40, 30), vec![face(1.0, 1.0, 50.0)]), cx);
        assert_eq!(found(cx, A), Some(vec![face(1.0, 1.0, 50.0)]));

        frame(A, Some(crop(5, 5, 20, 10, 0, true, false)), cx);
        assert_eq!(found(cx, A), None, "the faces of the previous framing were kept");
        assert_eq!(scripted.run_count(), 2);

        land(&scripted, enhanced_with_faces("r2", (20, 10), vec![face(2.0, 2.0, 60.0)]), cx);

        assert_eq!(found(cx, A), Some(vec![face(2.0, 2.0, 60.0)]), "the re-run's faces were not recorded");
        assert_eq!(scripted.run_count(), 2, "recording the faces started another run");
    }
}
