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

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::base::{Button as BaseButton, Scrollbar};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::{Family, InstalledModel, ModelRef, Opai, StorageError};
use rust_i18n::t;
use serde::{Deserialize, Deserializer};

use super::lenient_or;

use super::Settings;
use super::dialog::SettingsDialog;
use super::enhancements::{presented, resolved};
use super::rows::{CommittedBox, action_button, card, description, edit, notify_failure, parse_clamped, row, switch};
use crate::assets::icon;
use crate::i18n::{t_plural, t_plural_with, t_plural_with_in};
use crate::runtime;
use crate::setup::Ready;
use crate::theme::{ActiveAppTheme, RADIUS_LG, RADIUS_MD, TEXT_13};
use crate::ui::{Button, ButtonVariant, DISABLED_OPACITY, Input, modal};

mod confirm;
mod format;
mod prefs;
mod view;

pub use confirm::*;
pub use format::*;
pub use prefs::*;
pub use view::*;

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
    /// The cache's bytes on disk (`None` where it is not on disk) and the installed models, most recently used first,
    /// the never-used ones last, ties in catalogue order ([`by_last_use`]). Built only through [`Measure::ready`].
    Ready { cache: Option<u64>, models: Vec<ModelEntry> },
    /// No application to ask, no runtime, or the models could not be listed: drawn as [`Measure::Loading`] is, with
    /// Free cache disabled.
    Unavailable,
}

impl Measure {
    /// [`Measure::Ready`] with `models`, as `opai` lists them in catalogue order, put in the order the page lists them.
    /// Every measure, the first and the one after a delete, goes through here, so the view never sorts.
    pub fn ready(cache: Option<u64>, mut models: Vec<ModelEntry>) -> Self {
        by_last_use(&mut models);
        Self::Ready { cache, models }
    }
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
    days: CommittedBox,
    /// The confirmation's focus, inside its own trap.
    confirm_focus: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl StoragePage {
    /// The page for `draft`, wired to the dialog `cx` belongs to. Measures nothing yet.
    pub fn new(draft: &Settings, window: &mut Window, cx: &mut Context<SettingsDialog>) -> Self {
        let (days, subscription) = CommittedBox::new(
            draft,
            |draft| draft.auto_delete_days.to_string(),
            |text, draft| {
                if let Some(days) = parse_days(text) {
                    draft.auto_delete_days = days;
                }
            },
            window,
            cx,
        );

        Self {
            measured: Measure::NotYet,
            generation: 0,
            freeing: false,
            freed: false,
            asking: None,
            deleting: None,
            days,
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
    pub fn days_input(&self) -> Entity<gpui_kit::component::input::InputState> {
        self.days.input.clone()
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
        self.measured = Measure::ready(cache, models);
    }

    /// Commits into `draft` the box's text if typed since its last commit, as leaving the box would. For Save, Reset
    /// and a page change, as the Export boxes' flush.
    pub fn flush(&self, draft: &mut Settings, cx: &App) {
        self.days.flush(draft, cx);
    }

    /// Puts the draft's number into the box unless text is being typed in it.
    pub fn sync(&self, draft: &Settings, window: &mut Window, cx: &mut App) {
        self.days.sync(draft, window, cx);
    }
}

/// The application to ask and the runtime to ask it on, or why there is neither.
fn backend(cx: &App) -> Result<(Opai, tokio::runtime::Handle), String> {
    let opai = cx.try_global::<Ready>().map(|ready| ready.opai.clone()).ok_or("setup has not finished")?;
    let handle = runtime::handle(cx).map_err(|reason| reason.to_string())?;
    Ok((opai, handle))
}

/// What a tokio task finished with: its own result, or a panic or cancellation, which is reported as a failure.
pub(super) type Joined<T> = Result<Result<T, StorageError>, tokio::task::JoinError>;

/// What a task finished with, its failure, of either kind, as text.
fn flatten<T>(joined: Joined<T>) -> Result<T, String> {
    joined.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
}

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
        let (cache, models) = tokio::join!(opai.cache_usage(), opai.installed_models());
        Ok((cache.bytes, models?.iter().map(ModelEntry::from).collect::<Vec<_>>()))
    });
    cx.spawn_in(window, async move |dialog, cx| {
        let joined: Joined<(Option<u64>, Vec<ModelEntry>)> = join.await;
        let _ = dialog.update_in(cx, |dialog, window, cx| {
            let page = dialog.storage_mut();
            if page.generation != generation {
                return;
            }
            page.measured = match flatten(joined) {
                Ok((cache, models)) => Measure::ready(cache, models),
                Err(error) => {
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
    match flatten(joined) {
        Ok(bytes) => {
            page.freed = true;
            if let Measure::Ready { cache, .. } = &mut page.measured {
                *cache = bytes;
            }
        }
        Err(error) => {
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
        Ok(Err(StorageError::InUse)) => {
            let message = t!("settings.storage.inUse", model = entry.label).to_string();
            notify_failure("storage-in-use-notice", message, window, cx);
            false
        }
        // Already gone: the list is simply out of date.
        Ok(Err(StorageError::NotInstalled)) => true,
        // `opai` logs the delete.
        other => {
            if let Err(error) = flatten(other) {
                tracing::warn!(%error, codename = model.codename, "could not delete a model");
                let message = t!("settings.storage.deleteFailed", model = entry.label).to_string();
                notify_failure("storage-delete-failed-notice", message, window, cx);
            }
            // After a failure too: part of it may be gone, so show what is left.
            true
        }
    };
    if measure {
        load(dialog, window, cx);
    }
    cx.notify();
}

#[cfg(test)]
mod tests;
