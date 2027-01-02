//! Screen 18d, the Export page: one row per lossy export format, each a slider and a box its quality can be typed into,
//! then what metadata exported files keep.
//!
//! Also the preference the page edits, as [`Settings`] stores it: [`ExportQualities`]. No format vocabulary of this
//! crate's own: which formats take a quality, their bounds and where each starts are [`opai::export::capabilities`]'s.
//! What is added here is how the GUI file spells the record, the typed box's commit rule ([`parse_quality`]) and the
//! rows, which are presentation.

use std::sync::LazyLock;

use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use opai::export::{ExportFormat, ExportFormats, MetadataChoice, QualityRange, capabilities};
use rust_i18n::t;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Settings;
use super::dialog::SettingsDialog;
use super::rows::{CommittedBox, card, edit, parse_clamped, row, switch};
use crate::theme::ActiveAppTheme;
use crate::ui::{Input, Segment, SegmentedControl, Slider};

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
/// lossless format. What the page shows, and what an export writes with.
pub fn quality_for(record: &ExportQualities, format: ExportFormat) -> Option<u8> {
    let range = range(format)?;
    Some(record.get(format).unwrap_or(range.default))
}

/// The quality `stored` holds for a format taking `range`: a finite JSON number inside the bounds, rounded. Anything
/// else - a string, `null`, zero or a value outside the bounds - is `None`.
///
/// Out of bounds is dropped rather than clamped: a 4000 written by something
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
/// the box answers by going back to the value it held. Over the shared [`parse_clamped`].
pub fn parse_quality(text: &str, range: QualityRange) -> Option<u8> {
    parse_clamped(text, f64::from(range.min), f64::from(range.max)).map(|value| value as u8)
}

/// One lossy format's controls: the slider, its focus handle, and the box. Each holds state that must outlive a render
/// (a drag in progress, the text being typed), so they are created with the dialog rather than per frame.
struct QualityControl {
    format: ExportFormat,
    range: QualityRange,
    slider: Entity<SliderState>,
    focus: FocusHandle,
    /// The box, committed only on Enter or on leaving it, and only for text typed since its last commit: focusing a box
    /// and leaving it untouched records no choice, so a format the user never set keeps following its published
    /// default.
    quality_box: CommittedBox,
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

            // The dialog is a cached view, which only what it observes redraws: the thumb moves as the slider changes.
            subscriptions.push(cx.observe(&slider, |_, _, cx| cx.notify()));
            // A drag, or an arrow key, sets the quality as it goes.
            subscriptions.push(cx.subscribe(&slider, move |dialog, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let quality = value.end().round().clamp(f32::from(range.min), f32::from(range.max)) as u8;
                    dialog.edit(|draft| draft.quality.set(format, Some(quality)), cx);
                }
            }));
            let (quality_box, committing) = CommittedBox::new(
                draft,
                move |draft| quality_for(&draft.quality, format).unwrap_or(range.default).to_string(),
                move |text, draft| {
                    if let Some(quality) = parse_quality(text, range) {
                        draft.quality.set(format, Some(quality));
                    }
                },
                window,
                cx,
            );
            subscriptions.push(committing);

            let focus = cx.focus_handle().tab_stop(true);
            rows.push(QualityControl { format, range, slider, focus, quality_box });
        }
        Self { rows, _subscriptions: subscriptions }
    }

    /// The value row `index`'s slider holds, and the text its box holds.
    #[cfg(test)]
    pub fn shown(&self, index: usize, cx: &App) -> (f32, String) {
        let row = &self.rows[index];
        (row.slider.read(cx).value().end(), row.quality_box.input.read(cx).value().to_string())
    }

    /// Row `index`'s box.
    #[cfg(test)]
    pub fn input(&self, index: usize) -> Entity<gpui_kit::component::input::InputState> {
        self.rows[index].quality_box.input.clone()
    }

    /// Commits into `draft` the text of every box typed in since its last commit, as leaving the box would. For Save,
    /// Reset and a page change: see [`CommittedBox::flush`].
    pub fn flush(&self, draft: &mut Settings, cx: &App) {
        for row in &self.rows {
            row.quality_box.flush(draft, cx);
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
            row.quality_box.sync(draft, window, cx);
        }
    }
}

/// A row's fixed columns, the name's and the box's, either side of the slider's, as a flex row.
const NAME_COLUMN: Pixels = px(72.0);
const BOX_COLUMN: Pixels = px(56.0);
/// A row's height.
const ROW_HEIGHT: Pixels = px(56.0);
/// The Metadata control's width, which a translation too long for it widens.
const METADATA_WIDTH: Pixels = px(200.0);

/// What `format` is called: its catalogue name where one exists, which the four lossy formats all have, and its own
/// spelling in capitals where none does, so a format a later `opai` publishes a quality for gets a readable row before
/// a catalogue names it.
fn format_name(format: ExportFormat) -> String {
    format_name_in(&rust_i18n::locale(), format.name())
}

