//! The source's EXIF, made true of the export: through `rust-sak`'s [`Exif`], which edits a block without moving what
//! it keeps, so a maker note that points into the block still reads.

use chrono::{DateTime, FixedOffset};
use rust_sak::image::{Exif, ExifDirectory, ExifTag};

/// Where in the photograph the camera found its subject, in pixels.
const SUBJECT_AREA: ExifTag = ExifTag::new(ExifDirectory::Photo, 0x9214);
const SUBJECT_LOCATION: ExifTag = ExifTag::new(ExifDirectory::Photo, 0xA214);

/// `block` corrected for an export `size` pixels wide and high, written at `now`, and without the GPS position where
/// `without_location`.
///
/// The camera maker's note is kept unless part of the photograph was taken out (`parts_removed`) or the location is
/// to go: some makers keep a preview of the whole picture in it, and some the place. It goes by
/// [`compact`](Exif::compact), the one way to drop it, which lays the block out anew.
///
/// The subject's position is in the source's pixels, so it goes where the export's no longer line up with them: the
/// picture was reframed (cropped, flipped or turned), had parts removed, or is another size than the block records.
///
/// When the photograph was taken (`DateTimeOriginal` and its kin) is the photograph's and is kept; `DateTime`, the
/// file's last change, becomes `now`, with its time zone and without a fraction of a second it no longer has.
///
/// # Errors
///
/// What `rust-sak` refuses: a block it cannot parse, or one with no room for a tag that has to change.
pub(super) fn corrected(
    block: &[u8],
    (width, height): (u32, u32),
    now: DateTime<FixedOffset>,
    without_location: bool,
    parts_removed: bool,
    reframed: bool,
) -> Result<Vec<u8>, String> {
    let mut exif = Exif::parse(block).map_err(|error| error.to_string())?;
    let refused = |error: rust_sak::image::ImageError| error.to_string();

    let recorded = exif.number(ExifTag::PIXEL_WIDTH).zip(exif.number(ExifTag::PIXEL_HEIGHT));
    if parts_removed || reframed || recorded.is_some_and(|recorded| recorded != (width, height)) {
        exif.remove(SUBJECT_AREA);
        exif.remove(SUBJECT_LOCATION);
    }
    exif.set_size(width, height).map_err(refused)?;
    // `rust-sak` has already made it upright on reading; this keeps the promise whoever built the picture.
    if exif.contains(ExifTag::ORIENTATION) {
        exif.set_number(ExifTag::ORIENTATION, 1).map_err(refused)?;
    }
    exif.remove_thumbnail();
    exif.set_text(ExifTag::SOFTWARE, &super::software()).map_err(refused)?;

    exif.set_text(ExifTag::DATE_TIME, &now.format("%Y:%m:%d %H:%M:%S").to_string())
        .map_err(refused)?;
    exif.set_text(ExifTag::OFFSET_TIME, &now.format("%:z").to_string()).map_err(refused)?;
    exif.remove(ExifTag::SUB_SEC_TIME);

    if without_location {
        exif.remove_location();
    }
    if without_location || parts_removed {
        exif.compact();
    }
    Ok(exif.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_sak::image::ExifDirectory;

    /// Half past ten on the 28th of December 2026, two hours behind UTC.
    fn now() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-28T10:30:00-02:00").expect("a valid time")
    }

    /// A tag in the GPS directory, which is what makes the directory exist.
    const GPS_VERSION: ExifTag = ExifTag::new(ExifDirectory::Gps, 0x0000);

    /// A camera's block: turned, at its sensor's size, with a modification time to the hundredth and a GPS directory.
    fn camera() -> Vec<u8> {
        let mut exif = Exif::new();
        exif.set_text(ExifTag::MAKE, "Camera Maker").unwrap();
        exif.set_number(ExifTag::ORIENTATION, 6).unwrap();
        exif.set_size(6000, 4000).unwrap();
        exif.set_text(ExifTag::SOFTWARE, "Camera firmware 1.0").unwrap();
        exif.set_text(ExifTag::DATE_TIME, "2024:06:01 09:00:00").unwrap();
        exif.set_text(ExifTag::DATE_TIME_ORIGINAL, "2024:06:01 09:00:00").unwrap();
        exif.set_text(ExifTag::SUB_SEC_TIME, "42").unwrap();
        exif.set_number(GPS_VERSION, 2).unwrap();
        exif.set_text(ExifTag::MAKER_NOTE, "a preview of the whole photograph").unwrap();
        exif.into()
    }

    #[test]
    fn the_size_orientation_software_and_date_become_the_exports() {
        let exif = Exif::parse(corrected(&camera(), (1200, 1800), now(), false, false, false).unwrap()).unwrap();

        assert_eq!(
            (exif.number(ExifTag::PIXEL_WIDTH), exif.number(ExifTag::PIXEL_HEIGHT)),
            (Some(1200), Some(1800))
        );
        assert_eq!(exif.number(ExifTag::ORIENTATION), Some(1));
        assert_eq!(exif.text(ExifTag::SOFTWARE), Some(format!("Open Photo AI {}", crate::version())));
        assert_eq!(exif.text(ExifTag::DATE_TIME).as_deref(), Some("2026:12:28 10:30:00"));
        assert_eq!(exif.text(ExifTag::OFFSET_TIME).as_deref(), Some("-02:00"));
        assert!(!exif.contains(ExifTag::SUB_SEC_TIME), "the old fraction of a second was kept");
    }

    #[test]
    fn when_the_photograph_was_taken_and_by_what_are_kept() {
        let exif = Exif::parse(corrected(&camera(), (10, 10), now(), false, false, false).unwrap()).unwrap();

        assert_eq!(exif.text(ExifTag::DATE_TIME_ORIGINAL).as_deref(), Some("2024:06:01 09:00:00"));
        assert_eq!(exif.text(ExifTag::MAKE).as_deref(), Some("Camera Maker"));
        assert!(exif.contains(GPS_VERSION), "keeping everything kept no location");
    }

    #[test]
    fn without_location_the_gps_directory_goes_and_nothing_else() {
        let exif = Exif::parse(corrected(&camera(), (10, 10), now(), true, false, false).unwrap()).unwrap();

        assert!(!exif.contains(GPS_VERSION));
        assert_eq!(exif.text(ExifTag::MAKE).as_deref(), Some("Camera Maker"));
    }

    #[test]
    fn the_maker_note_is_kept_unless_parts_were_removed_or_the_location_goes() {
        let kept = |without_location, parts_removed| {
            let block = corrected(&camera(), (10, 10), now(), without_location, parts_removed, false).unwrap();
            Exif::parse(block).unwrap().contains(ExifTag::MAKER_NOTE)
        };

        assert!(kept(false, false));
        assert!(!kept(false, true), "a removal or crop kept the maker note");
        assert!(!kept(true, false), "removing the location kept the maker note");
        let compacted = Exif::parse(corrected(&camera(), (10, 10), now(), false, true, false).unwrap()).unwrap();
        assert_eq!(compacted.text(ExifTag::SOFTWARE), Some(format!("Open Photo AI {}", crate::version())));
        assert!(compacted.contains(GPS_VERSION), "compacting lost the location it was not asked to remove");
    }

    #[test]
    fn the_subjects_position_goes_once_the_pixels_no_longer_line_up() {
        let mut source = Exif::new();
        source.set_size(6000, 4000).unwrap();
        source.set_number(SUBJECT_AREA, 100).unwrap();
        source.set_number(SUBJECT_LOCATION, 100).unwrap();
        let block: Vec<u8> = source.into();
        let kept = |size, parts_removed, reframed| {
            let exif = Exif::parse(corrected(&block, size, now(), false, parts_removed, reframed).unwrap()).unwrap();
            (exif.contains(SUBJECT_AREA), exif.contains(SUBJECT_LOCATION))
        };

        assert_eq!(kept((6000, 4000), false, false), (true, true));
        assert_eq!(kept((6000, 4000), true, false), (false, false), "a removal kept the subject's position");
        assert_eq!(kept((6000, 4000), false, true), (false, false), "a flip or turn kept the subject's position");
        assert_eq!(kept((12000, 8000), false, false), (false, false), "an upscale kept the subject's position");
    }

    #[test]
    fn a_block_with_no_orientation_is_not_given_one() {
        let exif =
            Exif::parse(corrected(Exif::new().as_bytes(), (10, 10), now(), false, false, false).unwrap()).unwrap();

        assert!(!exif.contains(ExifTag::ORIENTATION));
    }

    #[test]
    fn a_block_that_is_not_exif_is_refused() {
        assert!(corrected(b"not a TIFF header", (10, 10), now(), false, false, false).is_err());
    }
}
