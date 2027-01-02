//! Putting the installed library folders where the dynamic loader will look for them.
//!
//! The mechanism is `rust-sak`'s `ai::libpath::prepare`: `LD_LIBRARY_PATH` and one restart on Linux (with the active
//! Windows driver's folder under WSL2), `PATH` on Windows, nothing on macOS. What is here is which folders: the four
//! version folders of the dependency root in the storage location, computed without touching the network, in install order.

use std::ffi::OsStr;
use std::path::PathBuf;

use crate::error::InitError;
use crate::location::{self, Base};

/// The variable whose presence says this process is already the replacement, so the restart happens at most once
/// however many times the entry point runs. Unchanged from earlier releases, so a process upgraded in place behaves
/// the same.
const REEXEC_GUARD: &str = "OPAI_REEXEC";

/// The variable Linux's loader reads its search path from, once, when a process starts.
#[cfg(target_os = "linux")]
const SEARCH_PATH: &str = "LD_LIBRARY_PATH";

/// Whether a process started under `inherited`, its loader's search path, finds the libraries in `dirs` first: the path
/// starts with the first of them, which is what a restart made for them starts with.
///
/// Also where `dirs` cannot be put on a search path at all, as when their path holds the separator: no restart would
/// change that, and one would follow another.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_path_for(inherited: Option<&OsStr>, dirs: &[PathBuf]) -> bool {
    let first = |path: &OsStr| std::env::split_paths(path).next().filter(|entry| !entry.as_os_str().is_empty());
    let Some(ours) = first(&rust_sak::ai::libpath::search_path(dirs, None)) else { return true };

    inherited.and_then(first) == Some(ours)
}

/// Whether `guard`, the value of [`REEXEC_GUARD`], was inherited from a process that used another storage location than
/// the one `dirs` are in.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn guard_is_stale(guard: Option<&OsStr>, inherited: Option<&OsStr>, dirs: &[PathBuf]) -> bool {
    guard.is_some() && !is_path_for(inherited, dirs)
}

/// Establishes the dynamic loader's search path for the runtime's and the NVIDIA libraries' folders, and on Linux
/// restarts the process under it.
///
/// Call this as the **first statement of `main`**, before the logging setup, before any runtime is started, and
/// before any other thread exists. What it does per platform:
///
/// - **Linux**: composes `LD_LIBRARY_PATH` and replaces the process image with one started under it, at most once per
///   process tree. On success this **does not return**. A replacement that fails is reported and startup continues
///   under the inherited path, which costs the GPU providers rather than the launch. A process started by one that used
///   another storage location inherits that one's path, and is replaced once more under its own.
/// - **Windows**: prepends the folders to `PATH`, which `LoadLibrary` consults at call time.
/// - **macOS**: nothing. No NVIDIA library is published for it, and the CoreML provider ships inside the runtime.
///
/// On Linux and Windows the folders are created, since a loader permanently skips a search-path entry that is missing
/// when the process starts. All four are created on every machine, NVIDIA or not: nothing can probe the GPU this early
/// (a CUDA probe starts threads), so a machine without one keeps three empty folders in the dependency root. `name` is
/// the application's, validated as [`Opai::initialize`](crate::Opai::initialize) validates it; the folders are those of
/// the storage location it uses.
///
/// # Safety
///
/// Must be called before any other thread exists — the first statement of `main`. It mutates the process environment,
/// which races with any other thread reading it, and on Linux it replaces the process image.
///
/// # Errors
///
/// Returns [`InitError::InvalidName`] if `name` cannot be a directory, [`InitError::Fs`] if the platform has no
/// configuration directory, [`InitError::LocationUnavailable`] if the chosen storage location cannot be used, with
/// nothing created in it and the search path as it was, and [`InitError::Io`] if a library folder could not be created. A failed restart is
/// **not** an error: it is reported and the folders are returned as though there had been nothing to restart for.
pub unsafe fn prepare_library_path(name: &str) -> Result<Vec<PathBuf>, InitError> {
    let place = location::resolve(&Base::of(name)?)?;
    // Here and not by `prepare` below, which would create it with its parents and with ordinary permissions.
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    place.create_root()?;
    let root = place.dirs.root;
    let dirs = crate::setup::dependency_dirs(&root);

    #[cfg(target_os = "linux")]
    if guard_is_stale(std::env::var_os(REEXEC_GUARD).as_deref(), std::env::var_os(SEARCH_PATH).as_deref(), &dirs) {
        // SAFETY: as below.
        unsafe { std::env::remove_var(REEXEC_GUARD) };
    }

    // SAFETY: forwarded from this function's own contract — the first statement of `main`, no other thread.
    unsafe { rust_sak::ai::libpath::prepare(&dirs, REEXEC_GUARD) }.map_err(InitError::io(&root))?;

    Ok(dirs)
}

/// Whether the running process can load the libraries of the storage location: what [`follow_library_path`] answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum LibraryPath {
    /// It can.
    Ready,
    /// It cannot, and a process started now can: the loader read its search path when this one started.
    RestartNeeded,
}

