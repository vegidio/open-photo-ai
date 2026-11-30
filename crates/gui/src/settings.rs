//! The GUI's own preferences, in `gui-settings.json` in the application's configuration directory.
//!
//! `gui_tauri` kept these in the webview's `localStorage`, which has no GPUI equivalent. They are GUI preferences - the
//! CLI takes `--autopilot` per invocation and stores nothing - so the file is this crate's, not `opai`'s. Only Autopilot
//! is stored so far; later slices add the background, the language and the rest of the Settings dialog's fields.
//!
//! Reading is tolerant: a missing file is the defaults, an unreadable or malformed one is logged and is the defaults
//! (and is left alone until the user next changes a setting), and unknown fields are ignored so a file written by a
//! newer build still loads. Writing is atomic: a temp file in the same directory is renamed over the target, so a
//! crash mid-write cannot leave a truncated file.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui_kit::{App, AppContext, Context, Global, Subscription};
use serde::{Deserialize, Serialize};

/// The file's name, inside [`opai::app_dir`].
pub const FILE: &str = "gui-settings.json";

/// What the GUI remembers between launches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether Autopilot suggests enhancements for each image. On unless the user turned it off.
    pub autopilot: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { autopilot: true }
    }
}

/// Reads the settings stored in `dir`.
///
/// # Errors
///
/// Returns the I/O error if the file exists but cannot be read, or one of kind [`io::ErrorKind::InvalidData`] if it is
/// not valid settings JSON. A missing file is not an error: it is the defaults.
pub fn read(dir: &Path) -> io::Result<Settings> {
    match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(error),
    }
}

/// [`read`], with a failure logged and answered with the defaults. The file is not touched.
pub fn load(dir: &Path) -> Settings {
    read(dir).unwrap_or_else(|error| {
        tracing::warn!(path = %dir.join(FILE).display(), %error, "could not read the GUI settings; using the defaults");
        Settings::default()
    })
}

/// Writes `settings` to `dir` atomically: serialised to a temp file beside the target, flushed to disk, then renamed
/// over it. A failure at any step leaves the previous file as it was and no temp file behind.
///
/// # Errors
///
/// Returns the I/O error of whichever step failed.
pub fn write(dir: &Path, settings: &Settings) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;

    // In `dir`, not the system temp directory: a rename across filesystems fails.
    let mut temp = rust_sak::fs::mk_temp_file_in(dir, ".gui-settings-").map_err(io::Error::other)?;
    temp.write_all(&json)?;
    temp.sync_all()?;

    // `persist` renames over the target, replacing it on every platform, and deletes the temp file if that fails.
    temp.into_inner().persist(dir.join(FILE)).map(drop).map_err(|error| error.error)
}

/// The loaded settings and where they are written, as a GPUI global.
struct Store {
    settings: Settings,
    /// `None` if the configuration directory could not be resolved: settings then live for this session only.
    dir: Option<PathBuf>,
}

impl Global for Store {}

/// Loads the settings into a global. Call once at startup, before the first window opens.
pub fn init(cx: &mut App) {
    let dir = match opai::app_dir() {
        Ok(dir) => Some(dir),
        Err(error) => {
            tracing::warn!(%error, "no configuration directory; settings will not be remembered");
            None
        }
    };
    init_in(cx, dir);
}

/// [`init`] with the directory given rather than resolved: `None` keeps the settings for this session only, which is
/// what tests use so they never write the user's file.
pub fn init_in(cx: &mut App, dir: Option<PathBuf>) {
    let settings = dir.as_deref().map(load).unwrap_or_default();

    cx.set_global(Store { settings, dir });
}

/// The current settings.
pub fn get(cx: &App) -> Settings {
    cx.global::<Store>().settings
}

/// Changes the settings with `edit` and writes them in the background.
///
/// The in-memory value is authoritative from the moment this returns: a write that fails is logged and the session
/// carries on with the new value.
pub fn update(cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    let store = cx.global_mut::<Store>();
    let before = store.settings;
    edit(&mut store.settings);

    let (settings, Some(dir)) = (store.settings, store.dir.clone()) else {
        return;
    };
    if settings == before {
        return;
    }

    let generation = next_generation();
    cx.background_spawn(async move { write_in_order(&dir, &settings, generation) }).detach();
}

/// Re-renders the view `cx` belongs to whenever the settings change, by whichever writer.
pub fn observe<V: 'static>(cx: &mut Context<V>) -> Subscription {
    cx.observe_global::<Store>(|_, cx| cx.notify())
}

