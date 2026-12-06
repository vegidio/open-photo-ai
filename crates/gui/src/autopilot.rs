//! Autopilot's analysis of the photograph the user is looking at: the trigger, the analyses in flight, the decline, and
//! the analysing row drawn while one runs.
//!
//! - **What starts an analysis** is decided in one place, as [`Run`](crate::enhancements::run::Run) decides a run:
//!   [`Autopilot`] observes the window's [`Files`], its [`Enhancements`](crate::enhancements::Enhancements), the
//!   settings and the setup, and on every notification walks [`Autopilot::evaluate`]'s steps. The current photograph
//!   is analysed when Autopilot is on and it has never had a list.
//! - **Many at once, one per photograph.** An analysis never displaces another one or a run. The window holds each
//!   one's [`CancellationToken`] rather than a name, and a generation number tells an answer from a stopped analysis
//!   from the newer one asked after it.
//! - **Only two things stop one**: its photograph closing, by any route, and Autopilot being switched off. Nothing is
//!   stopped as a side effect of re-evaluating: if writing the list, or moving off, stopped the analysis, its row would
//!   be left up for good.
//! - **What an answer becomes**: the entries the add menu would build, added in one update to the photograph they
//!   were made for, then the faces a face-recovery suggestion found, recorded for its row. A failure is announced as an
//!   [`AutopilotEvent`] for the shell to raise as a notice; a stop says nothing.
//! - **An export joins, it does not re-ask** ([`Autopilot::analyse_for_export`]): an
//!   analysis in flight for the file is waited for, and otherwise a *quiet* one is started, whose failure is the
//!   export row's to report rather than a notice's. Abort stops it through [`Autopilot::stop`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::*;
use opai::{CancellationToken, ExecutionProvider, Family, Suggestion, Suggestions, SupportedProviders};
use rust_i18n::t;

use crate::assets::icon;
use crate::enhancements::{self, Enhancement, new_enhancement};
use crate::events::{self, EnhancementSource};
use crate::faces;
use crate::images::backend::{self, SuggestError, SuggestRequest};
use crate::images::crop::Crop;
use crate::images::{Files, files, framings};
use crate::settings::{self, Settings, performance};
use crate::setup::Setup;
use crate::theme::ActiveAppTheme;

/// One analysis in flight.
struct InFlight {
    generation: u64,
    /// What the photograph's bytes were when it was asked about, the framing it was asked at, and the processor it was
    /// asked on: what the follow-up face detection is asked with. A new framing re-asks it.
    identity: String,
    crop: Option<Crop>,
    provider: ExecutionProvider,
    cancel: CancellationToken,
    /// Awaits the answer. `None` once it is being applied.
    landing: Option<Task<()>>,
    /// Asked for an export rather than by the trigger: a failure emits no notice and declines nothing, since the export
    /// row reports it.
    quiet: bool,
    /// The exports waiting on this analysis, each told how it ended. One dropped untold (the photograph closed, or
    /// Autopilot switched off) closes the channel, which the waiter reads from the photograph's list.
    waiters: Vec<async_channel::Sender<Analysed>>,
}

impl InFlight {
    /// Tells every export waiting on this analysis that it ended as `analysed`.
    fn settle(&mut self, analysed: &Analysed) {
        for waiter in self.waiters.drain(..) {
            let _ = waiter.try_send(analysed.clone());
        }
    }
}

impl Drop for InFlight {
    /// An analysis the window lets go of is stopped, whatever the reason: closed, or Autopilot switched off.
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// What an analysis that ended has to say to the user. A stop has nothing to say, so it is not one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutopilotEvent {
    /// The analysis failed, and the photograph's list is as it was.
    Failed,
}

/// How an analysis an export waited on ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Analysed {
    /// The photograph has a list now.
    Added,
    /// It was stopped: by Abort, through [`Autopilot::stop`].
    Stopped,
    /// It gave no list: `opai`'s reason where the export's own analysis failed, and none for one it joined, whose own
    /// asker reported it already.
    Failed(Option<String>),
}

/// The window's Autopilot: the analyses in flight, and the one photograph not to ask about again yet.
#[derive(Default)]
pub struct Autopilot {
    /// What this machine offers, once setup is ready. Until then nothing is analysed.
    providers: Option<SupportedProviders>,
    /// The generation of the newest analysis asked for.
    generation: u64,
    /// The analysis in flight for each photograph, by path, as the lists are kept: two open files with the same bytes
    /// are two lists, and each gets its own.
    analysing: HashMap<PathBuf, InFlight>,
    /// The current photograph, where its analysis just failed, so it is not asked about again straight away, fails
    /// again and loops. Lifted when another photograph becomes current or Autopilot is switched on.
    declined: Option<PathBuf>,
    /// The current photograph and the switch as the last pass saw them: what tells a pass that a photograph has just
    /// become current or Autopilot has just been switched on, the two events that lift a decline.
    seen: (Option<PathBuf>, bool),
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<AutopilotEvent> for Autopilot {}

impl Autopilot {
    /// Whether the photograph at `path` is being analysed.
    pub fn is_analysing(&self, path: &Path) -> bool {
        self.analysing.contains_key(path)
    }

    /// The processor an analysis is asked on now, as a run's is: the saved one against what this machine offers.
    /// `None` until setup is ready.
    fn provider(&self, settings: &Settings) -> Option<ExecutionProvider> {
        performance::effective(|| settings.processor, self.providers.as_ref())
    }

