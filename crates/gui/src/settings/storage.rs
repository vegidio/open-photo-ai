//! Screen 17e, the Storage page, and 17f, the confirmation before a model is deleted. New in this application:
//! `gui_tauri` has neither, so the design artifact "Open Photo AI" is the only reference.
//!
//! Also the two preferences the page edits, as [`Settings`] stores them ([`Settings::auto_delete`] and
//! [`Settings::auto_delete_days`]), and the sweep that reads them once per launch ([`sweep_after_setup`]).
//!
//! **What is not a draft.** Free cache and Delete model change the disk the moment the user asks (and, for a delete,
//! confirms). Neither touches the dialog's draft, so neither Save nor Cancel changes their outcome, and Reset cannot
//! reach them. Only the two auto-delete preferences are drafts.
//!
//! **Where the work is.** Everything that measures, deletes or decides what is old enough is `opai`'s
//! (`Opai::cache_usage`, `clear_cache`, `installed_models`, `delete_model`, `sweep_models`), run on the tokio runtime
//! and awaited from a GPUI task, so the GPUI thread never blocks. What is here is presentation: sizes and relative
//! dates as labels, the Default badge, the amber hint, and the choice to sweep once after setup.
//!
//! **The confirmation stacks on Kit's base `Dialog`** ([`modal::stacked`], layer 1 over the settings dialog's 0), drawn
//! as a sibling of the settings overlay. Task 3.3 of `gui-settings-4-storage` checked it: Escape reaches only the
//! confirmation, Tab stays inside it, and its backdrop occludes the settings card, so D5's fallback (a focused layer
//! inside the settings overlay) was not needed.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::base::{Button as BaseButton, Scrollbar};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::{Family, InstalledModel, ModelRef, Opai, StorageError};
use rust_i18n::t;
use serde::{Deserialize, Deserializer};

use super::Settings;
use super::dialog::SettingsDialog;
use super::enhancements::{ENHANCEMENTS, resolved};
use super::rows::{notify_failure, parse_clamped, switch};
use crate::assets::icon;
use crate::i18n::{t_plural, t_plural_with, t_plural_with_in};
use crate::runtime;
use crate::setup::Ready;
use crate::theme::{ActiveAppTheme, RADIUS_LG, RADIUS_MD};
use crate::ui::{Button, ButtonVariant, DISABLED_OPACITY, Input, modal};

/// Whether unused models are deleted, for a user who never chose.
pub const AUTO_DELETE: bool = true;
/// After how many days without use, for a user who never chose.
pub const AUTO_DELETE_DAYS: u16 = 30;
/// The fewest and the most days the box accepts.
pub const DAYS_MIN: u16 = 1;
pub const DAYS_MAX: u16 = 365;

/// A day, as the sweep and the relative dates count it: 24 hours.
const DAY: u64 = 86_400;

/// Reads the stored auto-delete choice, answering anything but a boolean with on and a warning, so it costs the file
/// nothing else.
pub(super) fn lenient_auto_delete<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or_else(|| {
        tracing::warn!(%value, "the auto-delete choice in the GUI settings is not a boolean; using on");
        AUTO_DELETE
    }))
}

/// Reads the stored number of days: a finite number that rounds into `1..=365`. Anything else - a string, `null`, or a
/// number outside the range - reads as 30 with a warning, and costs the file nothing else.
///
/// Out of range is dropped rather than clamped, as the export qualities are: a 4000 written by something other than
/// this application is no evidence the user wanted 365.
pub(super) fn lenient_auto_delete_days<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u16, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let days = value
        .as_f64()
        .filter(|days| days.is_finite())
        .map(f64::round)
        .filter(|days| (f64::from(DAYS_MIN)..=f64::from(DAYS_MAX)).contains(days));
    Ok(match days {
        Some(days) => days as u16,
        None => {
            tracing::warn!(%value, "unusable auto-delete days in the GUI settings; using 30");
            AUTO_DELETE_DAYS
        }
    })
}

/// How long a model may go unused before the sweep deletes it, or `None` while auto-delete is off.
pub fn sweep_age(settings: &Settings) -> Option<Duration> {
    settings.auto_delete.then(|| Duration::from_secs(u64::from(settings.auto_delete_days) * DAY))
}

/// The sweep, once per launch: called when setup succeeds, after the [`Ready`] global is set. If the saved settings
/// have auto-delete on, asks `opai` to delete every model unused for longer than the saved number of days.
///
/// In the background: the tokio task is detached and nothing in the UI waits on it or shows its result, which is logged
/// as a summary of what was deleted, a warning per model skipped, and a warning if the models could not be listed.
/// `opai` skips a model a run is using, and makes a run that asks for one mid-delete wait and reinstall it, so nothing
/// here orders the sweep against anything else.
///
/// Once: [`Setup::start`](crate::setup::Setup::start) refuses to begin after a success, so a success, and this, happen
/// at most once per process.
pub fn sweep_after_setup(cx: &mut App) {
    let Some(age) = sweep_age(&super::get(cx)) else {
        tracing::debug!("auto-delete is off; no model sweep this launch");
        return;
    };
    #[cfg(test)]
    test_sweeps::record();

    let Some(opai) = cx.try_global::<Ready>().map(|ready| ready.opai.clone()) else {
        tracing::warn!("no ready application to sweep the models with");
        return;
    };
    let handle = match runtime::handle(cx) {
        Ok(handle) => handle,
        Err(reason) => {
            tracing::warn!(%reason, "no async runtime to sweep the models on");
            return;
        }
    };

    drop(handle.spawn(async move {
        match opai.sweep_models(age).await {
            Ok(swept) => {
                let bytes: u64 = swept.deleted.iter().map(|(_, bytes)| bytes).sum();
                let models: Vec<_> = swept
                    .deleted
                    .iter()
                    .map(|(model, _)| format!("{:?} {}", model.family, model.codename))
                    .collect();
                tracing::info!(
                    days = age.as_secs() / DAY,
                    deleted = models.len(),
                    bytes,
                    ?models,
                    "swept the models unused for too long"
                );
                for (model, reason) in &swept.skipped {
                    let (family, codename) = (model.family, model.codename);
                    tracing::warn!(?family, codename, ?reason, "the sweep left a model");
                }
            }
            Err(error) => tracing::warn!(%error, "the model sweep could not list the installed models"),
        }
    }));
}

