//! The one seam between the setup and `opai`'s storage location: where it stands, checking and choosing a folder, and
//! what follows from a choice.
//!
//! Every one of `opai`'s functions here blocks on the disk, or asks the network, and answers for this user's real
//! configuration directory. So the setup asks a [`Locations`], whose answers are tasks. The application installs
//! [`Native`]; GPUI tests install a scripted one, which also keeps them away from the developer's own files.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{App, Global, Task};
use opai::{InitError, LibraryPath, Location, LocationError, LocationState};

use crate::runtime;

/// A parent folder the files can be kept under. [`Location`] as this crate holds it, since only `opai` can make one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// The folder itself, never one of those the application creates in it.
    pub path: PathBuf,
    /// Whether it is the default location.
    pub is_default: bool,
}

impl From<Location> for Folder {
    fn from(location: Location) -> Self {
        Self { path: location.parent().to_path_buf(), is_default: location.is_default() }
    }
}

/// Whether the application has a location to initialize at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// None was ever chosen: a new user.
    NotChosen,
    /// It has one, and it can be used.
    Available,
    /// The chosen one is missing. `None` where the record of it cannot be read.
    Unavailable(Option<PathBuf>),
}

impl From<LocationState> for Standing {
    fn from(state: LocationState) -> Self {
        match state {
            LocationState::NotChosen => Self::NotChosen,
            LocationState::Available(_) => Self::Available,
            LocationState::Unavailable { path } => Self::Unavailable(path),
        }
    }
}

/// What the setup asks about the storage location. Each answer comes off the main thread.
pub trait Locations: 'static {
    /// Where the location stands.
    fn standing(&self, cx: &mut App) -> Task<Result<Standing, LocationError>>;

    /// The default location.
    fn default_folder(&self, cx: &mut App) -> Task<Result<Folder, LocationError>>;

    /// Checks that the folder at `path` can be the location.
    fn check(&self, path: PathBuf, cx: &mut App) -> Task<Result<Folder, LocationError>>;

    /// Records `folder` as the location.
    fn choose(&self, folder: Folder, cx: &mut App) -> Task<Result<(), LocationError>>;

    /// The bytes free at `path`, or `None` where they cannot be read, which is logged here.
    fn free_space(&self, path: PathBuf, cx: &mut App) -> Task<Option<u64>>;

    /// What this machine's components come to, or `None` where it cannot be found out, which is logged here.
    fn download_size(&self, cx: &mut App) -> Task<Option<u64>>;

    /// Makes the library search path follow the recorded location.
    fn follow_library_path(&self, cx: &mut App) -> Task<Result<LibraryPath, InitError>>;

    /// Quits this process and starts the application again. Returns with the process still running, and only logs where
    /// the new one could not be started.
    fn restart(&self, cx: &mut App);
}

/// The installed [`Locations`].
struct Installed(Rc<dyn Locations>);

impl Global for Installed {}

/// Installs the application's [`Locations`]: [`Native`], or in a debug build what `OPAI_GUI_SETUP_SCRIPT` puts in front
/// of it.
pub fn init(cx: &mut App) {
    #[cfg(debug_assertions)]
    if let Some(script) = super::script::Script::from_env() {
        install(script.locations(), cx);
        return;
    }

    install(Rc::new(Native), cx);
}

/// Installs `locations` as the one the setup asks.
pub fn install(locations: Rc<dyn Locations>, cx: &mut App) {
    cx.set_global(Installed(locations));
}

/// The installed [`Locations`]. Panics if none was installed.
pub fn locations(cx: &App) -> Rc<dyn Locations> {
    cx.global::<Installed>().0.clone()
}

/// `opai`'s own answers.
pub struct Native;

/// Runs `work` on GPUI's background threads.
fn background<T: Send + 'static>(cx: &App, work: impl FnOnce() -> T + Send + 'static) -> Task<T> {
    cx.background_executor().spawn(async move { work() })
}

impl Locations for Native {
    fn standing(&self, cx: &mut App) -> Task<Result<Standing, LocationError>> {
        background(cx, || opai::location_state().map(Standing::from))
    }

    fn default_folder(&self, cx: &mut App) -> Task<Result<Folder, LocationError>> {
        background(cx, || opai::default_location().map(Folder::from))
    }

    fn check(&self, path: PathBuf, cx: &mut App) -> Task<Result<Folder, LocationError>> {
        background(cx, move || opai::check_location(&path).map(Folder::from))
    }

    fn choose(&self, folder: Folder, cx: &mut App) -> Task<Result<(), LocationError>> {
        background(cx, move || {
            opai::choose_location((!folder.is_default).then_some(folder.path.as_path())).map(|_| ())
        })
    }

    fn free_space(&self, path: PathBuf, cx: &mut App) -> Task<Option<u64>> {
        background(cx, move || {
            opai::free_space(&path)
                .inspect_err(|error| tracing::warn!(%error, "the free space of the location could not be read"))
                .ok()
        })
    }

    fn download_size(&self, cx: &mut App) -> Task<Option<u64>> {
        // On the tokio runtime, which the listing's request needs.
        let handle = match runtime::handle(cx) {
            Ok(handle) => handle,
            Err(reason) => {
                tracing::warn!(%reason, "the download size could not be looked up");
                return Task::ready(None);
            }
        };
        let sizing = handle.spawn(opai::download_size());
        cx.foreground_executor().spawn(async move {
            match sizing.await {
                Ok(Ok(size)) => Some(size),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "the download size could not be looked up");
                    None
                }
                Err(error) => {
                    tracing::warn!(%error, "the download size could not be looked up");
                    None
                }
            }
        })
    }

    fn follow_library_path(&self, cx: &mut App) -> Task<Result<LibraryPath, InitError>> {
        background(cx, || opai::follow_library_path(opai::APP_NAME))
    }

    fn restart(&self, cx: &mut App) {
        cx.restart();
    }
}

#[cfg(test)]
pub mod scripted;
