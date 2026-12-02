//! Screen 17d, the Export page: one row per lossy export format, each a slider and a box its quality can be typed into.
//! `gui_tauri`'s `features/settings/ExportPage.tsx` and the parts of `stores/settings.ts` it reads (`QualityChoices`,
//! `clampQuality`, `repairQuality`).
//!
//! Also the preference the page edits, as [`Settings`] stores it: [`ExportQualities`]. No format vocabulary of this
//! crate's own: which formats take a quality, their bounds and where each starts are [`opai::export::capabilities`]'s.
//! What is added here is how the GUI file spells the record, the typed box's commit rule ([`parse_quality`]) and the
//! rows, which are presentation.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use opai::export::{ExportFormat, ExportFormats, QualityRange, capabilities};
use rust_i18n::t;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Settings;
use super::dialog::SettingsDialog;
use super::rows::card;
use crate::ui::{Input, Slider};

/// How many formats an export can be written in: [`ExportFormat::ALL`]'s length.
const FORMATS: usize = ExportFormat::ALL.len();

/// What `opai` publishes about every format, read once: it does not change while the process runs.
static CAPABILITIES: LazyLock<ExportFormats> = LazyLock::new(capabilities);

/// The quality range `format` takes, or `None` for a lossless format.
pub fn range(format: ExportFormat) -> Option<QualityRange> {
    CAPABILITIES.formats.iter().find(|capability| capability.format == format)?.quality
}

/// The formats that take a quality, each with its range, in the order `opai` publishes them: the Export page's rows.
pub fn lossy() -> impl Iterator<Item = (ExportFormat, QualityRange)> {
    CAPABILITIES
        .formats
        .iter()
        .filter_map(|capability| Some((capability.format, capability.quality?)))
}

/// The position of `format` in [`ExportFormat::ALL`]: its slot in [`ExportQualities`].
fn slot(format: ExportFormat) -> usize {
    ExportFormat::ALL.iter().position(|each| *each == format).expect("every format is in ALL")
}

/// The quality each lossy export format is written at, where the user chose one. Indexed by [`ExportFormat::ALL`]
/// position, so `opai` alone decides which slots can ever hold a value; `None` is "never chosen", which reads as the
/// format's published default.
///
/// Stored as an object keyed by format, `{"jpeg": 42}`, with only the chosen formats written, and left out of the file
/// while none is. Read by [`lenient_qualities`], through [`quality_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExportQualities([Option<u8>; FORMATS]);

impl ExportQualities {
    /// What the user chose for `format`, or `None` where they never chose.
    pub fn get(&self, format: ExportFormat) -> Option<u8> {
        self.0[slot(format)]
    }

    /// Records `quality` for `format`, brought inside its range; `None` clears it. A lossless format is ignored: it
    /// takes no quality, so there is nothing to remember.
    pub fn set(&mut self, format: ExportFormat, quality: Option<u8>) {
        if let Some(range) = range(format) {
            self.0[slot(format)] = quality.map(|quality| quality.clamp(range.min, range.max));
        }
    }

    /// Whether no format has a choice: the file then leaves the field out.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }
}

impl Serialize for ExportQualities {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let chosen: Vec<_> = ExportFormat::ALL
            .into_iter()
            .filter_map(|format| Some((format.name(), self.get(format)?)))
            .collect();
        let mut map = serializer.serialize_map(Some(chosen.len()))?;
        for (name, quality) in chosen {
            map.serialize_entry(name, &quality)?;
        }
        map.end()
    }
}

/// The quality `format` is written at: the one chosen in `record`, else its published starting value, or `None` for a
/// lossless format. What the page shows, and what the `gui-export` port writes with.
pub fn quality_for(record: &ExportQualities, format: ExportFormat) -> Option<u8> {
    let range = range(format)?;
    Some(record.get(format).unwrap_or(range.default))
}

/// The quality `stored` holds for a format taking `range`: a finite JSON number inside the bounds, rounded. Anything
/// else - a string, `null`, zero or a value outside the bounds - is `None`.
///
/// Out of bounds is dropped rather than clamped, as the reference's `repairQuality` does: a 4000 written by something
/// other than this application is no evidence the user wanted 100.
fn stored_quality(stored: &serde_json::Value, range: QualityRange) -> Option<u8> {
    let value = stored.as_f64().filter(|value| value.is_finite())?;
    (f64::from(range.min)..=f64::from(range.max)).contains(&value).then(|| value.round() as u8)
}

