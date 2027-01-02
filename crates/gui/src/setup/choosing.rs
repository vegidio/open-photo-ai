//! Where the files are kept, asked before anything is downloaded: the steps of [`Setup`] between the window opening and
//! the initialization.
//!
//! A user whose location is available passes through here without seeing anything. A new user, and one whose location is
//! missing, get the location screen ([`super::location_screen`]), which stays up after Continue until the initialization
//! has something to show.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::Context;
use opai::{LibraryPath, LocationError};
use rust_i18n::t;

use super::location::{Folder, Standing, locations};
use super::{Phase, Setup, SetupError};
use crate::images::backend;

/// How long a restart has to end this process before the setup goes on without it.
pub const RESTART_GRACE: Duration = Duration::from_secs(5);

/// Why the location screen is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// No location was ever chosen.
    New,
    /// The chosen location is missing. `None` where it is not known which one it was.
    Missing(Option<PathBuf>),
}

/// What the screen says went wrong with a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// Nothing can be created in it.
    NotWritable,
    /// It is not there, or it is a file.
    NotAFolder,
    /// The application keeps its own files in it.
    InsideApplication,
    /// Another Open Photo AI process is in use, so nothing can be recorded.
    AlreadyRunning,
    /// Anything else. The log has the details.
    Other,
}

impl Message {
    fn of(error: &LocationError) -> Self {
        match error {
            LocationError::NotWritable { .. } => Self::NotWritable,
            LocationError::NotAFolder { .. } => Self::NotAFolder,
            LocationError::InsideApplication { .. } => Self::InsideApplication,
            LocationError::AlreadyRunning { .. } => Self::AlreadyRunning,
            _ => Self::Other,
        }
    }

    /// The key of its sentence.
    pub fn key(self) -> &'static str {
        match self {
            Self::NotWritable => "setup.location.error.notWritable",
            Self::NotAFolder => "setup.location.error.notAFolder",
            Self::InsideApplication => "setup.location.error.insideApplication",
            Self::AlreadyRunning => "setup.location.error.alreadyRunning",
            Self::Other => "setup.location.error.other",
        }
    }
}

/// The location screen's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choosing {
    pub why: Why,
    /// The folder Continue records.
    pub selected: Folder,
    default: Folder,
    /// The bytes free in `selected`, once known.
    pub free: Option<u64>,
    /// What went wrong last, until something goes right.
    pub message: Option<Message>,
    /// Whether the user continued: nothing on the screen can be used.
    pub busy: bool,
}

impl Choosing {
    pub(super) fn new(why: Why, default: Folder) -> Self {
        Self { why, selected: default.clone(), default, free: None, message: None, busy: false }
    }
}

impl Setup {
    /// The location screen's state, while the status is [`Status::Choosing`](super::state::Status::Choosing).
    pub fn choosing(&self) -> Option<&Choosing> {
        match &self.phase {
            Phase::Choosing(choosing) => Some(choosing),
            _ => None,
        }
    }

    /// What this machine's components come to, once known.
    pub fn download_size(&self) -> Option<u64> {
        self.download_size
    }

    /// The screen's state while it can be used.
    fn usable(&mut self) -> Option<&mut Choosing> {
        match &mut self.phase {
            Phase::Choosing(choosing) if !choosing.busy => Some(choosing),
            _ => None,
        }
    }

