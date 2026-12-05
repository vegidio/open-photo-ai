//! The GUI's own preferences, in `gui-settings.json` in the application's configuration directory.
//!
//! They are GUI preferences - the CLI takes `--autopilot` per invocation and stores nothing - so the file is this
//! crate's, not `opai`'s. Autopilot, the processor, the canvas's comparison, the language, whether the window reopens
//! where it was, the canvas's background, the analytics choice, each enhancement's default model, the Autopilot
//! exclusions, each lossy export format's quality, and whether and after how many days unused models are deleted are
//! stored: every field of the Settings dialog.
//!
//! The Settings dialog edits a draft of these ([`dialog`]), which reaches this store only through [`update`] on Save.
//!
//! The file also records whether the TensorRT question was answered. That record is not a preference: it sits beside
//! [`Settings`] in [`Stored`] rather than inside it, so what the Settings dialog drafts and resets cannot clear it.
//! Both live in one file, so the answer and the record are one atomic write and a restart never finds one without the
//! other. The window's placement at the last quit is recorded the same way, beside [`Settings`] (see [`window`]).
//!
//! Reading is tolerant: a missing file is the defaults, an unreadable or malformed one is logged and is the defaults
//! (a malformed one is also copied to `gui-settings.json.bad` first, since the user's next change overwrites it), and
//! unknown fields are ignored so a file written by a newer build still loads. So is an unknown or mistyped value in any
//! field: each reads as its default rather than costing the file's other settings.
//! Writing is atomic: a temp file in the same directory is renamed over the target, so a crash mid-write cannot leave a
//! truncated file. Writes run in the background, one at a time and always of the newest value, and whatever is still
//! queued when the application quits is written before it exits.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui_kit::{App, AppContext, Context, Global, Subscription, Window};
use opai::ExecutionProvider;
use serde::{Deserialize, Deserializer, Serialize};

use self::enhancements::{AutopilotExcluded, ModelChoices};
use self::export::ExportQualities;
use crate::export::choices::ExportChoices;
use crate::i18n::Language;
use crate::placement::WindowPlacement;
use crate::preview::PreviewMode;

pub mod dialog;
pub mod enhancements;
pub mod export;
mod general;
pub mod pages;
pub mod performance;
mod rows;
pub mod storage;

pub(crate) use rows::notify_failure;

/// The file's name, inside [`opai::app_dir`].
pub const FILE: &str = "gui-settings.json";

/// The user's preferences: what the GUI remembers between launches and a settings surface edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether Autopilot suggests enhancements for each image. On unless the user turned it off. Read leniently: see
    /// [`lenient_autopilot`].
    #[serde(deserialize_with = "lenient_autopilot")]
    pub autopilot: bool,
    /// The processor the AI models are asked to run on. The automatic choice unless the user picked one, or answered
    /// No to the TensorRT question. Stored in `rust-sak`'s stable spelling (`"Auto"`, `"CUDA"`, ...), and read
    /// leniently: see [`lenient_processor`].
    ///
    /// **What the user stored, not what runs.** A processor this machine no longer offers (a driver removed, a file
    /// copied from another machine) is kept here, so it comes back when the machine offers it again, and is shown and
    /// used as the automatic choice meanwhile. Every reader therefore resolves it through
    /// [`performance::shown`](crate::settings::performance::shown) against the providers setup reported, never reads
    /// the field raw.
    #[serde(deserialize_with = "lenient_processor")]
    pub processor: ExecutionProvider,
    /// How the canvas compares the current image. Side by Side unless the user chose another. Read leniently: see
    /// [`lenient_preview_mode`].
    #[serde(deserialize_with = "lenient_preview_mode")]
    pub preview_mode: PreviewMode,
    /// The language the user chose, or `None` until they choose one: the interface then follows the system's language
    /// on each launch. Stored as the tag (`"pt"`); a tag the build does not ship reads as no choice.
    #[serde(deserialize_with = "lenient_language", skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    /// Whether the window reopens at the position and size it had when the application last quit. On unless the user
    /// turned it off. The placement itself is recorded on every quit whatever this holds (see [`window`]), so switching
    /// it back on restores the last one. Read leniently: see [`lenient_remember_window`].
    #[serde(deserialize_with = "lenient_remember_window")]
    pub remember_window: bool,
    /// What the canvas draws behind the image. The particle field unless the user chose the dots.
    #[serde(deserialize_with = "lenient_background")]
    pub background: Background,
    /// Whether the application may send anonymous usage analytics. On unless the user turned it off. Read at launch to
    /// decide whether telemetry starts, and on a Save that turns it off to stop it: see [`crate::analytics`].
    #[serde(deserialize_with = "lenient_analytics")]
    pub analytics: bool,
    /// The model each enhancement starts with, where the user chose one; a family never chosen reads as
    /// [`enhancements::default_model`]. Read through [`enhancements::resolved`] when an enhancement is added, by hand
    /// or by Autopilot.
    #[serde(
        deserialize_with = "enhancements::lenient_models",
        skip_serializing_if = "ModelChoices::is_empty"
    )]
    pub models: ModelChoices,
    /// The enhancements the user switched Autopilot off for; every one is allowed unless switched off here. Read by
    /// [`crate::autopilot`], which does not suggest an excluded one.
    #[serde(
        deserialize_with = "enhancements::lenient_excluded",
        skip_serializing_if = "AutopilotExcluded::is_empty"
    )]
    pub autopilot_excluded: AutopilotExcluded,
    /// The quality each lossy export format is written at, where the user chose one; a format never chosen reads as
    /// its published starting value. Read through [`export::quality_for`] by the export dialog, which
    /// seeds its quality draft from it.
    #[serde(
        deserialize_with = "export::lenient_qualities",
        skip_serializing_if = "ExportQualities::is_empty"
    )]
    pub quality: ExportQualities,
    /// Whether installed models unused for [`Self::auto_delete_days`] are deleted, once per launch after setup. On
    /// unless the user turned it off. Read leniently: see [`storage::lenient_auto_delete`].
    #[serde(deserialize_with = "storage::lenient_auto_delete")]
    pub auto_delete: bool,
    /// After how many days without use a model is deleted, `1..=365`, 30 unless the user chose. Kept while
    /// [`Self::auto_delete`] is off, so switching it back on brings the number back. Read leniently: see
    /// [`storage::lenient_auto_delete_days`].
    #[serde(deserialize_with = "storage::lenient_auto_delete_days")]
    pub auto_delete_days: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autopilot: true,
            processor: ExecutionProvider::Auto,
            preview_mode: PreviewMode::default(),
            language: None,
            remember_window: true,
            background: Background::default(),
            analytics: true,
            models: ModelChoices::default(),
            autopilot_excluded: AutopilotExcluded::default(),
            quality: ExportQualities::default(),
            auto_delete: storage::AUTO_DELETE,
            auto_delete_days: storage::AUTO_DELETE_DAYS,
        }
    }
}

