//! The application's usage events, under the names and parameter names `gui_tauri`'s window sent them with
//! (`frontend/lib/events.ts`) and the command line sends its own with (`cli/src/events.rs`).
//!
//! `gui_tauri` sent them through Faro, from its webview. Here each one is an `info` record under [`TARGET`], the event's
//! name as its message and each parameter a field of the same name, and it reaches the collector as every other record
//! does, only while telemetry runs. An event the command line also sends has the same name, the same fields and the
//! same spellings, so the two applications are queried alike and told apart by the application that sent them.
//!
//! **A closed vocabulary.** Every value is a count, a duration, a yes-or-no, the window's size, one of the fixed
//! spellings below, or [`format_list`]'s output. Never a path, a name, a folder, an image's dimensions, text the user
//! typed or an error's text: no function here takes a string a caller could fill with one.

use std::path::PathBuf;
use std::time::Duration;

use opai::export::FormatChoice;
use opai::{ExecutionProvider, Family};

use crate::i18n::Language;
use crate::preview::PreviewMode;
use crate::settings::pages::Field;
use crate::settings::{Background, Settings};

/// The target every event is recorded under.
pub const TARGET: &str = "gui::event";

/// How images came in: the drawer's Add images (`browse`), the empty canvas's control (`empty`), or a drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Browse,
    Empty,
    Drop,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Self::Browse => "browse",
            Self::Empty => "empty",
            Self::Drop => "drop",
        }
    }
}

/// Who added an enhancement: the user, from the menu, or Autopilot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnhancementSource {
    Manual,
    Autopilot,
}

impl EnhancementSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Autopilot => "autopilot",
        }
    }
}

/// A preference `settings_saved` may name, spelled as `gui_tauri`'s settings keys are. Never the analytics choice,
/// which has no variant here: an opt-out that is reported is not one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingKey {
    Language,
    RememberWindow,
    Background,
    Processor,
    Models,
    AutopilotExcluded,
    Quality,
    AutoDelete,
    AutoDeleteDays,
}

impl SettingKey {
    /// Every key, in the settings surface's order.
    pub const ALL: [Self; 9] = [
        Self::Language,
        Self::RememberWindow,
        Self::Background,
        Self::Processor,
        Self::Models,
        Self::AutopilotExcluded,
        Self::Quality,
        Self::AutoDelete,
        Self::AutoDeleteDays,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Language => "language",
            Self::RememberWindow => "rememberWindow",
            Self::Background => "background",
            Self::Processor => "processor",
            Self::Models => "models",
            Self::AutopilotExcluded => "autopilotExcluded",
            Self::Quality => "quality",
            Self::AutoDelete => "autoDelete",
            Self::AutoDeleteDays => "autoDeleteDays",
        }
    }

    /// The settings surface's field this key names.
    fn field(self) -> Field {
        match self {
            Self::Language => Field::Language,
            Self::RememberWindow => Field::RememberWindow,
            Self::Background => Field::Background,
            Self::Processor => Field::Processor,
            Self::Models => Field::Models,
            Self::AutopilotExcluded => Field::AutopilotExcluded,
            Self::Quality => Field::Quality,
            Self::AutoDelete => Field::AutoDelete,
            Self::AutoDeleteDays => Field::AutoDeleteDays,
        }
    }
}

/// The preferences that differ between `before` and `after`, sorted by their spelling. Never the analytics choice.
pub fn changed_settings(before: &Settings, after: &Settings) -> Vec<SettingKey> {
    let mut changed: Vec<SettingKey> = SettingKey::ALL
        .into_iter()
        .filter(|key| {
            // The field alone carried over from `after`: anything that differs then is that field.
            let mut probe = *before;
            key.field().copy(after, &mut probe);
            probe != *before
        })
        .collect();
    changed.sort_by_key(|key| key.as_str());

    changed
}

// ── The events ────────────────────────────────────────────────────────────────────────────────────────────────────

/// Once per launch, when setup succeeds: what people run with, and the window's size in logical pixels.
pub fn app_ready(
    processor: ExecutionProvider,
    language: Language,
    background: Background,
    autopilot: bool,
    window_width: u32,
    window_height: u32,
) {
    let (processor, language, background) = (processor_name(processor), language.tag(), background_name(background));
    tracing::info!(target: TARGET, processor, language, background, autopilot, window_width, window_height, "app_ready");
}

