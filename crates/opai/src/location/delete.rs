//! Deleting what the application keeps in a storage location it no longer uses.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::dirs::{Dirs, same_folder};
use crate::cache::CACHE_DIR;
use crate::deps::model::paths::{ENGINES_DIR, MODELS_DIR};
use crate::instance;
use crate::storage::usage::USAGE_FILE;

/// How far a deletion has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeletionProgress {
    /// The bytes deleted so far. Ends at `total`, unless some files could not be deleted.
    pub bytes: u64,
    /// The bytes there were to delete.
    pub total: u64,
}

/// The callback a caller registers to receive [`DeletionProgress`]: once before the first file, then after each one.
///
/// Called from a blocking thread.
pub type OnDeleted = Arc<dyn Fn(&DeletionProgress) + Send + Sync>;

/// What to delete from one location.
#[derive(Debug, Default)]
pub(super) struct Targets {
    /// The files and folders to delete whole.
    whole: Vec<PathBuf>,
    /// The application's folder, where it is to be removed once nothing else is in it.
    when_empty: Option<PathBuf>,
}

impl Targets {
    /// The application's own files in `old`: the models, the engines, the run cache and the last-use record. In a custom
    /// location the claim's files too, and then the folder itself. In the default one, the folder stays with what else
    /// it holds.
    pub(super) fn own(old: &Dirs) -> Self {
        let mut names = vec![MODELS_DIR, ENGINES_DIR, CACHE_DIR, USAGE_FILE];
        let custom = !same_folder(&old.data, &old.home);
        if custom {
            // A link is removed and never followed.
            if old.data.is_symlink() {
                return Self { whole: vec![old.data.clone()], when_empty: None };
            }
            names.extend(instance::FILES);
        }

        Self {
            whole: names.into_iter().map(|name| old.data.join(name)).collect(),
            when_empty: custom.then(|| old.data.clone()),
        }
    }

    /// The dependency root in `old`, which in the default location other applications share.
    pub(super) fn shared(old: &Dirs) -> Self {
        Self { whole: vec![old.root.clone()], when_empty: None }
    }

    /// [`own`](Self::own) and, where `shared`, [`shared`](Self::shared), but nothing in a folder that `current` uses
    /// too, as two locations do when one holds a link to the other's.
    pub(super) fn unused(old: &Dirs, current: &Dirs, shared: bool) -> Self {
        let mut targets = Self::default();
        if shared && !same_folder(&old.root, &current.root) {
            targets.whole.extend(Self::shared(old).whole);
        }
        if !same_folder(&old.data, &current.data) {
            let own = Self::own(old);
            targets.whole.extend(own.whole);
            targets.when_empty = own.when_empty;
        }
        targets
    }

    /// The bytes these hold.
    ///
    /// # Errors
    ///
    /// The first folder or file that could not be read, and why.
    pub(super) fn bytes(&self) -> Result<u64, (PathBuf, io::Error)> {
        let found = self.find();
        match found.unreadable.into_iter().next() {
            Some(unreadable) => Err(unreadable),
            None => Ok(found.total),
        }
    }

    fn find(&self) -> Found {
        let mut found = Found::default();
        self.whole.iter().for_each(|path| found.add(path));
        found
    }

    /// Deletes these, file by file, reporting to `on_progress`, and returns every path that could not be deleted.
    ///
    /// One that fails is logged and the rest go on. A path that is already gone is not a failure, and a symbolic link
    /// is removed and never followed.
    pub(super) fn delete(&self, on_progress: Option<&OnDeleted>) -> Vec<PathBuf> {
        let Found { files, folders, unreadable, total } = self.find();
        let report = |bytes| {
            if let Some(on_progress) = on_progress {
                on_progress(&DeletionProgress { bytes, total });
            }
        };

        let mut left = Vec::new();
        let mut failed = |path: PathBuf, error: io::Error| {
            tracing::warn!(path = %path.display(), %error, "a file of the old storage location could not be deleted");
            left.push(path);
        };
        unreadable.into_iter().for_each(|(path, error)| failed(path, error));

        let mut deleted = 0;
        report(deleted);
        for (path, bytes) in files {
            match remove_file(&path) {
                Ok(()) => {
                    deleted += bytes;
                    report(deleted);
                }
                Err(error) => failed(path, error),
            }
        }

        // Children come before their parents. A folder that still holds something is not worth a record of its own.
        for path in folders.into_iter().chain(self.when_empty.clone()) {
            match std::fs::remove_dir(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {
                    // Something else in the application's own folder is what it is kept for. In one of the others it is
                    // a file that was left, or one that arrived meanwhile.
                    if self.when_empty.as_ref() != Some(&path) {
                        left.push(path);
                    }
                }
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "a folder of the old storage location could not be deleted");
                    left.push(path);
                }
            }
        }

        tracing::info!(bytes = deleted, total, left = left.len(), "deleted the files of an old storage location");
        left
    }
}

/// What a walk over the targets found.
#[derive(Debug, Default)]
struct Found {
    /// Every file, link included, with its length.
    files: Vec<(PathBuf, u64)>,
    /// Every folder, children before their parents.
    folders: Vec<PathBuf>,
    /// What could not be read, and why.
    unreadable: Vec<(PathBuf, io::Error)>,
    /// The sum of the files' lengths.
    total: u64,
}

impl Found {
    /// Adds `path` and everything under it.
    // Not `rust-sak`'s `list_path`, which fails the whole listing over one folder it cannot read: here that folder is
    // left and the rest is deleted.
    fn add(&mut self, path: &Path) {
        let metadata = match path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(error) => return self.unreadable.push((path.to_path_buf(), error)),
        };
        if !metadata.is_dir() {
            self.total = self.total.saturating_add(metadata.len());
            return self.files.push((path.to_path_buf(), metadata.len()));
        }

        match std::fs::read_dir(path).and_then(Iterator::collect::<io::Result<Vec<_>>>) {
            Ok(entries) => entries.iter().for_each(|entry| self.add(&entry.path())),
            Err(error) => self.unreadable.push((path.to_path_buf(), error)),
        }
        self.folders.push(path.to_path_buf());
    }
}

/// Removes a file or a link. One that is already gone is removed.
fn remove_file(path: &Path) -> io::Result<()> {
    let removed = std::fs::remove_file(path);
    // On Windows a link to a folder is removed as a folder, which removes the link alone.
    #[cfg(windows)]
    let removed = removed.or_else(|error| if path.is_symlink() { std::fs::remove_dir(path) } else { Err(error) });

    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}
