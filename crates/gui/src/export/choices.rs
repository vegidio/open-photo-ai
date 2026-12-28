//! What the export dialog's settings column remembers across launches: the filename's affixes, the folder, whether to
//! overwrite, the format, the metadata and whether to remove the location.
//!
//! Stored in the GUI settings file beside [`Settings`](crate::settings::Settings), not inside it (see
//! [`settings::export_choices`](crate::settings::export_choices)), and written as each choice changes rather than
//! drafted: the queue's names are drawn from these values, and a queue that did not follow them would show names that
//! will not be written. The quality is not one of them: it is `Settings::quality`, which the Settings dialog edits.
//!
//! Read leniently, field by field: a value this build cannot use is logged and reads as that field's default, and costs
//! the file nothing else.

use std::path::PathBuf;

use opai::export::{ExportFormat, FormatChoice, MetadataChoice, Naming};
use serde::{Deserialize, Deserializer, Serialize};

use crate::settings::lenient_or;

/// The export dialog's remembered choices. The defaults are a user who never chose: no affixes, the original
/// directory, overwriting off, PNG and every piece of metadata kept, the location included.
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
    /// Whether each file keeps its source's metadata. A file written before there was a choice reads as keeping it.
    #[serde(deserialize_with = "lenient_metadata")]
    pub metadata: MetadataChoice,
    /// Whether the metadata kept leaves out where the photograph was taken. Means nothing while
    /// [`metadata`](Self::metadata) is [`None`](MetadataChoice::None), and is kept for when it is not.
    #[serde(deserialize_with = "lenient_remove_location")]
    pub remove_location: bool,
}

/// The format of a user who never chose.
pub const DEFAULT_FORMAT: FormatChoice = FormatChoice::Format(ExportFormat::Png);

impl Default for ExportChoices {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            suffix: String::new(),
            folder: None,
            overwrite: false,
            format: DEFAULT_FORMAT,
            metadata: MetadataChoice::default(),
            remove_location: false,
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

/// An affix: a string, and anything else reads as empty.
fn lenient_affix<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    lenient_or(deserializer, String::new(), "export affix")
}

/// The folder: a non-empty string, and anything else reads as the original directory. `null` is the original directory
/// without a warning.
fn lenient_folder<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<PathBuf>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::String(folder) if !folder.is_empty() => Some(PathBuf::from(folder)),
        serde_json::Value::Null => None,
        other => {
            tracing::warn!(target: opai::logging::LOCAL_TARGET, value = %other, "unusable export folder in the GUI settings; using the default");
            None
        }
    })
}

/// Overwriting: on only for `true`, and anything but a boolean reads as off.
fn lenient_overwrite<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, false, "export overwrite choice")
}

/// The format: a word [`FormatChoice`] reads, and anything else reads as PNG.
fn lenient_format<'de, D: Deserializer<'de>>(deserializer: D) -> Result<FormatChoice, D::Error> {
    lenient_or(deserializer, DEFAULT_FORMAT, "export format")
}

/// The metadata choice: a word [`MetadataChoice`] reads, and anything else reads as keeping it all.
fn lenient_metadata<'de, D: Deserializer<'de>>(deserializer: D) -> Result<MetadataChoice, D::Error> {
    lenient_or(deserializer, MetadataChoice::default(), "export metadata choice")
}

/// Removing the location: on only for `true`, and anything but a boolean reads as off.
fn lenient_remove_location<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, false, "export location choice")
}

/// The whole record: an object read field by field, every field leniently, and anything else reads as the defaults.
pub(crate) fn lenient_choices<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ExportChoices, D::Error> {
    lenient_or(deserializer, ExportChoices::default(), "export choices")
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
        assert_eq!((defaults.metadata, defaults.remove_location), (MetadataChoice::Keep, false));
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
            metadata: MetadataChoice::None,
            remove_location: true,
        };
        let json = serde_json::to_value(&choices).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"prefix": "new-", "suffix": "-opai", "folder": "/exports", "overwrite": true, "format": "preserve", "metadata": "none", "remove_location": true})
        );
        assert_eq!(read(&json.to_string()), choices);
    }

    #[test]
    fn each_unusable_field_reads_as_its_default_and_keeps_the_others() {
        let others = r#""prefix": "a-", "suffix": "-b", "folder": "/out", "overwrite": true, "format": "webp", "metadata": "none", "remove_location": true"#;
        let good = read(&format!("{{{others}}}"));
        assert_eq!(good.format, FormatChoice::Format(ExportFormat::Webp));
        assert_eq!(good.metadata, MetadataChoice::None);

        for (field, check) in [
            (r#""prefix": 7"#, &(|c: &ExportChoices| c.prefix.is_empty()) as &dyn Fn(&ExportChoices) -> bool),
            (r#""suffix": null"#, &|c: &ExportChoices| c.suffix.is_empty()),
            (r#""folder": """#, &|c: &ExportChoices| c.folder.is_none()),
            (r#""folder": 3"#, &|c: &ExportChoices| c.folder.is_none()),
            (r#""overwrite": "yes""#, &|c: &ExportChoices| !c.overwrite),
            (r#""overwrite": 1"#, &|c: &ExportChoices| !c.overwrite),
            (r#""format": "jpg""#, &|c: &ExportChoices| c.format == DEFAULT_FORMAT),
            (r#""format": 4"#, &|c: &ExportChoices| c.format == DEFAULT_FORMAT),
            (r#""metadata": "gps""#, &|c: &ExportChoices| c.metadata == MetadataChoice::Keep),
            (r#""metadata": false"#, &|c: &ExportChoices| c.metadata == MetadataChoice::Keep),
            (r#""metadata": "no-location""#, &|c: &ExportChoices| c.metadata == MetadataChoice::Keep),
            (r#""remove_location": "yes""#, &|c: &ExportChoices| !c.remove_location),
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
                    each.metadata == good.metadata,
                    each.remove_location == good.remove_location,
                ]
            };
            let broken = untouched(&choices).iter().filter(|same| !**same).count();
            assert_eq!(broken, 1, "{field} cost more than itself: {choices:?}");
        }
    }

    #[test]
    fn a_record_written_before_the_metadata_choice_keeps_everything_and_its_other_choices() {
        let choices = read(r#"{"prefix": "a-", "overwrite": true, "format": "jpeg"}"#);

        assert_eq!((choices.metadata, choices.remove_location), (MetadataChoice::Keep, false));
        assert_eq!((choices.prefix.as_str(), choices.overwrite), ("a-", true));
        assert_eq!(choices.format, FormatChoice::Format(ExportFormat::Jpeg));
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
