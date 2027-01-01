//! The source's XMP, made true of the export by changing as little of it as will do.
//!
//! The packet is parsed only to find what has to change, and the change is made in its own bytes: everything else is
//! written exactly as it was, layout, prefixes and properties this module knows nothing about included. Properties are
//! matched by namespace rather than by prefix, whether written as an attribute (`tiff:Orientation="6"`) or as an
//! element (`<tiff:Orientation>6</tiff:Orientation>`).
//!
//! What is removed is removed at any depth, since a composite keeps the metadata of each photograph placed in it
//! (`xmpMM:Pantry`). What is given a new value is only the packet's own: the properties of the `rdf:Description`s
//! directly under an `rdf:RDF` (every one, should there be several, as there are once a JPEG's extended XMP is joined
//! in).
//!
//! What changes:
//!
//! - Camera Raw's develop settings (`crs:`), `xmp:Thumbnails`, and the pictures and depth maps Google's portrait and
//!   Lens Blur photographs carry (`GImage:`, `GDepth:`) are removed: they describe an edit of, or are, other pixels. So
//!   is everything of Google's Dynamic Depth (`Device:` and the rest), which describes pictures appended to the
//!   source's file.
//! - `GCamera:MotionPhoto…` and `GCamera:MicroVideo…` are removed: the video is not carried into the export.
//! - `tiff:Orientation` becomes 1, since the export is upright, and `tiff:ImageWidth`, `tiff:ImageLength`,
//!   `exif:PixelXDimension` and `exif:PixelYDimension` become the export's size, where the packet has them. One that
//!   is not a plain value is removed instead.
//! - `xmp:ModifyDate`, `xmp:MetadataDate` and `tiff:DateTime` become the time of the export, and `xmp:CreatorTool` and
//!   `tiff:Software` this application, where the packet has them, as the EXIF's do.
//! - Without positions, for a picture that no longer lines up with its source (cropped, flipped, turned, or with
//!   something removed): face and subject regions (`mwg-rs:Regions`, `MP:RegionInfo`, `Iptc4xmpExt:ImageRegion`) are
//!   removed.
//! - Without location: the `exif:GPS…` properties, `photoshop:City`, `State` and `Country`, `Iptc4xmpCore:Location`
//!   and `CountryCode`, `Iptc4xmpExt:LocationCreated` and `LocationShown`, and a DJI drone's position, altitudes and
//!   RTK fields (`drone-dji:Gps…`, `AbsoluteAltitude`, `RelativeAltitude`, `Rtk…`) are removed.
//! - Without the maker note: a Google Pixel's `GCamera:HdrPlusMakernote` and `PortraitNote` are removed. They are the
//!   camera's maker notes, kept in the XMP rather than the EXIF, and go whenever the EXIF's does, for the same reasons.
//!
//! A packet still too long for one JPEG segment has its long attributes written as elements, which `rust-sak` can move
//! into extended XMP; it cannot move attributes, and would leave the whole packet out.
//!
//! The history and the document and instance IDs are left as they are.

use std::fmt::Write as _;
use std::ops::Range;

use chrono::{DateTime, FixedOffset};
use roxmltree::{Document, Node, ParsingOptions};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";
const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const IPTC_CORE: &str = "http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/";
const IPTC_EXT: &str = "http://iptc.org/std/Iptc4xmpExt/2008-02-29/";
const DRONE_DJI: &str = "http://www.dji.com/drone-dji/1.0/";
const GOOGLE_CAMERA: &str = "http://ns.google.com/photos/1.0/camera/";
const GOOGLE_IMAGE: &str = "http://ns.google.com/photos/1.0/image/";
const GOOGLE_DEPTH: &str = "http://ns.google.com/photos/1.0/depthmap/";
const MWG_REGIONS: &str = "http://www.metadataworkinggroup.com/schemas/regions/";
const MICROSOFT_PHOTO: &str = "http://ns.microsoft.com/photo/1.2/";
/// What every namespace of Google's Dynamic Depth starts with.
const DYNAMIC_DEPTH: &str = "http://ns.google.com/photos/dd/1.0/";

