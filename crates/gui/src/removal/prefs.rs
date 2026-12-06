//! What the Object Removal dialog remembers between openings and launches: its mode, its tool, the brush's size, and
//! the colour and opacity the mask is drawn in. Stored in `gui-settings.json` as `object_removal`.
//!
//! Remembered state rather than a setting, as the canvas's comparison is: no Settings page shows it. Each field is read
//! leniently, so a value this build cannot use reads as that field's default and costs nothing else.

use gpui_kit::Rgba;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{Mode, Tool};
use crate::settings::lenient_or;

/// The brush's smallest size, in screen pixels.
pub const BRUSH_MIN: u16 = 4;

/// The brush's largest size, in screen pixels.
pub const BRUSH_MAX: u16 = 200;

/// The brush's size until the user picks one.
pub const BRUSH_DEFAULT: u16 = 40;

/// The mask's colour until the user picks one: red, `#EF4444`.
pub const COLOUR_DEFAULT: Colour = Colour([0xEF, 0x44, 0x44]);

/// The mask's opacity until the user picks one, in percent.
pub const OPACITY_DEFAULT: u8 = 50;

/// The highest opacity, in percent.
pub const OPACITY_MAX: u8 = 100;

/// An opaque colour, stored as `"#RRGGBB"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Colour(pub [u8; 3]);

impl Colour {
    /// The colour as GPUI's, at `alpha`.
    pub fn rgba(self, alpha: f32) -> Rgba {
        let [red, green, blue] = self.0;
        Rgba { r: f32::from(red) / 255.0, g: f32::from(green) / 255.0, b: f32::from(blue) / 255.0, a: alpha }
    }

    /// `#RRGGBB`, upper case: the stored spelling and the one the dialog shows.
    pub fn hex(self) -> String {
        let [red, green, blue] = self.0;
        format!("#{red:02X}{green:02X}{blue:02X}")
    }

    /// A colour from `#RRGGBB` or `RRGGBB`, either case. `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.trim().strip_prefix('#').unwrap_or(text.trim());
        if digits.len() != 6 || !digits.is_ascii() {
            return None;
        }
        let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
        Some(Self([channel(0)?, channel(2)?, channel(4)?]))
    }
}

impl Serialize for Colour {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Colour {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not a #RRGGBB colour")))
    }
}

/// The dialog's remembered tool settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemovalPrefs {
    #[serde(deserialize_with = "lenient_mode")]
    pub mode: Mode,
    /// Kept as stored, Auto included: the dialog opens with it, falling back to Brush only on an opening where Auto cannot be loaded.
    #[serde(deserialize_with = "lenient_tool")]
    pub tool: Tool,
    /// The brush's size in screen pixels, [`BRUSH_MIN`] to [`BRUSH_MAX`].
    #[serde(deserialize_with = "lenient_brush")]
    pub brush: u16,
    #[serde(deserialize_with = "lenient_colour")]
    pub colour: Colour,
    /// The mask's opacity in percent, 0 to [`OPACITY_MAX`].
    #[serde(deserialize_with = "lenient_opacity")]
    pub opacity: u8,
}

impl Default for RemovalPrefs {
    fn default() -> Self {
        Self {
            mode: Mode::Paint,
            tool: Tool::Brush,
            brush: BRUSH_DEFAULT,
            colour: COLOUR_DEFAULT,
            opacity: OPACITY_DEFAULT,
        }
    }
}

impl RemovalPrefs {
    /// Whether nothing differs from the defaults: the settings file then leaves the key out.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// An opacity typed as `text`, brought inside 0 to 100: a number past either end is held at that end. `None` for text
/// that is no number at all.
pub fn parse_opacity(text: &str) -> Option<u8> {
    let number: f64 = text.trim().trim_end_matches('%').trim().parse().ok()?;
    if !number.is_finite() {
        return None;
    }
    Some(number.round().clamp(0.0, f64::from(OPACITY_MAX)) as u8)
}

fn lenient_mode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Mode, D::Error> {
    lenient_or(deserializer, Mode::Paint, "Object Removal mode")
}

fn lenient_tool<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Tool, D::Error> {
    lenient_or(deserializer, Tool::Brush, "Object Removal tool")
}

fn lenient_colour<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Colour, D::Error> {
    lenient_or(deserializer, COLOUR_DEFAULT, "Object Removal colour")
}

/// The brush size, where it is a whole number inside its range; the default otherwise.
fn lenient_brush<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u16, D::Error> {
    let brush = lenient_or(deserializer, BRUSH_DEFAULT, "Object Removal brush size")?;
    if (BRUSH_MIN..=BRUSH_MAX).contains(&brush) {
        return Ok(brush);
    }
    tracing::warn!(brush, "Object Removal brush size out of range in the GUI settings; using the default");
    Ok(BRUSH_DEFAULT)
}

/// The opacity, where it is a whole number inside its range; the default otherwise.
fn lenient_opacity<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    let opacity = lenient_or(deserializer, OPACITY_DEFAULT, "Object Removal opacity")?;
    if opacity <= OPACITY_MAX {
        return Ok(opacity);
    }
    tracing::warn!(opacity, "Object Removal opacity out of range in the GUI settings; using the default");
    Ok(OPACITY_DEFAULT)
}