/// Reads the stored qualities, keeping an entry only where its key names a format that takes a quality and its value is
/// a number inside that format's bounds. Anything else is dropped with a warning, which reads as that format's starting
/// value, and costs the file nothing more. A value that is not an object reads as no choice.
pub(super) fn lenient_qualities<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ExportQualities, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut qualities = ExportQualities::default();
    let Some(entries) = value.as_object() else {
        tracing::warn!(%value, "the export qualities in the GUI settings are not an object; using the defaults");
        return Ok(qualities);
    };

    for (key, stored) in entries {
        let format = key.parse::<ExportFormat>().ok();
        let read = format.and_then(|format| Some((format, stored_quality(stored, range(format)?)?)));
        match read {
            Some((format, quality)) => qualities.set(format, Some(quality)),
            None => tracing::warn!(%key, %stored, "unusable export quality in the GUI settings; using the default"),
        }
    }
    Ok(qualities)
}

/// What a typed quality commits as: rounded and brought inside `range`, or `None` for text that is not a number, which
/// the box answers by going back to the value it held. The reference's `parseQuality`.
///
/// An empty box is `None` rather than the minimum: a user who cleared it has not finished, not asked for 1.
pub fn parse_quality(text: &str, range: QualityRange) -> Option<u8> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let value = text.parse::<f64>().ok().filter(|value| value.is_finite())?;
    Some(value.round().clamp(f64::from(range.min), f64::from(range.max)) as u8)
}

/// One lossy format's controls: the slider, its focus handle, and the box. Each holds state that must outlive a render
/// (a drag in progress, the text being typed), so they are created with the dialog rather than per frame.
struct QualityControl {
    format: ExportFormat,
    range: QualityRange,
    slider: Entity<SliderState>,
    focus: FocusHandle,
    input: Entity<InputState>,
    /// Whether the box holds text typed since its last commit that differs from the value it shows. Set by a keystroke
    /// that leaves such text, cleared by the commit.
    ///
    /// Not the same as the box having focus: moving focus out of it draws a frame, and syncs the controls, before
    /// the box reports `Blur`, so a sync that went by focus alone would put the draft's value back over the text the
    /// commit is about to read. Cleared by [`ExportControls::flush`] too.
    ///
    /// Also what makes a commit happen at all: Enter or leaving the box with nothing typed records nothing.
    editing: Rc<Cell<bool>>,
}

/// The Export page's controls, one per format that takes a quality, in the order `opai` publishes them.
///
/// **The draft stays the only truth.** A slider's change and a box's commit write into the draft; [`Self::sync`] puts
/// the draft's value back into each slider, and each box not being edited, before the page is drawn. So Reset, a drag
/// and a commit all reach both controls, and no second copy of a value is kept.
pub struct ExportControls {
    rows: Vec<QualityControl>,
    _subscriptions: Vec<Subscription>,
}

impl ExportControls {
    /// The controls for `draft`'s qualities, wired to the dialog `cx` belongs to.
    pub fn new(draft: &Settings, window: &mut Window, cx: &mut Context<SettingsDialog>) -> Self {
        let mut rows = Vec::new();
        let mut subscriptions = Vec::new();

        for (format, range) in lossy() {
            let value = quality_for(&draft.quality, format).unwrap_or(range.default);
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(f32::from(range.min))
                    .max(f32::from(range.max))
                    .step(1.0)
                    .default_value(f32::from(value))
            });
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value.to_string()));

            // A drag, or an arrow key, sets the quality as it goes, as the reference's `onValueChange` does.
            subscriptions.push(cx.subscribe(&slider, move |dialog, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let quality = value.end().round().clamp(f32::from(range.min), f32::from(range.max)) as u8;
                    dialog.edit(|draft| draft.quality.set(format, Some(quality)), cx);
                }
            }));
            // Only Enter and leaving the box commit: typing "4" on the way to "42" moves nothing. And only text typed
            // since the last commit does: focusing a box and leaving it untouched records no choice, so a format the
            // user never set keeps following its published default. The reference commits the shown value there.
            let editing = Rc::new(Cell::new(false));
            subscriptions.push(cx.subscribe_in(&input, window, {
                let editing = editing.clone();
                move |dialog, input, event: &InputEvent, window, cx| match event {
                    // Kit also reports a change that leaves the text as it was (one follows Enter), so what counts is
                    // whether the box now holds something other than the value it shows.
                    InputEvent::Change => {
                        let shown = quality_for(&dialog.draft().quality, format).unwrap_or(range.default);
                        editing.set(input.read(cx).value() != shown.to_string());
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        if editing.replace(false) {
                            commit(dialog, format, range, input, window, cx);
                        }
                    }
                    InputEvent::Focus => {}
                }
            }));

            let focus = cx.focus_handle().tab_stop(true);
            rows.push(QualityControl { format, range, slider, focus, input, editing });
        }
        Self { rows, _subscriptions: subscriptions }
    }

    /// The value row `index`'s slider holds, and the text its box holds.
    #[cfg(test)]
    pub fn shown(&self, index: usize, cx: &App) -> (f32, String) {
        let row = &self.rows[index];
        (row.slider.read(cx).value().end(), row.input.read(cx).value().to_string())
    }

    /// Row `index`'s box.
    #[cfg(test)]
    pub fn input(&self, index: usize) -> Entity<InputState> {
        self.rows[index].input.clone()
    }

    /// Commits into `draft` the text of every box typed in since its last commit, as leaving the box would.
    ///
    /// For Save, Reset and a page change. In the reference, pressing one of those takes focus from the box first, so the
    /// box commits before the press acts. GPUI reports the box's `Blur` only after the press has run, so without this
    /// Save would drop the typed value, and a `Blur` arriving after Reset would write it back over the reset.
    pub fn flush(&self, draft: &mut Settings, cx: &App) {
        for row in &self.rows {
            if row.editing.replace(false)
                && let Some(quality) = parse_quality(&row.input.read(cx).value(), row.range)
            {
                draft.quality.set(row.format, Some(quality));
            }
        }
    }

    /// Puts `draft`'s quality into each slider, and into each box that is not being edited, where they differ.
    ///
    /// A slider is written only when its value differs, so a drag, which writes the draft first, finds them agreeing
    /// and is not fought. A box holding text not yet committed keeps it until it commits; one that has focus but holds
    /// no new text follows the draft, so Reset reaches it.
    pub fn sync(&self, draft: &Settings, window: &mut Window, cx: &mut App) {
        for row in &self.rows {
            let value = quality_for(&draft.quality, row.format).unwrap_or(row.range.default);

            if row.slider.read(cx).value().end() != f32::from(value) {
                row.slider.update(cx, |slider, cx| slider.set_value(f32::from(value), window, cx));
            }
            let input = row.input.read(cx);
            if !row.editing.get() && input.value() != value.to_string() {
                row.input.update(cx, |input, cx| input.set_value(value.to_string(), window, cx));
            }
        }
    }
}