/// The longest packet a JPEG holds in one segment.
const JPEG_SEGMENT: usize = 65_504;
/// An attribute's value longer than this is worth moving out of a packet too long for a segment.
const LONG_VALUE: usize = 1024;

/// What happens to a property.
enum Change {
    Remove,
    Set(String),
}

/// What a corrected packet leaves out besides what it always does.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Without {
    /// Where the photograph was taken.
    pub location: bool,
    /// The camera's maker note.
    pub maker_note: bool,
    /// What gives a position in the source's frame.
    pub positions: bool,
}

/// `packet` corrected for an export `size` pixels wide and high written at `now`, and without what `without` says.
///
/// # Errors
///
/// Why the packet cannot be corrected safely: it is not UTF-8, it is not well-formed XML or declares a DTD, or it has
/// no `rdf:RDF`.
pub(super) fn corrected(
    packet: &[u8],
    size: (u32, u32),
    now: DateTime<FixedOffset>,
    without: Without,
) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(packet).map_err(|_| "it is not UTF-8".to_owned())?;
    // Some writers pad the packet with NULs, which are not XML.
    let text = text.trim_end_matches('\0');
    // A DTD is refused rather than read: XMP has no use for one, and entities are how a packet would grow without
    // bound or say something other than its bytes.
    let options = ParsingOptions { allow_dtd: false, ..ParsingOptions::default() };
    let document = Document::parse_with_options(text, options).map_err(|error| error.to_string())?;
    if !document.descendants().any(|node| node.has_tag_name((RDF, "RDF"))) {
        return Err("it has no rdf:RDF".to_owned());
    }
    let export = Export { size, now, without };

    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    // Where the last element removed ends: what is inside it goes with it. Elements come in document order.
    let mut removed_to = 0;
    for element in document.descendants().filter(Node::is_element) {
        if element.range().start < removed_to {
            continue;
        }
        let name = element.tag_name();
        match name.namespace().and_then(|ns| change(ns, name.name(), &export)) {
            Some(Change::Set(value)) if element.parent().is_some_and(is_own_description) => {
                if let Some(range) = plain_value(element) {
                    edits.push((range, value));
                    continue;
                }
            }
            Some(Change::Remove) => {}
            _ => {
                for attribute in element.attributes() {
                    match attribute.namespace().and_then(|ns| change(ns, attribute.name(), &export)) {
                        Some(Change::Remove) => {
                            edits.push((with_space_before(text, attribute.range()), String::new()));
                        }
                        Some(Change::Set(value)) if is_own_description(element) => {
                            edits.push((attribute.range_value(), value));
                        }
                        _ => {}
                    }
                }
                continue;
            }
        }
        // To be removed, or given a value it has no plain place for.
        removed_to = element.range().end;
        edits.push((with_space_before(text, element.range()), String::new()));
    }

    let corrected = splice(text, edits)?;
    if corrected.len() <= JPEG_SEGMENT {
        return Ok(corrected);
    }
    long_attributes_as_elements(std::str::from_utf8(&corrected).map_err(|error| error.to_string())?)
}

/// `packet` with each long attribute of its own descriptions written as a child element instead, which says the same.
fn long_attributes_as_elements(packet: &str) -> Result<Vec<u8>, String> {
    let document = Document::parse(packet).map_err(|error| error.to_string())?;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for description in document.descendants().filter(|&node| is_own_description(node)) {
        let mut elements = String::new();
        for attribute in description.attributes() {
            if attribute.namespace().is_none_or(|ns| ns == RDF) || attribute.value().len() <= LONG_VALUE {
                continue;
            }
            // Both as written: the prefix is in scope inside the element, and what an attribute escapes text may too.
            let (name, value) = (&packet[attribute.range_qname()], &packet[attribute.range_value()]);
            let _ = write!(elements, "<{name}>{value}</{name}>");
            edits.push((with_space_before(packet, attribute.range()), String::new()));
        }
        if elements.is_empty() {
            continue;
        }
        let range = description.range();
        let source = &packet[range.clone()];
        if source.ends_with("/>") {
            let name: &str = source[1..].split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or_default();
            edits.push((range.end - 2..range.end, format!(">{elements}</{name}>")));
        } else {
            let end = range.start + source.rfind("</").ok_or("a description has no end")?;
            edits.push((end..end, elements));
        }
    }
    splice(packet, edits)
}