    /// Stops the analyses of photographs no longer open, re-asks those whose framing changed, then walks the trigger,
    /// in order:
    ///
    /// 0. Another photograph is current, or Autopilot was just switched on: lift the decline.
    /// 1. Autopilot off: stop every analysis in flight. Done.
    /// 2. Setup not ready, no current photograph, or one whose bytes could not be read: done.
    /// 3. The current photograph is being analysed: done. Coming back to it asks nothing new.
    /// 4. It has had a list, emptied ones included: done. A photograph is analysed once.
    /// 5. It is the declined one: done.
    /// 6. Analyse it.
    fn evaluate(&mut self, cx: &mut Context<Self>) {
        // Nothing is asked for before setup is ready, so nothing can be in flight to stop either.
        if self.providers.is_none() {
            return;
        }
        let files: Entity<Files> = files::files(cx);
        let settings = settings::get(cx);
        let (current, stale) = {
            let files = files.read(cx);
            let open = files.open_paths();
            let stale: Vec<PathBuf> =
                self.analysing.keys().filter(|path| !open.contains(path.as_path())).cloned().collect();
            (files.current().cloned(), stale)
        };

        // Closing a photograph, by any route, stops its analysis: the one rule that prunes the lists and the faces.
        let mut changed = !stale.is_empty();
        for path in stale {
            tracing::debug!(path = %path.display(), "a closed photograph's analysis was stopped");
            self.analysing.remove(&path);
        }

        // An analysis asked at another framing than the photograph has now is about pixels that are no longer what is
        // drawn: it is stopped and asked again at the new one, as `gui-autopilot` requires. Only one in flight: a
        // photograph that already has a list is never analysed, so a framing never starts an analysis by itself.
        let reframed: Vec<(PathBuf, String)> = self
            .analysing
            .iter()
            .filter(|(path, flight)| framings::get(path, cx) != flight.crop)
            .map(|(path, flight)| (path.clone(), flight.identity.clone()))
            .collect();
        for (path, identity) in reframed {
            let Some(mut flight) = self.analysing.remove(&path) else { continue };
            let (provider, quiet, waiters) = (flight.provider, flight.quiet, std::mem::take(&mut flight.waiters));
            drop(flight);
            tracing::debug!(path = %path.display(), "the framing changed during an analysis; it is asked again");
            if settings.autopilot {
                let crop = framings::get(&path, cx);
                self.analyse(path.clone(), identity, crop, provider, &settings, quiet, cx);
                // The exports waiting on it wait on the new one.
                if let Some(flight) = self.analysing.get_mut(&path) {
                    flight.waiters = waiters;
                }
            }
            changed = true;
        }

        let path = current.as_ref().map(|record| record.path.clone());
        if self.seen.0 != path || (settings.autopilot && !self.seen.1) {
            self.declined = None;
        }
        self.seen = (path, settings.autopilot);

        if !settings.autopilot {
            if !self.analysing.is_empty() {
                tracing::debug!(count = self.analysing.len(), "Autopilot was switched off; its analyses were stopped");
                self.analysing.clear();
                changed = true;
            }
        } else if let Some(provider) = self.provider(&settings)
            && let Some(record) = current
            && let Some(identity) = record.identity.clone()
            && !self.analysing.contains_key(&record.path)
            && !enhancements::enhancements(cx).read(cx).has_list(&record.path)
            && self.declined.as_ref() != Some(&record.path)
        {
            let crop = framings::get(&record.path, cx);
            self.analyse(record.path, identity, crop, provider, &settings, false, cx);
            changed = true;
        }

        if changed {
            cx.notify();
        }
    }

    /// Asks for an analysis of the photograph at `path`, framed as `crop` describes, among the families the user allows
    /// Autopilot as the switches stand now, under a new generation. `quiet` for one an export asked for.
    #[allow(clippy::too_many_arguments, reason = "the parts of one request, each read by the caller")]
    fn analyse(
        &mut self,
        path: PathBuf,
        identity: String,
        crop: Option<Crop>,
        provider: ExecutionProvider,
        settings: &Settings,
        quiet: bool,
        cx: &mut Context<Self>,
    ) {
        self.generation += 1;
        let generation = self.generation;
        // Every family less the ones switched off. None left still asks: it answers nothing, which is what the user
        // asked for, and the photograph then has a list.
        let families: Vec<Family> = crate::settings::enhancements::ENHANCEMENT_ORDER
            .into_iter()
            .filter(|family| !settings.autopilot_excluded.contains(*family))
            .collect();
        let cancel = CancellationToken::new();
        let request = SuggestRequest { path: path.clone(), identity: identity.clone(), crop, families, provider };
        let asking = backend::backend(cx).suggest(request, cancel.clone(), cx);

        let landing = {
            let path = path.clone();
            cx.spawn(async move |this, cx| {
                let answer = asking.await;
                let _ = this.update(cx, |this, cx| this.land(path, generation, answer, cx));
            })
        };
        tracing::debug!(path = %path.display(), generation, quiet, "an Autopilot analysis was asked for");
        let flight = InFlight {
            generation,
            identity,
            crop,
            provider,
            cancel,
            landing: Some(landing),
            quiet,
            waiters: Vec::new(),
        };
        self.analysing.insert(path, flight);
    }