/// The generation of the newest settings written so far, which also serialises the writes.
static WRITTEN: Mutex<u64> = Mutex::new(0);

/// A number for an update, greater than every earlier one's.
fn next_generation() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Writes `settings` unless a newer update has already been written, so two quick changes whose background writes
/// run out of order cannot leave the older value on disk.
fn write_in_order(dir: &Path, settings: &Settings, generation: u64) {
    let mut written = WRITTEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if generation < *written {
        return;
    }

    match write(dir, settings) {
        Ok(()) => *written = generation,
        Err(error) => {
            tracing::warn!(path = %dir.join(FILE).display(), %error, "could not save the GUI settings");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Level, Metadata, Subscriber};

    use super::*;

    /// Held by every test that reaches `load`'s warning.
    ///
    /// Tracing caches, per call site and for the whole process, whether any subscriber wants its events. A test on
    /// another thread reaching the same `warn!` with no subscriber can cache "nobody is listening" while the counting
    /// test's thread-local subscriber is live, and the warning is then skipped. Running those tests one at a time, and
    /// refreshing the cache once the counting subscriber is installed, keeps the count from depending on scheduling.
    static LOAD_WARNING: Mutex<()> = Mutex::new(());

    fn temp_dir() -> rust_sak::fs::TempDir {
        rust_sak::fs::mk_temp_dir("gui-settings-test").unwrap()
    }

    /// Counts the `warn` events emitted while it is the default subscriber.
    #[derive(Default, Clone)]
    struct Warnings(Arc<AtomicUsize>);

    impl Subscriber for Warnings {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, event: &Event<'_>) {
            if *event.metadata().level() == Level::WARN {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    #[test]
    fn a_missing_file_means_autopilot_is_on() {
        let dir = temp_dir();

        assert_eq!(read(dir.path()).unwrap(), Settings { autopilot: true });
        assert!(!dir.path().join(FILE).exists(), "reading created the file");
    }

    #[test]
    fn autopilot_off_survives_a_round_trip() {
        let dir = temp_dir();

        write(dir.path(), &Settings { autopilot: false }).unwrap();
        assert_eq!(load(dir.path()), Settings { autopilot: false });

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(json, serde_json::json!({ "autopilot": false }));
    }

    #[test]
    fn a_malformed_file_gives_the_defaults_and_a_warning() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), b"{\"autopilot\": fal").unwrap();

        assert_eq!(read(dir.path()).unwrap_err().kind(), io::ErrorKind::InvalidData);

        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let warnings = Warnings::default();
        let settings = tracing::subscriber::with_default(warnings.clone(), || {
            tracing::callsite::rebuild_interest_cache();
            load(dir.path())
        });

        assert_eq!(settings, Settings::default());
        assert_eq!(warnings.0.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"{\"autopilot\": fal", "the file was rewritten");
    }

    #[test]
    fn a_field_of_the_wrong_type_is_malformed() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": "yes"}"#).unwrap();

        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(load(dir.path()), Settings::default());
    }

    #[test]
    fn unknown_fields_are_ignored_and_absent_ones_default() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": false, "background": "particles"}"#).unwrap();
        assert_eq!(read(dir.path()).unwrap(), Settings { autopilot: false });

        std::fs::write(dir.path().join(FILE), b"{}").unwrap();
        assert_eq!(read(dir.path()).unwrap(), Settings { autopilot: true });
    }

    #[test]
    fn a_write_leaves_only_the_settings_file() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": true}"#).unwrap();

        write(dir.path(), &Settings { autopilot: false }).unwrap();

        let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(entries, [FILE]);
        assert_eq!(read(dir.path()).unwrap(), Settings { autopilot: false });
    }

    #[test]
    fn a_failed_write_leaves_the_previous_file_and_no_temp_file() {
        let dir = temp_dir();
        let target = dir.path().join(FILE);
        // A directory where the file should be: the rename over it fails on every platform.
        std::fs::create_dir(&target).unwrap();

        assert!(write(dir.path(), &Settings { autopilot: false }).is_err());

        let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(entries, [FILE]);
        assert!(target.is_dir());
    }

    #[test]
    fn an_older_update_never_overwrites_a_newer_one() {
        let dir = temp_dir();
        let newer = next_generation();
        let older = newer - 1;

        write_in_order(dir.path(), &Settings { autopilot: false }, newer);
        write_in_order(dir.path(), &Settings { autopilot: true }, older);

        assert_eq!(read(dir.path()).unwrap(), Settings { autopilot: false });
    }
}
