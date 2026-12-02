//! When each model artifact was last used, kept in `model-usage.json` beside the other files this application owns.
//!
//! # One writer, so the map in memory is the record
//!
//! The single-instance claim (`instance.rs`) means at most one process is past initialization, and that process holds
//! one [`Usage`] per configuration directory. So the map loaded on first use is authoritative for the life of the
//! process: every change goes through it, and the file is only ever the map written out. There is no read-modify-write
//! of the file to race.
//!
//! # Per artifact, not per model
//!
//! `{"up_kyoto_4x_fp32": 1764672000, ...}`, Unix seconds. The record then does not depend on how artifacts are grouped
//! into models, and a model's last use is the latest of its artifacts'.
//!
//! # Outside `models/`
//!
//! The installer empties a model's folder of everything it did not put there, so a record inside would be erased by a
//! reinstall. At the root of the configuration directory it survives a model being replaced by a newer published
//! version, and the folder scan has nothing to step around.
//!
//! # Throttled
//!
//! A run dragging a slider acquires the same sessions dozens of times a minute, and a sweep that counts in days and a
//! label that says "3 days ago" need nothing finer than an hour. So a use is written only when the stored one is more
//! than an hour old, and what is reported can be up to an hour behind.

use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::task::lock;

/// The file the record is kept in, at the root of the configuration directory.
pub(crate) const USAGE_FILE: &str = "model-usage.json";

/// How old a recorded use must be before a new one is written over it.
pub(crate) const THROTTLE: Duration = Duration::from_secs(60 * 60);

/// What tells the record the time. A parameter so a test can move it by hours without waiting them out.
pub(crate) type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// The last-used record of one configuration directory.
pub(crate) struct Usage {
    /// `<config_dir>/model-usage.json`.
    path: PathBuf,
    /// The record, by artifact name, in Unix seconds. `None` until first used, when it is read from the file.
    map: Mutex<Option<BTreeMap<String, u64>>>,
    /// Held for the length of a write, so two writes cannot land out of order: each snapshots the map under it, so the
    /// last to land is the latest.
    writing: Mutex<()>,
    /// Where the time comes from.
    clock: Clock,
    /// How many writes reached the file. Test-only.
    #[cfg(test)]
    writes: std::sync::atomic::AtomicUsize,
}

impl std::fmt::Debug for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Usage").field("path", &self.path).finish_non_exhaustive()
    }
}

/// `time` in Unix seconds, or 0 for a time before the epoch.
fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

impl Usage {
    /// The record kept in `config_dir`, read on first use, telling the time by the system clock.
    pub(crate) fn new(config_dir: &Path) -> Self {
        Self::with_clock(config_dir, Arc::new(SystemTime::now))
    }