/// Whether `node` describes the packet's own file: an `rdf:Description` directly under an `rdf:RDF`.
fn is_own_description(node: Node) -> bool {
    node.has_tag_name((RDF, "Description")) && node.parent().is_some_and(|rdf| rdf.has_tag_name((RDF, "RDF")))
}

/// What an export makes true of its packet.
struct Export {
    size: (u32, u32),
    now: DateTime<FixedOffset>,
    without: Without,
}

/// What happens to the property `ns`:`local`, if anything.
fn change(ns: &str, local: &str, export: &Export) -> Option<Change> {
    let Export { size: (width, height), now, without } = *export;
    match (ns, local) {
        (CRS | GOOGLE_IMAGE | GOOGLE_DEPTH, _) | (XMP, "Thumbnails") => Some(Change::Remove),
        (GOOGLE_CAMERA, _) if local.starts_with("MotionPhoto") || local.starts_with("MicroVideo") => {
            Some(Change::Remove)
        }
        (TIFF, "Orientation") => Some(Change::Set("1".to_owned())),
        (TIFF, "ImageWidth") | (EXIF, "PixelXDimension") => Some(Change::Set(width.to_string())),
        (TIFF, "ImageLength") | (EXIF, "PixelYDimension") => Some(Change::Set(height.to_string())),
        (XMP, "ModifyDate" | "MetadataDate") | (TIFF, "DateTime") => {
            Some(Change::Set(now.format("%Y-%m-%dT%H:%M:%S%:z").to_string()))
        }
        (XMP, "CreatorTool") | (TIFF, "Software") => Some(Change::Set(super::software())),
        _ if ns.starts_with(DYNAMIC_DEPTH) => Some(Change::Remove),
        (GOOGLE_CAMERA, "HdrPlusMakernote" | "PortraitNote") if without.maker_note => Some(Change::Remove),
        (MWG_REGIONS, "Regions") | (MICROSOFT_PHOTO, "RegionInfo") | (IPTC_EXT, "ImageRegion") if without.positions => {
            Some(Change::Remove)
        }
        _ if without.location && is_location(ns, local) => Some(Change::Remove),
        _ => None,
    }
}

/// Whether the property `ns`:`local` says where the photograph was taken.
fn is_location(ns: &str, local: &str) -> bool {
    match ns {
        EXIF => local.starts_with("GPS"),
        PHOTOSHOP => matches!(local, "City" | "State" | "Country"),
        IPTC_CORE => matches!(local, "Location" | "CountryCode"),
        IPTC_EXT => matches!(local, "LocationCreated" | "LocationShown"),
        // `Gps` covers DJI's own misspelt `GpsLongtitude` beside `GpsLongitude`.
        DRONE_DJI => {
            local.starts_with("Gps")
                || local.starts_with("Rtk")
                || matches!(local, "AbsoluteAltitude" | "RelativeAltitude")
        }
        _ => false,
    }
}

/// Where the value of a property element is written, if it is a plain one: text and nothing else.
fn plain_value(property: Node) -> Option<Range<usize>> {
    let mut children = property.children();
    match (children.next(), children.next()) {
        (Some(text), None) if text.is_text() && property.attributes().len() == 0 => Some(text.range()),
        _ => None,
    }
}

/// `range` widened back over the white space before it, so that a removal leaves no gap or empty line.
fn with_space_before(text: &str, range: Range<usize>) -> Range<usize> {
    let before = &text.as_bytes()[..range.start];
    let space = before.iter().rev().take_while(|byte| byte.is_ascii_whitespace()).count();
    range.start - space..range.end
}