/// Reads the whole record leniently: anything that is not an object reads as the defaults.
pub(crate) fn lenient_prefs<'de, D: Deserializer<'de>>(deserializer: D) -> Result<RemovalPrefs, D::Error> {
    lenient_or(deserializer, RemovalPrefs::default(), "Object Removal preferences")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn a_file_without_the_key_reads_as_the_defaults() {
        let settings: Settings = serde_json::from_str(r#"{ "autopilot": false }"#).unwrap();
        assert_eq!(settings.object_removal, RemovalPrefs::default());
        assert_eq!(
            (
                settings.object_removal.brush,
                settings.object_removal.colour.hex(),
                settings.object_removal.opacity
            ),
            (40, "#EF4444".to_string(), 50)
        );
        assert!(!settings.autopilot);
    }

    #[test]
    fn a_bad_value_reads_as_that_fields_default_and_keeps_the_rest() {
        let settings: Settings = serde_json::from_str(
            r##"{ "autopilot": false, "object_removal": {
                "mode": "erase", "tool": "lasso", "brush": 1000, "colour": "#GG0000", "opacity": 70 } }"##,
        )
        .unwrap();
        let prefs = settings.object_removal;
        assert_eq!(prefs.mode, Mode::Erase, "a good value was lost to a bad neighbour");
        assert_eq!(prefs.tool, Tool::Brush);
        assert_eq!(prefs.brush, BRUSH_DEFAULT, "a brush of 1000 was kept");
        assert_eq!(prefs.colour, COLOUR_DEFAULT, "a bad hex was kept");
        assert_eq!(prefs.opacity, 70);
        assert!(!settings.autopilot, "a bad preference cost the rest of the file");

        let settings: Settings = serde_json::from_str(r#"{ "object_removal": "red", "autopilot": false }"#).unwrap();
        assert_eq!(settings.object_removal, RemovalPrefs::default());
        assert!(!settings.autopilot);

        let opacity: Settings = serde_json::from_str(r#"{ "object_removal": { "opacity": 150 } }"#).unwrap();
        assert_eq!(opacity.object_removal.opacity, OPACITY_DEFAULT);
    }

    #[test]
    fn the_values_round_trip() {
        let prefs = RemovalPrefs {
            mode: Mode::Erase,
            tool: Tool::Auto,
            brush: 90,
            colour: Colour([0x22, 0xC5, 0x5E]),
            opacity: 70,
        };
        let settings = Settings { object_removal: prefs, ..Settings::default() };
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains(r##""colour":"#22C55E""##), "{json}");
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.object_removal, prefs);
    }

    #[test]
    fn a_remembered_auto_opens_as_auto_and_an_unreadable_tool_as_brush() {
        let auto: Settings = serde_json::from_str(r#"{ "object_removal": { "tool": "auto" } }"#).unwrap();
        assert_eq!(auto.object_removal.tool, Tool::Auto);

        let unreadable: Settings = serde_json::from_str(r#"{ "object_removal": { "tool": "lasso" } }"#).unwrap();
        assert_eq!(unreadable.object_removal.tool, Tool::Brush);
        let brush: Settings = serde_json::from_str(r#"{ "object_removal": { "tool": 7 } }"#).unwrap();
        assert_eq!(brush.object_removal.tool, Tool::Brush);
    }

    #[test]
    fn a_colour_reads_with_or_without_the_hash_in_either_case() {
        assert_eq!(Colour::parse("#ef4444"), Some(COLOUR_DEFAULT));
        assert_eq!(Colour::parse("EF4444"), Some(COLOUR_DEFAULT));
        assert_eq!(Colour::parse("#EF444"), None);
        assert_eq!(Colour::parse("#EF4444FF"), None);
    }

    #[test]
    fn a_typed_opacity_is_brought_inside_the_range() {
        assert_eq!(parse_opacity("150"), Some(100));
        assert_eq!(parse_opacity("-5"), Some(0));
        assert_eq!(parse_opacity(" 70 % "), Some(70));
        assert_eq!(parse_opacity("abc"), None);
        assert_eq!(parse_opacity(""), None);
    }
}