/// Images admitted: how many, how they came in, and their types.
pub fn files_added(paths: &[PathBuf], source: Source) {
    let (count, source, formats) = (paths.len(), source.as_str(), formats_of(paths));
    tracing::info!(target: TARGET, count, source, formats = %formats, "files_added");
}

/// A drop that held files this application cannot open: how many, and their types.
pub fn files_refused(paths: &[PathBuf]) {
    let (count, formats) = (paths.len(), formats_of(paths));
    tracing::info!(target: TARGET, count, formats = %formats, "files_refused");
}

/// An enhancement added to an image, by the user or by Autopilot.
pub fn enhancement_added(family: Family, source: EnhancementSource) {
    let (family, source) = (family_name(family), source.as_str());
    tracing::info!(target: TARGET, family, source, "enhancement_added");
}

/// An enhancement the user removed.
pub fn enhancement_removed(family: Family) {
    let family = family_name(family);
    tracing::info!(target: TARGET, family, "enhancement_removed");
}

/// An analysis the user started, completed: how many enhancements it suggested, zero included. Never an export's own.
pub fn autopilot_run(count: usize) {
    tracing::info!(target: TARGET, count, "autopilot_run");
}

/// The comparison view changed.
pub fn preview_mode_changed(mode: PreviewMode) {
    let mode = preview_mode_name(mode);
    tracing::info!(target: TARGET, mode, "preview_mode_changed");
}

/// A framing that changes something was applied: whether it rotates, flips, or keeps a ratio. Never where, or how
/// large.
pub fn crop_applied(rotated: bool, flipped: bool, has_ratio: bool) {
    tracing::info!(target: TARGET, rotated, flipped, has_ratio, "crop_applied");
}

/// A batch export started.
pub fn export_started(file_count: usize, format: FormatChoice, processor: ExecutionProvider) {
    let (format, processor) = (format.to_string(), processor_name(processor));
    tracing::info!(target: TARGET, file_count, format = %format, processor, "export_started");
}

/// A batch export ended, run to the end or not. Milliseconds, unbucketed.
pub fn export_finished(file_count: usize, exported: usize, completed: bool, duration: Duration) {
    // Saturated rather than truncated: a `u64` is what a field records as an integer.
    let duration_ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
    tracing::info!(target: TARGET, file_count, exported, completed, duration_ms, "export_finished");
}

/// Settings saved with something changed: which preferences, sorted and joined by commas. Their values are in the next
/// launch's `app_ready`.
pub fn settings_saved(changed: &[SettingKey]) {
    let changed = changed.iter().map(|key| key.as_str()).collect::<Vec<_>>().join(",");
    tracing::info!(target: TARGET, changed = %changed, "settings_saved");
}

/// The TensorRT question answered.
pub fn tensorrt_prompt_answered(accepted: bool) {
    tracing::info!(target: TARGET, accepted, "tensorrt_prompt_answered");
}

/// The update notice followed to the releases page.
pub fn update_opened() {
    tracing::info!(target: TARGET, "update_opened");
}

// ── Spellings ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The file types in one import: sorted, distinct, lowercase extensions joined by commas. Sorted and de-duplicated so
/// "jpg then raw" and "raw then jpg" are one value on a dashboard. Extensions only, never a file's name.
pub fn format_list<'a>(extensions: impl IntoIterator<Item = &'a str>) -> String {
    let mut extensions: Vec<String> = extensions
        .into_iter()
        .map(|extension| extension.trim_start_matches('.').to_lowercase())
        .filter(|extension| !extension.is_empty())
        .collect();
    extensions.sort();
    extensions.dedup();

    extensions.join(",")
}

/// [`format_list`] over the files at `paths`, reading each one's extension and nothing else of it.
pub fn formats_of(paths: &[PathBuf]) -> String {
    format_list(paths.iter().filter_map(|path| path.extension()).filter_map(|extension| extension.to_str()))
}

/// `processor` as `gui_tauri`'s settings and the command line's `--processor` spell it.
fn processor_name(processor: ExecutionProvider) -> &'static str {
    match processor {
        ExecutionProvider::Auto => "auto",
        ExecutionProvider::Cpu => "cpu",
        ExecutionProvider::CoreMl => "coreml",
        ExecutionProvider::Cuda => "cuda",
        ExecutionProvider::TensorRt => "tensorrt",
        ExecutionProvider::WebGpu => "webgpu",
    }
}