/// How many sweeps [`sweep_after_setup`] has asked for on this thread: the counter seam the setup tests read, since a
/// test cannot build the `Opai` a real sweep needs.
#[cfg(test)]
pub mod test_sweeps {
    use std::cell::Cell;

    thread_local! {
        static SWEEPS: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn record() {
        SWEEPS.set(SWEEPS.get() + 1);
    }

    /// The sweeps asked for on this thread since the last reset.
    pub fn count() -> usize {
        SWEEPS.get()
    }

    pub fn reset() {
        SWEEPS.set(0);
    }
}

/// A byte count as the design labels it (`fmtMB`): binary megabytes, `"684 MB"` under 1000 of them, and `"1.8 GB"`
/// from there, the megabytes over 1024. The design labels binary units "MB" and "GB", and so does this; the `.` is
/// drawn in every language.
pub fn format_bytes(bytes: u64) -> String {
    let mib = (bytes as f64 / (1024.0 * 1024.0)).round();
    if mib >= 1000.0 { format!("{:.1} GB", mib / 1024.0) } else { format!("{mib} MB") }
}

/// Whole 24-hour periods from `last_used` to `now`, floored; a time after `now` is 0. `None` stays `None`: a model with
/// no recorded use.
pub fn days_since(last_used: Option<SystemTime>, now: SystemTime) -> Option<u64> {
    let last_used = last_used?;
    Some(now.duration_since(last_used).map_or(0, |elapsed| elapsed.as_secs() / DAY))
}

/// The last use as the table shows it: "Today", "Yesterday", "N days ago", or a dash where none is recorded.
pub fn last_used_label(days: Option<u64>) -> String {
    last_used_label_in(days, &rust_i18n::locale())
}

/// [`last_used_label`] in `locale`.
fn last_used_label_in(days: Option<u64>, locale: &str) -> String {
    match days {
        None => "—".to_string(),
        Some(0) => t!("settings.storage.today", locale = locale).to_string(),
        Some(1) => t!("settings.storage.yesterday", locale = locale).to_string(),
        Some(days) => t_plural_with_in(locale, "settings.storage.daysAgo", days as usize, &[]),
    }
}

/// The confirmation's "Used …", in a form that reads mid-sentence in each language, or `None` where no use is
/// recorded and the strip leaves the segment out.
fn used_label(days: Option<u64>) -> Option<String> {
    Some(match days? {
        0 => t!("dialogs.deleteModel.usedToday").to_string(),
        1 => t!("dialogs.deleteModel.usedYesterday").to_string(),
        days => t_plural("dialogs.deleteModel.usedDaysAgo", days as usize),
    })
}

/// Whether the next sweep, as `draft` has it, would take a model last used at `last_used`: auto-delete on, and unused
/// for longer than [`sweep_age`] at `now`. The same comparison `opai`'s sweep makes, on the exact time rather than the
/// whole days the table shows, so a model 30 days and some hours old is amber at 30 days, as the sweep takes it. Reads
/// the draft, so the amber follows the switch and the box before Save. A model with no recorded use is never stale.
pub fn is_stale(last_used: Option<SystemTime>, now: SystemTime, draft: &Settings) -> bool {
    sweep_age(draft)
        .zip(last_used)
        .is_some_and(|(age, last_used)| now.duration_since(last_used).is_ok_and(|elapsed| elapsed > age))
}

/// Whether `model` is the one its enhancement starts with, as the draft's Enhancements page has it. Face detection is
/// not a choice, so it is never the default.
pub fn is_default(model: ModelRef, draft: &Settings) -> bool {
    model.family.applied_at().is_some()
        && resolved(&draft.models, model.family).is_some_and(|choice| choice.codename == model.codename)
}

/// What `family` is called in the table: its enhancement's name, or "Face detection" for the model that finds faces.
pub fn family_label(family: Family) -> String {
    family_label_in(family, &rust_i18n::locale())
}

/// [`family_label`] in `locale`.
fn family_label_in(family: Family, locale: &str) -> String {
    match ENHANCEMENTS.iter().find(|enhancement| enhancement.family == family) {
        Some(enhancement) => t!(enhancement.name, locale = locale).to_string(),
        None => t!("settings.storage.faceDetection", locale = locale).to_string(),
    }
}

/// What a typed number of days commits as: rounded and brought into `1..=365`, or `None` for empty or non-numeric
/// text, which the box answers by going back to the number it held.
pub fn parse_days(text: &str) -> Option<u16> {
    parse_clamped(text, f64::from(DAYS_MIN), f64::from(DAYS_MAX)).map(|days| days as u16)
}

/// One installed model, as the page draws it: [`InstalledModel`]'s fields, which a test can build.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelEntry {
    pub model: ModelRef,
    /// The catalogue's display name, `Kyoto`.
    pub label: &'static str,
    pub bytes: u64,
    pub last_used: Option<SystemTime>,
}

impl From<&InstalledModel> for ModelEntry {
    fn from(installed: &InstalledModel) -> Self {
        Self {
            model: installed.model(),
            label: installed.label,
            bytes: installed.bytes,
            last_used: installed.last_used,
        }
    }
}

/// What the page has measured.
#[derive(Debug, Clone, PartialEq)]
pub enum Measure {
    /// The page has not been shown in this dialog.
    NotYet,
    /// The first measure is in flight: sizes read as a dash and the list is empty.
    Loading,
    /// The cache's bytes on disk (`None` where it is not on disk) and the installed models, in catalogue order.
    Ready { cache: Option<u64>, models: Vec<ModelEntry> },
    /// No application to ask, no runtime, or the models could not be listed: drawn as [`Measure::Loading`] is, with
    /// Free cache disabled.
    Unavailable,
}