/// Commits what `input` holds as `format`'s quality: a number is rounded, brought inside `range` and written into the
/// draft; anything else leaves the draft alone. Either way the box then shows the draft's value, as the reference's box
/// does once it drops its own text, so "250" reads back as "100" and "abc" as what it held.
fn commit(
    dialog: &mut SettingsDialog,
    format: ExportFormat,
    range: QualityRange,
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) {
    if let Some(quality) = parse_quality(&input.read(cx).value(), range) {
        dialog.edit(|draft| draft.quality.set(format, Some(quality)), cx);
    }
    let shown = quality_for(&dialog.draft().quality, format).unwrap_or(range.default).to_string();
    if input.read(cx).value() != shown {
        input.update(cx, |input, cx| input.set_value(shown, window, cx));
    }
    cx.notify();
}

/// A row's `grid-cols-[72px_minmax(0,1fr)_56px]` fixed columns, as a flex row, which GPUI can lay out.
const NAME_COLUMN: Pixels = px(72.0);
const BOX_COLUMN: Pixels = px(56.0);
/// A row's `h-14`.
const ROW_HEIGHT: Pixels = px(56.0);

/// What `format` is called: its catalogue name where one exists, which the four lossy formats all have, and its own
/// spelling in capitals where none does, as the reference's `defaultValue: format.toUpperCase()` does, so a format a
/// later `opai` publishes a quality for gets a readable row before a catalogue names it.
fn format_name(format: ExportFormat) -> String {
    let key = format!("settings.export.{}.title", format.name());
    let name = t!(&key).to_string();
    if name == key { format.name().to_uppercase() } else { name }
}

/// The page: one card, one row per format that takes a quality.
pub fn body(controls: &ExportControls, cx: &App) -> impl IntoElement {
    card(controls.rows.iter().enumerate().map(|(index, row)| quality_row(index, row, cx)), cx)
}

