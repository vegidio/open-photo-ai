//! The GUI's own preferences, in `gui-settings.json` in the application's configuration directory.
//!
//! They are GUI preferences - the CLI takes `--autopilot` per invocation and stores nothing - so the file is this
//! crate's, not `opai`'s. Autopilot, the processor, the canvas's comparison, the language, whether the window reopens
//! where it was, the canvas's background, the analytics choice, each enhancement's default model, the Autopilot
//! exclusions, each lossy export format's quality, whether exports keep their metadata and its location, and whether and
//! after how many days unused models are deleted are stored: every field of the Settings dialog.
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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::{App, AppContext, Context, Global, Subscription, Window};
use opai::ExecutionProvider;
use opai::export::MetadataChoice;
use serde::{Deserialize, Deserializer, Serialize};

use self::enhancements::{AutopilotExcluded, ModelChoices};
use self::export::ExportQualities;
use crate::export::choices::ExportChoices;
use crate::i18n::Language;
use crate::placement::WindowPlacement;
use crate::preview::PreviewMode;
use crate::removal::prefs::RemovalPrefs;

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
    /// Whether exported files keep their source's metadata. All of it unless the user chose otherwise. Read by the export
    /// dialog when a batch starts. Read leniently: see [`lenient_metadata`].
    #[serde(deserialize_with = "lenient_metadata")]
    pub metadata: MetadataChoice,
    /// Whether the metadata kept leaves out where the photograph was taken. On unless the user turned it off. Means
    /// nothing while [`Self::metadata`] is [`None`](MetadataChoice::None), and is kept for when it is not. Read
    /// leniently: see [`lenient_remove_location`].
    #[serde(deserialize_with = "lenient_remove_location")]
    pub remove_location: bool,
    /// Whether installed models unused for [`Self::auto_delete_days`] are deleted, once per launch after setup. On
    /// unless the user turned it off. Read leniently: see [`storage::lenient_auto_delete`].
    #[serde(deserialize_with = "storage::lenient_auto_delete")]
    pub auto_delete: bool,
    /// After how many days without use a model is deleted, `1..=365`, 30 unless the user chose. Kept while
    /// [`Self::auto_delete`] is off, so switching it back on brings the number back. Read leniently: see
    /// [`storage::lenient_auto_delete_days`].
    #[serde(deserialize_with = "storage::lenient_auto_delete_days")]
    pub auto_delete_days: u16,
    /// What the Object Removal dialog remembers: its mode, tool, brush size, colour and opacity. Remembered state, as
    /// [`Self::preview_mode`] is, written when the dialog closes and shown on no Settings page. Read leniently, field by
    /// field: see [`crate::removal::prefs`].
    #[serde(
        deserialize_with = "crate::removal::prefs::lenient_prefs",
        skip_serializing_if = "RemovalPrefs::is_default"
    )]
    pub object_removal: RemovalPrefs,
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
            metadata: MetadataChoice::default(),
            remove_location: true,
            auto_delete: storage::AUTO_DELETE,
            auto_delete_days: storage::AUTO_DELETE_DAYS,
            object_removal: RemovalPrefs::default(),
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

/// Reads the stored metadata choice, answering anything [`MetadataChoice`] does not spell with keeping it and a warning.
fn lenient_metadata<'de, D: Deserializer<'de>>(deserializer: D) -> Result<MetadataChoice, D::Error> {
    lenient_or(deserializer, MetadataChoice::default(), "metadata choice")
}

/// Reads the stored choice to remove the location, answering anything but a boolean with on and a warning: a value that
/// cannot be read must not put the location in a file.
fn lenient_remove_location<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, true, "location choice")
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
/// "background": .., "analytics": .., "models": {..}, "autopilot_excluded": [..], "quality": {..}, "metadata": ..,
/// "remove_location": .., "auto_delete": .., "auto_delete_days": .., "tensorrt_asked": .., "export": {..},
/// "window": {..} }`, the models, the exclusions, the qualities, the export dialog's choices and the window's
/// placement written only while they hold something.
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
        tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %error, "could not read the GUI settings; using the defaults");
        if error.kind() == io::ErrorKind::InvalidData
            && let Err(error) = std::fs::copy(&path, dir.join(BACKUP))
        {
            tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %error, "could not back up the unreadable GUI settings");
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
    //
    // On Windows a rename onto a file another process has open (an indexer, an antivirus scan) is refused with
    // `PermissionDenied` for as long as that process holds it, usually a few milliseconds, so it is tried a few times
    // before failing. Elsewhere the first answer is the answer.
    let target = dir.join(FILE);
    let mut temp = temp.into_inner();
    let mut attempts = if cfg!(windows) { 3 } else { 1 };
    loop {
        attempts -= 1;
        match temp.persist(&target) {
            Ok(_) => break,
            Err(error) if attempts > 0 && error.error.kind() == io::ErrorKind::PermissionDenied => {
                temp = error.file;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(error) => return Err(error.error),
        }
    }

    // The rename is an entry in the directory: until the directory is synced, a power cut can bring the previous file
    // back. Windows has no directory handle to sync; NTFS journals the rename itself.
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}