    /// The record kept in `config_dir`, telling the time by `clock`.
    pub(crate) fn with_clock(config_dir: &Path, clock: Clock) -> Self {
        Self {
            path: config_dir.join(USAGE_FILE),
            map: Mutex::new(None),
            writing: Mutex::new(()),
            clock,
            #[cfg(test)]
            writes: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// The time now, by this record's clock.
    pub(crate) fn now(&self) -> SystemTime {
        (self.clock)()
    }

    /// Whether [`touch`](Self::touch) of `artifact` might write: the record has not been read yet, or the stored use
    /// is more than [`THROTTLE`] old. Reads nothing from disk, so a caller on an async thread can ask it and skip the
    /// blocking hop for the dozens of acquisitions an hour that would write nothing.
    pub(crate) fn wants_touch(&self, artifact: &str) -> bool {
        let now = seconds(self.now());

        match lock(&self.map).as_ref() {
            None => true,
            Some(map) => map.get(artifact).is_none_or(|&used| stale(used, now)),
        }
    }

    /// Records `artifact` as used now, and writes the record if the stored use was more than [`THROTTLE`] old. Blocks
    /// on the file.
    ///
    /// Never fails: a run must not fail because its use could not be recorded. A failure is logged as a warning, and
    /// the stored time goes back to what it was, so the next use tries again rather than waiting out the hour.
    pub(crate) fn touch(&self, artifact: &str) {
        let now = seconds(self.now());

        let previous = {
            let mut guard = self.loaded();
            let map = guard.as_mut().expect("loaded");
            let previous = map.get(artifact).copied();
            if previous.is_some_and(|used| !stale(used, now)) {
                return;
            }
            map.insert(artifact.to_string(), now);
            previous
        };

        if let Err(error) = self.write() {
            tracing::warn!(path = %self.path.display(), %artifact, %error, "the model's last use could not be recorded");

            let mut guard = lock(&self.map);
            let map = guard.as_mut().expect("loaded");
            // Only where nothing has moved it since: a later touch that wrote its own time keeps it.
            if map.get(artifact) == Some(&now) {
                match previous {
                    Some(used) => map.insert(artifact.to_string(), used),
                    None => map.remove(artifact),
                };
            }
        }
    }

    /// Records every one of `artifacts` that has no recorded use as used now, and writes the record once. Blocks on
    /// the file.
    ///
    /// # Errors
    ///
    /// Returns the I/O error of the write. The times stay recorded in memory, and are written by the next write.
    pub(crate) fn seed<'a>(&self, artifacts: impl IntoIterator<Item = &'a str>) -> io::Result<()> {
        let now = seconds(self.now());

        let added = {
            let mut guard = self.loaded();
            let map = guard.as_mut().expect("loaded");
            let mut added = false;
            for artifact in artifacts {
                if !map.contains_key(artifact) {
                    map.insert(artifact.to_string(), now);
                    added = true;
                }
            }
            added
        };

        if added { self.write() } else { Ok(()) }
    }

    /// Drops the recorded use of every artifact `owned` accepts, and writes the record if any went. Blocks on the file.
    ///
    /// # Errors
    ///
    /// Returns the I/O error of the write. The entries stay dropped in memory, and are written by the next write.
    pub(crate) fn forget(&self, owned: impl Fn(&str) -> bool) -> io::Result<()> {
        let removed = {
            let mut guard = self.loaded();
            let map = guard.as_mut().expect("loaded");
            let before = map.len();
            map.retain(|artifact, _| !owned(artifact));
            map.len() != before
        };

        if removed { self.write() } else { Ok(()) }
    }

    /// The latest recorded use among the artifacts `owned` accepts, or `None` where none has one. Reads the file on
    /// first use.
    pub(crate) fn last_used(&self, owned: impl Fn(&str) -> bool) -> Option<SystemTime> {
        let guard = self.loaded();
        let map = guard.as_ref().expect("loaded");

        map.iter()
            .filter(|(artifact, _)| owned(artifact))
            .map(|(_, &used)| used)
            .max()
            .map(|used| UNIX_EPOCH + Duration::from_secs(used))
    }

    /// The map, read from the file first if this is its first use.
    fn loaded(&self) -> std::sync::MutexGuard<'_, Option<BTreeMap<String, u64>>> {
        let mut guard = lock(&self.map);
        if guard.is_none() {
            *guard = Some(self.read());
        }
        guard
    }