/// The Storage page's state that is not a preference, owned by the dialog and dropped with it, so a new dialog measures
/// afresh.
pub struct StoragePage {
    measured: Measure,
    /// Bumped per measure; a result from an older one is ignored.
    generation: u64,
    /// Free cache is in flight.
    freeing: bool,
    /// The cache was emptied in this dialog: "Cache is empty" until it is next opened.
    freed: bool,
    /// The confirmation is up for this model.
    asking: Option<ModelEntry>,
    /// A delete is in flight; every trash button is disabled meanwhile.
    deleting: Option<ModelRef>,
    /// The days box, committed as an Export box is.
    days: Entity<InputState>,
    /// Whether the box holds text typed since its last commit that differs from the number it shows: what makes Enter
    /// or leaving it commit, as [`super::export::ExportControls`] has it.
    editing: Rc<Cell<bool>>,
    /// The confirmation's focus, inside its own trap.
    confirm_focus: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl StoragePage {
    /// The page for `draft`, wired to the dialog `cx` belongs to. Measures nothing yet.
    pub fn new(draft: &Settings, window: &mut Window, cx: &mut Context<SettingsDialog>) -> Self {
        let days = cx.new(|cx| InputState::new(window, cx).default_value(draft.auto_delete_days.to_string()));
        let editing = Rc::new(Cell::new(false));

        let subscription = cx.subscribe_in(&days, window, {
            let editing = editing.clone();
            move |dialog, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let shown = dialog.draft().auto_delete_days.to_string();
                    editing.set(input.read(cx).value() != shown);
                }
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    if editing.replace(false) {
                        commit(dialog, input, window, cx);
                    }
                }
                InputEvent::Focus => {}
            }
        });

        Self {
            measured: Measure::NotYet,
            generation: 0,
            freeing: false,
            freed: false,
            asking: None,
            deleting: None,
            days,
            editing,
            confirm_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _subscriptions: vec![subscription],
        }
    }

    #[cfg(test)]
    pub fn measured(&self) -> &Measure {
        &self.measured
    }

    /// The model the confirmation is up for.
    #[cfg(test)]
    pub fn asking(&self) -> Option<&ModelEntry> {
        self.asking.as_ref()
    }

    /// The days box.
    #[cfg(test)]
    pub fn days_input(&self) -> Entity<InputState> {
        self.days.clone()
    }

    /// The confirmation's focus.
    #[cfg(test)]
    pub fn confirm_focus(&self) -> FocusHandle {
        self.confirm_focus.clone()
    }

    /// The list's scroll position.
    #[cfg(test)]
    pub fn list_scroll(&self) -> ScrollHandle {
        self.scroll.clone()
    }

    /// Marks `model` as being deleted, as a confirmed delete does while it runs: the seam for the trash buttons'
    /// disabled state, since a test has no `Opai` to delete with.
    #[cfg(test)]
    pub fn set_deleting(&mut self, model: Option<ModelRef>) {
        self.deleting = model;
    }

    /// Sets what was measured, as a measure finishing would: the seam the dialog's tests feed the page through, with no
    /// `Opai`.
    #[cfg(test)]
    pub fn set_measured(&mut self, cache: Option<u64>, models: Vec<ModelEntry>) {
        self.generation += 1;
        self.measured = Measure::Ready { cache, models };
    }

    /// Commits into `draft` the box's text if typed since its last commit, as leaving the box would. For Save, Reset
    /// and a page change, as the Export boxes' flush.
    pub fn flush(&self, draft: &mut Settings, cx: &App) {
        if self.editing.replace(false)
            && let Some(days) = parse_days(&self.days.read(cx).value())
        {
            draft.auto_delete_days = days;
        }
    }

    /// Puts the draft's number into the box unless text is being typed in it.
    pub fn sync(&self, draft: &Settings, window: &mut Window, cx: &mut App) {
        let shown = draft.auto_delete_days.to_string();
        if !self.editing.get() && self.days.read(cx).value() != shown {
            self.days.update(cx, |input, cx| input.set_value(shown, window, cx));
        }
    }
}

/// Commits the box: a number is rounded, brought into the range and written into the draft; anything else leaves the
/// draft. Either way the box then shows the draft's number, so "500" reads back as "365" and "abc" as what it held.
fn commit(
    dialog: &mut SettingsDialog,
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) {
    if let Some(days) = parse_days(&input.read(cx).value()) {
        dialog.edit(|draft| draft.auto_delete_days = days, cx);
    }
    let shown = dialog.draft().auto_delete_days.to_string();
    if input.read(cx).value() != shown {
        input.update(cx, |input, cx| input.set_value(shown, window, cx));
    }
    cx.notify();
}

/// The application to ask and the runtime to ask it on, or why there is neither.
fn backend(cx: &App) -> Result<(Opai, tokio::runtime::Handle), String> {
    let opai = cx.try_global::<Ready>().map(|ready| ready.opai.clone()).ok_or("setup has not finished")?;
    let handle = runtime::handle(cx).map_err(|reason| reason.to_string())?;
    Ok((opai, handle))
}

/// What a tokio task finished with: its own result, or a panic or cancellation, which is reported as a failure.
pub(super) type Joined<T> = Result<Result<T, StorageError>, tokio::task::JoinError>;

/// Measures the first time the Storage page is shown in this dialog. Showing it again measures nothing.
pub fn show(dialog: &mut SettingsDialog, window: &mut Window, cx: &mut Context<SettingsDialog>) {
    if dialog.storage().measured == Measure::NotYet {
        load(dialog, window, cx);
    }
}

