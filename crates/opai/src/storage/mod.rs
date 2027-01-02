//! How much disk this application uses, and getting it back: the run cache's size and a clear, the installed models
//! grouped as the catalogue names them, when each was last used, deleting one, and sweeping the unused ones.
//!
//! # Why here, and not in a front end
//!
//! The command-line application uses the same `models/` folder as the GUI. A last-use record only the GUI kept would
//! have an age-based sweep delete a model the command line runs every day, so the record is written where every run
//! passes — the session acquisition — and everything that reads it lives beside it.
//!
//! # What makes a delete safe
//!
//! The single-instance claim makes this process the only one past initialization, so the only runs that can be using a
//! model are this process's own, and the session cache knows all of them. A delete reserves the model there — refused
//! while a run holds a session of it or one of its artifacts is being installed or built, its idle sessions released,
//! and any request for it held at the door until the files are gone. See `SessionCache::reserve`.
//!
//! # What `opai` does not decide
//!
//! When the sweep runs and with what age. Those are a front end's preferences: the GUI calls
//! [`Opai::sweep_models`] once after setup with the user's setting, and the command line never calls it.

mod installed;
mod size;
pub(crate) mod usage;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::Opai;
use crate::cache::CacheMode;
use crate::error::StorageError;
use crate::models::{Family, VariantEntry};
use crate::sessions::SessionCache;
use crate::task::spawn_blocking;

use installed::{Found, folder_prefix};
pub(crate) use size::bytes_under;
pub(crate) use usage::Usage;

/// How much disk the run cache uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CacheUsage {
    /// What is backing the cache, as [`Opai::cache_mode`] reports it.
    pub mode: CacheMode,
    /// The bytes its files take on disk, or `None` where the cache is not on disk: in memory, or no cache at all.
    pub bytes: Option<u64>,
}

/// One model of the catalogue — a family and a codename, such as Upscale and Kyoto — as a storage request names it.
///
/// A model rather than an artifact: Kyoto is installed as several artifacts, one per native scale and precision, and
/// a user deletes Kyoto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModelRef {
    /// The family the model belongs to.
    pub family: Family,
    /// The model's codename, as [`VariantEntry::codename`](crate::VariantEntry::codename) spells it: `kyoto`.
    pub codename: &'static str,
}

/// One catalogue model with something on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InstalledModel {
    /// The family the model belongs to.
    pub family: Family,
    /// The model's codename: `kyoto`.
    pub codename: &'static str,
    /// The model's display name, as the catalogue gives it: `Kyoto`.
    pub label: &'static str,
    /// Everything of the model on disk, in bytes: every installed artifact at every scale, precision and graph,
    /// whatever an execution provider compiled from them, and any partial download waiting to be resumed.
    pub bytes: u64,
    /// When the model was last used by a run, from any front end, or `None` where no use has been recorded.
    ///
    /// Up to an hour behind the latest use: a use is recorded at most once an hour per artifact.
    pub last_used: Option<SystemTime>,
}

impl InstalledModel {
    /// The model this entry is about, to hand to [`Opai::delete_model`].
    pub const fn model(&self) -> ModelRef {
        ModelRef { family: self.family, codename: self.codename }
    }
}

/// What deleting a model gave back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Deleted {
    /// The bytes the model's folders held.
    pub bytes: u64,
}

/// What a sweep did.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Swept {
    /// Every model the sweep deleted, with the bytes each one held.
    pub deleted: Vec<(ModelRef, u64)>,
    /// Every model old enough to delete that the sweep left on disk, and why.
    pub skipped: Vec<(ModelRef, Skipped)>,
}

/// Why a sweep left a model it would have deleted.
#[derive(Debug)]
#[non_exhaustive]
pub enum Skipped {
    /// A run held one of its sessions, or one of its artifacts was being installed or built.
    InUse,
    /// Removing it failed. Some of its folders may be gone; the error names the path that could not be removed.
    Failed(crate::error::StorageError),
}

impl Opai {
    /// How much disk the run cache uses, beside what is backing it.
    ///
    /// [`CacheUsage::bytes`] is the size of the cache's files on disk, and `None` where the cache is kept in memory or
    /// there is none. Measured on a blocking thread.
    pub async fn cache_usage(&self) -> CacheUsage {
        let cache = self.inner.cache.clone();
        let mode = cache.mode();

        // A runtime shutting down mid-measurement has no figure to give.
        spawn_blocking::<_, StorageError, _>(move || cache.usage())
            .await
            .unwrap_or(CacheUsage { mode, bytes: None })
    }

    /// Empties the run cache. Nothing stored before this is served again, and the disk space it held is returned now.
    ///
    /// A run in progress is not disturbed: it completes, and what it stores after this is kept as an ordinary new
    /// entry. Compacting a large cache excludes the cache's readers while it runs, on a blocking thread.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Cache`] where the cache could not be emptied, which affects no run.
    pub async fn clear_cache(&self) -> Result<(), StorageError> {
        let cache = self.inner.cache.clone();

        spawn_blocking::<_, StorageError, _>(move || cache.clear()).await?
    }

