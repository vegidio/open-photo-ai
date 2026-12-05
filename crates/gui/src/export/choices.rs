//! What the export dialog's settings column remembers across launches: the filename's affixes, the folder, whether to
//! overwrite and the format. `gui_tauri`'s `stores/exportSettings.ts`, re-derived.
//!
//! Stored in the GUI settings file beside [`Settings`](crate::settings::Settings), not inside it (see
//! [`settings::export_choices`](crate::settings::export_choices)), and written as each choice changes rather than
//! drafted: the queue's names are drawn from these values, and a queue that did not follow them would show names that
//! will not be written. The quality is not one of them: it is `Settings::quality`, which the Settings dialog edits.
//!
//! Read leniently, field by field: a value this build cannot use is logged and reads as that field's default, and costs
//! the file nothing else.

use std::path::PathBuf;

use opai::export::{ExportFormat, FormatChoice, Naming};
use serde::{Deserialize, Deserializer, Serialize};

/// The export dialog's remembered choices. The defaults are a user who never chose: no affixes, the original
/// directory, overwriting off and PNG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportChoices {
    /// Put in front of every file's name.
    #[serde(deserialize_with = "lenient_affix")]
    pub prefix: String,
    /// Put after every file's name, before its extension.
    #[serde(deserialize_with = "lenient_affix")]
    pub suffix: String,
    /// The folder to write into, or `None` for the directory each source is in. A folder whose path is not UTF-8 is
    /// kept for the session but not written, since the file is JSON: the next launch is back on the original directory.
    #[serde(deserialize_with = "lenient_folder", skip_serializing_if = "unwritable")]
    pub folder: Option<PathBuf>,
    /// Whether a file already at a destination may be replaced. Without it, a numbered name is written instead.
    #[serde(deserialize_with = "lenient_overwrite")]
    pub overwrite: bool,
    /// The format every file is written in, or Preserve.
    #[serde(deserialize_with = "lenient_format")]
    pub format: FormatChoice,
}

/// The format of a user who never chose, as the reference defaults it.
pub const DEFAULT_FORMAT: FormatChoice = FormatChoice::Format(ExportFormat::Png);

impl Default for ExportChoices {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            suffix: String::new(),
            folder: None,
            overwrite: false,
            format: DEFAULT_FORMAT,
        }
    }
}

impl ExportChoices {
    /// What decides each file's name under these choices, as `opai::export` asks for it.
    pub fn naming(&self) -> Naming {
        Naming { prefix: self.prefix.clone(), suffix: self.suffix.clone(), format: self.format }
    }

    /// Whether these are the defaults: the file then leaves them out.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Whether `folder` is left out of the file: none chosen, or one JSON cannot spell.
fn unwritable(folder: &Option<PathBuf>) -> bool {
    folder.as_deref().is_none_or(|folder| folder.to_str().is_none())
}

/// Warns that the stored `what` was unusable and is read as its default.
fn warn(value: &serde_json::Value, what: &str) {
    tracing::warn!(%value, "unusable export {what} in the GUI settings; using the default");
}

/// An affix: a string, and anything else reads as empty.
fn lenient_affix<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::String(affix) => affix,
        other => {
            warn(&other, "affix");
            String::new()
        }
    })
}

/// The folder: a non-empty string, and anything else reads as the original directory. `null` is the original directory
/// without a warning.
fn lenient_folder<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<PathBuf>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::String(folder) if !folder.is_empty() => Some(PathBuf::from(folder)),
        serde_json::Value::Null => None,
        other => {
            warn(&other, "folder");
            None
        }
    })
}

/// Overwriting: on only for `true`, and anything but a boolean reads as off.
fn lenient_overwrite<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::Bool(overwrite) => overwrite,
        other => {
            warn(&other, "overwrite choice");
            false
        }
    })
}

/// The format: a word [`FormatChoice`] reads, and anything else reads as PNG.
fn lenient_format<'de, D: Deserializer<'de>>(deserializer: D) -> Result<FormatChoice, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    match value.as_str().map(str::parse::<FormatChoice>) {
        Some(Ok(format)) => Ok(format),
        _ => {
            warn(&value, "format");
            Ok(DEFAULT_FORMAT)
        }
    }
}

