//! Whether a folder can be the storage location.

use std::io;
use std::path::{Path, PathBuf};

use super::dirs::Base;
use super::{Location, LocationError};

/// Checks that `parent` can be the location of the application `base` names, which now uses `current`, or the default
/// where that is `None`. Leaves nothing behind.
///
/// # Errors
///
/// As [`check_location`](super::check_location).
pub(super) fn check(base: &Base, current: Option<&Path>, parent: &Path) -> Result<Location, LocationError> {
    let path = || parent.to_path_buf();
    if !parent.is_absolute() {
        return Err(LocationError::NotAbsolute { path: path() });
    }
    if !parent.is_dir() {
        return Err(LocationError::NotAFolder { path: path() });
    }

    // Resolved on both sides, so a link or another spelling cannot hide that a folder is inside one of these.
    let resolved_parent = parent.canonicalize().map_err(LocationError::io(parent))?;
    let in_use = [Some(base.parent()), current]
        .into_iter()
        .flatten()
        .flat_map(|parent| own_folders(base, parent));
    if in_use.map(|folder| resolved(&folder)).any(|folder| resolved_parent.starts_with(folder)) {
        return Err(LocationError::InsideApplication { path: path() });
    }

    // The folder itself, where the application's two are created, and then those that are already there.
    probe(parent)?;
    for folder in own_folders(base, parent) {
        // Not `exists`, which is false for a link to nothing: that one cannot be created either.
        if folder.symlink_metadata().is_ok() {
            probe(&folder)?;
        }
    }

    Ok(base.location(parent))
}

/// The two folders the application keeps in the location at `parent`.
fn own_folders(base: &Base, parent: &Path) -> [PathBuf; 2] {
    let dirs = base.place(base.location(parent)).dirs;
    [dirs.data, dirs.root]
}

/// `folder` with its links resolved, or with its parent's where it does not exist itself.
fn resolved(folder: &Path) -> PathBuf {
    folder
        .canonicalize()
        .or_else(|error| match (folder.parent(), folder.file_name()) {
            (Some(parent), Some(name)) => parent.canonicalize().map(|parent| parent.join(name)),
            _ => Err(error),
        })
        .unwrap_or_else(|_| folder.to_path_buf())
}

/// Creates a folder in `dir` and removes it again.
///
/// Trying is the only answer that holds: permission bits predict neither Windows access lists nor read-only mounts. A
/// folder and not a file, because a standard Windows user may create folders in `C:\` but not files.
fn probe(dir: &Path) -> Result<(), LocationError> {
    rust_sak::fs::mk_temp_dir_in(dir, ".opai-check-")
        .map_err(io::Error::other)
        .and_then(|probe| probe.into_inner().close())
        .map_err(|source| LocationError::NotWritable { path: dir.to_path_buf(), source })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{NAME, listing};
    use super::*;
    use crate::deps::folders;

    /// A base whose default location is a folder of the test's own, with both application folders in it.
    fn base(root: &Path) -> Base {
        let base = Base::at(&root.join("default"), NAME);
        for folder in own_folders(&base, base.parent()) {
            std::fs::create_dir_all(folder).unwrap();
        }
        base
    }

    /// A folder called `name` under `root`.
    fn folder(root: &Path, name: &str) -> PathBuf {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_writable_folder_is_accepted_and_left_as_it_was() {
        let root = tempfile::tempdir().unwrap();
        let base = base(root.path());
        let photos = folder(root.path(), "photos");
        std::fs::write(photos.join("a.jpg"), b"a").unwrap();
        folder(&photos, NAME);
        let before = listing(root.path());

        let location = check(&base, None, &photos).unwrap();

        assert_eq!(location.parent(), photos);
        assert!(!location.is_default());
        assert_eq!(listing(root.path()), before);
    }

    #[test]
    fn the_default_folder_is_the_default_location() {
        let root = tempfile::tempdir().unwrap();
        let base = base(root.path());

        assert_eq!(check(&base, None, base.parent()).unwrap(), base.default_location());
    }

    #[test]
    fn a_relative_path_is_refused() {
        let root = tempfile::tempdir().unwrap();

        let error = check(&base(root.path()), None, Path::new("photos")).unwrap_err();

        assert!(matches!(error, LocationError::NotAbsolute { .. }), "got {error:?}");
    }

    #[test]
    fn a_missing_folder_and_a_file_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let base = base(root.path());
        let file = root.path().join("file");
        std::fs::write(&file, b"x").unwrap();

        for path in [root.path().join("missing"), file] {
            let error = check(&base, None, &path).unwrap_err();
            assert!(matches!(error, LocationError::NotAFolder { .. }), "got {error:?}");
        }
    }

    #[test]
    fn a_folder_inside_the_applications_own_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let base = base(root.path());
        let current = folder(root.path(), "current");
        let models = folder(&current, &format!("{NAME}/models"));
        let libraries = folder(&current, folders::ROOT);
        let default_models = folder(&base.home(), "models");

        for inside in [models, libraries, default_models, base.home()] {
            let before = listing(root.path());
            let error = check(&base, Some(&current), &inside).unwrap_err();
            assert!(matches!(error, LocationError::InsideApplication { .. }), "{}: {error:?}", inside.display());
            assert_eq!(listing(root.path()), before);
        }

        // Beside them is fine.
        assert!(check(&base, Some(&current), &folder(&current, "photos")).is_ok());
    }

    #[test]
    #[cfg(unix)]
    fn a_link_into_the_applications_own_folder_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let base = base(root.path());
        let link = root.path().join("link");
        std::os::unix::fs::symlink(folder(&base.home(), "models"), &link).unwrap();

        let error = check(&base, None, &link).unwrap_err();

        assert!(matches!(error, LocationError::InsideApplication { .. }), "got {error:?}");
    }

    #[test]
    #[cfg(unix)]
    fn a_folder_that_cannot_be_written_to_is_refused_naming_it() {
        use super::super::tests::ReadOnly;

        let root = tempfile::tempdir().unwrap();
        let base = base(root.path());
        let photos = folder(root.path(), "photos");
        let own = folder(&photos, NAME);

        // The folder itself, and then only the application's folder that is already in it.
        for locked in [&photos, &own] {
            let _locked = ReadOnly::new(locked);
            let error = check(&base, None, &photos).unwrap_err();
            assert!(matches!(&error, LocationError::NotWritable { path, .. } if path == locked), "got {error:?}");
            assert!(error.to_string().contains("cannot be written to"), "{error}");
        }
        assert_eq!(listing(&photos), [PathBuf::from(NAME)]);
    }
}