/// What the canvas draws behind the image, stored lowercase: the spelling the settings file and the analytics events
/// carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    /// The drifting particle field.
    #[default]
    Particles,
    /// A dot every 48px.
    Dotted,
}

impl Background {
    /// Both, in the order the Settings page offers them.
    pub const ALL: [Self; 2] = [Self::Particles, Self::Dotted];

    /// The stored spelling: the settings file's, the debug selectors' and the analytics events'.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Particles => "particles",
            Self::Dotted => "dotted",
        }
    }
}

/// Reads the stored comparison, answering anything it does not recognise with the default and a warning.
///
/// A plain field would fail the whole file on an unknown value and drop Autopilot, the processor and the TensorRT
/// record with it, so a file written by a newer build with a fourth comparison would re-ask the TensorRT question.
fn lenient_preview_mode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PreviewMode, D::Error> {
    lenient_or(deserializer, PreviewMode::default(), "preview mode")
}

/// Reads the stored processor, answering anything `rust-sak` does not spell with the automatic choice and a warning.
///
/// A plain field would fail the whole file on a spelling a newer build added, and drop the TensorRT record with it.
fn lenient_processor<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ExecutionProvider, D::Error> {
    lenient_or(deserializer, ExecutionProvider::Auto, "processor")
}

/// Reads the stored language: a tag the build ships is that language; a missing or `null` one is no choice; anything
/// else is no choice too, with a warning, so a catalogue dropped from a later build costs nothing but the choice.
fn lenient_language<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Language>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let language = match &value {
        serde_json::Value::Null => return Ok(None),
        serde_json::Value::String(tag) => Language::from_tag(tag),
        _ => None,
    };
    if language.is_none() {
        tracing::warn!(%value, "unknown language in the GUI settings; following the system's");
    }
    Ok(language)
}

/// Reads the stored background, answering anything it does not recognise with the particle field and a warning.
fn lenient_background<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Background, D::Error> {
    lenient_or(deserializer, Background::default(), "background")
}

/// Reads the stored Autopilot choice, answering anything but a boolean with on and a warning.
fn lenient_autopilot<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, true, "Autopilot choice")
}

/// Reads the stored record of the TensorRT question, answering anything but a boolean with "not asked" and a warning:
/// the question is asked again, which costs less than the rest of the file.
fn lenient_asked<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, false, "TensorRT record")
}

/// Reads the stored analytics choice, answering anything but a boolean with on and a warning.
fn lenient_analytics<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, true, "analytics choice")
}

/// Reads the stored choice to remember the window, answering anything but a boolean with on and a warning.
fn lenient_remember_window<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, true, "window choice")
}

/// Reads the stored window placement, answering a record of the wrong shape with none and a warning: the window then
/// opens centred, which costs less than the rest of the file.
fn lenient_window<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<WindowPlacement>, D::Error> {
    lenient_or(deserializer, None, "window placement")
}

/// Reads a stored field as a `T`, answering anything that does not read as one with `fallback` and a warning naming
/// `what` the field is, so a value this build does not know costs the file nothing else.
pub(crate) fn lenient_or<'de, D, T>(deserializer: D, fallback: T, what: &str) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned + std::fmt::Debug,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(T::deserialize(&value).unwrap_or_else(|error| {
        tracing::warn!(%value, %error, ?fallback, "unusable {what} in the GUI settings; using the default");
        fallback
    }))
}

/// The file's shape: the preferences, flattened, beside the record of the TensorRT question. `gui-settings.json` stays
/// one flat object, `{ "autopilot": .., "processor": .., "preview_mode": .., "language": .., "remember_window": ..,
/// "background": .., "analytics": .., "models": {..}, "autopilot_excluded": [..], "quality": {..}, "auto_delete": ..,
/// "auto_delete_days": .., "tensorrt_asked": .., "export": {..}, "window": {..} }`, the models, the exclusions, the
/// qualities, the export dialog's choices and the window's placement written only while they hold something.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(flatten)]
    settings: Settings,
    /// Whether the TensorRT question has been answered, on this launch or an earlier one. Not a preference: resetting
    /// the preferences leaves it as it is.
    #[serde(deserialize_with = "lenient_asked")]
    tensorrt_asked: bool,
    /// What the export dialog's settings column remembers. Beside [`Settings`] rather than inside it, as the TensorRT
    /// record is: the Settings dialog drafts and saves the whole of [`Settings`], and a draft holding stale export
    /// choices would roll back ones changed meanwhile. Read leniently, field by field.
    #[serde(
        deserialize_with = "crate::export::choices::lenient_choices",
        skip_serializing_if = "ExportChoices::is_default"
    )]
    export: ExportChoices,
    /// Where the window was, and at what size, when the application last quit. Beside [`Settings`] for the same reason
    /// as the export choices, and so the General page's Reset cannot erase it. Read leniently: see [`lenient_window`].
    #[serde(deserialize_with = "lenient_window", skip_serializing_if = "Option::is_none")]
    window: Option<WindowPlacement>,
}

/// Reads what is stored in `dir`.
///
/// # Errors
///
/// Returns the I/O error if the file exists but cannot be read, or one of kind [`io::ErrorKind::InvalidData`] if it is
/// not valid settings JSON. A missing file is not an error: it is the defaults.
fn read(dir: &Path) -> io::Result<Stored> {
    match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error),
    }
}

/// The name a malformed settings file is copied to before the defaults replace it.
const BACKUP: &str = "gui-settings.json.bad";

