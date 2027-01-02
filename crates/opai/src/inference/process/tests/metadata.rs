//! A photograph's metadata, end to end: loaded, framed, enhanced and exported, and true of the file at the end of it.

use super::*;
use crate::export::{WriteOptions, write};
use crate::image::test_support::{DISPLAY_P3, sample_image, sample_metadata};
use crate::image::{ImageFormat, save_with_metadata_blocking};
use rust_sak::image::{Exif, ExifTag, read_metadata_file};

#[tokio::test]
async fn a_photographs_metadata_survives_a_framing_and_an_enhancement_and_describes_the_export() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("p3.jpg");
    save_with_metadata_blocking(&sample_image(), &path, ImageFormat::Jpeg, None, sample_metadata()).expect("writable");

    let loaded = crate::image::load_blocking(&path).expect("decodable");
    assert_eq!(loaded.metadata().icc.as_deref(), Some(DISPLAY_P3));

    // A framing as the GUI makes one: new pixels and a new identity, derived from the source.
    let framed = loaded.derive(loaded.pixels().crop_imm(4, 2, 24, 16), format!("{}-framed", loaded.identity()));
    // A one-step chain on the fake backend: no model file is read.
    let backend = Fake::new();
    let enhanced = process(&backend, None, &framed, &[kyoto(2.0)], None).await.expect("ran").picture;
    assert_eq!(enhanced.dimensions(), (48, 32), "the chain did not run on the framing");

    let written = write(&enhanced, &dir.path().join("out.jpg"), ImageFormat::Jpeg, WriteOptions::default())
        .await
        .expect("written");

    let read = read_metadata_file(&written.path).expect("readable");
    assert_eq!(read.icc.as_deref(), Some(DISPLAY_P3), "the profile was lost on the way");
    let exif = Exif::parse(read.exif.expect("the EXIF was lost on the way")).unwrap();
    assert_eq!((exif.number(ExifTag::PIXEL_WIDTH), exif.number(ExifTag::PIXEL_HEIGHT)), (Some(48), Some(32)));
    assert_eq!(exif.text(ExifTag::MAKE).as_deref(), Some("Camera Maker"));
}

#[tokio::test]
async fn a_chain_with_an_object_removal_marks_its_result_as_having_parts_removed_and_one_without_does_not() {
    let backend = Fake::new();
    let source = picture(300, 200);
    // An empty mask, so the fake has no model to run: what is checked is the chain's marking, not the removal.
    let removal =
        crate::models::ObjectRemoval::dubai(crate::models::FloatPrecision::Fp32, &crate::image::Mask::new(300, 200));

    let removed = process(&backend, None, &source, &[removal], None).await.expect("ran").picture;
    let upscaled = process(&backend, None, &source, &[kyoto(2.0)], None).await.expect("ran").picture;

    assert!(removed.parts_removed());
    assert!(!upscaled.parts_removed());
}