/// Measures the cache and lists the models on the runtime, then draws what came back, if no newer measure has begun.
///
/// A re-measure after an action keeps the figures already drawn until the new ones arrive, so the list does not empty
/// and refill under the pointer; only the first measure shows [`Measure::Loading`].
fn load(dialog: &mut SettingsDialog, window: &mut Window, cx: &mut Context<SettingsDialog>) {
    let page = dialog.storage_mut();
    page.generation += 1;
    let generation = page.generation;

    let (opai, handle) = match backend(cx) {
        Ok(backend) => backend,
        Err(reason) => {
            tracing::debug!(%reason, "nothing to measure the disk with");
            page.measured = Measure::Unavailable;
            cx.notify();
            return;
        }
    };
    if !matches!(page.measured, Measure::Ready { .. }) {
        page.measured = Measure::Loading;
    }

    let join = handle.spawn(async move {
        let cache = opai.cache_usage().await.bytes;
        let models = opai.installed_models().await?;
        Ok((cache, models.iter().map(ModelEntry::from).collect::<Vec<_>>()))
    });
    cx.spawn_in(window, async move |dialog, cx| {
        let joined: Joined<(Option<u64>, Vec<ModelEntry>)> = join.await;
        let _ = dialog.update_in(cx, |dialog, window, cx| {
            let page = dialog.storage_mut();
            if page.generation != generation {
                return;
            }
            page.measured = match joined {
                Ok(Ok((cache, models))) => Measure::Ready { cache, models },
                failed => {
                    let error = match failed {
                        Ok(Err(error)) => error.to_string(),
                        Err(error) => error.to_string(),
                        Ok(Ok(_)) => unreachable!(),
                    };
                    tracing::warn!(%error, "could not list the installed models");
                    notify_failure(
                        "storage-list-failed-notice",
                        t!("settings.storage.listFailed").to_string(),
                        window,
                        cx,
                    );
                    Measure::Unavailable
                }
            };
            cx.notify();
        });
    })
    .detach();
    cx.notify();
}

/// Free cache: empties the run cache at once, with no confirmation, then measures it again and says it is empty. A
/// failure is reported and the size shown is kept.
fn free_cache(dialog: &mut SettingsDialog, window: &mut Window, cx: &mut Context<SettingsDialog>) {
    let page = dialog.storage();
    if page.freeing || page.freed || !matches!(page.measured, Measure::Ready { .. }) {
        return;
    }
    let (opai, handle) = match backend(cx) {
        Ok(backend) => backend,
        Err(reason) => {
            tracing::warn!(%reason, "nothing to free the cache with");
            return;
        }
    };
    dialog.storage_mut().freeing = true;

    let join = handle.spawn(async move {
        opai.clear_cache().await?;
        Ok(opai.cache_usage().await.bytes)
    });
    cx.spawn_in(window, async move |dialog, cx| {
        let joined: Joined<Option<u64>> = join.await;
        let _ = dialog.update_in(cx, |dialog, window, cx| freed(dialog, joined, window, cx));
    })
    .detach();
    cx.notify();
}

/// What Free cache does with its outcome: on success, the size measured after the clear and "Cache is empty"; on
/// failure, a notice and the size as it was.
pub(super) fn freed(
    dialog: &mut SettingsDialog,
    joined: Joined<Option<u64>>,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) {
    let page = dialog.storage_mut();
    page.freeing = false;
    match joined {
        Ok(Ok(bytes)) => {
            page.freed = true;
            if let Measure::Ready { cache, .. } = &mut page.measured {
                *cache = bytes;
            }
        }
        failed => {
            let error = match failed {
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
                Ok(Ok(_)) => unreachable!(),
            };
            tracing::warn!(%error, "could not empty the image cache");
            notify_failure("storage-free-failed-notice", t!("settings.storage.freeFailed").to_string(), window, cx);
        }
    }
    cx.notify();
}

/// A trash button: puts the confirmation up for `entry`, with focus in it.
pub fn ask(dialog: &mut SettingsDialog, entry: ModelEntry, window: &mut Window, cx: &mut Context<SettingsDialog>) {
    let page = dialog.storage_mut();
    if page.deleting.is_some() {
        return;
    }
    page.asking = Some(entry);
    page.confirm_focus.focus(window, cx);
    cx.notify();
}

/// Cancel and Escape in the confirmation: it goes, nothing is deleted, and focus goes back to the settings dialog,
/// which stays open with its draft.
pub fn cancel_ask(dialog: &mut SettingsDialog, window: &mut Window, cx: &mut Context<SettingsDialog>) {
    dialog.storage_mut().asking = None;
    dialog.focus_handle().focus(window, cx);
    cx.notify();
}

/// Delete model: the confirmation goes and the delete runs at once, one at a time. Then the list is measured again,
/// unless the model was in use and nothing changed.
fn confirm_delete(dialog: &mut SettingsDialog, window: &mut Window, cx: &mut Context<SettingsDialog>) {
    let Some(entry) = dialog.storage_mut().asking.take() else {
        return;
    };
    dialog.focus_handle().focus(window, cx);
    let (opai, handle) = match backend(cx) {
        Ok(backend) => backend,
        Err(reason) => {
            tracing::warn!(%reason, "nothing to delete the model with");
            cx.notify();
            return;
        }
    };
    dialog.storage_mut().deleting = Some(entry.model);

    let model = entry.model;
    let join = handle.spawn(async move { opai.delete_model(model).await });
    cx.spawn_in(window, async move |dialog, cx| {
        let joined: Joined<opai::Deleted> = join.await;
        let _ = dialog.update_in(cx, |dialog, window, cx| deleted(dialog, &entry, joined, window, cx));
    })
    .detach();
    cx.notify();
}