/// `text` with each range replaced by its text.
fn splice(text: &str, mut edits: Vec<(Range<usize>, String)>) -> Result<Vec<u8>, String> {
    edits.sort_by_key(|(range, _)| range.start);
    let mut spliced = String::with_capacity(text.len());
    let mut at = 0;
    for (range, replacement) in edits {
        // Ranges from one parse of one packet do not overlap; one that did would be a change this module cannot make.
        if range.start < at || range.end > text.len() {
            return Err("two of its changes overlap".to_owned());
        }
        spliced.push_str(&text[at..range.start]);
        spliced.push_str(&replacement);
        at = range.end;
    }
    spliced.push_str(&text[at..]);
    Ok(spliced.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_sak::image::ImageFormat;

    /// A packet as Lightroom writes one, cut down: properties as attributes and as elements, under the usual prefixes.
    const LIGHTROOM: &str = r#"<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:tiff="http://ns.adobe.com/tiff/1.0/"
    xmlns:exif="http://ns.adobe.com/exif/1.0/"
    xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
   xmp:Rating="4"
   tiff:Orientation="6"
   exif:PixelXDimension="6000"
   exif:GPSLatitude="42,20.5N"
   xmpMM:InstanceID="xmp.iid:1234"
   crs:Exposure2012="+0.50"
   photoshop:City="Boston">
   <tiff:ImageWidth>6000</tiff:ImageWidth>
   <exif:PixelYDimension>4000</exif:PixelYDimension>
   <crs:ToneCurvePV2012>
    <rdf:Seq>
     <rdf:li>0, 0</rdf:li>
    </rdf:Seq>
   </crs:ToneCurvePV2012>
   <xmp:Thumbnails>
    <rdf:Alt>
     <rdf:li rdf:parseType="Resource"/>
    </rdf:Alt>
   </xmp:Thumbnails>
   <dc:subject>
    <rdf:Bag>
     <rdf:li>harbour</rdf:li>
    </rdf:Bag>
   </dc:subject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;

    fn now() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-28T10:30:00-02:00").expect("a valid time")
    }

    fn corrected_text(packet: &str, without_location: bool) -> String {
        let without = Without { location: without_location, maker_note: without_location, positions: false };
        corrected_without(packet, without)
    }

    fn corrected_without(packet: &str, without: Without) -> String {
        String::from_utf8(corrected(packet.as_bytes(), (1200, 1800), now(), without).expect("correctable")).unwrap()
    }

    /// A packet of one description carrying `body`, with the namespaces the tests below use.
    fn described(body: &str) -> String {
        let namespaces: String = [
            ("xmp", XMP),
            ("xmpMM", "http://ns.adobe.com/xap/1.0/mm/"),
            ("tiff", TIFF),
            ("exif", EXIF),
            ("photoshop", PHOTOSHOP),
            ("Iptc4xmpExt", IPTC_EXT),
            ("GCamera", GOOGLE_CAMERA),
            ("GImage", GOOGLE_IMAGE),
            ("GDepth", GOOGLE_DEPTH),
            ("mwg-rs", MWG_REGIONS),
            ("MP", MICROSOFT_PHOTO),
        ]
        .iter()
        .map(|(prefix, uri)| format!(" xmlns:{prefix}=\"{uri}\""))
        .collect();
        format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="{RDF}"><rdf:Description rdf:about=""{namespaces}>{body}</rdf:Description></rdf:RDF></x:xmpmeta>"#
        )
    }

    #[test]
    fn the_pictures_and_depth_maps_google_carries_go() {
        let packet = described(
            "<GImage:Data>ORIGINAL</GImage:Data><GImage:Mime>image/jpeg</GImage:Mime><GDepth:Data>DEPTH</GDepth:Data>\
             <xmp:Rating>4</xmp:Rating>",
        );

        let text = corrected_text(&packet, false);

        assert!(!text.contains("ORIGINAL") && !text.contains("DEPTH") && !text.contains("image/jpeg"), "{text}");
        assert!(text.contains("<xmp:Rating>4</xmp:Rating>"), "{text}");
    }

    #[test]
    fn what_dynamic_depth_says_of_the_appended_pictures_goes() {
        let packet = described(
            "<Device:Cameras xmlns:Device=\"http://ns.google.com/photos/dd/1.0/device/\" \
             xmlns:DepthMap=\"http://ns.google.com/photos/dd/1.0/depthmap/\"><rdf:Seq><rdf:li DepthMap:Near=\"0.25\">\
             android/original_image</rdf:li></rdf:Seq></Device:Cameras><xmp:Rating>4</xmp:Rating>",
        );

        let text = corrected_text(&packet, false);

        assert!(!text.contains("Device:Cameras") && !text.contains("original_image"), "{text}");
        assert!(text.contains("<xmp:Rating>4</xmp:Rating>"), "{text}");
    }

    /// As a Pixel writes its maker note: an attribute far longer than a JPEG segment, which `rust-sak` cannot move.
    #[test]
    fn a_long_attribute_survives_into_a_jpeg() {
        let value = "A".repeat(100_000);
        let namespaces = format!(r#"xmlns:GCamera="{GOOGLE_CAMERA}" GCamera:HdrPlusMakernote="{value}""#);
        for description in [
            format!(r#"<rdf:Description rdf:about="" {namespaces}/>"#),
            format!(
                r#"<rdf:Description rdf:about="" {namespaces}><GCamera:BurstID>b1</GCamera:BurstID></rdf:Description>"#
            ),
        ] {
            let packet = format!(
                r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="{RDF}">{description}</rdf:RDF></x:xmpmeta>"#
            );
            let corrected = corrected(packet.as_bytes(), (64, 64), now(), Without::default()).expect("correctable");

            let dir = tempfile::tempdir().expect("a temporary directory");
            let path = dir.path().join("out.jpg");
            let pixels = image::DynamicImage::new_rgb8(64, 64);
            let metadata = rust_sak::image::Metadata::default().with_xmp(corrected);
            crate::image::save_with_metadata_blocking(&pixels, &path, ImageFormat::Jpeg, None, metadata)
                .expect("writable");

            let read = rust_sak::image::read_metadata_bytes(&std::fs::read(&path).unwrap()).expect("readable");
            let text = String::from_utf8(read.xmp.expect("the XMP was written")).unwrap();
            assert!(text.contains(&format!(">{value}</GCamera:HdrPlusMakernote>")), "the value was lost");
        }
    }

    #[test]
    fn a_motion_photo_no_longer_claims_its_video() {
        let packet = described(
            "<GCamera:MotionPhoto>1</GCamera:MotionPhoto><GCamera:MotionPhotoVersion>1</GCamera:MotionPhotoVersion>\
             <GCamera:MicroVideo>1</GCamera:MicroVideo><GCamera:MicroVideoOffset>4096</GCamera:MicroVideoOffset>\
             <GCamera:BurstID>b1</GCamera:BurstID>",
        );

        let text = corrected_text(&packet, false);

        assert!(!text.contains("MotionPhoto") && !text.contains("MicroVideo"), "{text}");
        assert!(text.contains("<GCamera:BurstID>b1</GCamera:BurstID>"), "{text}");
    }

    #[test]
    fn the_dates_and_software_become_the_exports_where_the_packet_has_them() {
        let packet = described(
            "<xmp:ModifyDate>2024-06-01T09:00:00</xmp:ModifyDate><xmp:MetadataDate>2024-06-01T09:00:00</xmp:MetadataDate>\
             <xmp:CreateDate>2024-06-01T09:00:00</xmp:CreateDate><xmp:CreatorTool>Lightroom</xmp:CreatorTool>\
             <tiff:Software>Lightroom</tiff:Software><tiff:DateTime>2024-06-01T09:00:00</tiff:DateTime>",
        );

        let text = corrected_text(&packet, false);

        let software = crate::export::metadata::software();
        for set in [
            "<xmp:ModifyDate>2026-12-28T10:30:00-02:00</xmp:ModifyDate>".to_owned(),
            "<xmp:MetadataDate>2026-12-28T10:30:00-02:00</xmp:MetadataDate>".to_owned(),
            "<tiff:DateTime>2026-12-28T10:30:00-02:00</tiff:DateTime>".to_owned(),
            format!("<xmp:CreatorTool>{software}</xmp:CreatorTool>"),
            format!("<tiff:Software>{software}</tiff:Software>"),
            "<xmp:CreateDate>2024-06-01T09:00:00</xmp:CreateDate>".to_owned(),
        ] {
            assert!(text.contains(&set), "{set} is missing:\n{text}");
        }
        assert!(!text.contains("Lightroom"), "{text}");
        assert!(!corrected_text(&described(""), false).contains("ModifyDate"), "a date was added");
    }

    #[test]
    fn face_and_subject_regions_go_only_without_positions() {
        let packet = described(
            "<mwg-rs:Regions rdf:parseType=\"Resource\">Alice</mwg-rs:Regions>\
             <MP:RegionInfo rdf:parseType=\"Resource\">Bob</MP:RegionInfo>\
             <Iptc4xmpExt:ImageRegion><rdf:Bag><rdf:li>Carol</rdf:li></rdf:Bag></Iptc4xmpExt:ImageRegion>",
        );
        assert_eq!(corrected_text(&packet, true), packet);

        let text = corrected_without(&packet, Without { positions: true, ..Without::default() });

        assert!(!text.contains("Alice") && !text.contains("Bob") && !text.contains("Carol"), "{text}");
    }

    #[test]
    fn what_a_composite_keeps_of_a_placed_photograph_loses_its_location_too() {
        let packet = described(
            "<tiff:ImageWidth>6000</tiff:ImageWidth>\
             <xmpMM:Pantry><rdf:Bag><rdf:li rdf:parseType=\"Resource\">\
             <exif:GPSLatitude>42,20.5N</exif:GPSLatitude><photoshop:City>Boston</photoshop:City>\
             <tiff:ImageWidth>111</tiff:ImageWidth>\
             <Iptc4xmpExt:LocationShown><rdf:Bag><rdf:li exif:GPSLongitude=\"71,3W\"/></rdf:Bag></Iptc4xmpExt:LocationShown>\
             </rdf:li><rdf:li><rdf:Description photoshop:State=\"MA\" xmp:Rating=\"2\"/></rdf:li></rdf:Bag></xmpMM:Pantry>",
        );

        let text = corrected_text(&packet, true);

        for gone in ["42,20.5N", "Boston", "71,3W", "MA\""] {
            assert!(!text.contains(gone), "{gone} was kept:\n{text}");
        }
        assert!(text.contains("<tiff:ImageWidth>1200</tiff:ImageWidth>"), "{text}");
        assert!(
            text.contains("<tiff:ImageWidth>111</tiff:ImageWidth>"),
            "a placed photograph was resized:\n{text}"
        );
        assert!(text.contains(r#"xmp:Rating="2""#), "{text}");
        Document::parse(&text).expect("the corrected packet parses");
    }

    #[test]
    fn a_packet_padded_with_nuls_is_corrected() {
        let packet = described("<tiff:Orientation>6</tiff:Orientation>");
        let padded = format!("{packet}\n\0\0\0\0");

        let text = corrected_text(&padded, false);

        assert_eq!(text, format!("{}\n", packet.replace(">6<", ">1<")));
    }

    #[test]
    fn the_develop_settings_and_thumbnails_go_and_the_sizes_and_orientation_become_the_exports() {
        let text = corrected_text(LIGHTROOM, false);

        assert!(!text.contains("crs:Exposure2012") && !text.contains("ToneCurve"), "{text}");
        assert!(!text.contains("xmp:Thumbnails"), "{text}");
        assert!(text.contains(r#"tiff:Orientation="1""#), "{text}");
        assert!(text.contains(r#"exif:PixelXDimension="1200""#), "{text}");
        assert!(text.contains("<tiff:ImageWidth>1200</tiff:ImageWidth>"), "{text}");
        assert!(text.contains("<exif:PixelYDimension>1800</exif:PixelYDimension>"), "{text}");
    }

    #[test]
    fn everything_else_is_kept_byte_for_byte() {
        let text = corrected_text(LIGHTROOM, false);

        for kept in [
            r#"xmp:Rating="4""#,
            r#"xmpMM:InstanceID="xmp.iid:1234""#,
            r#"exif:GPSLatitude="42,20.5N""#,
            r#"photoshop:City="Boston""#,
            "   <dc:subject>\n    <rdf:Bag>\n     <rdf:li>harbour</rdf:li>\n    </rdf:Bag>\n   </dc:subject>\n",
            r#"<?xpacket end="w"?>"#,
        ] {
            assert!(text.contains(kept), "{kept} was not kept as written:\n{text}");
        }
        // A removal takes its indentation with it, so it leaves no blank line.
        assert!(!text.lines().any(|line| line.trim().is_empty()), "{text}");
    }

    #[test]
    fn the_corrected_packet_still_parses() {
        let text = corrected_text(LIGHTROOM, true);

        Document::parse(&text).expect("still well-formed");
    }

    #[test]
    fn without_location_the_gps_and_the_place_go() {
        let text = corrected_text(LIGHTROOM, true);

        assert!(!text.contains("GPSLatitude") && !text.contains("Boston"), "{text}");
        assert!(text.contains(r#"xmp:Rating="4""#), "{text}");
    }

    #[test]
    fn the_iptc_location_structures_go_without_location() {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:Iptc4xmpCore="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/"
 xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/" Iptc4xmpCore:Location="Back Bay">
 <Iptc4xmpCore:CountryCode>US</Iptc4xmpCore:CountryCode>
 <Iptc4xmpExt:LocationShown><rdf:Bag><rdf:li rdf:parseType="Resource"><Iptc4xmpExt:City>Boston</Iptc4xmpExt:City></rdf:li></rdf:Bag></Iptc4xmpExt:LocationShown>
 <Iptc4xmpExt:PersonInImage><rdf:Bag><rdf:li>Someone</rdf:li></rdf:Bag></Iptc4xmpExt:PersonInImage>
</rdf:Description></rdf:RDF></x:xmpmeta>"#;

        let text = corrected_text(packet, true);

        assert!(!text.contains("Back Bay") && !text.contains(">US<") && !text.contains("Boston"), "{text}");
        assert!(text.contains("Someone"), "{text}");
        assert_eq!(
            corrected_text(packet, false),
            packet,
            "keeping location changed a packet with nothing to correct"
        );
    }

    #[test]
    fn a_drone_position_goes_without_location_in_every_rdf_block() {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
 <rdf:Description rdf:about="" xmlns:drone-dji="http://www.dji.com/drone-dji/1.0/"
   drone-dji:GpsLatitude="+42.35" drone-dji:GpsLongtitude="-71.06" drone-dji:GpsLongitude="-71.06"
   drone-dji:AbsoluteAltitude="+120.5" drone-dji:RelativeAltitude="+80.0" drone-dji:RtkFlag="50"
   drone-dji:RtkStdLon="0.01" drone-dji:FlightYawDegree="+12.3"/>
</rdf:RDF>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
 <rdf:Description rdf:about="" xmlns:exif="http://ns.adobe.com/exif/1.0/">
  <exif:GPSAltitude>120/1</exif:GPSAltitude>
 </rdf:Description>
</rdf:RDF>
</x:xmpmeta>"#;

        let text = corrected_text(packet, true);

        for gone in ["Gps", "Altitude", "Rtk", "120/1"] {
            assert!(!text.contains(gone), "{gone} was kept:\n{text}");
        }
        assert!(text.contains(r#"drone-dji:FlightYawDegree="+12.3""#), "{text}");
        assert_eq!(corrected_text(packet, false), packet);
    }

    #[test]
    fn location_is_found_by_namespace_whatever_its_prefix() {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description xmlns:e="http://ns.adobe.com/exif/1.0/" xmlns:ps="http://ns.adobe.com/photoshop/1.0/"
 xmlns:ic="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/" xmlns:ix="http://iptc.org/std/Iptc4xmpExt/2008-02-29/"
 xmlns:dj="http://www.dji.com/drone-dji/1.0/" e:GPSLatitude="42,20.5N" ps:City="Boston" ic:Location="Back Bay"
 dj:GpsLatitude="+42.35" ps:Headline="Harbour">
 <ix:LocationCreated><rdf:Bag><rdf:li rdf:parseType="Resource"><ix:City>Boston</ix:City></rdf:li></rdf:Bag></ix:LocationCreated>
</rdf:Description></rdf:RDF></x:xmpmeta>"#;

        let text = corrected_text(packet, true);

        assert!(!text.contains("42") && !text.contains("Boston") && !text.contains("Back Bay"), "{text}");
        assert!(text.contains(r#"ps:Headline="Harbour""#), "{text}");
    }

    #[test]
    fn properties_are_found_by_namespace_whatever_their_prefix() {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description xmlns:t="http://ns.adobe.com/tiff/1.0/" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/" t:Orientation="8" c:Exposure2012="1"/>
</rdf:RDF></x:xmpmeta>"#;

        let text = corrected_text(packet, false);

        assert!(text.contains(r#"t:Orientation="1""#) && !text.contains("Exposure2012"), "{text}");
    }

    #[test]
    fn a_byte_order_mark_in_front_of_the_packet_does_not_move_the_changes() {
        let packet = "\u{feff}<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" tiff:Orientation=\"6\"/></rdf:RDF></x:xmpmeta>";

        assert_eq!(corrected_text(packet, false), packet.replace("\"6\"", "\"1\""));
    }

    #[test]
    fn a_size_that_is_not_a_plain_value_is_removed_rather_than_left_wrong() {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description xmlns:tiff="http://ns.adobe.com/tiff/1.0/"><tiff:ImageWidth rdf:parseType="Resource"><rdf:value>6000</rdf:value></tiff:ImageWidth></rdf:Description>
</rdf:RDF></x:xmpmeta>"#;

        assert!(!corrected_text(packet, false).contains("6000"));
    }

    #[test]
    fn a_pixels_maker_note_goes_only_without_the_maker_note_whatever_its_prefix() {
        let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
 <rdf:Description rdf:about="" xmlns:GCamera="http://ns.google.com/photos/1.0/camera/" GCamera:HdrPlusMakernote="SGRSUExVUw==" GCamera:PortraitNote="SERSUA==" GCamera:BurstID="1"/>
 <rdf:Description rdf:about="" xmlns:g="http://ns.google.com/photos/1.0/camera/">
  <g:HdrPlusMakernote>SGRSUExVUw==</g:HdrPlusMakernote>
 </rdf:Description>
</rdf:RDF></x:xmpmeta>"#;
        let unchanged = corrected_without(packet, Without { location: true, ..Without::default() });
        assert_eq!(unchanged, packet);

        let text = corrected_without(packet, Without { maker_note: true, ..Without::default() });
        assert!(!text.contains("HdrPlusMakernote") && !text.contains("PortraitNote"), "{text}");
        assert!(text.contains(r#"GCamera:BurstID="1""#), "{text}");
        Document::parse(&text).expect("the corrected packet parses");
    }

    #[test]
    fn a_packet_that_cannot_be_corrected_safely_is_refused() {
        for packet in [
            &b"\xff\xfe not UTF-8"[..],
            b"<x:xmpmeta xmlns:x='adobe:ns:meta/'><unclosed></x:xmpmeta>",
            b"<?xml version='1.0'?><!DOCTYPE x [<!ENTITY e 'boom'>]><x>&e;</x>",
            b"<x:xmpmeta xmlns:x='adobe:ns:meta/'/>",
        ] {
            assert!(
                corrected(packet, (1, 1), now(), Without::default()).is_err(),
                "{}",
                String::from_utf8_lossy(packet)
            );
        }
    }
}