/// [`format_name`] for the format spelled `name`, in `language`.
///
/// Asked through `_rust_i18n_try_translate`, as [`crate::i18n::t_plural_with_in`] does: `t!` answers a missing key with
/// `"{locale}.{key}"`, never the bare key, so comparing its answer to the key could never see one missing.
fn format_name_in(language: &str, name: &str) -> String {
    crate::_rust_i18n_try_translate(language, format!("settings.export.{name}.title"))
        .map_or_else(|| name.to_uppercase(), std::borrow::Cow::into_owned)
}

/// The page: a card with one row per format that takes a quality, then the metadata card, drawn from `draft` and
/// writing to it through `dialog`.
pub fn body(
    controls: &ExportControls,
    draft: &Settings,
    dialog: &WeakEntity<SettingsDialog>,
    cx: &App,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(card(controls.rows.iter().enumerate().map(|(index, row)| quality_row(index, row, cx)), cx))
        .child(card([metadata_row(draft, dialog, cx), location_row(draft, dialog, cx)], cx))
}

/// Whether exported files keep their source's metadata. The colour profile is kept either way, so it is not offered.
fn metadata_row(draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> AnyElement {
    let segments = MetadataChoice::ALL
        .into_iter()
        .map(|choice| {
            let label = match choice {
                MetadataChoice::Keep => t!("settings.export.metadata.keep"),
                MetadataChoice::None => t!("settings.export.metadata.none"),
            };
            Segment::text(choice, label.to_string())
        })
        .collect();
    let control = div().flex_none().min_w(METADATA_WIDTH).child(
        SegmentedControl::new("settings-metadata", segments)
            .labelled()
            .selected(Some(draft.metadata))
            .on_change({
                let dialog = dialog.clone();
                move |metadata, _, cx| {
                    let metadata = *metadata;
                    edit(&dialog, cx, |draft| draft.metadata = metadata);
                }
            }),
    );

    row(
        t!("settings.export.metadata.title").to_string(),
        t!("settings.export.metadata.description").to_string(),
        control,
        cx,
    )
}

/// How the Remove location row is shown.
#[derive(Debug, PartialEq, Eq)]
struct LocationDisplay {
    /// Whether the switch is on.
    on: bool,
    /// Whether the switch is unavailable and the row's label dimmed.
    locked: bool,
    /// The translation key of the line under the label.
    description: &'static str,
}

impl LocationDisplay {
    /// While no metadata is kept the switch is on and unavailable, whatever the draft holds: the user's own choice
    /// stays there for when metadata is kept again.
    fn of(draft: &Settings) -> Self {
        match draft.metadata {
            MetadataChoice::Keep => {
                Self { on: draft.remove_location, locked: false, description: "settings.export.location.description" }
            }
            MetadataChoice::None => Self { on: true, locked: true, description: "settings.export.location.removed" },
        }
    }
}

/// Whether the metadata kept leaves out the location, shown as [`LocationDisplay`] says.
fn location_row(draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> AnyElement {
    let title = t!("settings.export.location.title").to_string();
    let LocationDisplay { on, locked, description } = LocationDisplay::of(draft);
    let color = if locked { cx.app_theme().foreground_dim } else { cx.theme().foreground };
    let control = div().flex_none().debug_selector(|| "settings-remove-location".into()).child(
        switch("settings-remove-location", cx)
            .checked(on)
            .disabled(locked)
            .label(title.clone())
            .on_change({
                let dialog = dialog.clone();
                move |remove_location, _, cx| {
                    let remove_location = *remove_location;
                    edit(&dialog, cx, |draft| draft.remove_location = remove_location);
                }
            }),
    );

    row(div().text_color(color).child(title), t!(description).to_string(), control, cx)
}

/// One format: its name, the slider, and the box its quality can be typed into.
fn quality_row(index: usize, row: &QualityControl, cx: &App) -> AnyElement {
    let name = format_name(row.format);
    let slider = Slider::new(&row.slider).track(cx.theme().input).focus(&row.focus).label(name.clone());
    let input = Input::new(SharedString::from(format!("settings-quality-{index}-box")), &row.quality_box.input)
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

    use super::{
        ExportQualities, LocationDisplay, MetadataChoice, Settings, lenient_qualities, lossy, parse_quality,
        quality_for, range,
    };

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
    fn remove_location_is_shown_on_and_locked_while_no_metadata_is_kept_and_as_chosen_otherwise() {
        for remove_location in [false, true] {
            let shown = |metadata| LocationDisplay::of(&Settings { metadata, remove_location, ..Settings::default() });

            assert_eq!(
                shown(MetadataChoice::None),
                LocationDisplay { on: true, locked: true, description: "settings.export.location.removed" }
            );
            assert_eq!(
                shown(MetadataChoice::Keep),
                LocationDisplay {
                    on: remove_location,
                    locked: false,
                    description: "settings.export.location.description"
                }
            );
        }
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

    #[test]
    fn a_format_without_a_catalogue_name_is_its_spelling_in_capitals() {
        assert_eq!(super::format_name_in("en", "bmp"), "BMP");
        assert!(!super::format_name_in("en", "jpeg").contains("settings.export"));
    }
}