/// What Delete model does with its outcome, once the delete of `entry` has finished: the trash buttons come back, and
/// the list is measured again unless the model was in use and nothing changed. In use and other failures are reported;
/// a model already gone is not.
pub(super) fn deleted(
    dialog: &mut SettingsDialog,
    entry: &ModelEntry,
    joined: Joined<opai::Deleted>,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) {
    let model = entry.model;
    dialog.storage_mut().deleting = None;
    let measure = match joined {
        Ok(Ok(deleted)) => {
            tracing::info!(codename = model.codename, bytes = deleted.bytes, "deleted a model");
            true
        }
        Ok(Err(StorageError::InUse)) => {
            let message = t!("settings.storage.inUse", model = entry.label).to_string();
            notify_failure("storage-in-use-notice", message, window, cx);
            false
        }
        // Already gone: the list is simply out of date.
        Ok(Err(StorageError::NotInstalled)) => true,
        failed => {
            let error = match failed {
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
                Ok(Ok(_)) => unreachable!(),
            };
            tracing::warn!(%error, codename = model.codename, "could not delete a model");
            let message = t!("settings.storage.deleteFailed", model = entry.label).to_string();
            notify_failure("storage-delete-failed-notice", message, window, cx);
            // Part of it may be gone: show what is left.
            true
        }
    };
    if measure {
        load(dialog, window, cx);
    }
    cx.notify();
}

/// The table's columns after the name: `128px 72px 88px 28px`, with `gap-3`.
const FAMILY_COLUMN: Pixels = px(128.0);
const SIZE_COLUMN: Pixels = px(72.0);
const USED_COLUMN: Pixels = px(88.0);
const TRASH: Pixels = px(28.0);
/// The column header's `h-8` and a row's `h-10`.
const HEADER_HEIGHT: Pixels = px(32.0);
const ROW_HEIGHT: Pixels = px(40.0);
/// The Free cache button's `120×34`.
const FREE_SIZE: Size<Pixels> = size(px(120.0), px(34.0));
/// The days box's `56×30`.
const DAYS_SIZE: Size<Pixels> = size(px(56.0), px(30.0));
/// The design's red, `rgba(239,68,68,…)` (Tailwind's `red-500`): the asked-about row's 8% tint and the trash button's
/// 14% under the pointer. No token: `danger` is the lighter `#f87171`, which the icon takes.
const RED: u32 = 0xef4444;

/// A label with its figure beside it in 13px mono, `items-baseline gap-2`: "Image cache  1.8 GB".
fn titled(title: String, figure: String, cx: &App) -> Div {
    let theme = cx.theme();
    div().flex().items_baseline().gap_2().text_sm().line_height(px(20.0)).child(title).child(
        div()
            .debug_selector(|| "storage-figure".into())
            .text_size(px(13.0))
            .text_color(theme.muted_foreground)
            .font_family(theme.mono_font_family.clone())
            .child(figure),
    )
}

/// The 12px line under a title.
fn description(text: String, cx: &App) -> Div {
    div().text_xs().line_height(relative(1.5)).text_color(cx.app_theme().foreground_dim).child(text)
}

/// The Default pill: `h-[18px] px-1.5 rounded-full text-[11px]` on `muted`.
fn default_pill(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.0))
        .px(px(6.0))
        .rounded_full()
        .text_size(px(11.0))
        .text_color(theme.muted_foreground)
        .bg(theme.muted)
        .child(t!("settings.storage.default").to_string())
}

/// The page: the image cache card over the models card, which fills the pane and scrolls only its list.
pub fn body(page: &StoragePage, draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap_5()
        .child(cache_card(page, dialog, cx))
        .child(models_card(page, draft, dialog, cx))
}

/// The image cache: its size, what it holds, and Free cache.
fn cache_card(page: &StoragePage, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> Div {
    let theme = cx.theme();
    let size = match &page.measured {
        Measure::Ready { cache: Some(bytes), .. } => format_bytes(*bytes),
        _ => "—".to_string(),
    };
    let ready = matches!(page.measured, Measure::Ready { .. });
    let label = if page.freed { t!("settings.storage.cache.empty") } else { t!("settings.storage.cache.free") };
    let page_freed = page.freed;

    let button = Button::new("storage-free-cache")
        .variant(ButtonVariant::Outline)
        .w(FREE_SIZE.width)
        .h(FREE_SIZE.height)
        // The design centres the label in the 120px box with no padding of its own; the variant's `px-4` would leave
        // 88px, which "Cache is empty" does not fit.
        .px_1()
        .text_size(px(13.0))
        .bg(theme.transparent)
        .shadow_none()
        .hover_bg(theme.accent)
        .disabled(page.freed || page.freeing || !ready)
        // "Cache is empty" is a statement rather than a dimmed action: dimmed text, at full opacity.
        .when(page.freed, |button| button.disabled_opacity(1.0).text_color(theme.muted_foreground))
        .label(label.to_string())
        .on_click({
            let dialog = dialog.clone();
            move |_, window, cx| {
                let _ = dialog.update(cx, |dialog, cx| free_cache(dialog, window, cx));
            }
        });

    div()
        .debug_selector(|| "storage-cache".into())
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap_6()
        .px_4()
        .py(px(14.0))
        .rounded(RADIUS_LG)
        .border_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(titled(t!("settings.storage.cache.title").to_string(), size, cx))
                .child(description(t!("settings.storage.cache.description").to_string(), cx)),
        )
        .child(
            div()
                .debug_selector(move || if page_freed { "storage-cache-empty" } else { "storage-free-cache" }.into())
                .child(button),
        )
}