    /// Reads where the location stands, and initializes or asks for one.
    pub(super) fn locate(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Locating;
        let standing = locations(cx).standing(cx);
        cx.spawn(async move |this, cx| {
            let standing = standing.await;
            let _ = this.update(cx, |setup, cx| {
                if !matches!(setup.phase, Phase::Locating) {
                    return;
                }
                match standing {
                    Ok(Standing::Available) => setup.launch(cx),
                    Ok(Standing::NotChosen) => setup.ask(Why::New, None, cx),
                    Ok(Standing::Unavailable(path)) => setup.ask(Why::Missing(path), None, cx),
                    Err(error) => {
                        // `Opai::initialize` meets the same cause, and its failure has a dialog.
                        tracing::warn!(%error, "where the storage location stands could not be read");
                        setup.launch(cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Puts the location screen up, with the default location selected. Where there is no default to offer, fails with
    /// `failure`, or initializes where nothing has failed yet.
    pub(super) fn ask(&mut self, why: Why, failure: Option<SetupError>, cx: &mut Context<Self>) {
        let default = locations(cx).default_folder(cx);
        cx.spawn(async move |this, cx| {
            let default = default.await;
            let _ = this.update(cx, |setup, cx| {
                match (default, failure) {
                    (Ok(default), _) => {
                        tracing::info!(?why, "asking where to keep the files");
                        setup.phase = Phase::Choosing(Choosing::new(why, default.clone()));
                        setup.look_up_space(default, cx);
                        setup.look_up_size(cx);
                    }
                    (Err(error), Some(failure)) => {
                        tracing::warn!(%error, "the default storage location could not be read");
                        setup.phase = Phase::Failed(failure.into());
                    }
                    (Err(error), None) => {
                        tracing::warn!(%error, "the default storage location could not be read");
                        setup.launch(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for the free space of `folder`. An answer that comes once another is selected is dropped.
    fn look_up_space(&mut self, folder: Folder, cx: &mut Context<Self>) {
        let space = locations(cx).free_space(folder.path.clone(), cx);
        cx.spawn(async move |this, cx| {
            let free = space.await;
            let _ = this.update(cx, |setup, cx| {
                if let Phase::Choosing(choosing) = &mut setup.phase
                    && choosing.selected == folder
                {
                    choosing.free = free;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Asks what the components come to, unless it is known. Nothing waits for it.
    fn look_up_size(&mut self, cx: &mut Context<Self>) {
        if self.download_size.is_some() {
            return;
        }
        let size = locations(cx).download_size(cx);
        cx.spawn(async move |this, cx| {
            if let Some(size) = size.await {
                let _ = this.update(cx, |setup, cx| {
                    setup.download_size = Some(size);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Browse…: the system's folder picker, and then the check of what it answered. A dismissal changes nothing.
    pub fn browse(&mut self, cx: &mut Context<Self>) {
        if self.usable().is_none() {
            return;
        }
        let picking = backend::backend(cx).pick_folder(t!("dialogs.native.selectDirectory").into(), cx);
        cx.spawn(async move |this, cx| {
            if let Some(path) = picking.await {
                let _ = this.update(cx, |setup, cx| setup.pick(path, cx));
            }
        })
        .detach();
    }

    /// Selects the folder at `path` if it can be used, and otherwise says why and keeps the selection.
    fn pick(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.usable().is_none() {
            return;
        }
        self.picks += 1;
        let pick = self.picks;
        let checking = locations(cx).check(path, cx);
        cx.spawn(async move |this, cx| {
            let checked = checking.await;
            let _ = this.update(cx, |setup, cx| {
                // The user picked again, went back to the default or continued while this was being checked.
                if setup.picks != pick {
                    return;
                }
                match checked {
                    Ok(folder) => setup.select(folder, cx),
                    Err(error) => {
                        tracing::warn!(%error, "the picked folder cannot be the storage location");
                        if let Some(choosing) = setup.usable() {
                            choosing.message = Some(Message::of(&error));
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach();
    }

    /// Use default location.
    pub fn use_default(&mut self, cx: &mut Context<Self>) {
        let Some(default) = self.usable().map(|choosing| choosing.default.clone()) else { return };
        self.picks += 1;
        self.select(default, cx);
    }

    fn select(&mut self, folder: Folder, cx: &mut Context<Self>) {
        let Some(choosing) = self.usable() else { return };
        choosing.selected = folder.clone();
        choosing.free = None;
        choosing.message = None;
        self.look_up_space(folder, cx);
        cx.notify();
    }

    /// Continue: records the selection, makes the library search path follow it, and initializes there, or restarts
    /// where only another process can. A record that fails leaves the screen usable, saying why.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(choosing) = self.usable() else { return };
        choosing.busy = true;
        choosing.message = None;
        let selected = choosing.selected.clone();
        self.picks += 1;
        cx.notify();

        let recording = locations(cx).choose(selected, cx);
        cx.spawn(async move |this, cx| {
            let recorded = recording.await;
            let Ok(Some(following)) = this.update(cx, |setup, cx| match recorded {
                Ok(()) => Some(locations(cx).follow_library_path(cx)),
                Err(error) => {
                    tracing::warn!(%error, "the storage location could not be recorded");
                    if let Phase::Choosing(choosing) = &mut setup.phase {
                        choosing.busy = false;
                        choosing.message = Some(Message::of(&error));
                    }
                    cx.notify();
                    None
                }
            }) else {
                return;
            };

            let followed = following.await;
            let _ = this.update(cx, |setup, cx| match followed {
                Ok(LibraryPath::Ready) => setup.launch(cx),
                Ok(LibraryPath::RestartNeeded) => setup.restart(cx),
                Err(error) => {
                    // As in `run`: only GPU providers are affected, and the initialization meets the cause again.
                    tracing::error!(%error, "could not establish the library search path; GPU providers may be unavailable");
                    setup.launch(cx);
                }
            });
        })
        .detach();
    }

    /// Restarts the application, and initializes in this process where that did not happen.
    fn restart(&mut self, cx: &mut Context<Self>) {
        tracing::info!("restarting, so the libraries of the chosen location can be found");
        // The timer first: the restart only asks this process to quit, and says nothing where it could not.
        let grace = cx.background_executor().timer(RESTART_GRACE);
        cx.spawn(async move |this, cx| {
            grace.await;
            let _ = this.update(cx, |setup, cx| {
                tracing::warn!("the restart did not happen; GPU processing may be unavailable until the next launch");
                setup.launch(cx);
            });
        })
        .detach();
        locations(cx).restart(cx);
    }
}

#[cfg(test)]
mod tests;
