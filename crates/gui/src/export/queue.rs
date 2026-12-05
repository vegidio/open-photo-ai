//! The queue's rules: which photographs it holds and in what order, what each row says about the file it will write, and
//! when one quality slider stands for the whole queue. GPUI-free, so each is tested on its own.
//!
//! `gui_tauri`'s `lib/export.ts` (`groupByChain`, `queueQualityFor`) and the arithmetic of `ExportRow.tsx`, re-derived.
//! The naming rule is `opai::export::name_for`'s, asked in-process on every render: it is pure and cheap, so the
//! reference's `useExportNames` (which re-asked Rust over IPC and held the last answer meanwhile) has nothing to port.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use opai::Family;
use opai::export::{ExportFormat, Naming, QualityRange, name_for};

use crate::enhancements::{Enhancement, Enhancements, upscale_factor};
use crate::images::{Files, ImageRecord, format_dimensions, output_dimensions};
use crate::settings::export::range;

/// The queue: the photographs picked in `files`, in drawer order, grouped by the families their lists run.
///
/// A snapshot, taken when the dialog opens: picking behind the dialog changes nothing. It holds paths only; what a row
/// shows is read live.
pub fn snapshot(files: &Files, enhancements: &Enhancements) -> Vec<PathBuf> {
    let picked = files.records().iter().filter(|record| files.is_picked(&record.path)).map(|record| &record.path);
    group_by_chain(picked, |path| signature(enhancements.get(path)))
}

/// The families `list` runs, in the order it runs them: what groups photographs needing the same models.
///
/// Keyed on the families rather than the models or their options, as the reference keys it: a key carrying options
/// would split a group that runs the same models after a parameter change.
fn signature(list: &[Enhancement]) -> Vec<Family> {
    list.iter().map(|enhancement| enhancement.family).collect()
}

/// `paths`, grouped by `signature_of`: the groups in the order of their first member, and the members of each in the
/// order given. The reference's `groupByChain`.
fn group_by_chain<'a, K: Eq + std::hash::Hash>(
    paths: impl IntoIterator<Item = &'a PathBuf>,
    signature_of: impl Fn(&Path) -> K,
) -> Vec<PathBuf> {
    let mut groups: Vec<Vec<PathBuf>> = Vec::new();
    let mut index: HashMap<K, usize> = HashMap::new();
    for path in paths {
        let slot = *index.entry(signature_of(path)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[slot].push(path.clone());
    }
    groups.into_iter().flatten().collect()
}

/// What one queued row says about the file it will write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowFacts {
    /// The name it will be written under, as `opai::export` names it. Lossy where the name is not UTF-8.
    pub name: String,
    /// The format it will be written in.
    pub format: ExportFormat,
    /// The framed dimensions and the dimensions after its upscale, each spelled `W x H`; `None` where the file's
    /// header could not be read.
    pub dimensions: Option<(String, String)>,
    /// The source's type and the written type, upper case: `("JPG", "WEBP")`.
    pub types: (String, String),
    /// The source file's size, or an em dash where it could not be read.
    pub size: String,
}

/// What `record`'s row says, framed to `framed` (its framing's dimensions, or its own; `None` where unknown), with
/// `list` as its enhancements and `naming` as the export settings.
pub fn describe(record: &ImageRecord, framed: Option<(u32, u32)>, list: &[Enhancement], naming: &Naming) -> RowFacts {
    let named = name_for(&record.path, naming);
    let scale = upscale_factor(list);
    RowFacts {
        name: named.name.to_string_lossy().into_owned(),
        format: named.format,
        dimensions: framed
            .map(|framed| (format_dimensions(framed), format_dimensions(output_dimensions(framed, scale)))),
        types: (record.extension.to_uppercase(), named.extension.to_uppercase()),
        // A dash where the size could not be read, which needs no translation.
        size: record.size.map_or_else(|| "—".to_owned(), format_size),
    }
}

/// A file's size as the export queue draws it: kilobytes or megabytes, to two places, untranslated. The reference's
/// `formatBytes`: binary units, as the file managers on two of the three platforms count them, so the size a row
/// reports is the one the user finds beside the file. Not the Storage page's whole megabytes.
pub fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let bytes = bytes as f64;
    if bytes >= KIB * KIB {
        format!("{:.2} MB", bytes / (KIB * KIB))
    } else {
        format!("{:.2} KB", bytes / KIB)
    }
}

/// The one lossy format every queued file is written in, and its range, or `None` where there is none: the queue holds
/// two formats (a mixed Preserve), a lossless one, or nothing. The reference's `queueQualityFor`: one slider cannot
/// honestly stand for two formats, whose scales are not comparable.
pub fn queue_quality(written: impl IntoIterator<Item = ExportFormat>) -> Option<(ExportFormat, QualityRange)> {
    let mut common: Option<(ExportFormat, QualityRange)> = None;
    for format in written {
        let quality = range(format)?;
        if common.is_some_and(|(shared, _)| shared != format) {
            return None;
        }
        common = Some((format, quality));
    }
    common
}

#[cfg(test)]
mod tests {

    use opai::export::FormatChoice;

    use super::*;
    use crate::enhancements::entry::Amount;
    use crate::images::test_record;
    use crate::settings::Settings;

    /// The enhancement `family` starts with, on its default model.
    fn entry(family: Family) -> Enhancement {
        crate::enhancements::new_enhancement(family, &test_record("/x.jpg", 400, 300), &Settings::default())
            .expect("the family has a default model")
    }