/// The models: the header with the total, the auto-delete row, the column header and the scrolling list.
fn models_card(page: &StoragePage, draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> Div {
    let border = cx.theme().border;
    let models: &[ModelEntry] = match &page.measured {
        Measure::Ready { models, .. } => models,
        _ => &[],
    };
    let total = match &page.measured {
        Measure::Ready { models, .. } => {
            let bytes = format_bytes(models.iter().map(|entry| entry.bytes).sum());
            t_plural_with("settings.storage.modelsTotal", models.len(), &[("size", &bytes)])
        }
        _ => "—".to_string(),
    };
    let now = SystemTime::now();

    let header = div()
        .debug_selector(|| "storage-models-header".into())
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .px_4()
        .py(px(14.0))
        .border_b_1()
        .border_color(border)
        .child(titled(t!("settings.storage.models.title").to_string(), total, cx))
        .child(description(t!("settings.storage.models.description").to_string(), cx));

    let list = div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .id("storage-list")
                .debug_selector(|| "storage-list".into())
                .track_scroll(&page.scroll)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .children(
                    models
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| model_row(index, entry, page, draft, now, dialog, cx)),
                ),
        )
        .child(div().absolute().inset_0().child(Scrollbar::vertical(&page.scroll)));

    div()
        .debug_selector(|| "storage-models".into())
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .rounded(RADIUS_LG)
        .border_1()
        .border_color(border)
        .child(header)
        .child(auto_delete_row(page, draft, dialog, cx))
        .child(column_header(cx))
        .child(list)
}

/// "Delete models not used for [30] days" and its switch. The sentence and the box are dimmed, and the box disabled,
/// while the switch is off.
fn auto_delete_row(page: &StoragePage, draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> Div {
    let theme = cx.theme();
    let on = draft.auto_delete;
    let (before, after) = (t!("settings.storage.autoDelete.before"), t!("settings.storage.autoDelete.after"));
    let sentence = format!("{before} {} {after}", draft.auto_delete_days).trim().to_string();

    let input = Input::new("storage-days-box", &page.days)
        .label(t!("settings.storage.autoDelete.label").to_string())
        .height(DAYS_SIZE.height)
        .disabled(!on);
    let toggle = switch("storage-auto-delete", cx).checked(on).label(sentence).on_change({
        let dialog = dialog.clone();
        move |on, _, cx| {
            let on = *on;
            let _ = dialog.update(cx, |dialog, cx| dialog.edit(|draft| draft.auto_delete = on, cx));
        }
    });

    div()
        .debug_selector(|| "storage-auto-delete-row".into())
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap_6()
        .px_4()
        .py(px(10.0))
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .debug_selector(|| "storage-auto-delete-sentence".into())
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .text_size(px(13.0))
                .text_color(if on { theme.foreground } else { theme.muted_foreground })
                // Each part wraps rather than pushing the switch out of the row, as a longer language's sentence would.
                .when(!before.is_empty(), |this| this.child(div().min_w_0().child(before.to_string())))
                .child(
                    div()
                        .debug_selector(|| "storage-days".into())
                        .flex()
                        .flex_none()
                        .w(DAYS_SIZE.width)
                        .child(input),
                )
                .when(!after.is_empty(), |this| this.child(div().min_w_0().child(after.to_string()))),
        )
        .child(div().debug_selector(|| "storage-auto-delete".into()).flex().flex_none().child(toggle))
}

/// The four columns and the trash column, as a flex row the header and every row share: `grid
/// grid-cols-[minmax(0,1fr)_128px_72px_88px_28px] gap-3 pl-4 pr-2.5`.
fn columns(
    height: Pixels,
    name: impl IntoElement,
    family: impl IntoElement,
    size: impl IntoElement,
    used: impl IntoElement,
    trash: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .h(height)
        .pl_4()
        .pr(px(10.0))
        .child(div().flex().flex_1().min_w_0().items_center().gap_2().child(name))
        .child(div().flex_none().w(FAMILY_COLUMN).truncate().child(family))
        .child(div().flex().flex_none().justify_end().w(SIZE_COLUMN).child(size))
        .child(div().flex_none().w(USED_COLUMN).truncate().child(used))
        .child(div().flex().flex_none().w(TRASH).child(trash))
}

/// Model, Enhancement, Size, Last used: 12px medium, dimmed.
fn column_header(cx: &App) -> Div {
    let theme = cx.theme();
    columns(
        HEADER_HEIGHT,
        t!("settings.storage.columns.model").to_string(),
        t!("settings.storage.columns.enhancement").to_string(),
        t!("settings.storage.columns.size").to_string(),
        t!("settings.storage.columns.lastUsed").to_string(),
        div(),
    )
    .text_xs()
    .font_weight(FontWeight::MEDIUM)
    .text_color(theme.muted_foreground)
    .border_b_1()
    .border_color(theme.border)
}

/// One installed model: its name (and Default), its enhancement, its size, its last use (amber when the next sweep
/// would take it) and its trash button. Tinted red while the confirmation is up for it.
fn model_row(
    index: usize,
    entry: &ModelEntry,
    page: &StoragePage,
    draft: &Settings,
    now: SystemTime,
    dialog: &WeakEntity<SettingsDialog>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let red: Hsla = rgb(RED).into();
    let asked = page.asking.as_ref().is_some_and(|asked| asked.model == entry.model);
    let days = days_since(entry.last_used, now);
    let stale = is_stale(entry.last_used, now, draft);

    let name = div()
        .flex()
        .min_w_0()
        .items_center()
        .gap_2()
        .child(div().min_w_0().truncate().child(entry.label))
        .when(is_default(entry.model, draft), |this| {
            this.child(default_pill(cx).debug_selector(move || format!("storage-default-{index}")))
        });
    let size = div()
        .text_xs()
        .text_color(muted)
        .font_family(theme.mono_font_family.clone())
        .child(format_bytes(entry.bytes));
    let used = div()
        .debug_selector(move || format!("storage-used-{index}{}", if stale { "-stale" } else { "" }))
        .text_color(if stale { cx.app_theme().warning_text } else { muted })
        .child(last_used_label(days));

    let (hover_bg, hover_fg) = (red.opacity(0.14), theme.danger);
    let trash = BaseButton::new(("storage-trash", index))
        .debug_selector(move || format!("storage-trash-{index}"))
        .accessibility_label(t!("settings.storage.deleteLabel").to_string())
        .disabled(page.deleting.is_some())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(TRASH)
        .rounded(RADIUS_MD)
        .text_color(if asked { hover_fg } else { muted })
        .when(asked, |this| this.bg(hover_bg))
        .when(page.deleting.is_none(), |this| this.hover(move |style| style.bg(hover_bg).text_color(hover_fg)))
        .when(page.deleting.is_some(), |this| this.opacity(DISABLED_OPACITY))
        .on_click({
            let dialog = dialog.clone();
            let entry = entry.clone();
            move |_, window, cx| {
                let entry = entry.clone();
                let _ = dialog.update(cx, |dialog, cx| ask(dialog, entry, window, cx));
            }
        })
        .child(Icon::default().path(icon::TRASH_2).size(px(15.0)));

    columns(ROW_HEIGHT, name, family_label(entry.model.family), size, used, trash)
        .debug_selector(move || format!("storage-row-{index}"))
        .text_size(px(13.0))
        .border_b_1()
        .border_color(theme.border)
        .when(asked, |this| this.bg(red.opacity(0.08)))
        .into_any_element()
}