/// What was loaded and where it is written, as a GPUI global.
///
/// The export choices are not kept here but in [`ExportStore`]: `stored.export` stays at its default after
/// [`init_in`], and every write puts the live choices back in ([`composed`]).
struct Store {
    stored: Stored,
    /// `None` if the configuration directory could not be resolved: settings then live for this session only.
    dir: Option<PathBuf>,
    /// Whether a background [`flush_writes`] is scheduled and has not started taking what is queued. Per application
    /// rather than process-wide, so a test whose application is dropped before its flush runs leaves no other test
    /// without one.
    flush_scheduled: Arc<AtomicBool>,
}

impl Global for Store {}

/// What the export dialog remembers, as a global of its own: written on every keystroke in an affix box, so keeping it
/// in [`Store`] would notify every observer of the preferences (the canvas, the run, Autopilot, the drawer...) as the
/// user types. Written to the same file as the rest ([`composed`]).
struct ExportStore(ExportChoices);

impl Global for ExportStore {}

/// What is stored, with the live export choices in it: what a write writes.
fn composed(cx: &App) -> Stored {
    Stored { export: cx.global::<ExportStore>().0.clone(), ..cx.global::<Store>().stored.clone() }
}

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
    let mut stored = dir.as_deref().map(load).unwrap_or_default();

    cx.set_global(ExportStore(std::mem::take(&mut stored.export)));
    cx.set_global(Store { stored, dir, flush_scheduled: Arc::default() });

    cx.set_global(PendingWindow(None));

    // A Save followed at once by Quit would otherwise race the background write against the process's exit. The
    // window's placement is committed first, in this same hook, so there is no order between two hooks to get wrong.
    cx.on_app_quit(|cx| {
        // An opt-out Save still waiting for telemetry to stop is part of what quitting must keep.
        crate::analytics::settle_pending(cx);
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
    cx.global::<ExportStore>().0.clone()
}

/// Changes what the export dialog remembers with `edit` and writes it in the background, as each choice is made: there
/// is no draft, since the queue's names are drawn from these values. Leaves [`Settings`] as it is, and notifies only
/// [`observe_export`]'s observers.
pub fn update_export(cx: &mut App, edit: impl FnOnce(&mut ExportChoices)) {
    let mut choices = cx.global::<ExportStore>().0.clone();
    edit(&mut choices);
    if choices == cx.global::<ExportStore>().0 {
        return;
    }

    cx.global_mut::<ExportStore>().0 = choices;
    write_in_background(cx);
}

/// Re-renders the view `cx` belongs to whenever what the export dialog remembers changes.
pub fn observe_export<V: 'static>(cx: &mut Context<V>) -> Subscription {
    cx.observe_global::<ExportStore>(|_, cx| cx.notify())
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

    cx.global_mut::<Store>().stored = stored;
    write_in_background(cx);
}

/// Queues what is stored for writing, and schedules a background flush unless one is already waiting to run: a burst
/// of changes (a slider dragged, a name typed) is one blocked thread, not one per change.
fn write_in_background(cx: &mut App) {
    let store = cx.global::<Store>();
    let (Some(dir), scheduled) = (store.dir.clone(), store.flush_scheduled.clone()) else {
        return;
    };

    queue_write(dir, composed(cx));
    if !scheduled.swap(true, Ordering::AcqRel) {
        cx.background_spawn(async move {
            // Cleared before anything is taken: a value queued from here on is either taken by this flush or
            // schedules its own.
            scheduled.store(false, Ordering::Release);
            flush_writes();
        })
        .detach();
    }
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
            tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %dir.join(FILE).display(), %error, "could not save the GUI settings");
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
mod tests;
