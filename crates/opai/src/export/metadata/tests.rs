use std::path::Path;

use ::image::DynamicImage;
use chrono::DateTime;
use rust_sak::image::{Exif, ExifDirectory, ExifTag};

use super::*;

const GPS_VERSION: ExifTag = ExifTag::new(ExifDirectory::Gps, 0x0000);

/// A source with a block of every kind, each with something to correct and a location to remove.
fn source() -> Metadata {
    let mut exif = Exif::new();
    exif.set_size(6000, 4000).unwrap();
    exif.set_number(GPS_VERSION, 2).unwrap();
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:tiff="http://ns.adobe.com/tiff/1.0/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" tiff:ImageWidth="6000" photoshop:City="Boston"/></rdf:RDF></x:xmpmeta>"#;
    let iptc = [&[0x1C, 2, 90, 0, 6][..], b"Boston", &[0x1C, 2, 120, 0, 7], b"Caption"].concat();
    Metadata::default()
        .with_exif(exif)
        .with_icc(b"a profile".to_vec())
        .with_xmp(xmp)
        .with_iptc(iptc)
}

/// A 300 x 200 picture carrying `metadata`.
fn picture(metadata: Metadata) -> Picture {
    Picture::new("/photos/in.jpg", DynamicImage::new_rgb8(300, 200), "0123456789abcdef").with_metadata(metadata)
}

fn exported(source: &Metadata, choice: MetadataChoice, remove_location: bool) -> Metadata {
    exported_picture(&picture(source.clone()), choice, remove_location)
}

fn exported_picture(picture: &Picture, choice: MetadataChoice, remove_location: bool) -> Metadata {
    let now = DateTime::parse_from_rfc3339("2026-12-28T10:30:00+01:00").unwrap();
    for_export(picture, choice, remove_location, now, Path::new("/exports/out.jpg"))
}

fn text(block: &Option<Vec<u8>>) -> String {
    String::from_utf8_lossy(block.as_deref().unwrap_or_default()).into_owned()
}