/// Makes the library search path follow the recorded storage location, for a process that chose it after
/// [`prepare_library_path`] ran, and answers whether this process can load what is installed there.
///
/// - **Linux**: changes nothing. [`LibraryPath::RestartNeeded`] unless the process was started with this location's
///   folders first, or they cannot be put on a search path, which no restart would change.
/// - **Windows**: creates the folders and puts them first on `PATH`, which `LoadLibrary` reads when it is called.
/// - **macOS**: nothing.
///
/// Never restarts the process: a front end has a window to close first. Blocks on the disk. `name` is the
/// application's, as for [`prepare_library_path`].
///
/// # Errors
///
/// As [`prepare_library_path`].
pub fn follow_library_path(name: &str) -> Result<LibraryPath, InitError> {
    let place = location::resolve(&Base::of(name)?)?;

    #[cfg(target_os = "linux")]
    if !is_path_for(std::env::var_os(SEARCH_PATH).as_deref(), &crate::setup::dependency_dirs(&place.dirs.root)) {
        return Ok(LibraryPath::RestartNeeded);
    }

    #[cfg(target_os = "windows")]
    {
        place.create_root()?;
        let root = &place.dirs.root;
        // SAFETY: what `prepare` asks for, that no other thread exists, is for Unix, where writing the environment
        // races with reading it. On Windows `std::env::set_var` is safe to call at any time, and `prepare` does nothing
        // else there but create the folders.
        unsafe { rust_sak::ai::libpath::prepare(&crate::setup::dependency_dirs(root), REEXEC_GUARD) }
            .map_err(InitError::io(root))?;
    }

    // Resolved for its errors alone where there is no search path.
    let _ = place;
    Ok(LibraryPath::Ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::Path;

    /// The library folders of the storage location at `parent`.
    fn dirs(parent: &str) -> Vec<PathBuf> {
        crate::setup::dependency_dirs(&Path::new(parent).join("io.vinicius.ai"))
    }

    /// The search path a replacement made for the storage location at `parent` runs under.
    fn path(parent: &str) -> OsString {
        rust_sak::ai::libpath::search_path(&dirs(parent), Some(OsStr::new("/opt/lib")))
    }

    fn set() -> Option<&'static OsStr> {
        Some(OsStr::new("1"))
    }

    /// Whether the guard is stale for the location at `/new`.
    fn stale(guard: Option<&OsStr>, inherited: Option<&OsStr>) -> bool {
        guard_is_stale(guard, inherited, &dirs("/new"))
    }

    #[test]
    fn a_process_started_for_this_location_needs_no_restart() {
        assert!(is_path_for(Some(&path("/new")), &dirs("/new")));
    }

    #[test]
    fn a_process_started_for_another_location_or_for_none_needs_one() {
        assert!(!is_path_for(Some(&path("/old")), &dirs("/new")));
        assert!(!is_path_for(Some(OsStr::new("/opt/lib")), &dirs("/new")));
        assert!(!is_path_for(Some(OsStr::new("")), &dirs("/new")));
        assert!(!is_path_for(None, &dirs("/new")));
    }

    #[test]
    fn folders_that_no_search_path_can_hold_need_no_restart() {
        // The separator of each platform, in a folder name it allows there.
        let parent = if cfg!(windows) { "C:\\a\"b" } else { "/a:b" };
        assert!(is_path_for(None, &dirs(parent)));
        assert!(is_path_for(Some(&path("/old")), &dirs(parent)));
    }

    #[test]
    fn a_guard_that_is_not_set_is_not_stale() {
        assert!(!stale(None, None));
        assert!(!stale(None, Some(&path("/old"))));
    }

    #[test]
    fn a_guard_with_this_locations_path_is_kept() {
        assert!(!stale(set(), Some(&path("/new"))));
    }

    #[test]
    fn a_guard_with_another_locations_path_is_stale() {
        assert!(stale(set(), Some(&path("/old"))));
        // Ours after the other one's is not ours first.
        let both = rust_sak::ai::libpath::search_path(&dirs("/old"), Some(&path("/new")));
        assert!(stale(set(), Some(&both)));
    }

    #[test]
    fn a_guard_with_no_path_is_stale() {
        assert!(stale(set(), None));
        assert!(stale(set(), Some(OsStr::new(""))));
    }

    #[test]
    fn the_replacement_for_a_stale_guard_is_not_replaced_again() {
        // What `rust-sak` starts the replacement under: this location's folders, then what was inherited.
        let replaced = rust_sak::ai::libpath::search_path(&dirs("/new"), Some(&path("/old")));
        assert!(!stale(set(), Some(&replaced)));
    }

    #[test]
    #[cfg(unix)]
    fn folders_that_no_search_path_can_hold_do_not_make_a_guard_stale() {
        assert!(!guard_is_stale(set(), None, &dirs("/a:b")));
    }
}