    /// The models installed on disk, one entry per catalogue model, in catalogue order: families in the order
    /// [`catalogue`](crate::catalogue) lists them, then their variants in theirs.
    ///
    /// An entry covers every installed artifact of the model and whatever an execution provider compiled from them, and
    /// a model is listed when any of that is on disk. A folder no catalogue model claims is neither listed nor touched.
    /// This reads the disk only: it needs no network and installs, verifies and changes nothing.
    ///
    /// The walk runs on a blocking thread, so this can be awaited from any runtime worker.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Io`] naming the folder that could not be read or measured.
    pub async fn installed_models(&self) -> Result<Vec<InstalledModel>, StorageError> {
        let config_dir = self.inner.place.dirs.data.clone();
        let usage = Arc::clone(&self.inner.usage);

        spawn_blocking::<_, StorageError, _>(move || installed_models(&config_dir, &usage)).await?
    }

    /// Deletes `model` from disk: every installed artifact of it, everything an execution provider compiled from them,
    /// and its recorded uses. Returns the bytes freed.
    ///
    /// Whether a front end uses the model by default does not protect it; a deleted model installs again the next time
    /// a run needs it.
    ///
    /// Refused while the model is in use: while a run holds one of its sessions, or one of its artifacts is being
    /// installed or its session built. A session of it that is loaded but idle is released first, and the delete goes
    /// ahead. A run that asks for the model while it is being deleted waits for the delete to finish, then installs it
    /// again.
    ///
    /// The `models/<artifact>.lock` files are left: they are empty, and the installer reuses them.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::UnknownModel`] where `model` is not in the catalogue, [`StorageError::NotInstalled`]
    /// where nothing of it is on disk and [`StorageError::InUse`] where it is in use, each having changed nothing; and
    /// [`StorageError::Io`] naming the path that could not be removed, in which case some folders may be gone and the
    /// model's recorded uses are kept.
    pub async fn delete_model(&self, model: ModelRef) -> Result<Deleted, StorageError> {
        delete(&self.inner.place.dirs.data, self.inner.sessions.cache(), &self.inner.usage, model).await
    }

    /// Deletes every installed model whose last use is older than `max_age`, skipping the ones in use.
    ///
    /// A model with no recorded use is dated now and kept, so a model installed before uses were recorded is deleted
    /// only after a full `max_age` with no use — and the first sweep after upgrading deletes nothing. A model that cannot
    /// be removed is reported and the sweep goes on to the next.
    ///
    /// Never run by this library on its own: when to sweep, and with what age, is the calling front end's decision.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Io`] where the installed models could not be listed, before anything was deleted. A
    /// failure to delete one model is not an error of the sweep: it is reported in [`Swept::skipped`].
    pub async fn sweep_models(&self, max_age: Duration) -> Result<Swept, StorageError> {
        sweep(&self.inner.place.dirs.data, self.inner.sessions.cache(), &self.inner.usage, max_age).await
    }
}

/// [`Opai::installed_models`]'s body, on the calling thread.
fn installed_models(config_dir: &Path, usage: &Usage) -> Result<Vec<InstalledModel>, StorageError> {
    let found = installed::scan(config_dir)?;

    found
        .into_iter()
        .map(|found| {
            Ok(InstalledModel {
                family: found.model.family,
                codename: found.model.codename,
                label: found.label,
                bytes: installed::measure(&found.folders)?,
                last_used: last_used(usage, found.model),
            })
        })
        .collect()
}

/// [`Opai::delete_model`]'s body, against any session cache.
pub(crate) async fn delete<S, E>(
    config_dir: &Path,
    cache: &SessionCache<S, E>,
    usage: &Arc<Usage>,
    model: ModelRef,
) -> Result<Deleted, StorageError> {
    let entry = VariantEntry::published(model.family, model.codename)
        .map_err(|_| StorageError::UnknownModel { family: model.family, codename: model.codename.to_string() })?;

    let dir = config_dir.to_path_buf();
    let found = spawn_blocking::<_, StorageError, _>(move || installed::scan_one(&dir, model, entry.label))
        .await??
        .ok_or(StorageError::NotInstalled)?;

    remove(config_dir, cache, usage, found).await
}

