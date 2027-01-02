//! Changing the storage location of an initialized application, and finishing the deletion at a later launch.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::delete::{OnDeleted, Targets};
use super::dirs::{Place, same_folder};
use super::record::{Pending, Record};
use super::{Location, check, recordable};
use crate::error::LocationError;
use crate::sessions::SessionCache;
use crate::storage::Usage;
use crate::task::spawn_blocking;
use crate::{Opai, cache, instance};

/// How long a change waits for the run cache's queued writes before deleting the cache.
const SETTLE: Duration = Duration::from_secs(10);

impl Opai {
    /// The storage location this application is using.
    pub fn location(&self) -> &Location {
        &self.inner.place.location
    }

    /// The bytes [`change_location`](Self::change_location) would delete: everything the application keeps in its
    /// storage location, the folder shared with other applications included.
    ///
    /// # Errors
    ///
    /// Returns [`LocationError::Io`] naming the file or folder that could not be read.
    pub async fn stored_bytes(&self) -> Result<u64, LocationError> {
        let dirs = self.inner.place.dirs.clone();
        spawn_blocking::<_, LocationError, _>(move || {
            let (own, shared) = (Targets::own(&dirs).bytes(), Targets::shared(&dirs).bytes());
            own.and_then(|own| Ok(own + shared?))
                .map_err(|(path, source)| LocationError::Io { path, source })
        })
        .await?
    }

    /// Changes the storage location to `parent`, or to the default one where it is `None`, and deletes what the old one
    /// held: the models, what was compiled from them, the run cache, and the whole `io.vinicius.ai` folder with the
    /// runtime, which in the default location other applications share.
    ///
    /// The new location is recorded before the first file is deleted, and used by the next launch: nothing is moved,
    /// and this process keeps the old one. **Restart the application after this returns.** A request for a model made
    /// after the record was written waits and never completes, so that nothing is installed into the old location again.
    ///
    /// A file that cannot be deleted, such as a loaded library on Windows, does not fail the change. The next
    /// initialization deletes it. So does it finish a deletion the process did not live to complete. Dropping the
    /// returned future stops neither.
    ///
    /// # Errors
    ///
    /// Each of these with nothing recorded or deleted: as [`check_location`](crate::check_location);
    /// [`LocationError::AlreadyInUse`] for the location in use, however its path is spelled; [`LocationError::InUse`]
    /// while a run is under way or a model is in use or being installed; [`LocationError::Changing`] where a change was already made; and
    /// [`LocationError::Io`] where the new folders could not be created or the choice recorded.
    pub async fn change_location(
        &self,
        parent: Option<&Path>,
        on_progress: Option<OnDeleted>,
    ) -> Result<(), LocationError> {
        let opai = self.clone();
        let parent = parent.map(Path::to_path_buf);
        spawn_blocking::<_, LocationError, _>(move || {
            let inner = &opai.inner;
            let in_use = InUse { sessions: inner.sessions.cache(), usage: &inner.usage, changing: &inner.changing };
            change(&inner.place, &in_use, parent.as_deref(), on_progress.as_ref())
        })
        .await?
    }
}

/// What an initialized application has working in its storage location, which a change has to stop.
pub(super) struct InUse<'a, S, E> {
    pub(super) sessions: &'a SessionCache<S, E>,
    pub(super) usage: &'a Usage,
    /// Set once a change is under way, and stays set where it was recorded.
    pub(super) changing: &'a AtomicBool,
}

/// [`Opai::change_location`]'s body, against any session cache. Blocks.
// One closure on one thread rather than a step per `await`: a caller that stops waiting cannot leave the change recorded
// with the models' door open again.
pub(super) fn change<S, E>(
    old: &Place,
    in_use: &InUse<'_, S, E>,
    parent: Option<&Path>,
    on_progress: Option<&OnDeleted>,
) -> Result<(), LocationError> {
    if in_use.changing.swap(true, Ordering::SeqCst) {
        return Err(LocationError::Changing);
    }

    let recorded = record_change(old, in_use.sessions, parent);
    let (new, written) = recorded.inspect_err(|_| in_use.changing.store(false, Ordering::SeqCst))?;

    // A use recorded on its own thread would otherwise put the record back after it was deleted.
    in_use.usage.close();

    // So that the cache's store is not written to while it is deleted.
    if !cache::settle(SETTLE) {
        tracing::warn!(timeout = ?SETTLE, "results are still being written to the run cache that is being deleted");
    }

    let left = Targets::unused(&old.dirs, &new.dirs, true).delete(on_progress);

    // The record as it is now, or the one written above where it cannot be read: never an empty one, which would be the
    // default location. One that cannot be updated only has the next launch look for files that are gone.
    let mut record = Record::read(&old.dirs.home).ok().flatten().unwrap_or(written);
    if left.is_empty() {
        record.pending.retain(|pending| !same_folder(&pending.parent, old.location.parent()));
    } else if !left.iter().any(|path| path.starts_with(&old.dirs.root)) {
        // Nothing of ours is left in the shared folder, so what is there at the next launch is another application's.
        for pending in &mut record.pending {
            pending.shared_attempted |= same_folder(&pending.parent, old.location.parent());
        }
    }
    save(&record, &old.dirs.home);

    Ok(())
}

