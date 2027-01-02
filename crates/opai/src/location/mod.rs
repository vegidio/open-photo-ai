//! Where the application keeps its large files, and changing it.
//!
//! A **storage location** is a parent folder holding two folders: `io.vinicius.ai`, with the ONNX Runtime and the
//! NVIDIA libraries, and the application's own, with the models, what execution providers compiled from them, the run
//! cache and the models' last-use record. By default it is the platform's configuration directory. Everything else —
//! settings, logs, the analytics record, the instance claim and the record of the chosen location — stays in the
//! application's folder in the default location, whichever location is chosen.
//!
//! This is the one place that resolves those paths: [`Opai::initialize`](crate::Opai::initialize),
//! [`prepare_library_path`](crate::prepare_library_path) and every front end get them from here.
//!
//! - `dirs` — which folder is where, for one location;
//! - `record` — `storage-location.json`, the choice and what is still to be deleted;
//! - `check` — whether a folder can be a location;
//! - `delete` — removing what an old location holds;
//! - `change` — [`Opai::change_location`](crate::Opai::change_location), and finishing its deletions at a later launch.

mod change;
mod check;
mod delete;
mod dirs;
mod record;

use std::io;
use std::path::{Path, PathBuf};

pub(crate) use change::finish_pending;
pub use delete::{DeletionProgress, OnDeleted};
pub(crate) use dirs::{Base, Place};
use record::Record;

use crate::error::{InitError, LocationError};
use crate::instance::{self, Claims};
use crate::{APP_NAME, app};

/// A storage location: the parent folder the application's large files are kept under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    parent: PathBuf,
    is_default: bool,
}

impl Location {
    /// The parent folder, as it was chosen: `D:\`, and not one of the folders the application creates in it.
    pub fn parent(&self) -> &Path {
        &self.parent
    }

    /// Whether this is the default location, the platform's configuration directory.
    pub const fn is_default(&self) -> bool {
        self.is_default
    }
}

/// Where the storage location stands before the application initializes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocationState {
    /// No location was ever chosen, and no release has initialized for this user.
    NotChosen,
    /// The location [`Opai::initialize`](crate::Opai::initialize) will use.
    Available(Location),
    /// The chosen location cannot be used: the application's folder is not there, as when its drive is unplugged, or
    /// the record of the choice cannot be read.
    Unavailable {
        /// The chosen parent folder, or `None` where the record cannot be read.
        path: Option<PathBuf>,
    },
}

/// Reports where the storage location stands, without creating or changing anything.
///
/// # Errors
///
/// Returns [`LocationError::Home`] if the platform has no configuration directory.
pub fn location_state() -> Result<LocationState, LocationError> {
    Ok(state(&Base::of(APP_NAME)?))
}

/// The default storage location, the platform's configuration directory, whichever location is recorded. Creates and
/// changes nothing.
///
/// # Errors
///
/// Returns [`LocationError::Home`] if the platform has no configuration directory.
pub fn default_location() -> Result<Location, LocationError> {
    Ok(Base::of(APP_NAME)?.default_location())
}

/// Checks that `parent` can be the storage location, leaving nothing behind on disk.
///
/// The location already in use passes; [`Opai::change_location`](crate::Opai::change_location) is what refuses it. Blocks
/// on the disk.
///
/// # Errors
///
/// [`LocationError::NotAbsolute`], [`LocationError::NotAFolder`], [`LocationError::InsideApplication`] or
/// [`LocationError::NotWritable`] for a folder that cannot be used, and [`LocationError::Home`] if the platform has no
/// configuration directory.
pub fn check_location(parent: &Path) -> Result<Location, LocationError> {
    let base = Base::of(APP_NAME)?;
    check::check(&base, recorded(&base).as_deref(), parent)
}

/// Makes `parent` the storage location, or the default one where it is `None`, for every later launch of any front end.
///
/// The folder is checked as [`check_location`] does, the application's two folders are created in it, and the choice is
/// recorded. What is already in those folders is used as any earlier install is. Nothing in an earlier location is
/// deleted: that is [`Opai::change_location`](crate::Opai::change_location), for an initialized application. Blocks on
/// the disk.
///
/// # Errors
///
/// As [`check_location`], [`LocationError::AlreadyRunning`] while another process is initialized, and
/// [`LocationError::Io`] where the folders could not be created or the choice could not be recorded. The earlier record
/// is then as it was.
pub fn choose_location(parent: Option<&Path>) -> Result<Location, LocationError> {
    let base = Base::of(APP_NAME)?;
    crate::config::app_dir(APP_NAME)?;
    choose(&base, APP_NAME, parent)
}