/// [`Opai::sweep_models`]'s body, against any session cache.
pub(crate) async fn sweep<S, E>(
    config_dir: &Path,
    cache: &SessionCache<S, E>,
    usage: &Arc<Usage>,
    max_age: Duration,
) -> Result<Swept, StorageError> {
    let dir = config_dir.to_path_buf();
    let reading = Arc::clone(usage);
    let listed = spawn_blocking::<_, StorageError, _>(move || {
        let found = installed::scan(&dir)?;

        let listed: Vec<(Found, Option<SystemTime>)> = found
            .into_iter()
            .map(|found| {
                let last_used = last_used(&reading, found.model);
                (found, last_used)
            })
            .collect();

        // Every artifact of every model with no recorded use starts its clock now, in one write.
        let unrecorded: Vec<String> = listed
            .iter()
            .filter(|(_, last_used)| last_used.is_none())
            .flat_map(|(found, _)| found.folders.iter().filter_map(|folder| folder_name(folder)))
            .collect();
        if let Err(error) = reading.seed(unrecorded.iter().map(String::as_str)) {
            tracing::warn!(%error, "the unrecorded models' first use could not be recorded");
        }

        Ok::<_, StorageError>(listed)
    })
    .await??;

    // Nothing is older than a cutoff before the epoch, which a huge `max_age` makes.
    let cutoff = usage.now().checked_sub(max_age);
    let mut swept = Swept::default();
    for (found, last_used) in listed {
        let Some(last_used) = last_used else { continue };
        if !cutoff.is_some_and(|cutoff| last_used < cutoff) {
            continue;
        }

        let model = found.model;
        match remove(config_dir, cache, usage, found).await {
            Ok(deleted) => swept.deleted.push((model, deleted.bytes)),
            Err(StorageError::InUse) => swept.skipped.push((model, Skipped::InUse)),
            // Gone since the scan, by some other hand: there is nothing left to delete or to report.
            Err(StorageError::NotInstalled) => {}
            Err(error) => {
                tracing::warn!(family = %model.family.label(), codename = model.codename, %error, "an unused model could not be deleted");
                swept.skipped.push((model, Skipped::Failed(error)));
            }
        }
    }

    let bytes: u64 = swept.deleted.iter().map(|(_, bytes)| bytes).sum();
    tracing::info!(
        deleted = swept.deleted.len(),
        skipped = swept.skipped.len(),
        bytes,
        ?max_age,
        "swept the unused models"
    );

    Ok(swept)
}

/// Removes everything of `found`'s model from disk, with `cache` reserved for the model for the length of it.
///
/// The model's folders are scanned **again under the reservation**, and that scan is what is removed and measured: an
/// artifact of the model that finished installing between the caller's scan and the reservation is removed with the
/// rest rather than left behind, and the bytes reported are what the folders held at the moment they went. Nothing of
/// the model can appear on disk after the reservation, which holds every request for it at the door.
///
/// The recorded uses are forgotten only where every folder went: a model left partly on disk still reports when it
/// was last used.
async fn remove<S, E>(
    config_dir: &Path,
    cache: &SessionCache<S, E>,
    usage: &Arc<Usage>,
    found: Found,
) -> Result<Deleted, StorageError> {
    let model = found.model;
    let label = found.label;
    let prefix = folder_prefix(model);
    let reservation = cache.reserve(&prefix).map_err(|_| StorageError::InUse)?;

    let dir = config_dir.to_path_buf();
    let forgetting = Arc::clone(usage);
    let owned = prefix.clone();
    let removed = spawn_blocking::<_, StorageError, _>(move || {
        // Gone since the caller's scan: nothing is left to remove.
        let Some(current) = installed::scan_one(&dir, model, label)? else {
            return Err(StorageError::NotInstalled);
        };
        let Found { folders, .. } = current;
        let bytes = installed::measure(&folders)?;

        for folder in &folders {
            match std::fs::remove_dir_all(folder) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(io_at(folder, error)),
            }
        }

        // The files are gone either way; a record that could not be rewritten is the record's problem, not the delete's.
        if let Err(error) = forgetting.forget(&owned) {
            tracing::warn!(%error, "a deleted model's recorded uses could not be removed");
        }

        Ok((folders, bytes))
    })
    .await;

    // Held across the removal, and dropped however it ended: the requests waiting for this model go on now.
    drop(reservation);
    let (folders, bytes) = removed??;

    let artifacts: Vec<String> = folders.iter().filter_map(|folder| folder_name(folder)).collect();
    tracing::info!(
        family = %model.family.label(),
        codename = model.codename,
        artifacts = %artifacts.join(","),
        bytes,
        "deleted a model"
    );

    Ok(Deleted { bytes })
}

/// The latest recorded use of any of `model`'s artifacts.
fn last_used(usage: &Usage, model: ModelRef) -> Option<SystemTime> {
    usage.last_used(&folder_prefix(model))
}

/// The last component of `folder`, which for a model's folder is the artifact's name.
fn folder_name(folder: &Path) -> Option<String> {
    folder.file_name().and_then(|name| name.to_str()).map(str::to_string)
}

/// An I/O failure against `path`, as a storage error naming it.
fn io_at(path: &Path, source: io::Error) -> StorageError {
    StorageError::Io { path: PathBuf::from(path), source }
}

#[cfg(test)]
mod tests;