/// [`read`], with a failure logged and answered with the defaults. A file that is there but is not settings JSON is
/// copied to [`BACKUP`] first: the user's next change writes the defaults over it, and what they had set would be lost.
fn load(dir: &Path) -> Stored {
    read(dir).unwrap_or_else(|error| {
        let path = dir.join(FILE);
        tracing::warn!(path = %path.display(), %error, "could not read the GUI settings; using the defaults");
        if error.kind() == io::ErrorKind::InvalidData
            && let Err(error) = std::fs::copy(&path, dir.join(BACKUP))
        {
            tracing::warn!(path = %path.display(), %error, "could not back up the unreadable GUI settings");
        }
        Stored::default()
    })
}

/// Writes `stored` to `dir` atomically: serialised to a temp file beside the target, flushed to disk, then renamed
/// over it. A failure at any step leaves the previous file as it was and no temp file behind.
///
/// # Errors
///
/// Returns the I/O error of whichever step failed.
fn write(dir: &Path, stored: &Stored) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(stored).map_err(io::Error::other)?;

    // In `dir`, not the system temp directory: a rename across filesystems fails.
    let mut temp = rust_sak::fs::mk_temp_file_in(dir, ".gui-settings-").map_err(io::Error::other)?;
    temp.write_all(&json)?;
    temp.sync_all()?;

    // `persist` renames over the target, replacing it on every platform, and deletes the temp file if that fails.
    temp.into_inner().persist(dir.join(FILE)).map(drop).map_err(|error| error.error)
}

/// What was loaded and where it is written, as a GPUI global.
struct Store {
    stored: Stored,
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
    let stored = dir.as_deref().map(load).unwrap_or_default();

    cx.set_global(Store { stored, dir });

    cx.set_global(PendingWindow(None));

    // A Save followed at once by Quit would otherwise race the background write against the process's exit. The
    // window's placement is committed first, in this same hook, so there is no order between two hooks to get wrong.
    cx.on_app_quit(|cx| {
        commit_window(cx);
        flush_writes();
        async {}
    })
    .detach();
}

/// The window's latest placement, not yet in [`Stored`]: kept apart from [`Store`] so that a drag, which reports every
/// frame, neither notifies the settings' observers nor queues a write. Committed once, on quit.
struct PendingWindow(Option<WindowPlacement>);

impl Global for PendingWindow {}

/// Notes `placement` as the window's latest, to be recorded when the application quits.
pub fn note_window(cx: &mut App, placement: WindowPlacement) {
    cx.set_global(PendingWindow(Some(placement)));
}

/// Records the noted placement, if any, in what is stored, and queues its write.
fn commit_window(cx: &mut App) {
    if let Some(placement) = cx.try_global::<PendingWindow>().and_then(|pending| pending.0) {
        update_stored(cx, |stored| stored.window = Some(placement));
    }
}

/// Where the window was when the application last quit, if that was recorded.
pub fn window(cx: &App) -> Option<WindowPlacement> {
    cx.global::<Store>().stored.window
}

/// The current settings.
pub fn get(cx: &App) -> Settings {
    cx.global::<Store>().stored.settings
}

/// Whether the TensorRT question has been answered, on this launch or an earlier one.
pub fn tensorrt_asked(cx: &App) -> bool {
    cx.global::<Store>().stored.tensorrt_asked
}

/// What the export dialog remembers: its affixes, folder, overwrite choice and format.
pub fn export_choices(cx: &App) -> ExportChoices {
    cx.global::<Store>().stored.export.clone()
}

/// Changes what the export dialog remembers with `edit` and writes it in the background, as each choice is made: there
/// is no draft, since the queue's names are drawn from these values. Leaves [`Settings`] as it is.
pub fn update_export(cx: &mut App, edit: impl FnOnce(&mut ExportChoices)) {
    update_stored(cx, |stored| edit(&mut stored.export));
}

/// Changes the settings with `edit` and writes them in the background.
///
/// The in-memory value is authoritative from the moment this returns: a write that fails is logged and the session
/// carries on with the new value.
pub fn update(cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    update_stored(cx, |stored| edit(&mut stored.settings));
}

/// Records the answer to the TensorRT question: Yes (`enable`) is the automatic processor, No is CUDA, on which
/// TensorRT is installed as a layer. The processor and the record are one edit and one write, so a restart can never
/// find one without the other. Applied at once, as a processor saved from the settings surface is.
pub fn answer_tensorrt(cx: &mut App, enable: bool) {
    update_stored(cx, |stored| {
        stored.settings.processor = if enable { ExecutionProvider::Auto } else { ExecutionProvider::Cuda };
        stored.tensorrt_asked = true;
    });
}

/// Changes what is stored with `edit` and writes it in the background, unless nothing changed.
///
/// Edited on a copy and compared before the global is touched: `global_mut` notifies every observer of the settings
/// whether or not anything changed, so a Save that changed nothing would refresh the canvas and re-evaluate the run.
fn update_stored(cx: &mut App, edit: impl FnOnce(&mut Stored)) {
    let mut stored = cx.global::<Store>().stored.clone();
    edit(&mut stored);
    if stored == cx.global::<Store>().stored {
        return;
    }

    let store = cx.global_mut::<Store>();
    store.stored = stored.clone();
    let Some(dir) = store.dir.clone() else {
        return;
    };

    queue_write(dir, stored.clone());
    cx.background_spawn(async { flush_writes() }).detach();
}

/// Re-renders the view `cx` belongs to whenever the settings change, by whichever writer.
pub fn observe<V: 'static>(cx: &mut Context<V>) -> Subscription {
    cx.observe_global::<Store>(|_, cx| cx.notify())
}

/// Calls `f` whenever the settings change, by whichever writer.
pub fn observe_with<V: 'static>(cx: &mut Context<V>, f: impl FnMut(&mut V, &mut Context<V>) + 'static) -> Subscription {
    cx.observe_global::<Store>(f)
}

/// Calls `f` whenever the settings change, by whichever writer, with the window the view is drawn in.
pub fn observe_in<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    f: impl FnMut(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Store>(window, f)
}

/// The newest settings not yet written, one per directory (the application has one; tests have one each). An update
/// replaces what its directory had queued, so an older value can never be written after a newer one, and a write that
/// fails is followed by the next update's, which carries everything.
static PENDING: Mutex<Vec<(PathBuf, Stored)>> = Mutex::new(Vec::new());

/// Held while writing, so the writes of [`flush_writes`] never run side by side.
static WRITING: Mutex<()> = Mutex::new(());