    fn naming(prefix: &str, suffix: &str, format: FormatChoice) -> Naming {
        Naming { prefix: prefix.into(), suffix: suffix.into(), format }
    }

    fn grouped(stacks: &[(&str, &[Family])]) -> Vec<String> {
        let paths: Vec<PathBuf> = stacks.iter().map(|(path, _)| PathBuf::from(path)).collect();
        let lists: HashMap<PathBuf, Vec<Family>> =
            stacks.iter().map(|(path, families)| (PathBuf::from(path), families.to_vec())).collect();
        group_by_chain(&paths, |path| lists[path].clone())
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn groups_keep_the_order_of_their_first_member_and_members_keep_theirs() {
        use Family::{Denoise as Dn, Upscale as Up};
        let order = grouped(&[("A", &[Up]), ("B", &[Dn, Up]), ("C", &[Up]), ("D", &[Dn, Up])]);
        assert_eq!(order, ["A", "C", "B", "D"]);
    }

    #[test]
    fn photographs_with_no_enhancements_form_one_group() {
        use Family::Upscale as Up;
        let order = grouped(&[("A", &[]), ("B", &[Up]), ("C", &[]), ("D", &[Up]), ("E", &[])]);
        assert_eq!(order, ["A", "C", "E", "B", "D"]);
    }

    #[test]
    fn the_snapshot_holds_the_picked_records_only_in_drawer_order() {
        let mut files = Files::default();
        files.admit(["/a.jpg", "/b.jpg", "/c.jpg", "/d.jpg"].map(|path| test_record(path, 4, 3)).to_vec());
        // The first open picks the first file; pick C and D too, and leave B out.
        files.toggle_picked(Path::new("/d.jpg"));
        files.toggle_picked(Path::new("/c.jpg"));

        let mut enhancements = Enhancements::default();
        enhancements.add_all(Path::new("/c.jpg"), [entry(Family::Denoise)]);

        let queue = snapshot(&files, &enhancements);
        assert_eq!(queue, ["/a.jpg", "/d.jpg", "/c.jpg"].map(PathBuf::from));
    }

    #[test]
    fn a_row_describes_its_affixed_name_its_upscaled_dimensions_and_its_types() {
        let mut beach = test_record("/photos/beach.jpg", 1000, 800);
        beach.size = Some(3 * 1024 * 1024 / 2);
        let mut upscale = entry(Family::Upscale);
        upscale.amount = Amount::Scale(opai::Scale::clamped(2.0));

        let facts =
            describe(&beach, Some((1000, 800)), &[upscale], &naming("new-", "-opai", ExportFormat::Webp.into()));
        assert_eq!(facts.name, "new-beach-opai.webp");
        assert_eq!(facts.format, ExportFormat::Webp);
        assert_eq!(facts.dimensions, Some(("1000 x 800".into(), "2000 x 1600".into())));
        assert_eq!(facts.types, ("JPG".into(), "WEBP".into()));
        assert_eq!(facts.size, "1.50 MB");
    }

    #[test]
    fn preserve_writes_a_raw_source_as_tiff_and_an_unknown_size_is_a_dash() {
        let mut shot = test_record("/photos/shot.nef", 6000, 4000);
        shot.size = None;
        let facts = describe(&shot, Some((6000, 4000)), &[], &naming("", "", FormatChoice::Preserve));
        assert_eq!(facts.name, "shot.tiff");
        assert_eq!(facts.types, ("NEF".into(), "TIFF".into()));
        assert_eq!(facts.dimensions, Some(("6000 x 4000".into(), "6000 x 4000".into())));
        assert_eq!(facts.size, "—");

        let unread = describe(&shot, None, &[], &naming("", "", FormatChoice::Preserve));
        assert_eq!(unread.dimensions, None);
    }

    #[test]
    fn sizes_are_kilobytes_under_a_megabyte_and_megabytes_from_there() {
        assert_eq!(format_size(512), "0.50 KB");
        assert_eq!(format_size(1024 * 1024 - 1), "1024.00 KB");
        assert_eq!(format_size(1024 * 1024), "1.00 MB");
    }

    #[test]
    fn one_quality_stands_for_the_queue_only_where_every_file_shares_one_lossy_format() {
        let preserve = naming("", "", FormatChoice::Preserve);
        let written = |paths: &[&str], naming: &Naming| -> Vec<ExportFormat> {
            paths.iter().map(|path| describe(&test_record(path, 4, 3), None, &[], naming).format).collect()
        };

        // Preserve over a JPEG and a PNG: two formats, no slider.
        assert_eq!(queue_quality(written(&["/a.jpg", "/b.png"], &preserve)), None);
        // Preserve over two JPEGs: the JPEG range.
        assert_eq!(
            queue_quality(written(&["/a.jpg", "/b.jpeg"], &preserve)).map(|(format, _)| format),
            Some(ExportFormat::Jpeg)
        );
        // All WebP: the WebP range, as `opai` publishes it.
        let webp = naming("", "", ExportFormat::Webp.into());
        assert_eq!(
            queue_quality(written(&["/a.jpg", "/b.png"], &webp)),
            Some((ExportFormat::Webp, range(ExportFormat::Webp).unwrap()))
        );
        // A lossless format, and an empty queue, have nothing to show.
        assert_eq!(queue_quality(written(&["/a.jpg"], &naming("", "", ExportFormat::Png.into()))), None);
        assert_eq!(queue_quality([]), None);
    }
}