/// The confirmation's width.
const CONFIRM_WIDTH: Pixels = px(440.0);

/// 17f: the delete confirmation over the settings dialog, while it is up. For [`super::dialog::overlay`] to draw after
/// the settings overlay, as a sibling of it.
pub fn confirmation(dialog: &Entity<SettingsDialog>, cx: &mut App) -> Option<AnyElement> {
    let page = dialog.read(cx).storage();
    let entry = page.asking.clone()?;
    let focus = page.confirm_focus.clone();
    let draft = dialog.read(cx).draft();

    let cancel: modal::OnDismiss = Rc::new({
        let dialog = dialog.downgrade();
        move |window, cx| {
            let _ = dialog.update(cx, |dialog, cx| cancel_ask(dialog, window, cx));
        }
    });
    let theme = cx.theme();
    let (muted, danger, border) = (theme.muted_foreground, theme.danger, theme.border);
    let default = is_default(entry.model, &draft);
    let family = family_label(entry.model.family);
    let size = format_bytes(entry.bytes);
    let title = t!("dialogs.deleteModel.title", model = entry.label).to_string();

    let top = div()
        .flex()
        .gap_4()
        .p_6()
        .pb_5()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(40.0))
                .rounded(px(10.0))
                .bg(danger.opacity(0.12))
                .border_1()
                .border_color(danger.opacity(0.28))
                .child(Icon::default().path(icon::TRASH_2).size(px(20.0)).text_color(danger)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .min_w_0()
                .child(
                    div()
                        .debug_selector(|| "delete-model-title".into())
                        .text_base()
                        .line_height(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.clone()),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(relative(1.6))
                        .text_color(muted)
                        .child(t!("dialogs.deleteModel.body", size = size.clone()).to_string()),
                ),
        );

    let strip = div()
        .flex()
        .items_center()
        .gap_3()
        .mx_6()
        .px_3()
        .py(px(10.0))
        .rounded(RADIUS_LG)
        .bg(theme.background)
        .border_1()
        .border_color(border)
        .text_size(px(13.0))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(div().min_w_0().truncate().child(entry.label))
                .when(default, |this| this.child(default_pill(cx))),
        )
        .child(div().flex_none().text_color(muted).child(family.clone()))
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .font_family(theme.mono_font_family.clone())
                .child(size),
        )
        .when_some(used_label(days_since(entry.last_used, SystemTime::now())), |this, used| {
            this.child(div().flex_none().text_xs().text_color(muted).child(used))
        });

    let warning = default.then(|| {
        div()
            .debug_selector(|| "delete-model-warning".into())
            .mt_3()
            .mx_6()
            .text_xs()
            .line_height(relative(1.6))
            .text_color(cx.app_theme().warning_text)
            .child(t!("dialogs.deleteModel.defaultWarning", enhancement = family).to_string())
    });

    let footer = div()
        .flex()
        .items_center()
        .justify_end()
        .gap_3()
        .mt_5()
        .px_4()
        .py_3()
        .border_t_1()
        .border_color(border)
        .child(
            div().debug_selector(|| "delete-model-cancel".into()).child(
                Button::new("delete-model-cancel")
                    .variant(ButtonVariant::Secondary)
                    .label(t!("common.cancel").to_string())
                    .on_click({
                        let cancel = cancel.clone();
                        move |_, window, cx| cancel(window, cx)
                    }),
            ),
        )
        .child(
            div().debug_selector(|| "delete-model-confirm".into()).child(
                Button::new("delete-model-confirm")
                    .variant(ButtonVariant::Destructive)
                    .label(t!("dialogs.deleteModel.confirm").to_string())
                    .on_click({
                        let dialog = dialog.downgrade();
                        move |_, window, cx| {
                            let _ = dialog.update(cx, |dialog, cx| confirm_delete(dialog, window, cx));
                        }
                    }),
            ),
        );

    let card = modal::surface("delete-model", CONFIRM_WIDTH, cx)
        .child(top)
        .child(strip)
        .children(warning)
        .child(footer);
    Some(modal::stacked(
        "delete-model",
        1,
        &focus,
        Some(title.into()),
        card,
        modal::Dismiss::Escape(cancel),
        cx,
    ))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use opai::{Family, ModelRef};
    use rust_i18n::t;

    use super::{
        days_since, family_label_in, format_bytes, is_default, is_stale, last_used_label_in, lenient_auto_delete,
        lenient_auto_delete_days, parse_days, sweep_age, t_plural_with_in,
    };
    use crate::settings::Settings;
    use crate::settings::enhancements::{default_model, model_options};

    const MIB: u64 = 1024 * 1024;

    #[test]
    fn sizes_are_binary_megabytes_then_gigabytes_from_a_thousand() {
        assert_eq!(format_bytes(0), "0 MB");
        assert_eq!(format_bytes(512 * MIB), "512 MB");
        assert_eq!(format_bytes(999 * MIB), "999 MB");
        assert_eq!(format_bytes(1000 * MIB), "1.0 GB");
        assert_eq!(format_bytes(1843 * MIB), "1.8 GB");
    }

    #[test]
    fn days_are_whole_24_hour_periods_and_never_negative() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86_400);
        let ago = |hours: u64| Some(now - Duration::from_secs(hours * 3600));

        assert_eq!(days_since(Some(now), now), Some(0));
        assert_eq!(days_since(ago(23), now), Some(0));
        assert_eq!(days_since(ago(25), now), Some(1));
        assert_eq!(days_since(Some(now + Duration::from_secs(3600)), now), Some(0));
        assert_eq!(days_since(None, now), None);
    }

    #[test]
    fn the_last_use_reads_today_yesterday_or_days_ago_in_english() {
        assert_eq!(last_used_label_in(Some(0), "en"), "Today");
        assert_eq!(last_used_label_in(Some(1), "en"), "Yesterday");
        assert_eq!(last_used_label_in(Some(2), "en"), "2 days ago");
        assert_eq!(last_used_label_in(None, "en"), "—");
    }

    #[test]
    fn a_model_is_stale_once_the_sweep_would_take_it_and_only_with_the_switch_on() {
        let on = Settings::default();
        let off = Settings { auto_delete: false, ..Settings::default() };
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * 86_400);
        let ago = |secs: u64| Some(now - Duration::from_secs(secs));

        // The sweep takes anything unused for longer than 30 × 24 h, so an hour past it is stale although the table
        // still reads "30 days ago".
        assert!(is_stale(ago(30 * 86_400 + 3600), now, &on));
        assert_eq!(days_since(ago(30 * 86_400 + 3600), now), Some(30));
        assert!(!is_stale(ago(30 * 86_400), now, &on), "exactly the age is kept, as the sweep keeps it");
        assert!(!is_stale(ago(29 * 86_400), now, &on));
        assert!(is_stale(ago(31 * 86_400), now, &on));
        assert!(!is_stale(None, now, &on), "a model with no recorded use is never stale");
        assert!(!is_stale(Some(now + Duration::from_secs(3600)), now, &on));
        assert!(!is_stale(ago(365 * 86_400), now, &off));
    }

    #[test]
    fn the_default_follows_the_draft_and_detection_never_is() {
        let first = default_model(Family::Upscale).unwrap();
        let second = model_options(Family::Upscale)
            .into_iter()
            .map(|o| o.choice)
            .find(|c| c.codename != first.codename);
        let second = second.expect("Upscale offers a second model");
        let upscale = |codename| ModelRef { family: Family::Upscale, codename };

        let mut draft = Settings::default();
        assert!(is_default(upscale(first.codename), &draft));
        assert!(!is_default(upscale(second.codename), &draft));

        draft.models.set(Family::Upscale, Some(second));
        assert!(is_default(upscale(second.codename), &draft));
        assert!(!is_default(upscale(first.codename), &draft));

        let detection = default_model(Family::Detection).expect("the catalogue publishes a detection model");
        assert!(!is_default(ModelRef { family: Family::Detection, codename: detection.codename }, &draft));
    }

    #[test]
    fn detection_is_named_face_detection() {
        assert_eq!(family_label_in(Family::Detection, "en"), "Face detection");
        assert_eq!(family_label_in(Family::Upscale, "en"), "Upscale");
    }

    #[test]
    fn the_page_reads_in_german_without_falling_back_to_english() {
        assert_eq!(last_used_label_in(Some(3), "de"), "Vor 3 Tagen");
        assert_eq!(family_label_in(Family::Detection, "de"), "Gesichtserkennung");
        for key in [
            "settings.pages.storage.title",
            "settings.storage.cache.title",
            "settings.storage.models.title",
            "settings.storage.autoDelete.before",
            "settings.storage.columns.lastUsed",
            "dialogs.deleteModel.confirm",
        ] {
            let (de, en) = (t!(key, locale = "de").to_string(), t!(key, locale = "en").to_string());
            assert!(de != key && de != en, "{key} is not translated: {de}");
        }
        let total = t_plural_with_in("de", "settings.storage.modelsTotal", 3, &[("size", "2.6 GB")]);
        assert_eq!(total, "2.6 GB · 3 heruntergeladen");
    }

    #[test]
    fn typed_days_are_rounded_and_clamped_or_refused() {
        for (text, expected) in [
            ("42", Some(42)),
            ("500", Some(365)),
            ("0", Some(1)),
            ("7.6", Some(8)),
            ("", None),
            ("abc", None),
        ] {
            assert_eq!(parse_days(text), expected, "{text:?}");
        }
    }

    #[test]
    fn unusable_stored_values_read_as_the_defaults() {
        for value in [serde_json::json!("yes"), serde_json::json!(0), serde_json::json!(null)] {
            assert!(lenient_auto_delete(value.clone()).unwrap(), "{value}");
        }
        assert!(!lenient_auto_delete(serde_json::json!(false)).unwrap());

        for value in [
            serde_json::json!("yes"),
            serde_json::json!(0),
            serde_json::json!(366),
            serde_json::json!(-1),
            serde_json::json!(null),
        ] {
            assert_eq!(lenient_auto_delete_days(value.clone()).unwrap(), 30, "{value}");
        }
        assert_eq!(lenient_auto_delete_days(serde_json::json!(29.6)).unwrap(), 30);
        assert_eq!(lenient_auto_delete_days(serde_json::json!(90)).unwrap(), 90);
    }

    #[test]
    fn the_sweep_age_is_none_while_off_and_the_days_while_on() {
        assert_eq!(sweep_age(&Settings { auto_delete: false, ..Settings::default() }), None);
        assert_eq!(sweep_age(&Settings::default()), Some(Duration::from_secs(30 * 86_400)));
    }
}