    /// The record on disk, read leniently: a missing file, or one that is not a JSON object, is empty; an entry whose
    /// value is not a non-negative integer is dropped; a time later than now reads as now.
    fn read(&self) -> BTreeMap<String, u64> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return BTreeMap::new(),
            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "the models' last-use record could not be read");
                return BTreeMap::new();
            }
        };

        let Ok(serde_json::Value::Object(entries)) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            tracing::warn!(path = %self.path.display(), "the models' last-use record is not a JSON object; starting afresh");
            return BTreeMap::new();
        };

        // A clock that jumped back, or a record copied from another machine, cannot make a model look used in the
        // future and so never sweepable.
        let now = seconds(self.now());
        entries
            .into_iter()
            .filter_map(|(artifact, used)| used.as_u64().map(|used| (artifact, used.min(now))))
            .collect()
    }

    /// Writes the map as it stands, atomically: to a temporary file beside the record, then renamed over it.
    fn write(&self) -> io::Result<()> {
        let _writing = lock(&self.writing);

        // Snapshotted under the write lock, so of two writes the later one carries every change the earlier did.
        let json = {
            let guard = lock(&self.map);
            serde_json::to_vec_pretty(guard.as_ref().unwrap_or(&BTreeMap::new())).map_err(io::Error::other)?
        };

        // Beside the record, not in the system temporary directory: a rename across filesystems fails.
        let dir = self.path.parent().unwrap_or(Path::new("."));
        let mut temp = rust_sak::fs::mk_temp_file_in(dir, ".model-usage-").map_err(io::Error::other)?;
        temp.write_all(&json)?;
        temp.sync_all()?;
        temp.into_inner().persist(&self.path).map_err(|error| error.error)?;

        #[cfg(test)]
        self.writes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

        Ok(())
    }

    /// How many writes reached the file. Test-only.
    #[cfg(test)]
    pub(crate) fn writes(&self) -> usize {
        self.writes.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Whether a use stored at `used` is old enough at `now` to be written over.
fn stale(used: u64, now: u64) -> bool {
    now.saturating_sub(used) > THROTTLE.as_secs()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A clock a test moves by hand, starting at a fixed day.
    #[derive(Clone)]
    pub(crate) struct Hands(pub(crate) Arc<AtomicU64>);

    impl Hands {
        /// A clock reading 2026-12-02 00:00 UTC.
        pub(crate) fn new() -> Self {
            Self(Arc::new(AtomicU64::new(1_796_169_600)))
        }

        /// The clock to hand a record.
        pub(crate) fn clock(&self) -> Clock {
            let hands = Arc::clone(&self.0);
            Arc::new(move || UNIX_EPOCH + Duration::from_secs(hands.load(Ordering::SeqCst)))
        }

        /// Moves the clock forward by `by`.
        pub(crate) fn advance(&self, by: Duration) {
            self.0.fetch_add(by.as_secs(), Ordering::SeqCst);
        }

        /// The time the clock reads.
        pub(crate) fn now(&self) -> SystemTime {
            UNIX_EPOCH + Duration::from_secs(self.0.load(Ordering::SeqCst))
        }
    }

    fn record(dir: &Path) -> (Usage, Hands) {
        let hands = Hands::new();
        (Usage::with_clock(dir, hands.clock()), hands)
    }

    fn on_disk(dir: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join(USAGE_FILE)).unwrap()).unwrap()
    }

    #[test]
    fn a_recorded_use_survives_into_a_new_record() {
        let dir = tempfile::tempdir().unwrap();
        let (usage, hands) = record(dir.path());

        usage.touch("up_kyoto_4x_fp32");
        assert_eq!(on_disk(dir.path())["up_kyoto_4x_fp32"], seconds(hands.now()));

        let reopened = Usage::with_clock(dir.path(), hands.clock());
        assert_eq!(reopened.last_used(|artifact| artifact.starts_with("up_kyoto_")), Some(hands.now()));
    }

    #[test]
    fn a_record_that_is_not_an_object_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        for content in ["[1, 2]", "\"text\"", "not json at all", ""] {
            std::fs::write(dir.path().join(USAGE_FILE), content).unwrap();
            let (usage, _) = record(dir.path());

            assert_eq!(usage.last_used(|_| true), None, "{content:?}");
        }
    }

    #[test]
    fn an_unreadable_entry_is_dropped_and_the_others_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(USAGE_FILE),
            r#"{"up_kyoto_4x_fp32": 1700000000, "dn_stockholm_fp32": "yesterday", "sh_moscow_fp32": -5, "la_paris_fp32": 1.5}"#,
        )
        .unwrap();
        let (usage, _) = record(dir.path());

        assert_eq!(
            usage.last_used(|artifact| artifact.starts_with("up_kyoto_")),
            Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        );
        for unreadable in ["dn_", "sh_", "la_"] {
            assert_eq!(usage.last_used(|artifact| artifact.starts_with(unreadable)), None, "{unreadable}");
        }
    }

    #[test]
    fn a_use_recorded_in_the_future_reads_as_now() {
        let dir = tempfile::tempdir().unwrap();
        let (usage, hands) = record(dir.path());
        let tomorrow = seconds(hands.now()) + 24 * 60 * 60;
        std::fs::write(dir.path().join(USAGE_FILE), format!(r#"{{"up_kyoto_4x_fp32": {tomorrow}}}"#)).unwrap();

        assert_eq!(usage.last_used(|_| true), Some(hands.now()));
    }

    #[test]
    fn uses_within_an_hour_write_once_and_one_after_it_writes_again() {
        let dir = tempfile::tempdir().unwrap();
        let (usage, hands) = record(dir.path());

        usage.touch("up_kyoto_4x_fp32");
        hands.advance(Duration::from_secs(30 * 60));
        assert!(!usage.wants_touch("up_kyoto_4x_fp32"));
        usage.touch("up_kyoto_4x_fp32");
        assert_eq!(usage.writes(), 1, "a second use within the hour wrote again");

        hands.advance(Duration::from_secs(31 * 60));
        assert!(usage.wants_touch("up_kyoto_4x_fp32"));
        usage.touch("up_kyoto_4x_fp32");
        assert_eq!(usage.writes(), 2, "a use over an hour after the recorded one did not write");
        assert_eq!(on_disk(dir.path())["up_kyoto_4x_fp32"], seconds(hands.now()));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_is_retried_on_the_next_use() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("config");
        std::fs::create_dir(&dir).unwrap();
        let (usage, _) = record(&dir);

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (log, ()) = crate::logging::records_of_blocking("warn", || usage.touch("up_kyoto_4x_fp32"));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(log.contains("the model's last use could not be recorded"), "no warning:\n{log}");
        assert!(log.contains(&dir.join(USAGE_FILE).display().to_string()), "the warning names no path:\n{log}");
        assert_eq!(usage.writes(), 0);
        assert!(
            usage.wants_touch("up_kyoto_4x_fp32"),
            "the failed use was kept, so the next one waits out the hour"
        );

        usage.touch("up_kyoto_4x_fp32");
        assert_eq!(usage.writes(), 1, "the next use did not retry");
    }

    #[test]
    fn forget_drops_only_the_artifacts_it_is_given() {
        let dir = tempfile::tempdir().unwrap();
        let (usage, hands) = record(dir.path());
        usage.touch("up_kyoto_4x_fp32");
        usage.touch("up_kyoto_2x_fp32");
        usage.touch("up_tokyo_4x_fp32");

        usage.forget(|artifact| artifact.starts_with("up_kyoto_")).unwrap();

        assert_eq!(usage.last_used(|artifact| artifact.starts_with("up_kyoto_")), None);
        assert_eq!(usage.last_used(|artifact| artifact.starts_with("up_tokyo_")), Some(hands.now()));
        let stored = on_disk(dir.path());
        assert_eq!(stored.as_object().unwrap().keys().collect::<Vec<_>>(), ["up_tokyo_4x_fp32"]);
    }

    #[test]
    fn seed_dates_only_what_has_no_use_and_writes_once() {
        let dir = tempfile::tempdir().unwrap();
        let (usage, hands) = record(dir.path());
        usage.touch("up_kyoto_4x_fp32");
        let kyoto = hands.now();
        hands.advance(Duration::from_secs(5 * 24 * 60 * 60));

        usage.seed(["up_kyoto_4x_fp32", "dn_stockholm_fp32", "sh_moscow_fp32"]).unwrap();

        assert_eq!(usage.writes(), 2);
        assert_eq!(usage.last_used(|artifact| artifact.starts_with("up_kyoto_")), Some(kyoto));
        assert_eq!(usage.last_used(|artifact| artifact.starts_with("dn_stockholm_")), Some(hands.now()));
    }

    #[test]
    fn the_latest_artifact_is_the_models_last_use() {
        let dir = tempfile::tempdir().unwrap();
        let (usage, hands) = record(dir.path());
        usage.touch("up_kyoto_4x_fp32");
        hands.advance(Duration::from_secs(3 * 60 * 60));
        usage.touch("up_kyoto_2x_fp16");

        assert_eq!(usage.last_used(|artifact| artifact.starts_with("up_kyoto_")), Some(hands.now()));
    }

    #[test]
    fn the_record_sits_outside_the_models_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (usage, _) = record(dir.path());
        usage.touch("up_kyoto_4x_fp32");

        // A reinstall empties `models/<artifact>/` of what it did not put there; the record is not in there to empty.
        assert!(dir.path().join(USAGE_FILE).is_file());
        assert!(!dir.path().join(USAGE_FILE).starts_with(dir.path().join(crate::deps::model::paths::MODELS_DIR)));
    }
}