    /// An analysis of the photograph at `path` for an export.
    ///
    /// - **One already in flight** for it, usually the canvas trigger's, is waited for rather than asked again. It
    ///   answers [`Analysed::Added`] where the photograph has a list once it ends, and a failure without a cause
    ///   otherwise: whoever asked it reported its own.
    /// - **Otherwise a quiet one is started**, registered like any other, so the trigger sees it and does not ask a
    ///   second time for the current photograph. Its failure emits no notice and declines nothing.
    ///
    /// Either answers [`Analysed::Stopped`] once [`Self::stop`] stops it.
    pub fn analyse_for_export(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<Analysed> {
        let (sender, receiver) = async_channel::bounded(1);
        let joined = match self.analysing.get_mut(path) {
            Some(flight) => {
                flight.waiters.push(sender);
                true
            }
            None => {
                let settings = settings::get(cx);
                let Some(provider) = self.provider(&settings) else {
                    return Task::ready(Analysed::Failed(Some("the application is not ready to run models".into())));
                };
                let record = files::files(cx).read(cx).record(path).cloned();
                let Some(identity) = record.and_then(|record| record.identity) else {
                    return Task::ready(Analysed::Failed(None));
                };
                let crop = framings::get(path, cx);
                self.analyse(path.to_path_buf(), identity, crop, provider, &settings, true, cx);
                if let Some(flight) = self.analysing.get_mut(path) {
                    flight.waiters.push(sender);
                }
                cx.notify();
                false
            }
        };

        let path = path.to_path_buf();
        cx.spawn(async move |_, cx| match receiver.recv().await.ok() {
            Some(Analysed::Stopped) => Analysed::Stopped,
            Some(analysed) if !joined => analysed,
            // Joined, or dropped untold: the list is what tells.
            _ => {
                let added = cx.update(|cx| enhancements::enhancements(cx).read(cx).has_list(&path));
                if added { Analysed::Added } else { Analysed::Failed(None) }
            }
        })
    }

    /// Stops the analysis in flight for the photograph at `path`, whoever asked it: Abort's stop. The exports waiting
    /// on it are told it stopped. The trigger asks again on its next pass where the photograph still has no list.
    pub fn stop(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(mut flight) = self.analysing.remove(path) {
            tracing::debug!(path = %path.display(), "an analysis was stopped for an export");
            flight.settle(&Analysed::Stopped);
            drop(flight);
            cx.notify();
        }
    }

    /// Applies the answer of the analysis of `generation` for `path`, if it is still the one in flight there. Anything
    /// else was stopped, by a close or a switch-off, and is dropped like a stop whatever it answered.
    ///
    /// The list is written before the entry is removed, in this one update: removed first, there would be a
    /// notification in which the photograph has neither a list nor an analysis, and a second one would be asked for.
    fn land(
        &mut self,
        path: PathBuf,
        generation: u64,
        answer: Result<Suggestions, SuggestError>,
        cx: &mut Context<Self>,
    ) {
        if !self.analysing.get(&path).is_some_and(|flight| flight.generation == generation) {
            tracing::debug!(path = %path.display(), generation, "a stopped analysis ended; its answer is dropped");
            return;
        }

        let quiet = self.analysing[&path].quiet;
        let analysed = match &answer {
            Ok(_) => Analysed::Added,
            Err(SuggestError::Stopped) => Analysed::Stopped,
            Err(SuggestError::Failed(reason)) => Analysed::Failed(Some(reason.clone())),
        };
        match answer {
            Ok(Suggestions { suggested, incomplete }) => {
                // Not the user's to hear: the signals that were read are still applied.
                if let Some(error) = incomplete {
                    tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %error, "the analysis could not read every signal");
                }
                let flight = &self.analysing[&path];
                let (identity, crop, provider) = (flight.identity.clone(), flight.crop, flight.provider);
                let added = self.apply(&path, &suggested, cx);
                // The user's analysis only: an export's own is not a decision anyone made about this photograph.
                if !quiet {
                    for family in &added {
                        events::enhancement_added(*family, EnhancementSource::Autopilot);
                    }
                    events::autopilot_run(suggested.len());
                }
                if added.contains(&Family::FaceRecovery) {
                    record_faces(path.clone(), identity, crop, provider, cx);
                }
            }
            Err(error) => {
                match error {
                    // Not stopped by the window, which would have dropped its entry: `opai` going down under it. Said
                    // to nobody, but declined below like a failure, so it is not asked again in a loop.
                    SuggestError::Stopped => tracing::debug!(path = %path.display(), "an analysis was stopped"),
                    SuggestError::Failed(reason) => {
                        tracing::error!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %reason, quiet, "the Autopilot analysis failed");
                        // An export's own analysis: its row says so, not a notice.
                        if !quiet {
                            cx.emit(AutopilotEvent::Failed);
                        }
                    }
                }
                // Only the current photograph: one the user moved off is asked about again when they come back. An
                // export's own analysis declines nothing.
                if !quiet && files::files(cx).read(cx).current().is_some_and(|record| record.path == path) {
                    self.declined = Some(path.clone());
                }
            }
        }

        if let Some(mut flight) = self.analysing.remove(&path) {
            // After the list is written, so a waiter reading it finds it.
            flight.settle(&analysed);
            if let Some(landing) = flight.landing.take() {
                // This task is the one applying the answer: let it finish rather than drop it from inside itself.
                landing.detach();
            }
        }
        cx.notify();
    }

    /// Adds `suggested` to the list of the photograph at `path` as the entries the add menu would build: the user's
    /// default model, at its quality, with the family's starting amount, as the settings stand now. An upscale keeps
    /// the scale the analysis chose. Answers the families actually added: one already on the list, added by hand
    /// during the analysis, is kept as it is.
    fn apply(&self, path: &Path, suggested: &[Suggestion], cx: &mut App) -> Vec<Family> {
        let Some(record) = files::files(cx).read(cx).record(path).cloned() else { return Vec::new() };
        let settings = settings::get(cx);
        let entries: Vec<Enhancement> = suggested
            .iter()
            .filter_map(|suggestion| {
                let Some(entry) = new_enhancement(suggestion.family(), &record, &settings) else {
                    tracing::warn!(family = ?suggestion.family(), "a suggested enhancement has no model to run");
                    return None;
                };
                Some(match suggestion {
                    Suggestion::Upscale { scale } => entry.with_scale(scale.get()),
                    _ => entry,
                })
            })
            .collect();

        let list = enhancements::enhancements(cx);
        let before: Vec<Family> = list.read(cx).get(path).iter().map(|entry| entry.family).collect();
        enhancements::update(cx, |list| list.add_all(path, entries));
        let after = list.read(cx).get(path).iter().map(|entry| entry.family);
        after.filter(|family| !before.contains(family)).collect()
    }
}

/// Asks for the faces of the photograph at `path`, whose bytes are `identity`, with its masked objects removed and
/// framed as `crop` describes, after a face-recovery suggestion, and records them under that photograph's key
/// ([`faces::key`]), so its row's face count and Select faces are ready at once. Without a mask, `opai`'s run store
/// serves it from the analysis's own detection; with one, from the run's removal. Not part of the analysis: the row
/// does not wait for it, and it cannot be stopped, as the picker's detection cannot. A failure records nothing and is
/// logged; the face recovery's run detects again and says so.
fn record_faces(path: PathBuf, identity: String, crop: Option<Crop>, provider: ExecutionProvider, cx: &mut App) {
    let removal = crate::removal::store::removal(&path, cx);
    let key = faces::key(&identity, removal.as_ref(), crop);
    let detecting = backend::backend(cx).detect(path.clone(), identity, removal, crop, provider, cx);
    let identity = key;
    cx.spawn(async move |cx| {
        let answer = detecting.await;
        match answer {
            // Refused by `record` where the photograph closed, was rewritten or was framed anew meanwhile.
            Ok(found) => cx.update(|cx| faces::record(&path, &identity, found.iter().copied().collect(), cx)),
            Err(reason) => {
                tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %reason, "the faces of a face-recovery suggestion were not found");
            }
        }
    })
    .detach();
}

/// The window's [`Autopilot`], as a global handle.
struct WindowAutopilot(Entity<Autopilot>);

impl Global for WindowAutopilot {}