#[test]
fn keeping_writes_every_block_corrected_and_the_profile_and_iptc_as_they_were() {
    let source = source();
    let metadata = exported(&source, MetadataChoice::Keep, false);

    let exif = Exif::parse(metadata.exif.clone().expect("the EXIF is kept")).unwrap();
    assert_eq!(exif.number(ExifTag::PIXEL_WIDTH), Some(300));
    assert!(exif.contains(GPS_VERSION));
    assert!(text(&metadata.xmp).contains(r#"tiff:ImageWidth="300""#) && text(&metadata.xmp).contains("Boston"));
    assert_eq!((metadata.icc, metadata.iptc), (source.icc, source.iptc));
}

#[test]
fn without_location_every_kind_loses_its_place_and_keeps_the_rest() {
    let metadata = exported(&source(), MetadataChoice::Keep, true);

    assert!(!Exif::parse(metadata.exif.clone().unwrap()).unwrap().contains(GPS_VERSION));
    assert!(!text(&metadata.xmp).contains("Boston") && text(&metadata.xmp).contains("ImageWidth"));
    assert_eq!(metadata.iptc.as_deref(), Some(&[&[0x1C, 2, 120, 0, 7][..], b"Caption"].concat()[..]));
    assert!(metadata.icc.is_some());
}

#[test]
fn none_keeps_the_profile_and_nothing_else() {
    let metadata = exported(&source(), MetadataChoice::None, false);

    assert_eq!(metadata, Metadata::default().with_icc(b"a profile".to_vec()));
}

#[test]
fn removing_everything_leaves_no_location_to_remove() {
    assert_eq!(
        exported(&source(), MetadataChoice::None, true),
        exported(&source(), MetadataChoice::None, false)
    );
}

#[test]
fn the_maker_note_in_the_exif_and_a_pixels_in_the_xmp_go_when_parts_were_removed_or_the_location_goes() {
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:GCamera="http://ns.google.com/photos/1.0/camera/" GCamera:HdrPlusMakernote="SGRSUExVUw==" GCamera:BurstID="1"/></rdf:RDF></x:xmpmeta>"#;
    let mut exif = Exif::new();
    exif.set_text(ExifTag::MAKER_NOTE, "a preview of the whole photograph").unwrap();
    let untouched = picture(Metadata::default().with_exif(exif).with_xmp(xmp));
    let kept = |picture: &Picture, remove_location: bool| {
        let metadata = exported_picture(picture, MetadataChoice::Keep, remove_location);
        let in_exif = Exif::parse(metadata.exif.expect("the EXIF is kept")).unwrap().contains(ExifTag::MAKER_NOTE);
        let xmp = text(&metadata.xmp);
        assert!(xmp.contains("BurstID"), "{xmp}");
        (in_exif, xmp.contains("HdrPlusMakernote"))
    };

    assert_eq!(kept(&untouched, false), (true, true), "an untouched export lost the maker note");
    let cut = untouched.clone().with_parts_removed();
    assert_eq!(kept(&cut, false), (false, false), "a removal or crop kept the maker note");
    assert_eq!(kept(&untouched, true), (false, false), "removing the location kept the maker note");
}

#[test]
fn face_regions_go_when_the_pixels_were_moved_or_parts_removed() {
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/" mwg-rs:Regions="Alice"/></rdf:RDF></x:xmpmeta>"#;
    let untouched = picture(Metadata::default().with_xmp(xmp));
    let kept = |picture: &Picture| text(&exported_picture(picture, MetadataChoice::Keep, false).xmp).contains("Alice");

    assert!(kept(&untouched));
    assert!(!kept(&untouched.clone().with_parts_removed()), "a removal kept the regions");
    assert!(!kept(&untouched.with_reframed()), "a flip or turn kept the regions");
}

#[test]
fn a_block_that_cannot_be_corrected_is_left_out_and_the_others_written() {
    let broken = Metadata { exif: Some(b"not EXIF".to_vec()), xmp: Some(b"<not xmp".to_vec()), ..source() };

    let (log, metadata) =
        crate::logging::records_of_blocking("info", || exported(&broken, MetadataChoice::Keep, false));

    assert_eq!((metadata.exif, metadata.xmp), (None, None));
    assert!(metadata.icc.is_some() && metadata.iptc.is_some());
    assert_eq!(log.matches("metadata that could not be corrected is left out").count(), 2, "{log}");
}

#[test]
fn an_unreadable_iptc_is_left_out_only_when_its_location_has_to_go() {
    let broken = Metadata { iptc: Some(b"\x1Cnot IPTC".to_vec()), ..source() };

    assert_eq!(exported(&broken, MetadataChoice::Keep, false).iptc, broken.iptc);
    assert_eq!(exported(&broken, MetadataChoice::Keep, true).iptc, None);
}

#[test]
fn a_source_without_metadata_exports_none() {
    assert!(exported(&Metadata::default(), MetadataChoice::Keep, false).is_empty());
}

#[test]
fn each_choice_is_spelled_the_same_way_by_every_route() {
    for (choice, word) in [(MetadataChoice::Keep, "keep"), (MetadataChoice::None, "none")] {
        assert_eq!(choice.to_string(), word);
        assert_eq!(word.parse::<MetadataChoice>(), Ok(choice));
        assert_eq!(serde_json::to_value(choice).unwrap(), serde_json::json!(word));
        assert_eq!(serde_json::from_value::<MetadataChoice>(serde_json::json!(word)).unwrap(), choice);
    }
    assert_eq!(MetadataChoice::default(), MetadataChoice::Keep);
    assert!("all".parse::<MetadataChoice>().is_err());
    assert!("no-location".parse::<MetadataChoice>().is_err(), "where it was taken is a choice of its own");
}