/// The whole record: an object read field by field, and anything else reads as the defaults.
pub(crate) fn lenient_choices<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ExportChoices, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    if !value.is_object() {
        warn(&value, "choices");
        return Ok(ExportChoices::default());
    }
    // Every field reads leniently, so an object cannot fail; the fallback is only for safety.
    Ok(ExportChoices::deserialize(&value).unwrap_or_else(|error| {
        tracing::warn!(%value, %error, "unusable export choices in the GUI settings; using the defaults");
        ExportChoices::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> ExportChoices {
        #[derive(Deserialize)]
        struct Holder {
            #[serde(deserialize_with = "lenient_choices")]
            export: ExportChoices,
        }
        serde_json::from_str::<Holder>(&format!(r#"{{"export": {json}}}"#)).unwrap().export
    }

    #[test]
    fn the_defaults_are_no_affixes_the_original_directory_no_overwriting_and_png() {
        let defaults = ExportChoices::default();
        assert_eq!((defaults.prefix.as_str(), defaults.suffix.as_str()), ("", ""));
        assert_eq!((defaults.folder, defaults.overwrite), (None, false));
        assert_eq!(defaults.format, FormatChoice::Format(ExportFormat::Png));
        assert_eq!(read("{}"), ExportChoices::default());
    }

    #[test]
    fn a_written_record_reads_back() {
        let choices = ExportChoices {
            prefix: "new-".into(),
            suffix: "-opai".into(),
            folder: Some("/exports".into()),
            overwrite: true,
            format: FormatChoice::Preserve,
        };
        let json = serde_json::to_value(&choices).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"prefix": "new-", "suffix": "-opai", "folder": "/exports", "overwrite": true, "format": "preserve"})
        );
        assert_eq!(read(&json.to_string()), choices);
    }

    #[test]
    fn each_unusable_field_reads_as_its_default_and_keeps_the_others() {
        let others = r#""prefix": "a-", "suffix": "-b", "folder": "/out", "overwrite": true, "format": "webp""#;
        let good = read(&format!("{{{others}}}"));
        assert_eq!(good.format, FormatChoice::Format(ExportFormat::Webp));

        for (field, check) in [
            (r#""prefix": 7"#, &(|c: &ExportChoices| c.prefix.is_empty()) as &dyn Fn(&ExportChoices) -> bool),
            (r#""suffix": null"#, &|c: &ExportChoices| c.suffix.is_empty()),
            (r#""folder": """#, &|c: &ExportChoices| c.folder.is_none()),
            (r#""folder": 3"#, &|c: &ExportChoices| c.folder.is_none()),
            (r#""overwrite": "yes""#, &|c: &ExportChoices| !c.overwrite),
            (r#""overwrite": 1"#, &|c: &ExportChoices| !c.overwrite),
            (r#""format": "jpg""#, &|c: &ExportChoices| c.format == DEFAULT_FORMAT),
            (r#""format": 4"#, &|c: &ExportChoices| c.format == DEFAULT_FORMAT),
        ] {
            // The bad field is written last, so it replaces the good one.
            let choices = read(&format!("{{{others}, {field}}}"));
            assert!(check(&choices), "{field} did not read as its default: {choices:?}");
            let untouched = |each: &ExportChoices| {
                [
                    each.prefix == good.prefix,
                    each.suffix == good.suffix,
                    each.folder == good.folder,
                    each.overwrite == good.overwrite,
                    each.format == good.format,
                ]
            };
            let broken = untouched(&choices).iter().filter(|same| !**same).count();
            assert_eq!(broken, 1, "{field} cost more than itself: {choices:?}");
        }
    }

    #[test]
    fn a_record_that_is_not_an_object_reads_as_the_defaults() {
        assert_eq!(read("[1]"), ExportChoices::default());
        assert_eq!(read(r#""png""#), ExportChoices::default());
    }

    #[test]
    fn the_naming_carries_the_affixes_and_the_format() {
        let choices = ExportChoices { prefix: "p".into(), suffix: "s".into(), ..ExportChoices::default() };
        assert_eq!(choices.naming(), Naming { prefix: "p".into(), suffix: "s".into(), format: DEFAULT_FORMAT });
    }
}