/// The steps of a change that can refuse it: checks `parent`, reserves every model, creates the new folders, and
/// records the new location with the old one as still to be deleted. Returns the new location and what was recorded. The
/// reservation outlives a success.
fn record_change<S, E>(
    old: &Place,
    sessions: &SessionCache<S, E>,
    parent: Option<&Path>,
) -> Result<(Place, Record), LocationError> {
    let parent = parent.unwrap_or(old.base.parent());
    let location = check::check(&old.base, Some(old.location.parent()), parent)?;
    if same_folder(location.parent(), old.location.parent()) {
        return Err(LocationError::AlreadyInUse { path: parent.to_path_buf() });
    }

    // Dropped with any error below, and work goes on.
    let reservation = sessions.reserve_all().map_err(|_| LocationError::InUse)?;

    let new = old.base.place(location);
    new.create()?;

    let earlier = Record::read(&old.dirs.home).ok().flatten().unwrap_or_default();
    let mut pending = earlier.pending;
    pending.retain(|pending| {
        ![&old.location, &new.location]
            .iter()
            .any(|location| same_folder(&pending.parent, location.parent()))
    });
    pending.push(Pending { parent: old.location.parent().to_path_buf(), shared_attempted: false });
    let record = Record { location: recordable(&new.location), pending };
    record.write(&old.dirs.home)?;
    tracing::info!(
        from = %old.location.parent().display(),
        to = %new.location.parent().display(),
        "storage location changed"
    );

    // Never given up: a request let through now would install into the folder being deleted. The process is expected to
    // restart.
    std::mem::forget(reservation);

    Ok((new, record))
}

/// Deletes what earlier changes left behind, for an initialization that holds its claims on `place` and has not loaded
/// the runtime. `app` is what those claims were recorded under. Blocks.
///
/// Never fails: what cannot be deleted is logged and, where it is the application's own, tried again at the next launch.
/// The default location's dependency root is tried once only, because another application may have installed into it
/// since.
pub(crate) fn finish_pending(place: &Place, app: &str) {
    let home = &place.dirs.home;
    // An unreadable record never gets here: the location would not have been resolved.
    let Ok(Some(mut record)) = Record::read(home) else { return };
    if record.pending.is_empty() {
        return;
    }

    let mut index = 0;
    while let Some(pending) = record.pending.get(index).cloned() {
        // Moved back to: what is there is in use again.
        if same_folder(&pending.parent, place.location.parent()) {
            record.pending.remove(index);
            continue;
        }

        let old = place.base.place(place.base.location(&pending.parent));
        let once = old.location.is_default();
        let mut shared = !(once && pending.shared_attempted);
        if once && shared {
            // Recorded before the attempt, so one that is killed is not repeated. Without the record there is none.
            record.pending[index].shared_attempted = true;
            shared = save(&record, home);
            record.pending[index].shared_attempted = shared;
        }

        let unmarked = once && !record.pending[index].shared_attempted;
        if finish(&old, place, app, shared) && !unmarked {
            record.pending.remove(index);
        } else {
            index += 1;
        }
    }

    save(&record, home);
}

/// Deletes what is left in `old`, and returns whether nothing of the application's own is.
fn finish(old: &Place, place: &Place, app: &str, shared: bool) -> bool {
    // A drive that is not connected still holds its files.
    if !old.location.parent().is_dir() {
        return false;
    }

    // Another user may have chosen the folder since, and be running from it.
    let claims_apart = !same_folder(&old.dirs.data, &old.dirs.home) && !same_folder(&old.dirs.data, &place.dirs.data);
    let _claim = if claims_apart && old.dirs.data.is_dir() {
        match instance::claim(&old.dirs.data, app) {
            Ok(claim) => Some(claim),
            Err(error) => {
                tracing::warn!(path = %old.dirs.data.display(), %error, "an old storage location is not free to delete");
                return false;
            }
        }
    } else {
        None
    };

    let left = Targets::unused(&old.dirs, &place.dirs, shared).delete(None);
    left.iter().all(|path| old.location.is_default() && path.starts_with(&old.dirs.root))
}

/// Writes `record`, and returns whether that worked. A failure is logged.
fn save(record: &Record, home: &Path) -> bool {
    record
        .write(home)
        .inspect_err(|error| tracing::warn!(%error, "the record of the storage location could not be updated"))
        .is_ok()
}