/// Locks `mutex`, carrying on through a panic in another holder: what it guards is always whole.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Queues `stored` as the next value to write to `dir`, replacing whatever was queued for it.
fn queue_write(dir: PathBuf, stored: Stored) {
    let mut pending = lock(&PENDING);
    match pending.iter_mut().find(|(queued, _)| *queued == dir) {
        Some(slot) => slot.1 = stored,
        None => pending.push((dir, stored)),
    }
}

/// Writes everything queued, newest values only, until nothing is left. Blocking: called on the background executor
/// after each update, and on the main thread when the application quits.
fn flush_writes() {
    let _writing = lock(&WRITING);
    loop {
        // Taken one at a time, so an update queued while a write runs is picked up by this same loop.
        let Some((dir, stored)) = lock(&PENDING).pop() else {
            return;
        };
        if let Err(error) = write(&dir, &stored) {
            tracing::warn!(path = %dir.join(FILE).display(), %error, "could not save the GUI settings");
        }
    }
}

/// Held by every test, in any module, that writes the settings file through [`update`] and reads it back: a flush
/// started by another test can be the one that writes this test's value, so without it a test could read its file
/// before the other test's flush reached it.
#[cfg(test)]
pub fn test_ordered_writes() -> std::sync::MutexGuard<'static, ()> {
    static ORDERED_WRITES: Mutex<()> = Mutex::new(());
    lock(&ORDERED_WRITES)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;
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

    use super::test_ordered_writes as ordered_writes;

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

    /// The settings with Autopilot as given and every other preference at its default.
    fn autopilot(on: bool) -> Stored {
        Stored {
            settings: Settings { autopilot: on, ..Settings::default() },
            tensorrt_asked: false,
            ..Stored::default()
        }
    }

    #[test]
    fn a_missing_file_means_autopilot_is_on() {
        let dir = temp_dir();

        assert_eq!(read(dir.path()).unwrap(), autopilot(true));
        assert!(!dir.path().join(FILE).exists(), "reading created the file");
    }

    #[test]
    fn autopilot_off_survives_a_round_trip() {
        let dir = temp_dir();

        write(dir.path(), &autopilot(false)).unwrap();
        assert_eq!(load(dir.path()), autopilot(false));
    }

    #[test]
    fn the_file_is_one_flat_object_in_rust_saks_spellings() {
        let dir = temp_dir();
        let stored = Stored {
            settings: Settings {
                autopilot: false,
                processor: ExecutionProvider::Cuda,
                preview_mode: PreviewMode::Split,
                language: Language::from_tag("pt"),
                background: Background::Dotted,
                analytics: false,
                ..Settings::default()
            },
            tensorrt_asked: true,
            ..Stored::default()
        };

        write(dir.path(), &stored).unwrap();
        assert_eq!(read(dir.path()).unwrap(), stored);

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "autopilot": false,
                "processor": "CUDA",
                "preview_mode": "split",
                "language": "pt",
                "remember_window": true,
                "background": "dotted",
                "analytics": false,
                "auto_delete": true,
                "auto_delete_days": 30,
                "tensorrt_asked": true
            })
        );
    }

    #[test]
    fn each_comparison_is_written_and_read_in_the_stored_spelling() {
        let dir = temp_dir();

        for (mode, spelling) in
            [(PreviewMode::Full, "full"), (PreviewMode::Side, "side"), (PreviewMode::Split, "split")]
        {
            let stored =
                Stored { settings: Settings { preview_mode: mode, ..Settings::default() }, ..Stored::default() };
            write(dir.path(), &stored).unwrap();

            let json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
            assert_eq!(json["preview_mode"], spelling);
            assert_eq!(read(dir.path()).unwrap().settings.preview_mode, mode, "{spelling} did not read back");
        }
    }

    #[test]
    fn a_file_that_predates_the_comparison_reads_side_by_side() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": false, "processor": "CUDA"}"#).unwrap();

        let stored = read(dir.path()).unwrap();
        assert_eq!(stored.settings.preview_mode, PreviewMode::Side);
        assert!(!stored.settings.autopilot);
        assert_eq!(stored.settings.processor, ExecutionProvider::Cuda);
    }

    #[test]
    fn an_unknown_comparison_reads_side_by_side_and_keeps_the_other_settings() {
        let dir = temp_dir();
        std::fs::write(
            dir.path().join(FILE),
            br#"{"autopilot": false, "processor": "CUDA", "preview_mode": "zoom", "tensorrt_asked": true}"#,
        )
        .unwrap();

        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let warnings = Warnings::default();
        let stored = tracing::subscriber::with_default(warnings.clone(), || {
            tracing::callsite::rebuild_interest_cache();
            read(dir.path()).unwrap()
        });

        assert_eq!(
            stored,
            Stored {
                settings: Settings {
                    autopilot: false,
                    processor: ExecutionProvider::Cuda,
                    preview_mode: PreviewMode::Side,
                    ..Settings::default()
                },
                tensorrt_asked: true,
                ..Stored::default()
            }
        );
        assert_eq!(warnings.0.load(Ordering::SeqCst), 1, "the unknown comparison was not reported");
    }

    /// What the file holds besides the field under test, so each test can check those survive it.
    const OTHERS: &str = r#""autopilot": false, "processor": "CUDA", "preview_mode": "split", "tensorrt_asked": true"#;

    /// Reads a file of [`OTHERS`] and `field`, counting the warnings the read raised.
    fn read_with(field: &str) -> (Stored, usize) {
        let dir = temp_dir();
        let json = if field.is_empty() { format!("{{{OTHERS}}}") } else { format!("{{{OTHERS}, {field}}}") };
        std::fs::write(dir.path().join(FILE), json).unwrap();

        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let warnings = Warnings::default();
        let stored = tracing::subscriber::with_default(warnings.clone(), || {
            tracing::callsite::rebuild_interest_cache();
            read(dir.path()).unwrap()
        });
        (stored, warnings.0.load(Ordering::SeqCst))
    }

    /// The settings [`OTHERS`] spells, with the three newer preferences as given.
    fn others_with(language: Option<Language>, background: Background, analytics: bool) -> Stored {
        Stored {
            settings: Settings {
                autopilot: false,
                processor: ExecutionProvider::Cuda,
                preview_mode: PreviewMode::Split,
                language,
                background,
                analytics,
                ..Settings::default()
            },
            tensorrt_asked: true,
            ..Stored::default()
        }
    }

    #[test]
    fn a_missing_unknown_or_mistyped_language_is_no_choice_and_keeps_the_rest() {
        for (field, warned) in [
            ("", 0),
            (r#""language": null"#, 0),
            (r#""language": "xx""#, 1),
            (r#""language": "pt-BR""#, 1),
            (r#""language": 7"#, 1),
        ] {
            let (stored, warnings) = read_with(field);
            assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
            assert_eq!(warnings, warned, "{field}");
        }

        let (stored, _) = read_with(r#""language": "de""#);
        assert_eq!(stored, others_with(Language::from_tag("de"), Background::Particles, true));
    }

    #[test]
    fn a_missing_unknown_or_mistyped_background_is_the_particle_field_and_keeps_the_rest() {
        for (field, warned) in [
            ("", 0),
            (r#""background": "stars""#, 1),
            (r#""background": true"#, 1),
            (r#""background": null"#, 1),
        ] {
            let (stored, warnings) = read_with(field);
            assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
            assert_eq!(warnings, warned, "{field}");
        }

        let (stored, _) = read_with(r#""background": "dotted""#);
        assert_eq!(stored, others_with(None, Background::Dotted, true));
    }

    #[test]
    fn a_missing_or_mistyped_analytics_choice_is_on_and_keeps_the_rest() {
        for (field, warned) in [("", 0), (r#""analytics": "no""#, 1), (r#""analytics": 0"#, 1)] {
            let (stored, warnings) = read_with(field);
            assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
            assert_eq!(warnings, warned, "{field}");
        }

        let (stored, _) = read_with(r#""analytics": false"#);
        assert_eq!(stored, others_with(None, Background::Particles, false));
    }

    #[test]
    fn each_background_and_analytics_choice_is_written_in_the_stored_spelling() {
        let dir = temp_dir();

        for (background, spelling) in [(Background::Particles, "particles"), (Background::Dotted, "dotted")] {
            for analytics in [true, false] {
                let stored =
                    Stored { settings: Settings { background, analytics, ..Settings::default() }, ..Stored::default() };
                write(dir.path(), &stored).unwrap();

                let json: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
                assert_eq!(json["background"], spelling);
                assert_eq!(json["analytics"], analytics);
                assert_eq!(read(dir.path()).unwrap(), stored);
            }
        }
    }

    #[test]
    fn no_language_chosen_writes_none() {
        let dir = temp_dir();
        write(dir.path(), &Stored::default()).unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert!(json.get("language").is_none(), "an unchosen language was written: {json}");
    }

    #[test]
    fn a_file_that_predates_the_processor_keeps_autopilot_and_was_never_asked() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": false}"#).unwrap();

        let stored = read(dir.path()).unwrap();
        assert!(!stored.settings.autopilot);
        assert_eq!(stored.settings.processor, ExecutionProvider::Auto);
        assert!(!stored.tensorrt_asked);
    }

    #[test]
    fn a_missing_unknown_or_mistyped_processor_is_automatic_and_keeps_the_rest() {
        // `OTHERS` spells the processor as CUDA, so each case here writes the file without it.
        let others = r#""autopilot": false, "preview_mode": "split", "language": "de", "background": "dotted", "analytics": false, "tensorrt_asked": true"#;
        for (field, warned) in [
            ("", 0),
            (r#", "processor": "Abacus""#, 1),
            (r#", "processor": 7"#, 1),
            (r#", "processor": null"#, 1),
        ] {
            let dir = temp_dir();
            std::fs::write(dir.path().join(FILE), format!("{{{others}{field}}}")).unwrap();

            let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let warnings = Warnings::default();
            let stored = tracing::subscriber::with_default(warnings.clone(), || {
                tracing::callsite::rebuild_interest_cache();
                read(dir.path()).unwrap()
            });

            assert_eq!(
                stored,
                Stored {
                    settings: Settings {
                        autopilot: false,
                        processor: ExecutionProvider::Auto,
                        preview_mode: PreviewMode::Split,
                        language: Language::from_tag("de"),
                        background: Background::Dotted,
                        analytics: false,
                        ..Settings::default()
                    },
                    tensorrt_asked: true,
                    ..Stored::default()
                },
                "{field}"
            );
            assert_eq!(warnings.0.load(Ordering::SeqCst), warned, "{field}");
        }
    }

    #[test]
    fn unreadable_model_choices_and_exclusions_keep_the_rest_of_the_file() {
        use opai::{Family, Precision};

        let others = r#""autopilot": false, "processor": "CUDA", "preview_mode": "split", "language": "de", "background": "dotted", "analytics": false, "tensorrt_asked": true"#;
        let dir = temp_dir();
        std::fs::write(
            dir.path().join(FILE),
            format!(
                r#"{{{others}, "models": {{"denoise": "gothenburg_fp16", "sharpen": "abacus_fp32", "detection": "newyork_fp32"}}, "autopilot_excluded": ["upscale", "detection", 7]}}"#
            ),
        )
        .unwrap();

        let stored = read(dir.path()).unwrap();
        let settings = stored.settings;
        assert_eq!(
            (settings.autopilot, settings.processor, settings.preview_mode, settings.language),
            (false, ExecutionProvider::Cuda, PreviewMode::Split, Language::from_tag("de"))
        );
        assert_eq!(
            (settings.background, settings.analytics, stored.tensorrt_asked),
            (Background::Dotted, false, true)
        );

        let denoise = settings.models.get(Family::Denoise).expect("the readable choice was dropped");
        assert_eq!((denoise.codename, denoise.precision), ("gothenburg", Precision::Fp16));
        assert_eq!(settings.models.get(Family::Sharpen), None);
        assert_eq!(settings.autopilot_excluded.iter().collect::<Vec<_>>(), [Family::Upscale]);

        // And a field of the wrong shape costs only itself.
        std::fs::write(
            dir.path().join(FILE),
            format!(r#"{{{others}, "models": ["denoise"], "autopilot_excluded": "upscale"}}"#),
        )
        .unwrap();
        let stored = read(dir.path()).unwrap();
        assert!(stored.settings.models.is_empty() && stored.settings.autopilot_excluded.is_empty());
        assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));
    }

    #[test]
    fn export_qualities_round_trip_and_an_unusable_one_keeps_the_rest_of_the_file() {
        use opai::export::ExportFormat;

        let dir = temp_dir();
        let mut stored = autopilot(false);
        stored.settings.quality.set(ExportFormat::Jpeg, Some(42));
        stored.tensorrt_asked = true;
        write(dir.path(), &stored).unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(json["quality"], serde_json::json!({"jpeg": 42}));
        assert_eq!(read(dir.path()).unwrap(), stored);

        let others = r#""autopilot": false, "processor": "CUDA", "language": "de", "tensorrt_asked": true"#;
        for bad in [
            r#""bogus": 50"#,
            r#""png": 50"#,
            r#""webp": "90""#,
            r#""webp": 0"#,
            r#""webp": 101"#,
            r#""webp": -5"#,
            r#""webp": null"#,
        ] {
            std::fs::write(dir.path().join(FILE), format!(r#"{{{others}, "quality": {{"jpeg": 42, {bad}}}}}"#))
                .unwrap();

            let stored = read(dir.path()).unwrap();
            let settings = stored.settings;
            assert_eq!(export::quality_for(&settings.quality, ExportFormat::Jpeg), Some(42), "{bad}");
            assert_eq!(export::quality_for(&settings.quality, ExportFormat::Webp), Some(75), "{bad}");
            assert_eq!(
                (settings.autopilot, settings.processor, settings.language, stored.tensorrt_asked),
                (false, ExecutionProvider::Cuda, Language::from_tag("de"), true),
                "{bad}"
            );
        }

        // A record of the wrong shape costs only itself.
        std::fs::write(dir.path().join(FILE), format!(r#"{{{others}, "quality": [42]}}"#)).unwrap();
        let stored = read(dir.path()).unwrap();
        assert!(stored.settings.quality.is_empty());
        assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));
    }

    #[test]
    fn the_auto_delete_preferences_round_trip_and_a_file_without_them_reads_on_and_30() {
        let dir = temp_dir();
        let stored = Stored {
            settings: Settings { auto_delete: false, auto_delete_days: 90, ..Settings::default() },
            tensorrt_asked: true,
            ..Stored::default()
        };
        write(dir.path(), &stored).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!((json["auto_delete"].clone(), json["auto_delete_days"].clone()), (false.into(), 90.into()));
        assert_eq!(read(dir.path()).unwrap(), stored);

        let (stored, warnings) = read_with("");
        assert_eq!((stored.settings.auto_delete, stored.settings.auto_delete_days, warnings), (true, 30, 0));
    }

    #[test]
    fn unusable_auto_delete_preferences_read_as_the_defaults_and_keep_the_rest() {
        let others = r#""autopilot": false, "processor": "CUDA", "models": {"denoise": "gothenburg_fp16"}, "quality": {"jpeg": 42}, "tensorrt_asked": true"#;
        for bad in ["\"yes\"", "0", "366", "-1", "null"] {
            let dir = temp_dir();
            std::fs::write(
                dir.path().join(FILE),
                format!(r#"{{{others}, "auto_delete": {bad}, "auto_delete_days": {bad}}}"#),
            )
            .unwrap();

            let stored = read(dir.path()).unwrap();
            let settings = stored.settings;
            assert_eq!((settings.auto_delete, settings.auto_delete_days), (true, 30), "{bad}");
            assert!(stored.tensorrt_asked, "{bad}");
            assert_eq!(settings.processor, ExecutionProvider::Cuda, "{bad}");
            assert!(settings.models.get(opai::Family::Denoise).is_some(), "{bad}: the models were dropped");
            assert_eq!(
                export::quality_for(&settings.quality, opai::export::ExportFormat::Jpeg),
                Some(42),
                "{bad}: the qualities were dropped"
            );
        }

        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), format!(r#"{{{others}, "auto_delete_days": 29.6}}"#)).unwrap();
        assert_eq!(read(dir.path()).unwrap().settings.auto_delete_days, 30);
    }

    #[test]
    fn no_export_quality_chosen_writes_none() {
        let dir = temp_dir();
        write(dir.path(), &Stored::default()).unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert!(json.get("quality").is_none(), "an empty record was written: {json}");
    }

    #[test]
    fn every_processor_round_trips_in_its_stable_spelling() {
        let dir = temp_dir();

        for processor in ExecutionProvider::ALL {
            let stored = Stored { settings: Settings { processor, ..Settings::default() }, ..Stored::default() };
            write(dir.path(), &stored).unwrap();

            let json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
            assert_eq!(json["processor"], processor.as_str(), "{processor:?}");
            assert_eq!(read(dir.path()).unwrap(), stored, "{processor:?}");
        }
    }

    #[test]
    fn a_malformed_file_gives_the_defaults_and_a_warning() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), b"{\"autopilot\": fal").unwrap();

        assert_eq!(read(dir.path()).unwrap_err().kind(), io::ErrorKind::InvalidData);

        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let warnings = Warnings::default();
        let stored = tracing::subscriber::with_default(warnings.clone(), || {
            tracing::callsite::rebuild_interest_cache();
            load(dir.path())
        });

        assert_eq!(stored, Stored::default());
        assert_eq!(warnings.0.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"{\"autopilot\": fal", "the file was rewritten");
    }

    #[test]
    fn a_field_of_the_wrong_type_is_malformed() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": "yes"}"#).unwrap();

        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(load(dir.path()), Stored::default());
    }

    #[test]
    fn unknown_fields_are_ignored_and_absent_ones_default() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": false, "watermark": {"text": "x"}}"#).unwrap();
        assert_eq!(read(dir.path()).unwrap(), autopilot(false));

        std::fs::write(dir.path().join(FILE), b"{}").unwrap();
        assert_eq!(read(dir.path()).unwrap(), autopilot(true));
    }

    #[test]
    fn a_write_leaves_only_the_settings_file() {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), br#"{"autopilot": true}"#).unwrap();

        write(dir.path(), &autopilot(false)).unwrap();

        let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(entries, [FILE]);
        assert_eq!(read(dir.path()).unwrap(), autopilot(false));
    }

    #[test]
    fn a_failed_write_leaves_the_previous_file_and_no_temp_file() {
        let dir = temp_dir();
        let target = dir.path().join(FILE);
        // A directory where the file should be: the rename over it fails on every platform.
        std::fs::create_dir(&target).unwrap();

        assert!(write(dir.path(), &autopilot(false)).is_err());

        let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(entries, [FILE]);
        assert!(target.is_dir());
    }

    #[test]
    fn only_the_newest_queued_value_is_written() {
        let _serial = ordered_writes();
        let dir = temp_dir();

        queue_write(dir.path().to_path_buf(), autopilot(true));
        queue_write(dir.path().to_path_buf(), autopilot(false));
        flush_writes();

        assert_eq!(read(dir.path()).unwrap(), autopilot(false));
    }

    #[test]
    fn a_failed_write_is_superseded_by_the_next_one() {
        let _serial = ordered_writes();
        let dir = temp_dir();
        let missing = dir.path().join("not-yet");

        queue_write(missing.clone(), autopilot(false));
        flush_writes();
        assert!(!missing.join(FILE).exists());

        std::fs::create_dir(&missing).unwrap();
        queue_write(missing.clone(), autopilot(false));
        flush_writes();
        assert_eq!(read(&missing).unwrap(), autopilot(false));
    }

    #[test]
    fn a_mistyped_boolean_costs_only_itself() {
        // Reaches `lenient_or`'s warning, which the counting tests share.
        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = temp_dir();
        let json = r#"{ "autopilot": "yes", "analytics": false, "tensorrt_asked": 1, "background": "dotted" }"#;
        std::fs::write(dir.path().join(FILE), json).unwrap();

        let stored = read(dir.path()).unwrap();
        assert!(stored.settings.autopilot);
        assert!(!stored.settings.analytics, "the rest of the file was lost");
        assert_eq!(stored.settings.background, Background::Dotted);
        assert!(!stored.tensorrt_asked);
    }

    #[test]
    fn a_malformed_file_is_backed_up_before_the_defaults_replace_it() {
        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), "{ not json").unwrap();

        assert_eq!(load(dir.path()), Stored::default());
        assert_eq!(std::fs::read_to_string(dir.path().join(BACKUP)).unwrap(), "{ not json");
    }

    #[test]
    fn a_file_without_export_choices_reads_the_defaults_and_writes_none() {
        let (stored, warnings) = read_with("");
        assert_eq!((stored.export, warnings), (ExportChoices::default(), 0));

        let dir = temp_dir();
        write(dir.path(), &Stored::default()).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert!(json.get("export").is_none(), "default export choices were written: {json}");
    }

    #[test]
    fn export_choices_round_trip_and_an_unusable_one_keeps_the_rest_of_the_file() {
        use opai::export::{ExportFormat, FormatChoice};

        let (stored, _) = read_with(r#""export": {"format": "webp", "suffix": "-opai"}"#);
        let expected = ExportChoices {
            suffix: "-opai".into(),
            format: FormatChoice::Format(ExportFormat::Webp),
            ..ExportChoices::default()
        };
        assert_eq!(stored.export, expected);
        assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));

        let dir = temp_dir();
        write(dir.path(), &stored).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(
            json["export"],
            serde_json::json!({"prefix": "", "suffix": "-opai", "overwrite": false, "format": "webp"})
        );
        assert_eq!(read(dir.path()).unwrap(), stored);

        // A malformed field costs only itself, and a record of the wrong shape only the record.
        let (stored, warnings) = read_with(r#""export": {"format": "bogus", "suffix": "-opai", "overwrite": "yes"}"#);
        assert_eq!(stored.export, ExportChoices { suffix: "-opai".into(), ..ExportChoices::default() });
        assert_eq!(warnings, 2);
        let (stored, warnings) = read_with(r#""export": 5"#);
        assert_eq!((stored.export, warnings), (ExportChoices::default(), 1));
        assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));
    }

    #[test]
    fn a_missing_or_mistyped_window_choice_is_on_and_keeps_the_rest() {
        for (field, warned) in [("", 0), (r#""remember_window": "no""#, 1), (r#""remember_window": 0"#, 1)] {
            let (stored, warnings) = read_with(field);
            assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
            assert!(stored.settings.remember_window, "{field}");
            assert_eq!(warnings, warned, "{field}");
        }
    }

    #[test]
    fn the_window_choice_round_trips() {
        let dir = temp_dir();
        for remember_window in [false, true] {
            let stored = Stored { settings: Settings { remember_window, ..Settings::default() }, ..Stored::default() };
            write(dir.path(), &stored).unwrap();

            let json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
            assert_eq!(json["remember_window"], remember_window);
            assert_eq!(read(dir.path()).unwrap(), stored);
        }
    }

    const PLACED: WindowPlacement = WindowPlacement { x: -40, y: 25, width: 1600, height: 900, maximized: true };

    #[test]
    fn the_window_placement_round_trips_and_none_writes_nothing() {
        let dir = temp_dir();
        let stored = Stored { window: Some(PLACED), ..autopilot(false) };
        write(dir.path(), &stored).unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(
            json["window"],
            serde_json::json!({"x": -40, "y": 25, "width": 1600, "height": 900, "maximized": true})
        );
        assert_eq!(read(dir.path()).unwrap(), stored);

        write(dir.path(), &Stored::default()).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert!(json.get("window").is_none(), "no placement was written as something: {json}");
    }

    #[test]
    fn a_file_without_a_window_placement_loads_unchanged() {
        let (stored, warnings) = read_with("");
        assert_eq!((stored.window, warnings), (None, 0));
        assert_eq!(stored, others_with(None, Background::Particles, true));
    }

    #[test]
    fn a_malformed_window_placement_is_none_and_keeps_the_rest() {
        for field in [
            r#""window": 5"#,
            r#""window": {"x": 1, "y": 2}"#,
            r#""window": {"x": "1", "y": 2, "width": 1600, "height": 900, "maximized": false}"#,
            r#""window": {"x": 1.5, "y": 2, "width": 1600, "height": 900, "maximized": false}"#,
        ] {
            let (stored, warnings) = read_with(field);
            assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
            assert_eq!(warnings, 1, "{field}");
        }
        let (stored, warnings) = read_with(r#""window": null"#);
        assert_eq!((stored.window, warnings), (None, 0));
    }

    /// The settings loaded from a fresh directory, with what was written there readable after each step.
    fn store(cx: &mut TestAppContext) -> rust_sak::fs::TempDir {
        let dir = temp_dir();
        let path = dir.path().to_path_buf();
        cx.update(|cx| init_in(cx, Some(path)));
        dir
    }

    #[gpui::test]
    fn yes_records_the_automatic_processor_and_the_answer_even_when_already_automatic(cx: &mut TestAppContext) {
        let _serial = ordered_writes();
        let dir = store(cx);
        assert_eq!(cx.update(|cx| get(cx).processor), ExecutionProvider::Auto);

        cx.update(|cx| answer_tensorrt(cx, true));
        cx.run_until_parked();

        assert!(cx.update(|cx| tensorrt_asked(cx)));
        let written = read(dir.path()).unwrap();
        assert_eq!(written.settings.processor, ExecutionProvider::Auto);
        assert!(written.tensorrt_asked, "the answer was not written");
    }

    #[gpui::test]
    fn no_records_cuda_and_the_answer(cx: &mut TestAppContext) {
        let _serial = ordered_writes();
        let dir = store(cx);

        cx.update(|cx| answer_tensorrt(cx, false));
        cx.run_until_parked();

        assert_eq!(cx.update(|cx| get(cx).processor), ExecutionProvider::Cuda);
        let written = read(dir.path()).unwrap();
        assert_eq!(written.settings.processor, ExecutionProvider::Cuda);
        assert!(written.tensorrt_asked);
    }

    #[gpui::test]
    fn resetting_the_preferences_leaves_the_answer_recorded(cx: &mut TestAppContext) {
        let _serial = ordered_writes();
        let dir = store(cx);
        cx.update(|cx| answer_tensorrt(cx, false));
        cx.run_until_parked();

        // What "Reset to defaults" will do: the preferences replaced by their defaults.
        cx.update(|cx| update(cx, |settings| *settings = Settings::default()));
        cx.run_until_parked();

        assert!(cx.update(|cx| tensorrt_asked(cx)), "the reset cleared the answer");
        let written = read(dir.path()).unwrap();
        assert_eq!(written.settings, Settings::default());
        assert!(written.tensorrt_asked, "the reset cleared the answer on disk");
    }

    #[gpui::test]
    fn export_choices_are_written_as_they_change_and_a_settings_save_leaves_them(cx: &mut TestAppContext) {
        let _serial = ordered_writes();
        let dir = store(cx);

        cx.update(|cx| update_export(cx, |choices| choices.prefix = "new-".into()));
        cx.run_until_parked();
        assert_eq!(read(dir.path()).unwrap().export.prefix, "new-", "the choice was not written as it changed");

        // What the Settings dialog's Save does: the whole of `Settings` replaced.
        cx.update(|cx| update(cx, |settings| *settings = Settings { autopilot: false, ..Settings::default() }));
        cx.run_until_parked();

        assert_eq!(
            cx.update(|cx| export_choices(cx)).prefix,
            "new-",
            "a Settings save rolled the export choices back"
        );
        let written = read(dir.path()).unwrap();
        assert_eq!((written.export.prefix.as_str(), written.settings.autopilot), ("new-", false));
    }

    #[gpui::test]
    fn a_settings_save_leaves_the_window_placement(cx: &mut TestAppContext) {
        let _serial = ordered_writes();
        let dir = temp_dir();
        write(dir.path(), &Stored { window: Some(PLACED), ..Stored::default() }).unwrap();
        let path = dir.path().to_path_buf();
        cx.update(|cx| init_in(cx, Some(path)));

        // What the Settings dialog's Save does, and its General page's Reset: the whole of `Settings` replaced.
        cx.update(|cx| update(cx, |settings| *settings = Settings { remember_window: false, ..Settings::default() }));
        cx.run_until_parked();
        cx.update(|cx| update(cx, |settings| *settings = Settings::default()));
        cx.run_until_parked();

        assert_eq!(cx.update(|cx| window(cx)), Some(PLACED));
        assert_eq!(read(dir.path()).unwrap().window, Some(PLACED), "a Settings save touched the placement");
    }

    /// A view that does nothing but track its window's placement, as the shell does.
    struct Tracked(#[allow(dead_code)] Subscription);

    impl gpui_kit::Render for Tracked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    #[gpui::test]
    fn the_window_placement_is_recorded_on_quit_and_not_before(cx: &mut TestAppContext) {
        let _serial = ordered_writes();
        let dir = store(cx);
        let (_, window) = cx.add_window_view(|window, cx| Tracked(crate::placement::track(window, cx)));
        window.simulate_resize(gpui_kit::size(gpui_kit::px(1500.0), gpui_kit::px(840.0)));
        window.run_until_parked();
        assert_eq!(read(dir.path()).unwrap().window, None, "the placement was written before the quit");

        cx.quit();

        let written = read(dir.path()).unwrap().window.expect("the quit recorded no placement");
        assert_eq!((written.width, written.height, written.maximized), (1500, 840, false));
    }

    #[gpui::test]
    fn a_fullscreen_window_is_recorded_at_its_restore_bounds_not_maximised(cx: &mut TestAppContext) {
        use gpui_kit::{Bounds, WindowBounds, point, px, size};

        let _serial = ordered_writes();
        let dir = store(cx);
        // The test platform's window reports only `Windowed`, so the fullscreen report is fed to the same tracker the
        // shell's bounds observer feeds, and its note passed on as the observer passes it: only GPUI's callback is
        // left out. The window first settles windowed elsewhere, so the record must come from the fullscreen report.
        let restore = Bounds::new(point(px(200.0), px(120.0)), size(px(1400.0), px(800.0)));
        let mut tracker = crate::placement::Tracker::new(None);
        let (before, turn) = tracker
            .changed(WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size(px(1280.0), px(720.0)))), false);
        tracker.settled(turn.unwrap());
        cx.update(|cx| note_window(cx, before));
        let (fullscreen, turn) = tracker.changed(WindowBounds::Fullscreen(restore), false);
        assert_eq!(turn, None, "a fullscreen report waited to settle as a normal placement");
        cx.update(|cx| note_window(cx, fullscreen));

        cx.quit();

        assert_eq!(
            read(dir.path()).unwrap().window,
            Some(WindowPlacement { x: 200, y: 120, width: 1400, height: 800, maximized: false })
        );
    }
}