/// One format: its name, the slider, and the box its quality can be typed into.
fn quality_row(index: usize, row: &QualityControl, cx: &App) -> AnyElement {
    let name = format_name(row.format);
    let slider = Slider::new(&row.slider).track(cx.theme().input).focus(&row.focus).label(name.clone());
    let input = Input::new(SharedString::from(format!("settings-quality-{index}-box")), &row.input)
        .label(t!("settings.export.valueLabel", format = name).to_string());

    div()
        .debug_selector(move || format!("settings-quality-{index}"))
        .flex()
        .items_center()
        .gap_5()
        .px_4()
        .h(ROW_HEIGHT)
        .child(div().flex_none().w(NAME_COLUMN).text_sm().line_height(px(20.0)).child(name))
        .child(
            div()
                .debug_selector(move || format!("settings-quality-{index}-slider"))
                .flex()
                .flex_1()
                .min_w_0()
                .child(slider),
        )
        .child(
            div()
                .debug_selector(move || format!("settings-quality-{index}-input"))
                .flex()
                .flex_none()
                .w(BOX_COLUMN)
                .child(input),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use opai::export::ExportFormat::{self, Avif, Bmp, Gif, Heic, Jpeg, Png, Tiff, Webp};

    use super::{ExportQualities, lenient_qualities, lossy, parse_quality, quality_for, range};

    fn read(json: serde_json::Value) -> ExportQualities {
        lenient_qualities(json).unwrap()
    }

    fn with(entries: &[(ExportFormat, u8)]) -> ExportQualities {
        let mut record = ExportQualities::default();
        for &(format, quality) in entries {
            record.set(format, Some(quality));
        }
        record
    }

    #[test]
    fn the_lossy_formats_are_avif_heic_jpeg_and_webp_in_that_order() {
        assert_eq!(lossy().map(|(format, _)| format).collect::<Vec<_>>(), [Avif, Heic, Jpeg, Webp]);
    }

    #[test]
    fn a_record_is_written_for_the_chosen_formats_only_and_read_back() {
        let record = ExportQualities::default();
        assert!(record.is_empty());
        assert_eq!(serde_json::to_value(record).unwrap(), serde_json::json!({}));

        let record = with(&[(Webp, 30), (Jpeg, 42)]);
        let json = serde_json::to_value(record).unwrap();

        assert_eq!(json, serde_json::json!({"jpeg": 42, "webp": 30}));
        assert_eq!(read(json), record);
    }

    #[test]
    fn an_unusable_entry_is_dropped_and_the_rest_kept() {
        for (key, value) in [
            ("bogus", serde_json::json!(50)),
            ("png", serde_json::json!(50)),
            ("webp", serde_json::json!("90")),
            ("webp", serde_json::json!(0)),
            ("webp", serde_json::json!(101)),
            ("webp", serde_json::json!(-5)),
            ("webp", serde_json::json!(null)),
            ("jpg", serde_json::json!(50)),
        ] {
            let mut entries = serde_json::Map::new();
            entries.insert("jpeg".into(), serde_json::json!(42));
            entries.insert(key.into(), value.clone());

            assert_eq!(read(serde_json::Value::Object(entries)), with(&[(Jpeg, 42)]), "{key}: {value}");
        }
    }

    #[test]
    fn a_record_that_is_not_an_object_reads_as_empty() {
        assert!(read(serde_json::json!([42])).is_empty());
        assert!(read(serde_json::json!(42)).is_empty());
        assert!(read(serde_json::json!(null)).is_empty());
    }

    #[test]
    fn a_fraction_inside_the_bounds_is_rounded() {
        assert_eq!(read(serde_json::json!({"jpeg": 41.6})), with(&[(Jpeg, 42)]));
    }

    #[test]
    fn an_empty_record_reads_each_format_at_its_published_default() {
        let record = ExportQualities::default();
        let read: Vec<_> = ExportFormat::ALL.map(|format| (format, quality_for(&record, format))).into();

        assert_eq!(
            read,
            [
                (Avif, Some(60)),
                (Bmp, None),
                (Gif, None),
                (Heic, Some(60)),
                (Jpeg, Some(90)),
                (Png, None),
                (Tiff, None),
                (Webp, Some(75)),
            ]
        );
    }

    #[test]
    fn a_stored_value_wins_and_setting_one_format_leaves_the_others() {
        let mut record = with(&[(Avif, 10)]);
        record.set(Jpeg, Some(42));

        assert_eq!(quality_for(&record, Jpeg), Some(42));
        assert_eq!(quality_for(&record, Avif), Some(10));
        assert_eq!(quality_for(&record, Heic), Some(60));
        assert_eq!(quality_for(&record, Webp), Some(75));
    }

    #[test]
    fn a_lossless_format_takes_no_quality() {
        let mut record = ExportQualities::default();
        record.set(Png, Some(50));

        assert!(record.is_empty());
        assert_eq!(quality_for(&record, Png), None);
    }

    #[test]
    fn typed_text_is_rounded_and_clamped_or_refused() {
        let jpeg = range(Jpeg).unwrap();

        for (text, expected) in [
            ("42", Some(42)),
            ("250", Some(100)),
            ("0", Some(1)),
            ("", None),
            ("  ", None),
            ("abc", None),
            ("41.6", Some(42)),
            (" 7 ", Some(7)),
            ("-5", Some(1)),
            ("inf", None),
            ("NaN", None),
        ] {
            assert_eq!(parse_quality(text, jpeg), expected, "{text:?}");
        }
    }
}