/// Creates the window's [`Autopilot`], following [`Files`], the enhancement lists and the settings. Nothing is
/// analysed until [`follow_setup`] reports a ready setup. Needs [`files::init`] and [`enhancements::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let enhancements = enhancements::enhancements(cx);
    let framings = framings::framings(cx);
    let autopilot = cx.new(|cx| Autopilot {
        _subscriptions: vec![
            // A new framing re-asks an analysis in flight for it.
            cx.observe(&framings, |autopilot: &mut Autopilot, _, cx| autopilot.evaluate(cx)),
            cx.observe(&files, |autopilot: &mut Autopilot, _, cx| autopilot.evaluate(cx)),
            cx.observe(&enhancements, |autopilot: &mut Autopilot, _, cx| autopilot.evaluate(cx)),
            // The switch, its exclusions and the saved processor: the Settings dialog's draft is not in the settings
            // until it is saved.
            settings::observe_with(cx, Autopilot::evaluate),
        ],
        ..Autopilot::default()
    });
    cx.set_global(WindowAutopilot(autopilot));
}

/// Follows `setup`: once it is ready, photographs may be analysed, on the processors it found.
pub fn follow_setup(setup: &Entity<Setup>, cx: &mut App) {
    autopilot(cx).update(cx, |autopilot, cx| {
        let follows = cx.observe(setup, |autopilot: &mut Autopilot, setup, cx| {
            autopilot.providers = setup.read(cx).providers().copied();
            autopilot.evaluate(cx);
        });
        autopilot._subscriptions.push(follows);
        autopilot.providers = setup.read(cx).providers().copied();
        autopilot.evaluate(cx);
    });
}

/// The window's [`Autopilot`]. Panics if [`init`] has not run.
pub fn autopilot(cx: &App) -> Entity<Autopilot> {
    cx.global::<WindowAutopilot>().0.clone()
}

/// Whether the photograph at `path` is being analysed: what the sidebar draws the analysing row on.
pub fn is_analysing(path: &Path, cx: &App) -> bool {
    autopilot(cx).read(cx).is_analysing(path)
}

/// How long the ring takes to turn once: 1s, linear.
const TURN: Duration = Duration::from_secs(1);

/// The ring's diameter.
const RING: Pixels = px(22.0);