/// `background` as the settings file spells it.
fn background_name(background: Background) -> &'static str {
    match background {
        Background::Particles => "particles",
        Background::Dotted => "dotted",
    }
}

/// `mode` as the settings file spells it.
fn preview_mode_name(mode: PreviewMode) -> &'static str {
    match mode {
        PreviewMode::Full => "full",
        PreviewMode::Side => "side",
        PreviewMode::Split => "split",
    }
}

/// `family` as `gui_tauri`'s `Family` type, the library's serde and the command line spell it.
fn family_name(family: Family) -> &'static str {
    match family {
        Family::Detection => "detection",
        Family::Denoise => "denoise",
        Family::FaceRecovery => "face_recovery",
        Family::Colorization => "colorization",
        Family::LightAdjustment => "light_adjustment",
        Family::ColorBalance => "color_balance",
        Family::Sharpen => "sharpen",
        Family::Upscale => "upscale",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use opai::export::ExportFormat;
    use tracing::Level;

    use super::*;
    use crate::test_log::{SeenEvent, recorded};

    /// The one event `emit` recorded, checked to be an `info` record under [`TARGET`] named `name`.
    fn only(emit: impl FnOnce(), name: &str) -> SeenEvent {
        let (seen, ()) = recorded(emit);
        let [event] = seen.events.as_slice() else { panic!("{:#?}", seen.events) };
        assert_eq!(event.level, Level::INFO);
        assert_eq!(event.target, TARGET);
        assert_eq!(event.field("message"), Some(name));

        event.clone()
    }

    fn fields(event: &SeenEvent) -> BTreeMap<&str, &str> {
        event
            .fields
            .iter()
            .filter(|(name, _)| name != "message")
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect()
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_format_list_is_sorted_distinct_and_lowercase_and_names_no_file() {
        let opened = paths(&["/home/me/Holiday.JPG", "scan.tiff", "IMG_2.jpg"]);
        assert_eq!(formats_of(&opened), "jpg,tiff");
        assert_eq!(format_list([".PNG", "png", "", "cr2"]), "cr2,png");
        assert_eq!(formats_of(&paths(&["noext"])), "");

        let event = only(|| files_added(&opened, Source::Browse), "files_added");
        assert_eq!(fields(&event), BTreeMap::from([("count", "3"), ("source", "browse"), ("formats", "jpg,tiff")]));
        assert!(event.fields.iter().all(|(_, value)| !value.contains("Holiday") && !value.contains("IMG_2")));
    }

    #[test]
    fn each_event_carries_its_parameters_under_the_references_names() {
        let event = only(
            || app_ready(ExecutionProvider::CoreMl, Language::detected(), Background::Dotted, true, 1280, 720),
            "app_ready",
        );
        let carried = fields(&event);
        assert_eq!(
            carried.keys().copied().collect::<Vec<_>>(),
            ["autopilot", "background", "language", "processor", "window_height", "window_width"]
        );
        assert_eq!(
            (carried["processor"], carried["background"], carried["window_width"], carried["window_height"]),
            ("coreml", "dotted", "1280", "720")
        );

        let event = only(|| files_refused(&paths(&["a.MOV", "b.pdf"])), "files_refused");
        assert_eq!(fields(&event), BTreeMap::from([("count", "2"), ("formats", "mov,pdf")]));

        let event = only(|| enhancement_added(Family::FaceRecovery, EnhancementSource::Autopilot), "enhancement_added");
        assert_eq!(fields(&event), BTreeMap::from([("family", "face_recovery"), ("source", "autopilot")]));

        let event = only(|| enhancement_removed(Family::Upscale), "enhancement_removed");
        assert_eq!(fields(&event), BTreeMap::from([("family", "upscale")]));

        assert_eq!(fields(&only(|| autopilot_run(0), "autopilot_run")), BTreeMap::from([("count", "0")]));

        let event = only(|| preview_mode_changed(PreviewMode::Split), "preview_mode_changed");
        assert_eq!(fields(&event), BTreeMap::from([("mode", "split")]));

        let event = only(|| crop_applied(true, false, true), "crop_applied");
        assert_eq!(
            fields(&event),
            BTreeMap::from([("rotated", "true"), ("flipped", "false"), ("has_ratio", "true")])
        );

        let event = only(
            || export_started(4, FormatChoice::Format(ExportFormat::Jpeg), ExecutionProvider::Auto),
            "export_started",
        );
        assert_eq!(fields(&event), BTreeMap::from([("file_count", "4"), ("format", "jpeg"), ("processor", "auto")]));

        let event = only(|| export_finished(5, 2, false, Duration::from_millis(1_250)), "export_finished");
        assert_eq!(
            fields(&event),
            BTreeMap::from([("file_count", "5"), ("exported", "2"), ("completed", "false"), ("duration_ms", "1250")])
        );

        let event = only(|| settings_saved(&[SettingKey::Background, SettingKey::Language]), "settings_saved");
        assert_eq!(fields(&event), BTreeMap::from([("changed", "background,language")]));

        let event = only(|| tensorrt_prompt_answered(false), "tensorrt_prompt_answered");
        assert_eq!(fields(&event), BTreeMap::from([("accepted", "false")]));

        assert!(fields(&only(update_opened, "update_opened")).is_empty());
    }

    #[test]
    fn the_analytics_choice_is_never_a_changed_setting() {
        let before = Settings::default();
        let after = Settings { analytics: !before.analytics, ..before };
        assert!(changed_settings(&before, &after).is_empty());

        // Every other field the surface holds is a key, and the analytics choice is the one that is not.
        let keyed: Vec<Field> = SettingKey::ALL.into_iter().map(SettingKey::field).collect();
        let unkeyed: Vec<Field> = Field::ALL.into_iter().filter(|field| !keyed.contains(field)).collect();
        assert_eq!(unkeyed, [Field::Analytics]);
    }

    #[test]
    fn the_changed_settings_are_sorted_by_their_spelling() {
        let before = Settings::default();
        let after = Settings {
            analytics: !before.analytics,
            remember_window: !before.remember_window,
            background: Background::Dotted,
            processor: ExecutionProvider::Cpu,
            ..before
        };

        assert_eq!(
            changed_settings(&before, &after),
            [SettingKey::Background, SettingKey::Processor, SettingKey::RememberWindow]
        );
        assert!(changed_settings(&before, &before).is_empty());
    }

    /// Each `tracing::info!(target: TARGET, <fields>, "<event>")` in `source`, as the event's name and its field
    /// names.
    fn catalogue(source: &str) -> BTreeMap<String, Vec<String>> {
        let mut events = BTreeMap::new();
        let code = &source[..source.find("#[cfg(test)]").unwrap_or(source.len())];
        for call in code.split("tracing::info!(target: TARGET").skip(1) {
            let call = &call[..call.find(");").expect("a closed call")];
            let mut parts: Vec<&str> = call.split(',').map(str::trim).filter(|part| !part.is_empty()).collect();
            let name = parts.pop().expect("a name").trim_matches('"').to_string();
            let names = parts.iter().map(|part| part.split('=').next().unwrap_or(part).trim().to_string()).collect();
            events.insert(name, names);
        }

        events
    }

    #[test]
    fn the_events_the_command_line_also_sends_share_its_names_and_fields() {
        let ours = catalogue(include_str!("events.rs"));
        let theirs = catalogue(include_str!("../../cli/src/events.rs"));
        assert!(theirs.len() >= 5, "the command line's catalogue was not read: {theirs:?}");

        for (event, fields) in &theirs {
            let mine = ours.get(event).unwrap_or_else(|| panic!("`{event}` is the command line's and not ours"));
            for field in fields {
                assert!(mine.contains(field), "`{event}` carries `{field}` on the command line and not here: {mine:?}");
            }
        }

        // And the thirteen the reference's window sent.
        let names: Vec<&str> = ours.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "app_ready",
                "autopilot_run",
                "crop_applied",
                "enhancement_added",
                "enhancement_removed",
                "export_finished",
                "export_started",
                "files_added",
                "files_refused",
                "preview_mode_changed",
                "settings_saved",
                "tensorrt_prompt_answered",
                "update_opened"
            ]
        );
    }
}