/// The bytes this user can still write to the volume that holds `path`.
///
/// A path that does not exist yet is answered for its nearest existing parent.
///
/// # Errors
///
/// Returns [`LocationError::Io`] where the volume could not be asked, which says nothing about whether the folder can
/// be a location.
pub fn free_space(path: &Path) -> Result<u64, LocationError> {
    for candidate in path.ancestors() {
        match rust_sak::sysinfo::free_space(candidate) {
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {}
            answer => return answer.map_err(LocationError::io(path)),
        }
    }
    Err(LocationError::io(path)(io::ErrorKind::NotFound.into()))
}

/// [`location_state`]'s body, for the application `base` names.
pub(crate) fn state(base: &Base) -> LocationState {
    let record = match Record::read(&base.home()) {
        Ok(Some(record)) => record,
        // Every release creates the lock file when it initializes and none removes it, while the settings and the logs
        // are already there before a first initialization.
        Ok(None) if instance::was_claimed(&base.home()) => Record::default(),
        Ok(None) => return LocationState::NotChosen,
        // Never the default: that would silently download gigabytes to the drive the user avoided.
        Err(_) => return LocationState::Unavailable { path: None },
    };

    let Some(parent) = record.location else {
        return LocationState::Available(base.default_location());
    };

    // The application's folder and not just the parent: an unmounted Linux volume often leaves an empty mount point,
    // and installing there would fill the system drive.
    let location = base.location(&parent);
    if parent.is_absolute() && base.place(location.clone()).dirs.data.is_dir() {
        LocationState::Available(location)
    } else {
        LocationState::Unavailable { path: Some(parent) }
    }
}

/// The location in use, for an initialization or for the library search path.
///
/// # Errors
///
/// Returns [`InitError::LocationUnavailable`] where the chosen location cannot be used.
pub(crate) fn resolve(base: &Base) -> Result<Place, InitError> {
    match state(base) {
        LocationState::NotChosen => Ok(base.place(base.default_location())),
        LocationState::Available(location) => Ok(base.place(location)),
        LocationState::Unavailable { path } => Err(InitError::LocationUnavailable { path }),
    }
}

/// Claims the application's fixed folder for this process, resolves the location, and claims the application's folder
/// there too where that is another one. The fixed folder must exist.
///
/// The location is resolved after the first claim, so a change made by the process that just ended is seen. The second
/// one is what keeps apart two users who chose the same folder, whose fixed folders are different.
///
/// # Errors
///
/// [`InitError::AlreadyRunning`] where another process holds either claim, [`InitError::LocationUnavailable`] where
/// the chosen location cannot be used, and [`InitError::Io`] where a claim could not be attempted.
pub(crate) fn claim(base: &Base, app: &str) -> Result<(Place, Claims), InitError> {
    let home = instance::claim(&base.home(), app)?;
    let place = resolve(base)?;
    let data = if dirs::same_folder(&place.dirs.home, &place.dirs.data) {
        None
    } else {
        Some(instance::claim(&place.dirs.data, app)?)
    };

    Ok((place, Claims::new(home, data)))
}

/// [`choose_location`]'s body, for the application `base` names, recording the claim under `app`.
fn choose(base: &Base, app: &str, parent: Option<&Path>) -> Result<Location, LocationError> {
    debug_assert!(app::validate(app).is_ok(), "the claim's record is one word");
    let location = check::check(base, recorded(base).as_deref(), parent.unwrap_or(base.parent()))?;

    // Held until the record is written, so no process initializes on the earlier location meanwhile.
    let home = base.home();
    let claimed_before = instance::was_claimed(&home);
    let claim = instance::claim(&home, app)?;
    if let Err(error) = record_choice(base, &location) {
        // The claim's file is what says a release has initialized, and none has.
        if !claimed_before {
            instance::withdraw(claim, &home);
        }
        return Err(error);
    }
    tracing::info!(path = %location.parent().display(), default = location.is_default(), "storage location chosen");

    Ok(location)
}

/// Creates `location`'s folders and records it.
fn record_choice(base: &Base, location: &Location) -> Result<(), LocationError> {
    base.place(location.clone()).create()?;

    // What earlier changes still have to delete is kept. A record that cannot be read has nothing to keep.
    let earlier = Record::read(&base.home()).ok().flatten().unwrap_or_default();
    Record { location: recordable(location), ..earlier }.write(&base.home())
}

/// The chosen parent folder, where there is a record that names one.
fn recorded(base: &Base) -> Option<PathBuf> {
    Record::read(&base.home()).ok().flatten()?.location
}

/// How `location` is recorded: the default as no path, so the record stays right if the configuration directory moves.
fn recordable(location: &Location) -> Option<PathBuf> {
    (!location.is_default()).then(|| location.parent().to_path_buf())
}

#[cfg(test)]
mod tests;