/// The row drawn in place of the current photograph's list while it is being analysed, design screen 04's: a spinning
/// ring and "Analysing image...". A status, so a screen reader announces why the list is not there.
///
/// Kit's `Spinner` turns one Lucide icon in one colour, and its base layer has no spinner; GPUI paints one border
/// colour per element. The ring is therefore three of Kit's icons over each other: the whole circle in `border`, and
/// its top and right edges in their own colours, turning together.
pub fn row(cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let app = cx.app_theme();
    let edge = |id: &'static str, path: &'static str, color: Hsla| {
        Icon::default()
            .path(path)
            .size(RING)
            .text_color(color)
            .absolute()
            .top_0()
            .left_0()
            .with_animation(id, Animation::new(TURN).repeat(), |icon, delta| {
                icon.transform(Transformation::rotate(percentage(delta)))
            })
    };

    div()
        .id("autopilot-analysing")
        .debug_selector(|| "autopilot-analysing".into())
        .role(Role::Status)
        .aria_label(t!("sidebar.analysing").to_string())
        .flex()
        .items_center()
        .gap_4()
        .mt_4()
        .pt_3()
        .pb_3()
        .pr_4()
        .pl_10()
        .child(
            div()
                .relative()
                .flex_none()
                .size(RING)
                .child(Icon::default().path(icon::ANALYSING_RING).size(RING).text_color(theme.border))
                .child(edge("autopilot-ring-top", icon::ANALYSING_TOP, app.success_bright))
                .child(edge("autopilot-ring-right", icon::ANALYSING_RIGHT, app.activity)),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.primary)
                .child(t!("sidebar.analysing").to_string()),
        )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Entity, Subscription, TestAppContext};
    use opai::{Family, InferenceError, Scale, Suggestion, Suggestions, SupportedProviders};

    use super::{AutopilotEvent, autopilot};
    use crate::faces::choice::tests::face;
    use crate::images::backend::SuggestError;
    use crate::images::backend::scripted::{Scripted, suggests};
    use crate::images::{Files, files, test_record};
    use crate::settings::{self, Settings};
    use crate::setup::Setup;

    const A: &str = "/photos/a.jpg";
    const B: &str = "/photos/b.jpg";
    const C: &str = "/photos/c.jpg";

    /// Every photograph is this size: large enough that an upscale the menu adds starts at 1x, so a 4x on the list can
    /// only be the analysis's.
    const SIZE: (u32, u32) = (4000, 3000);

    fn record(path: &str) -> crate::images::ImageRecord {
        test_record(path, SIZE.0, SIZE.1)
    }

    /// The window's models with a scripted backend that holds its analyses, and a setup, ready when `ready` is set.
    fn window(ready: bool, cx: &mut TestAppContext) -> (Scripted, Entity<Setup>) {
        let scripted = cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
            crate::images::test_init(cx)
        });
        scripted.hold_suggestions();
        let setup = cx.new(|_| Setup::default());
        cx.update(|cx| super::follow_setup(&setup, cx));
        if ready {
            make_ready(&setup, cx);
        }
        (scripted, setup)
    }

    fn make_ready(setup: &Entity<Setup>, cx: &mut TestAppContext) {
        cx.update(|cx| {
            setup.update(cx, |setup, cx| {
                setup.ready(SupportedProviders::detect(false, false));
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    /// [`window`], ready, with `paths` open and the first current.
    fn opened(paths: &[&str], cx: &mut TestAppContext) -> Scripted {
        let (scripted, _) = window(true, cx);
        open(paths, cx);
        scripted
    }

    fn open(paths: &[&str], cx: &mut TestAppContext) {
        update_files(cx, |files| {
            files.admit(paths.iter().map(|path| record(path)).collect());
        });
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

    fn select(path: &str, cx: &mut TestAppContext) {
        update_files(cx, |files| {
            let index = files.records().iter().position(|record| record.path == Path::new(path)).unwrap();
            files.set_current(index);
        });
    }

    fn close(path: &str, cx: &mut TestAppContext) {
        update_files(cx, |files| files.close(Path::new(path)));
    }

    fn set(cx: &mut TestAppContext, write: impl FnOnce(&mut Settings)) {
        cx.update(|cx| settings::update(cx, write));
        cx.run_until_parked();
    }

    fn switch(on: bool, cx: &mut TestAppContext) {
        set(cx, |settings| settings.autopilot = on);
    }

    fn answer(scripted: &Scripted, answer: Result<Suggestions, SuggestError>, cx: &mut TestAppContext) {
        scripted.answer_suggest(answer);
        cx.run_until_parked();
    }

    fn asked_paths(scripted: &Scripted) -> Vec<String> {
        let asked = scripted.state().suggestions.borrow();
        asked.iter().map(|asked| asked.request.path.display().to_string()).collect()
    }

    fn cancelled(scripted: &Scripted) -> Vec<bool> {
        scripted.state().suggestions.borrow().iter().map(|asked| asked.cancel.is_cancelled()).collect()
    }

    fn analysing(path: &str, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| super::is_analysing(Path::new(path), cx))
    }

    fn list(path: &str, cx: &mut TestAppContext) -> Option<Vec<crate::enhancements::Enhancement>> {
        cx.update(|cx| {
            let list = crate::enhancements::enhancements(cx);
            let list = list.read(cx);
            list.has_list(Path::new(path)).then(|| list.get(Path::new(path)).to_vec())
        })
    }

    fn families(path: &str, cx: &mut TestAppContext) -> Vec<Family> {
        list(path, cx).unwrap_or_default().iter().map(|entry| entry.family).collect()
    }

    fn add_by_hand(path: &str, family: Family, scale: Option<f64>, cx: &mut TestAppContext) {
        cx.update(|cx| {
            let entry = crate::enhancements::new_enhancement(family, &record(path), &Settings::default()).unwrap();
            let entry = scale.map_or(entry, |scale| entry.with_scale(scale));
            crate::enhancements::update(cx, |list| list.add(Path::new(path), entry).unwrap());
        });
        cx.run_until_parked();
    }

    fn remove(path: &str, family: Family, cx: &mut TestAppContext) {
        cx.update(|cx| crate::enhancements::update(cx, |list| list.remove(Path::new(path), family)));
        cx.run_until_parked();
    }

    /// Collects every [`AutopilotEvent`] for as long as the subscription is held.
    fn events(cx: &mut TestAppContext) -> (Rc<RefCell<Vec<AutopilotEvent>>>, Subscription) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let subscription = cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&autopilot(cx), move |_, event: &AutopilotEvent, _| events.borrow_mut().push(*event))
        });
        (events, subscription)
    }

    fn upscale(scale: f64) -> Suggestion {
        Suggestion::Upscale { scale: Scale::clamped(scale) }
    }

    // ── What starts an analysis ─────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn opening_a_photograph_with_autopilot_on_asks_for_one_analysis(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);

        assert_eq!(asked_paths(&scripted), [A]);
        scripted.last_suggest(|asked| {
            assert_eq!(asked.request.identity, record(A).identity.unwrap());
            assert_eq!(asked.request.provider, opai::ExecutionProvider::Auto);
        });
        assert!(analysing(A, cx));
    }

    #[gpui::test]
    fn opening_several_asks_only_for_the_current_one_and_moving_asks_for_the_next(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B, C, "/photos/d.jpg", "/photos/e.jpg"], cx);
        assert_eq!(asked_paths(&scripted), [A], "a photograph that is not current was analysed");

        select(C, cx);

        assert_eq!(asked_paths(&scripted), [A, C]);
        assert_eq!(cancelled(&scripted), [false, false], "moving on stopped the analysis left behind");
        assert!(analysing(A, cx) && analysing(C, cx));
    }

    #[gpui::test]
    fn autopilot_off_asks_nothing_and_switching_it_on_over_the_photograph_asks(cx: &mut TestAppContext) {
        let (scripted, _setup) = window(true, cx);
        switch(false, cx);
        open(&[A], cx);
        assert_eq!(scripted.suggest_count(), 0, "a photograph was analysed with Autopilot off");

        switch(true, cx);

        assert_eq!(asked_paths(&scripted), [A]);
    }

    #[gpui::test]
    fn nothing_is_asked_before_setup_is_ready(cx: &mut TestAppContext) {
        let (scripted, setup) = window(false, cx);
        open(&[A], cx);
        assert_eq!(scripted.suggest_count(), 0, "a photograph was analysed before setup was ready");

        make_ready(&setup, cx);

        assert_eq!(asked_paths(&scripted), [A], "readiness did not ask for the analysis already wanted");
    }

    #[gpui::test]
    fn moving_off_and_back_during_an_analysis_asks_nothing_new(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        select(B, cx);
        select(A, cx);

        assert_eq!(asked_paths(&scripted), [A, B]);
        assert_eq!(cancelled(&scripted), [false, false]);
    }

    #[gpui::test]
    fn closing_a_photograph_stops_only_its_own_analysis(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        select(B, cx);

        close(A, cx);

        assert_eq!(cancelled(&scripted), [true, false]);
        assert!(!analysing(A, cx) && analysing(B, cx));
    }

    #[gpui::test]
    fn closing_all_stops_every_analysis(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        select(B, cx);

        update_files(cx, Files::close_all);

        assert_eq!(cancelled(&scripted), [true, true]);
    }

    #[gpui::test]
    fn switching_autopilot_off_stops_every_analysis(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        select(B, cx);

        switch(false, cx);

        assert_eq!(cancelled(&scripted), [true, true]);
        assert!(!analysing(A, cx) && !analysing(B, cx));
    }

    #[gpui::test]
    fn stopping_an_analysis_never_stops_a_run(cx: &mut TestAppContext) {
        let (scripted, setup) = window(true, cx);
        cx.update(|cx| crate::enhancements::run::follow_setup(&setup, cx));
        open(&[A], cx);
        add_by_hand(A, Family::Denoise, None, cx);
        assert_eq!(scripted.run_count(), 1, "an entry added by hand during the analysis was not run");

        switch(false, cx);

        assert_eq!(cancelled(&scripted), [true]);
        assert!(
            !scripted.state().runs.borrow()[0].cancel.is_cancelled(),
            "switching Autopilot off stopped a run"
        );
    }

    // ── What is asked, and what an answer becomes ───────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn an_excluded_family_is_not_asked_about(cx: &mut TestAppContext) {
        let (scripted, _setup) = window(true, cx);
        set(cx, |settings| settings.autopilot_excluded.set(Family::Colorization, true));
        open(&[A], cx);

        let asked = scripted.last_suggest(|asked| asked.request.families.clone());
        let expected: Vec<Family> = crate::settings::enhancements::ENHANCEMENT_ORDER
            .into_iter()
            .filter(|family| *family != Family::Colorization)
            .collect();
        assert_eq!(asked, expected);
        assert!(!asked.contains(&Family::ObjectRemoval), "Autopilot was asked about Object Removal");
    }

    #[gpui::test]
    fn excluding_everything_asks_about_nothing_and_leaves_an_empty_list(cx: &mut TestAppContext) {
        let (scripted, _setup) = window(true, cx);
        set(cx, |settings| {
            for family in crate::settings::enhancements::ENHANCEMENT_ORDER {
                settings.autopilot_excluded.set(family, true);
            }
        });
        open(&[A], cx);
        assert!(scripted.last_suggest(|asked| asked.request.families.is_empty()));

        answer(&scripted, suggests([]), cx);

        assert_eq!(list(A, cx), Some(Vec::new()), "a photograph that needs nothing has no list");
        assert!(!analysing(A, cx));
    }

    #[gpui::test]
    fn suggestions_become_the_menus_entries_and_an_upscale_keeps_its_scale(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);

        answer(&scripted, suggests([Suggestion::Colorization, upscale(4.0)]), cx);

        let menu = |family| crate::enhancements::new_enhancement(family, &record(A), &Settings::default()).unwrap();
        assert_eq!(list(A, cx), Some(vec![menu(Family::Colorization), menu(Family::Upscale).with_scale(4.0)]));
        assert_eq!(crate::enhancements::upscale_factor(&list(A, cx).unwrap()), 4.0);
        assert!(!analysing(A, cx));
    }

    #[gpui::test]
    fn a_hand_added_family_is_kept_and_its_suggestion_dropped(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        add_by_hand(A, Family::Upscale, Some(2.0), cx);

        answer(&scripted, suggests([Suggestion::Denoise, upscale(4.0)]), cx);

        assert_eq!(families(A, cx), [Family::Denoise, Family::Upscale]);
        assert_eq!(
            crate::enhancements::upscale_factor(&list(A, cx).unwrap()),
            2.0,
            "the hand-added upscale changed"
        );
    }

    #[gpui::test]
    fn an_answer_for_a_photograph_moved_off_lands_on_it_and_not_on_the_current_one(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        select(B, cx);

        scripted.state().suggestions.borrow()[0].answer(suggests([Suggestion::Sharpen]));
        cx.run_until_parked();

        assert_eq!(families(A, cx), [Family::Sharpen]);
        assert_eq!(list(B, cx), None, "the answer landed on the current photograph");
        assert!(analysing(B, cx));
    }

    #[gpui::test]
    fn a_photograph_that_needs_nothing_is_not_asked_about_again(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        answer(&scripted, suggests([]), cx);

        select(B, cx);
        select(A, cx);

        assert_eq!(asked_paths(&scripted), [A, B], "a photograph that needs nothing was analysed again");
    }

    #[gpui::test]
    fn emptying_the_list_asks_nothing_again(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        answer(&scripted, suggests([Suggestion::Denoise]), cx);

        remove(A, Family::Denoise, cx);

        assert_eq!(scripted.suggest_count(), 1, "an emptied list was analysed again");
        assert_eq!(list(A, cx), Some(Vec::new()));
    }

    #[gpui::test]
    fn closing_and_reopening_a_photograph_asks_again(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        answer(&scripted, suggests([Suggestion::Denoise]), cx);
        close(A, cx);
        answer(&scripted, suggests([]), cx);

        open(&[A], cx);
        select(A, cx);

        assert_eq!(asked_paths(&scripted), [A, B, A]);
    }

    #[gpui::test]
    fn an_answer_after_switching_off_and_on_is_dropped_and_only_the_new_one_applies(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        switch(false, cx);
        switch(true, cx);
        assert_eq!(scripted.suggest_count(), 2);

        scripted.state().suggestions.borrow()[0].answer(suggests([Suggestion::Sharpen]));
        cx.run_until_parked();
        assert_eq!(list(A, cx), None, "a stopped analysis's answer was applied");
        assert!(analysing(A, cx), "a stopped analysis's answer ended the newer one");

        answer(&scripted, suggests([Suggestion::Denoise]), cx);
        assert_eq!(families(A, cx), [Family::Denoise]);
    }

    #[gpui::test]
    fn an_incomplete_answer_applies_what_it_read_and_says_nothing(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        let (events, _subscription) = events(cx);

        let incomplete =
            Suggestions { suggested: vec![Suggestion::Denoise], incomplete: Some(InferenceError::Shutdown) };
        answer(&scripted, Ok(incomplete), cx);

        assert_eq!(families(A, cx), [Family::Denoise]);
        assert!(events.borrow().is_empty(), "an incomplete analysis was announced");
    }

    // ── Faces ───────────────────────────────────────────────────────────────────────────────────────────────────────

    fn found(path: &str, cx: &mut TestAppContext) -> Option<Vec<opai::Face>> {
        cx.update(|cx| crate::faces::faces(cx).read(cx).get(Path::new(path)).and_then(|image| image.found.clone()))
    }

    #[gpui::test]
    fn a_face_recovery_suggestion_records_the_faces_found(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        answer(&scripted, suggests([Suggestion::FaceRecovery]), cx);

        assert_eq!(scripted.detection_count(), 1);
        {
            let asked = &scripted.state().detections.borrow()[0];
            assert_eq!(asked.path, Path::new(A));
            assert_eq!(asked.identity, record(A).identity.unwrap());
        }
        assert!(!analysing(A, cx), "the analysing row waited for the detection");
        let faces = vec![face(10.0, 10.0, 50.0), face(100.0, 10.0, 50.0)];
        scripted.answer_detection(Ok(faces.clone()));
        cx.run_until_parked();

        assert_eq!(found(A, cx), Some(faces));
        assert_eq!(cx.update(|cx| crate::faces::faces(cx).read(cx).counts(Path::new(A))), Some((2, 2)));
    }

    #[gpui::test]
    fn a_failed_detection_records_nothing_and_says_nothing(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        let (events, _subscription) = events(cx);
        answer(&scripted, suggests([Suggestion::FaceRecovery]), cx);

        scripted.answer_detection(Err("boom".into()));
        cx.run_until_parked();

        assert_eq!(found(A, cx), None);
        assert!(events.borrow().is_empty());
        assert_eq!(families(A, cx), [Family::FaceRecovery], "a failed detection took the suggestion away");
    }

    #[gpui::test]
    fn an_answer_without_face_recovery_asks_for_no_detection(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);

        answer(&scripted, suggests([Suggestion::Denoise, upscale(2.0)]), cx);

        assert_eq!(scripted.detection_count(), 0);
    }

    #[gpui::test]
    fn a_detection_answering_after_its_photograph_closed_records_nothing(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        answer(&scripted, suggests([Suggestion::FaceRecovery]), cx);

        close(A, cx);
        scripted.answer_detection(Ok(vec![face(10.0, 10.0, 50.0)]));
        cx.run_until_parked();

        assert_eq!(found(A, cx), None);
    }

    // ── Failures ────────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn a_failure_is_announced_once_leaves_no_list_and_is_not_retried_while_current(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        let (events, _subscription) = events(cx);

        answer(&scripted, Err(SuggestError::Failed("unreadable".into())), cx);

        assert_eq!(*events.borrow(), [AutopilotEvent::Failed]);
        assert_eq!(list(A, cx), None, "a failed analysis wrote a list");
        assert!(!analysing(A, cx));
        assert_eq!(scripted.suggest_count(), 1, "a failed analysis was retried straight away");
    }

    #[gpui::test]
    fn a_failed_photograph_is_asked_about_again_when_it_becomes_current_again(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        answer(&scripted, Err(SuggestError::Failed("unreadable".into())), cx);

        select(B, cx);
        answer(&scripted, suggests([]), cx);
        select(A, cx);

        assert_eq!(asked_paths(&scripted), [A, B, A]);
    }

    #[gpui::test]
    fn a_failed_photograph_is_asked_about_again_when_autopilot_is_switched_on_again(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        answer(&scripted, Err(SuggestError::Failed("unreadable".into())), cx);

        switch(false, cx);
        switch(true, cx);

        assert_eq!(asked_paths(&scripted), [A, A]);
    }

    #[gpui::test]
    fn a_photograph_failed_after_it_was_left_is_asked_about_when_it_is_current_again(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        select(B, cx);
        let (events, _subscription) = events(cx);

        scripted.state().suggestions.borrow()[0].answer(Err(SuggestError::Failed("unreadable".into())));
        cx.run_until_parked();
        assert_eq!(*events.borrow(), [AutopilotEvent::Failed]);
        answer(&scripted, suggests([]), cx);
        select(A, cx);

        assert_eq!(asked_paths(&scripted), [A, B, A], "a photograph that failed while left was declined");
    }

    #[gpui::test]
    fn a_stopped_analysis_says_nothing_and_writes_nothing(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        let (events, _subscription) = events(cx);

        answer(&scripted, Err(SuggestError::Stopped), cx);

        assert!(events.borrow().is_empty(), "a stop was announced");
        assert_eq!(list(A, cx), None);
        assert!(!analysing(A, cx));
        assert_eq!(scripted.suggest_count(), 1, "a stop the window did not ask for was retried in a loop");
    }

    // ── Usage events ────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn the_users_analysis_sends_how_many_it_suggested_and_each_enhancement_autopilot_added(cx: &mut TestAppContext) {
        let recording = crate::test_log::Recording::start();
        let scripted = opened(&[A], cx);

        answer(&scripted, suggests([Suggestion::Denoise, Suggestion::Colorization, upscale(2.0)]), cx);

        let seen = recording.recorded();
        let runs = seen.sent("autopilot_run");
        let [run] = runs.as_slice() else { panic!("{runs:#?}") };
        assert_eq!(run.field("count"), Some("3"));
        let added = seen.sent("enhancement_added");
        assert_eq!(added.len(), 3, "{added:#?}");
        assert!(added.iter().all(|event| event.field("source") == Some("autopilot")), "{added:#?}");
        let mut families: Vec<_> = added.iter().filter_map(|event| event.field("family")).collect();
        families.sort();
        assert_eq!(families, ["colorization", "denoise", "upscale"]);
    }

    #[gpui::test]
    fn an_analysis_that_suggests_nothing_sends_a_run_of_zero(cx: &mut TestAppContext) {
        let recording = crate::test_log::Recording::start();
        let scripted = opened(&[A], cx);

        answer(&scripted, suggests([]), cx);

        let seen = recording.recorded();
        assert_eq!(seen.sent_names(), ["autopilot_run"]);
        assert_eq!(seen.sent("autopilot_run")[0].field("count"), Some("0"));
    }

    #[gpui::test]
    fn an_exports_own_analysis_sends_no_event(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        let recording = crate::test_log::Recording::start();

        let own = for_export(B, cx);
        answer(&scripted, suggests([Suggestion::Denoise, Suggestion::Sharpen]), cx);
        assert_eq!(outcome(own, cx), super::Analysed::Added);
        assert_eq!(families(B, cx).len(), 2, "the export's analysis added nothing");

        assert!(recording.recorded().sent_names().is_empty(), "{:#?}", recording.recorded().sent_names());
    }

    // ── For an export ───────────────────────────────────────────────────────────────────────────────────────────────

    fn for_export(path: &str, cx: &mut TestAppContext) -> gpui_kit::Task<super::Analysed> {
        let task =
            cx.update(|cx| autopilot(cx).update(cx, |autopilot, cx| autopilot.analyse_for_export(Path::new(path), cx)));
        cx.run_until_parked();
        task
    }

    fn outcome(task: gpui_kit::Task<super::Analysed>, cx: &mut TestAppContext) -> super::Analysed {
        cx.run_until_parked();
        cx.foreground_executor().block_test(task)
    }

    #[gpui::test]
    fn an_export_joins_the_triggers_analysis_without_asking_again_and_hears_added(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        assert_eq!(scripted.suggest_count(), 1);

        let joined = for_export(A, cx);
        assert_eq!(scripted.suggest_count(), 1, "an analysis in flight was asked again");

        answer(&scripted, suggests([Suggestion::Denoise]), cx);
        assert_eq!(outcome(joined, cx), super::Analysed::Added);
        assert_eq!(families(A, cx), [Family::Denoise]);
    }

    #[gpui::test]
    fn an_exports_own_analysis_that_fails_answers_its_reason_says_nothing_and_declines_nothing(
        cx: &mut TestAppContext,
    ) {
        let scripted = opened(&[A, B], cx);
        let (events, _subscription) = events(cx);

        let own = for_export(B, cx);
        assert_eq!(asked_paths(&scripted), [A, B], "the export's analysis was not asked for");
        assert!(analysing(B, cx), "the export's analysis is not registered for the trigger to see");
        answer(&scripted, Err(SuggestError::Failed("unreadable".into())), cx);

        assert_eq!(outcome(own, cx), super::Analysed::Failed(Some("unreadable".into())));
        assert!(events.borrow().is_empty(), "a quiet failure was announced");
        select(B, cx);
        assert_eq!(asked_paths(&scripted), [A, B, B], "a quiet failure declined the photograph");
    }

    #[gpui::test]
    fn stop_stops_the_exports_analysis_and_it_hears_stopped(cx: &mut TestAppContext) {
        let scripted = opened(&[A, B], cx);
        let own = for_export(B, cx);

        cx.update(|cx| autopilot(cx).update(cx, |autopilot, cx| autopilot.stop(Path::new(B), cx)));

        assert_eq!(outcome(own, cx), super::Analysed::Stopped);
        assert_eq!(cancelled(&scripted), [false, true], "the analysis was not the one stopped");
        assert!(!analysing(B, cx));
        assert_eq!(list(B, cx), None);
    }

    #[gpui::test]
    fn stopping_a_joined_analysis_answers_stopped_and_the_trigger_asks_again(cx: &mut TestAppContext) {
        let scripted = opened(&[A], cx);
        let joined = for_export(A, cx);

        cx.update(|cx| autopilot(cx).update(cx, |autopilot, cx| autopilot.stop(Path::new(A), cx)));
        cx.run_until_parked();

        assert_eq!(outcome(joined, cx), super::Analysed::Stopped);
        assert!(cancelled(&scripted)[0]);
        // Nothing re-evaluates the trigger until something it follows changes.
        update_files(cx, |_| {});
        assert_eq!(asked_paths(&scripted), [A, A], "the trigger did not ask again for the photograph with no list");
    }

    // ── Framing ─────────────────────────────────────────────────────────────────────────────────────────────────────

    fn frame(path: &str, framing: Option<crate::images::crop::Crop>, cx: &mut TestAppContext) {
        cx.update(|cx| crate::images::framings::set(Path::new(path), framing, cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_new_framing_mid_analysis_stops_it_and_asks_again_at_the_framing(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;

        let scripted = opened(&[A], cx);
        assert_eq!(scripted.last_suggest(|asked| asked.request.crop), None, "an unframed photograph sent a framing");
        let framing = crop(100, 100, 2000, 1500, 6_000, true, false);

        frame(A, Some(framing), cx);

        assert_eq!(asked_paths(&scripted), [A, A], "the analysis was not asked again");
        assert_eq!(cancelled(&scripted), [true, false], "the first analysis was not the one stopped");
        assert_eq!(scripted.last_suggest(|asked| asked.request.crop), Some(framing));
        assert!(analysing(A, cx));

        // The first answers anyway: dropped. The second's suggestions are the ones applied.
        scripted.state().suggestions.borrow()[0].answer(suggests([Suggestion::Denoise]));
        cx.run_until_parked();
        assert_eq!(list(A, cx), None, "the stopped analysis's suggestions were applied");
        answer(&scripted, suggests([upscale(2.0)]), cx);
        assert_eq!(families(A, cx), [Family::Upscale]);
        assert!(!analysing(A, cx));
    }

    #[gpui::test]
    fn a_new_framing_as_autopilot_is_switched_off_stops_the_analysis_and_asks_nothing(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;

        let scripted = opened(&[A], cx);
        assert!(analysing(A, cx));

        // Both land before Autopilot looks again, so the reframed analysis meets the switch already off.
        cx.update(|cx| {
            crate::images::framings::set(Path::new(A), Some(crop(100, 100, 2000, 1500, 6_000, true, false)), cx);
            settings::update(cx, |settings| settings.autopilot = false);
        });
        cx.run_until_parked();

        assert_eq!(cancelled(&scripted), [true], "the analysis was not stopped, or was asked again while off");
        assert!(!analysing(A, cx), "an analysis is still in flight with Autopilot off");
        assert_eq!(list(A, cx), None, "a list was written with Autopilot off");
    }

    #[gpui::test]
    fn a_new_framing_of_a_photograph_that_has_a_list_asks_nothing(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;

        let scripted = opened(&[A], cx);
        answer(&scripted, suggests([Suggestion::Denoise]), cx);
        assert_eq!(scripted.suggest_count(), 1);

        frame(A, Some(crop(100, 100, 2000, 1500, 0, true, false)), cx);
        frame(A, None, cx);

        assert_eq!(scripted.suggest_count(), 1, "a framing analysed a photograph that already has a list");
    }

    #[gpui::test]
    fn the_faces_of_a_suggestion_at_a_framing_are_found_and_recorded_there(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::crop::tests::crop;

        let (scripted, _setup) = window(true, cx);
        open(&[A], cx);
        let framing = crop(100, 100, 2000, 1500, 0, false, true);
        frame(A, Some(framing), cx);

        answer(&scripted, suggests([Suggestion::FaceRecovery]), cx);
        assert_eq!(scripted.detection_count(), 1);
        let asked = scripted.state().detections.borrow()[0].crop;
        assert_eq!(asked, Some(framing), "the faces were not looked for in the framing");
        scripted.answer_detection(Ok(vec![face(1.0, 1.0, 60.0)]));
        cx.run_until_parked();

        let found = cx.update(|cx| crate::faces::faces(cx).read(cx).counts(Path::new(A)));
        assert_eq!(found, Some((1, 1)), "the faces found at the framing were not recorded under it");
    }

    #[gpui::test]
    fn one_framing_change_stops_and_reasks_the_analysis_runs_once_and_fits_the_view(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;
        use crate::images::views::{View, views};

        let (scripted, setup) = window(true, cx);
        cx.update(|cx| crate::enhancements::run::follow_setup(&setup, cx));
        open(&[A], cx);
        assert!(analysing(A, cx));
        // A face recovery added by hand while the analysis is in flight, so the list runs and restores faces.
        add_by_hand(A, Family::FaceRecovery, None, cx);
        let runs = scripted.run_count();
        let panned = View { scale: 3.0, centre: gpui_kit::point(0.3, 0.6) };
        cx.update(|cx| crate::images::views::update(cx, |views| views.set(Path::new(A), panned)));
        let framing = crop(100, 100, 2000, 1500, 6_000, false, false);

        frame(A, Some(framing), cx);

        assert_eq!(cancelled(&scripted), [true, false], "not exactly one analysis was stopped and one asked");
        assert_eq!(scripted.last_suggest(|asked| asked.request.crop), Some(framing));
        assert_eq!(scripted.run_count(), runs + 1, "the framing did not start exactly one run");
        assert_eq!(scripted.last_run(|run| run.request.crop), Some(framing));
        let stale = scripted.state().detections.borrow().iter().filter(|asked| asked.crop != Some(framing)).count();
        assert_eq!(stale, 0, "a detection was asked at the previous framing");
        assert_eq!(cx.update(|cx| views(cx).read(cx).get(Path::new(A))), View::FITTED, "the view was not fitted");
    }
}
