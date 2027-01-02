//! What a framing is, and what it does to a photograph's pixels and to its identity.
//!
//! A framing is the flip, the turn and the rectangle a user drags in the Crop/Rotate dialog. [`frame`] is the one place
//! one is applied to pixels: directly for a rendition, and through [`cropped`] for what a run, a detection and an
//! analysis are given. [`identity_of`] is the one place a framed picture is named, whether or not its pixels exist yet.
//!
//! A framing is a Rust value from end to end: it is never encoded to text or parsed back.

// Why this is in `gui` and not in `opai`: a framing exists because a window let someone drag one, in the coordinate
// space one widget defines, which is also what fixes the flip-flip-rotate-cut order below. `cli` has no framing, so
// under the project's "would both front ends need it?" test this is GUI logic. It is a plain function over an
// `opai::Picture`, so a second front end moves it into `opai` without rewriting it.

use std::borrow::Cow;

use image::DynamicImage;
use image::metadata::Orientation;
use opai::Picture;

// A thousandth of a degree over a 60-megapixel edge is a fifth of a pixel, so nothing a user can express is lost to
// the unit; see `Crop` for why the turn is an integer.
/// How many of [`Crop`]'s millidegrees make one degree.
pub(crate) const MILLIDEGREES_PER_DEGREE: f64 = 1_000.0;

/// The framing a user applied to one photograph: two flips, a turn, and the rectangle to cut.
///
/// The turn is an integer count of millidegrees, positive clockwise, and the rectangle is in the *turned* photograph's
/// coordinate space at the file's full resolution, which is what the Crop/Rotate dialog reports.
// An integer count of millidegrees, not a float of degrees: a crop is part of three keys (a `Rendition`, a run's
// `Wanted` and the derived identity), and `f64` is neither `Eq` nor `Hash`, because `NaN != NaN` and `0.0 == -0.0`
// while their bit patterns differ. `Crop::rotation_degrees` is the one place it becomes a float.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crop {
    /// Whether the photograph is mirrored left-to-right, before anything else.
    flip_horizontal: bool,
    /// Whether the photograph is mirrored top-to-bottom, after the horizontal flip.
    flip_vertical: bool,
    /// The turn, in thousandths of a degree, positive clockwise.
    millidegrees: i32,
    /// The rectangle's left edge, in the turned photograph.
    left: u32,
    /// The rectangle's top edge, in the turned photograph.
    top: u32,
    /// The rectangle's width. Never zero: see [`Crop::new`].
    width: u32,
    /// The rectangle's height. Never zero: see [`Crop::new`].
    height: u32,
}

impl Crop {
    /// A framing, or `None` where the rectangle has no area.
    ///
    /// Everything else is legal: a rectangle running past an edge is brought inside the picture when it is cut rather
    /// than refused here, because what "past the edge" means depends on a photograph this type has never seen.
    pub fn new(
        left: u32,
        top: u32,
        width: u32,
        height: u32,
        millidegrees: i32,
        flip_horizontal: bool,
        flip_vertical: bool,
    ) -> Option<Self> {
        // The one door into this type, which is why the fields are private: a type that can describe nothing is one
        // every consumer has to check.
        if width == 0 || height == 0 {
            return None;
        }
        Some(Self { flip_horizontal, flip_vertical, millidegrees, left, top, width, height })
    }

    /// The rectangle's left edge, in the turned photograph.
    pub fn left(self) -> u32 {
        self.left
    }

    /// The rectangle's top edge, in the turned photograph.
    pub fn top(self) -> u32 {
        self.top
    }

    /// The turn, in thousandths of a degree, positive clockwise.
    pub fn millidegrees(self) -> i32 {
        self.millidegrees
    }

    /// Whether the photograph is mirrored left to right and top to bottom.
    pub fn flips(self) -> (bool, bool) {
        (self.flip_horizontal, self.flip_vertical)
    }

    /// The rectangle's width, which is the width of the framed photograph.
    pub fn width(self) -> u32 {
        self.width
    }

    /// The rectangle's height, which is the height of the framed photograph.
    pub fn height(self) -> u32 {
        self.height
    }

    /// Whether this framing selects the whole of a `width` x `height` photograph exactly as it is: no flip, no turn,
    /// and a rectangle from the origin at least the photograph's size. A rectangle *larger* than the picture counts,
    /// because the cut clamps it back to the picture's own bounds.
    pub fn changes_nothing(self, (width, height): (u32, u32)) -> bool {
        !self.flip_horizontal
            && !self.flip_vertical
            && self.millidegrees == 0
            && self.left == 0
            && self.top == 0
            && self.width >= width
            && self.height >= height
    }

    /// The same framing in a coordinate space `factor` times the size: the flips and the turn are untouched, and only
    /// the rectangle moves. Still a legal [`Crop`]: a rectangle scaled to nothing is floored at one pixel on each edge.
    ///
    /// What lets a bounded rendition reduce the photograph *first* and frame the small copy.
    pub fn scaled(self, factor: f64) -> Self {
        let scale = |value: u32| (f64::from(value) * factor).round().max(0.0) as u32;
        Self {
            left: scale(self.left),
            top: scale(self.top),
            width: scale(self.width).max(1),
            height: scale(self.height).max(1),
            ..self
        }
    }

    /// The turn in degrees, which is what [`rust_sak::image::rotate`] takes. The one place the integer becomes a
    /// float: a caller doing the arithmetic itself would be a second spelling of the unit.
    fn rotation_degrees(self) -> f64 {
        f64::from(self.millidegrees) / MILLIDEGREES_PER_DEGREE
    }
}

// `opai`'s own identity derivations fold discriminators of their own and are private to it, so a test on this side
// cannot assert the three never collide. What makes it true is that no operation's cache tag emits this word.
/// The word folded into a framed picture's identity, which keeps this derivation clear of the ones `opai` makes.
const DISCRIMINATOR: &str = "crop";

/// Frames `picture` as `crop` describes, and names the pixels that produces. Blocking.
///
/// A framing that changes nothing answers the source, identity included, as `opai::process` answers an empty chain:
/// the dialog can be dismissed having changed nothing, and that must not mint a new identity for the same pixels and
/// re-run a chain already computed. Any other is named by [`identity_of`], at the source's own path, and marked as
/// having had parts removed where it [leaves out](leaves_out) part of the photograph.
pub fn cropped(picture: &Picture, crop: Crop) -> Picture {
    match frame(picture.pixels(), crop) {
        Cow::Borrowed(_) => picture.clone(),
        // `Picture::derive` is `opai`'s reviewed place for a caller pairing pixels it computed with the identity it
        // derived for them, keeping the source's path and metadata. Folding through `xxh3_string` makes a framed
        // picture indistinguishable from any other picture to the run store `opai` keys on.
        Cow::Owned(framed) => {
            let framed = picture.derive(framed, identity_of(picture.identity(), crop)).with_reframed();
            if leaves_out(crop, picture.dimensions()) { framed.with_parts_removed() } else { framed }
        }
    }
}

/// Whether `crop` leaves out part of a `width` x `height` photograph, which its export's metadata must then not show:
/// a rectangle smaller than the turned photograph, or a turn by other than quarters, whose corners are cut. Flips and
/// quarter turns of the whole leave nothing out.
fn leaves_out(crop: Crop, (width, height): (u32, u32)) -> bool {
    if crop.millidegrees % 90_000 != 0 {
        return true;
    }
    let sideways = (crop.millidegrees / 90_000) % 2 != 0;
    let (width, height) = if sideways { (height, width) } else { (width, height) };
    !(crop.left == 0 && crop.top == 0 && crop.width >= width && crop.height >= height)
}

/// The pixel half of [`cropped`]: flip, flip, turn, cut, with no identity derived. Blocking.
///
/// A positive angle turns clockwise. The turn is skipped entirely when there is none; otherwise the result is promoted
/// to the alpha-bearing sibling of the input's colour type, because a turn exposes corners no source pixel covers.
///
/// Nothing fails: the origin is clamped into the picture and the extent to what remains, with a floor of one pixel on
/// each edge. `Cow::Borrowed` is the framing that changes nothing.
pub fn frame(pixels: &DynamicImage, crop: Crop) -> Cow<'_, DynamicImage> {
    if crop.changes_nothing((pixels.width(), pixels.height())) {
        return Cow::Borrowed(pixels);
    }

    // The order is fixed because the rectangle is measured in the *turned* picture's space: it only means anything
    // once the same two flips and the same turn have been applied.
    //
    // `DynamicImage`'s own flips and cut rather than `image::imageops`' free functions, which see a `DynamicImage` as
    // `Rgba<u8>` and would flatten a developed sixteen-bit RAW. These dispatch on the variant and keep it.
    //
    // With no turn, the rectangle is cut first and only the cut is flipped: a flip maps the picture onto itself, so
    // copying out the rectangle's mirror and flipping it is the same pixels as flipping the whole photograph and
    // copying out the rectangle, for the cost of the rectangle rather than a second full-size buffer.
    if crop.millidegrees == 0 {
        // Against `pixels` rather than a flipped copy: a flip keeps the dimensions, so the clamp is the same.
        let (left, top, width, height) = inside(pixels, crop);
        // `inside` keeps `left + width` within the width and `top + height` within the height, so neither wraps.
        let left = if crop.flip_horizontal { pixels.width() - left - width } else { left };
        let top = if crop.flip_vertical { pixels.height() - top - height } else { top };

        let mut cut = pixels.crop_imm(left, top, width, height);
        if crop.flip_horizontal {
            cut.apply_orientation(Orientation::FlipHorizontal);
        }
        if crop.flip_vertical {
            cut.apply_orientation(Orientation::FlipVertical);
        }
        return Cow::Owned(cut);
    }

    // A turn is about the picture's centre, so the flips cannot be moved past it: flip the whole photograph, turn, cut.
    let mut framed = Cow::Borrowed(pixels);
    if crop.flip_horizontal {
        framed.to_mut().apply_orientation(Orientation::FlipHorizontal);
    }
    if crop.flip_vertical {
        framed.to_mut().apply_orientation(Orientation::FlipVertical);
    }
    // Only reached with a turn: `rotate` promotes to an alpha colour type, and turning by zero would give every
    // plain rectangular cut an alpha channel it has no exposed corners to need.
    let turned = rust_sak::image::rotate(&framed, crop.rotation_degrees());
    let (left, top, width, height) = inside(&turned, crop);
    Cow::Owned(turned.crop_imm(left, top, width, height))
}

/// `crop`'s rectangle brought inside `pixels`, as `(left, top, width, height)`.
fn inside(pixels: &DynamicImage, crop: Crop) -> (u32, u32, u32, u32) {
    // The last pixel that exists on each axis is where an origin past the edge lands. A picture with no pixels on an
    // axis is not something a decoder produces; saturating rather than asserting keeps this total.
    let left = crop.left.min(pixels.width().saturating_sub(1));
    let top = crop.top.min(pixels.height().saturating_sub(1));
    (
        left,
        top,
        crop.width.min(pixels.width() - left).max(1),
        crop.height.min(pixels.height() - top).max(1),
    )
}

/// Where a point of a photograph lands once it is framed, and back: the transform [`frame`] applies to pixels, as a
/// map of points.
///
/// Points are continuous, in pixels, with pixel `(i, j)` covering `[i, i + 1) × [j, j + 1)`, so its centre is
/// `(i + 0.5, j + 0.5)`. The map is affine with no scale, because framing never resamples: mirror, then the signed turn
/// about the photograph's centre onto the extent `rust_sak::image::rotate` expands to, then the rectangle's origin
/// taken off, clamped as [`frame`] clamps it.
// Named here, next to `frame`, rather than inside the Crop dialog's model: the Object Removal dialog paints through it,
// and its clicks will map through it too. `frame` is not rewritten in its terms; a test checks the two agree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    /// The photograph's size.
    photo: (f64, f64),
    flip_horizontal: bool,
    flip_vertical: bool,
    /// The turn's cosine and sine, exact at the quarter turns.
    cos: f64,
    sin: f64,
    /// The centre of the turned extent.
    turned_centre: (f64, f64),
    /// The rectangle's origin in the turned extent, as `frame` clamps it.
    origin: (f64, f64),
    /// The framed picture's size, in pixels.
    size: (u32, u32),
}

impl Framing {
    /// The map of a `photo`-sized photograph framed as `crop` describes, or the identity for none.
    pub fn of(photo: (u32, u32), crop: Option<Crop>) -> Self {
        let (width, height) = (f64::from(photo.0), f64::from(photo.1));
        let identity = Self {
            photo: (width, height),
            flip_horizontal: false,
            flip_vertical: false,
            cos: 1.0,
            sin: 0.0,
            turned_centre: (width / 2.0, height / 2.0),
            origin: (0.0, 0.0),
            size: photo,
        };
        let Some(crop) = crop.filter(|crop| !crop.changes_nothing(photo)) else { return identity };

        let (cos, sin, turned) = turn_of(photo, crop.millidegrees);
        // `inside`, over the turned extent: the last pixel that exists is where an origin past the edge lands.
        let left = crop.left.min(turned.0.saturating_sub(1));
        let top = crop.top.min(turned.1.saturating_sub(1));
        let size = (
            crop.width.min(turned.0.saturating_sub(left)).max(1),
            crop.height.min(turned.1.saturating_sub(top)).max(1),
        );
        Self {
            flip_horizontal: crop.flip_horizontal,
            flip_vertical: crop.flip_vertical,
            cos,
            sin,
            turned_centre: (f64::from(turned.0) / 2.0, f64::from(turned.1) / 2.0),
            origin: (f64::from(left), f64::from(top)),
            size,
            ..identity
        }
    }

    /// The framed picture's size, in pixels: what [`frame`] answers for a photograph of the size this map was made for.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The point of the framed picture that the photograph's point `(x, y)` lands on.
    pub fn to_framed(self, (x, y): (f64, f64)) -> (f64, f64) {
        let x = if self.flip_horizontal { self.photo.0 - x } else { x };
        let y = if self.flip_vertical { self.photo.1 - y } else { y };
        let (dx, dy) = (x - self.photo.0 / 2.0, y - self.photo.1 / 2.0);
        // Clockwise in a y-down picture: `(x cos - y sin, x sin + y cos)`, as `rotate` turns.
        (
            dx * self.cos - dy * self.sin + self.turned_centre.0 - self.origin.0,
            dx * self.sin + dy * self.cos + self.turned_centre.1 - self.origin.1,
        )
    }

    /// The point of the photograph that lands on the framed picture's point `(x, y)`: [`to_framed`](Self::to_framed)'s
    /// inverse.
    pub fn to_photo(self, (x, y): (f64, f64)) -> (f64, f64) {
        let (dx, dy) = (x + self.origin.0 - self.turned_centre.0, y + self.origin.1 - self.turned_centre.1);
        // The turn's inverse is its transpose.
        let x = dx * self.cos + dy * self.sin + self.photo.0 / 2.0;
        let y = -dx * self.sin + dy * self.cos + self.photo.1 / 2.0;
        (
            if self.flip_horizontal { self.photo.0 - x } else { x },
            if self.flip_vertical { self.photo.1 - y } else { y },
        )
    }
}

/// The cosine and sine of a turn of `millidegrees`, and the extent `rust_sak::image::rotate` turns a `photo` onto: the
/// photograph's own at no turn, its transpose at a quarter, and otherwise the bounding box rounded outward.
fn turn_of(photo: (u32, u32), millidegrees: i32) -> (f64, f64, (u32, u32)) {
    // Exact at the quarter turns, as `rotate` takes `image`'s exact quarter turns: no `cos 90 = 6e-17` sliver.
    let (sin, cos) = sin_cos(millidegrees);
    let (width, height) = (f64::from(photo.0), f64::from(photo.1));
    // `rotate`'s own rounding: settled to six decimals, then up.
    let outward = |value: f64| ((value * 1e6).round() / 1e6).ceil().max(0.0) as u32;
    let turned = (
        outward(width * cos.abs() + height * sin.abs()).max(1),
        outward(width * sin.abs() + height * cos.abs()).max(1),
    );
    (cos, sin, turned)
}

/// `millidegrees`' sine and cosine, exact at the quarter turns, where a float's `cos 90°` is 6e-17 rather than zero.
pub(crate) fn sin_cos(millidegrees: i32) -> (f64, f64) {
    const QUARTER: i32 = 90_000;
    match millidegrees.rem_euclid(4 * QUARTER) {
        0 => (0.0, 1.0),
        QUARTER => (1.0, 0.0),
        180_000 => (0.0, -1.0),
        270_000 => (-1.0, 0.0),
        angle => (f64::from(angle) / MILLIDEGREES_PER_DEGREE).to_radians().sin_cos(),
    }
}

/// What identifies the pixels `crop` frames out of the picture identified by `source`.
///
/// Every field of the crop is folded in, so two framings of one photograph are two identities and the same framing
/// twice is one. Callable without the pixels, so the window can name a framed picture it has not made: a framing that
/// changes nothing is the caller's to recognise first, as [`cropped`] does.
pub(crate) fn identity_of(source: &str, crop: Crop) -> String {
    rust_sak::crypto::xxh3_string(&format!(
        "{source}|{DISCRIMINATOR}|{}|{}{}|{}|{}|{}|{}",
        crop.millidegrees, crop.flip_horizontal, crop.flip_vertical, crop.left, crop.top, crop.width, crop.height
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use image::{DynamicImage, GenericImageView, ImageBuffer, Rgb, RgbImage};

    use super::*;

    /// A legal framing, for tests: `Crop::new` that panics on a rectangle with no area.
    pub fn crop(left: u32, top: u32, width: u32, height: u32, millidegrees: i32, fh: bool, fv: bool) -> Crop {
        Crop::new(left, top, width, height, millidegrees, fh, fv).expect("a rectangle with area is a legal crop")
    }

    /// A framing of the whole of a 100x50 picture, unturned and unflipped, which tests vary one field of.
    fn whole() -> Crop {
        crop(0, 0, 100, 50, 0, false, false)
    }

    /// A picture whose every pixel is distinguishable from every other, so a flip, a turn or a cut that went the wrong
    /// way shows up as a different picture.
    fn picture_of(width: u32, height: u32) -> Picture {
        let pixels = RgbImage::from_fn(width, height, |x, y| Rgb([x as u8, y as u8, 7]));
        Picture::new("/pictures/holiday.jpg", DynamicImage::ImageRgb8(pixels), "5ec0ffee5ec0ffee")
    }

    #[test]
    fn a_rectangle_with_no_area_is_refused() {
        assert!(Crop::new(0, 0, 0, 50, 0, false, false).is_none(), "a zero-width rectangle frames nothing");
        assert!(Crop::new(0, 0, 100, 0, 0, false, false).is_none(), "a zero-height rectangle frames nothing");
        assert!(Crop::new(0, 0, 0, 0, 0, false, false).is_none());
        assert!(Crop::new(0, 0, 1, 1, 0, false, false).is_some(), "a single pixel is a framing");
    }

    #[test]
    fn a_crop_is_a_key() {
        let mut framings: HashMap<Crop, &str> = HashMap::new();
        framings.insert(whole(), "the whole photograph");
        framings.insert(crop(10, 0, 90, 50, 0, false, false), "its right-hand side");

        assert_eq!(framings.get(&whole()), Some(&"the whole photograph"));
        assert_eq!(framings.len(), 2, "two different framings collapsed into one entry");

        for different in [
            crop(1, 0, 100, 50, 0, false, false),
            crop(0, 1, 100, 50, 0, false, false),
            crop(0, 0, 99, 50, 0, false, false),
            crop(0, 0, 100, 49, 0, false, false),
            crop(0, 0, 100, 50, 1, false, false),
            crop(0, 0, 100, 50, 0, true, false),
            crop(0, 0, 100, 50, 0, false, true),
        ] {
            assert_ne!(different, whole(), "two framings that differ compared equal");
            assert!(!framings.contains_key(&different), "a framing found an entry belonging to another");
        }
    }

    #[test]
    fn a_framed_picture_keeps_the_sources_metadata_for_its_export() {
        let metadata = opai::image::Metadata::default().with_icc(b"a profile".to_vec());
        let source = picture_of(100, 50).with_metadata(metadata.clone());

        let framed = cropped(&source, crop(10, 0, 50, 50, 0, false, false));

        assert_eq!(framed.dimensions(), (50, 50));
        assert_eq!(framed.metadata(), &metadata);
        assert!(framed.parts_removed(), "a cut is not marked as leaving part of the photograph out");
    }

    /// A camera's EXIF for a picture stored 40 x 20 and shown turned (Orientation 6): its size, a GPS directory and an
    /// IFD1 thumbnail, laid out by hand since nothing else here writes a thumbnail.
    fn turned_camera_exif() -> Vec<u8> {
        let entry = |tag: u16, kind: u16, count: u32, value: [u8; 4]| {
            [&tag.to_le_bytes()[..], &kind.to_le_bytes(), &count.to_le_bytes(), &value].concat()
        };
        let short = |value: u16| {
            let [low, high] = value.to_le_bytes();
            [low, high, 0, 0]
        };
        let long = |value: u32| value.to_le_bytes();
        let thumbnail = b"\xFF\xD8 a small copy of the picture as it was \xFF\xD9";
        let mut block = b"II*\0\x08\0\0\0".to_vec();
        // IFD0 at 8, three entries, to 50; the EXIF directory at 50, to 80; the GPS one at 80, to 98; IFD1 at 98, to 128.
        block.extend(3u16.to_le_bytes());
        block.extend(entry(0x0112, 3, 1, short(6)));
        block.extend(entry(0x8769, 4, 1, long(50)));
        block.extend(entry(0x8825, 4, 1, long(80)));
        block.extend(long(98));
        block.extend(2u16.to_le_bytes());
        block.extend(entry(0xA002, 4, 1, long(40)));
        block.extend(entry(0xA003, 4, 1, long(20)));
        block.extend(long(0));
        block.extend(1u16.to_le_bytes());
        block.extend(entry(0x0000, 1, 4, [2, 2, 0, 0]));
        block.extend(long(0));
        block.extend(2u16.to_le_bytes());
        block.extend(entry(0x0201, 4, 1, long(128)));
        block.extend(entry(0x0202, 4, 1, long(thumbnail.len() as u32)));
        block.extend(long(0));
        block.extend(thumbnail);
        block
    }

    #[test]
    fn a_turned_photographs_metadata_describes_its_export_after_a_turned_crop() {
        use rust_sak::image::{Exif, ExifDirectory, ExifTag, read_metadata_file};

        let dir = rust_sak::fs::mk_temp_dir("gui-crop-metadata-test").unwrap();
        let source = dir.path().join("turned.jpg");
        let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:tiff="http://ns.adobe.com/tiff/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/" tiff:Orientation="6" tiff:ImageWidth="40" tiff:ImageLength="20" exif:PixelXDimension="40" exif:PixelYDimension="20"/></rdf:RDF></x:xmpmeta>"#;
        let metadata = opai::image::Metadata::default().with_exif(turned_camera_exif()).with_xmp(xmp);
        let stored = DynamicImage::ImageRgb8(RgbImage::from_fn(40, 20, |x, y| Rgb([x as u8 * 6, y as u8 * 12, 90])));
        opai::image::save_with_metadata_blocking(&stored, &source, opai::ImageFormat::Jpeg, None, metadata)
            .expect("writable");

        // Upright, the photograph is 20 x 40; turned a quarter more, 40 x 20, of which the crop keeps 36 x 18.
        let loaded = opai::image::load_blocking(&source).expect("decodable");
        assert_eq!(loaded.dimensions(), (20, 40));
        let framed = cropped(&loaded, crop(2, 1, 36, 18, 90_000, false, false));
        assert_eq!(framed.dimensions(), (36, 18));

        let out = dir.path().join("out.png");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let options = opai::export::WriteOptions::default();
        let written = runtime.block_on(opai::export::write(&framed, &out, opai::ImageFormat::Png, options)).unwrap();

        let read = read_metadata_file(&written.path).expect("readable");
        let mut exif = Exif::parse(read.exif.expect("the EXIF was kept")).unwrap();
        assert_eq!((exif.number(ExifTag::PIXEL_WIDTH), exif.number(ExifTag::PIXEL_HEIGHT)), (Some(36), Some(18)));
        assert_eq!(exif.number(ExifTag::ORIENTATION), Some(1));
        assert!(exif.contains(ExifTag::new(ExifDirectory::Gps, 0x0000)), "keeping everything lost the location");
        assert!(!exif.remove_thumbnail(), "the thumbnail of the uncropped picture was kept");
        let xmp = String::from_utf8(read.xmp.expect("the XMP was kept")).unwrap();
        for corrected in [
            r#"tiff:Orientation="1""#,
            r#"tiff:ImageWidth="36""#,
            r#"tiff:ImageLength="18""#,
            r#"exif:PixelXDimension="36""#,
            r#"exif:PixelYDimension="18""#,
        ] {
            assert!(xmp.contains(corrected), "{corrected} is not in {xmp}");
        }
    }

    #[test]
    fn a_flip_or_quarter_turn_of_the_whole_leaves_nothing_out() {
        let source = picture_of(100, 50);

        assert!(!cropped(&source, crop(0, 0, 100, 50, 0, true, false)).parts_removed());
        assert!(!cropped(&source, crop(0, 0, 50, 100, 90_000, false, false)).parts_removed());
        assert!(!cropped(&source, crop(0, 0, 100, 50, -180_000, false, true)).parts_removed());
        assert!(cropped(&source, crop(0, 0, 50, 99, 90_000, false, false)).parts_removed());
        assert!(cropped(&source, crop(0, 0, 100, 50, 1_500, false, false)).parts_removed());
    }

    #[test]
    fn any_framing_that_moves_pixels_marks_the_picture_as_reframed() {
        let source = picture_of(100, 50);

        assert!(cropped(&source, crop(0, 0, 100, 50, 0, true, false)).reframed(), "a flip");
        assert!(cropped(&source, crop(0, 0, 50, 100, 90_000, false, false)).reframed(), "a quarter turn");
        assert!(cropped(&source, crop(10, 0, 50, 50, 0, false, false)).reframed(), "a cut");
        assert!(!cropped(&source, crop(0, 0, 100, 50, 0, false, false)).reframed(), "nothing changed");
    }

    #[test]
    fn the_turn_is_read_back_in_degrees() {
        let turned = |millidegrees| crop(0, 0, 100, 50, millidegrees, false, false).rotation_degrees();
        assert!((turned(0) - 0.0).abs() < f64::EPSILON);
        assert!((turned(90_000) - 90.0).abs() < f64::EPSILON);
        assert!((turned(-1_500) - -1.5).abs() < f64::EPSILON, "a counter-clockwise turn lost its sign");
    }

    #[test]
    fn scaling_moves_the_rectangle_and_nothing_else() {
        let original = crop(40, 20, 100, 50, -1_500, true, true);
        let half = original.scaled(0.5);

        assert_eq!((half.left, half.top, half.width(), half.height()), (20, 10, 50, 25));
        assert_eq!(half.millidegrees, original.millidegrees, "scaling changed the turn");
        assert_eq!((half.flip_horizontal, half.flip_vertical), (true, true), "scaling changed a flip");
        assert_eq!(original.scaled(1.0), original, "scaling by one changed the framing");
    }

    #[test]
    fn a_rectangle_scaled_to_nothing_keeps_a_legal_crop() {
        // A 4x2 rectangle in a miniature of a 60-megapixel photograph reduces to well under a pixel.
        let vanishing = crop(1_000, 500, 4, 2, 0, false, false).scaled(0.001);

        assert_eq!((vanishing.width(), vanishing.height()), (1, 1), "a framing was scaled out of existence");
        assert_eq!((vanishing.left, vanishing.top), (1, 1), "the origin was not scaled with the rectangle");
    }

    #[test]
    fn the_order_is_flip_flip_turn_cut() {
        let source = picture_of(4, 2);
        let expected = rust_sak::image::rotate(&source.pixels().fliph().flipv(), 90.0).crop_imm(0, 1, 2, 3);

        let framed = cropped(&source, crop(0, 1, 2, 3, 90_000, true, true));

        assert_eq!(framed.pixels(), &expected, "the framing was not flip, flip, turn, cut");
        assert_eq!(framed.dimensions(), (2, 3));
    }

    #[test]
    fn cutting_before_flipping_is_the_same_pixels() {
        // Asymmetric on both axes, so a mirror taken the wrong way cannot agree by accident. The last rectangle runs
        // past both edges, so the clamp is covered too.
        let source = picture_of(37, 23);

        for (flip_horizontal, flip_vertical) in [(false, false), (true, false), (false, true), (true, true)] {
            for (left, top, width, height) in [(3, 5, 11, 7), (0, 0, 36, 22), (30, 1, 20, 40)] {
                let framing = crop(left, top, width, height, 0, flip_horizontal, flip_vertical);

                let mut flipped = source.pixels().clone();
                if flip_horizontal {
                    flipped = flipped.fliph();
                }
                if flip_vertical {
                    flipped = flipped.flipv();
                }
                let (cut_left, cut_top, cut_width, cut_height) = inside(&flipped, framing);
                let expected = flipped.crop_imm(cut_left, cut_top, cut_width, cut_height);

                assert_eq!(
                    frame(source.pixels(), framing).as_ref(),
                    &expected,
                    "flips {flip_horizontal}/{flip_vertical} over {left},{top} {width}x{height} framed other pixels"
                );
            }
        }
    }

    #[test]
    fn turning_happens_after_the_flips_and_not_before() {
        let source = picture_of(4, 2);
        let flipped_first = rust_sak::image::rotate(&source.pixels().fliph(), 90.0);
        let turned_first = rust_sak::image::rotate(source.pixels(), 90.0).fliph();
        assert_ne!(flipped_first, turned_first, "the fixture cannot tell the two orders apart");

        let framed = cropped(&source, crop(0, 0, 2, 4, 90_000, true, false));

        assert_eq!(framed.pixels(), &flipped_first, "the photograph was turned before it was flipped");
    }

    #[test]
    fn a_positive_angle_turns_clockwise() {
        let source = picture_of(2, 2);
        let corner = source.pixels().get_pixel(0, 1);

        let framed = cropped(&source, crop(0, 0, 2, 2, 90_000, false, false));

        assert_eq!(framed.pixels().get_pixel(0, 0), corner, "a positive angle turned counter-clockwise");
    }

    #[test]
    fn a_rectangle_running_past_the_edge_frames_what_exists() {
        let framed = cropped(&picture_of(100, 50), crop(90, 40, 50, 50, 0, false, false));
        assert_eq!(framed.dimensions(), (10, 10), "a rectangle past the edge was not brought inside the picture");
    }

    #[test]
    fn a_rectangle_wholly_outside_frames_the_nearest_pixel_that_exists() {
        let source = picture_of(100, 50);
        let last = source.pixels().get_pixel(99, 49);

        let framed = cropped(&source, crop(500, 500, 10, 10, 0, false, false));

        assert_eq!(framed.dimensions(), (1, 1), "the clamp did not keep one pixel");
        assert_eq!(framed.pixels().get_pixel(0, 0), last, "the framing answered a pixel other than the nearest");
    }

    #[test]
    fn a_turn_promotes_to_alpha_and_no_turn_keeps_the_colour_type() {
        let source = picture_of(100, 50);

        let cut = cropped(&source, crop(10, 10, 20, 20, 0, true, false));
        assert_eq!(cut.pixels().color(), image::ColorType::Rgb8, "an unturned cut gained an alpha channel");

        // The whole of the turned canvas, which an over-dragged rectangle reaches, corners included.
        let turned = cropped(&source, crop(0, 0, 10_000, 10_000, 45_000, false, false));
        assert_eq!(turned.pixels().color(), image::ColorType::Rgba8, "a turn was not promoted to alpha");
        assert_eq!(turned.pixels().get_pixel(0, 0)[3], 0, "a corner no source pixel covers was given a colour");
    }

    #[test]
    fn a_sixteen_bit_photograph_stays_sixteen_bit() {
        let deep = Picture::new(
            "/pictures/sunset.dng",
            DynamicImage::ImageRgb16(ImageBuffer::from_fn(8, 4, |x, y| Rgb([x as u16 * 8_000, y as u16 * 8_000, 7]))),
            "cafebabecafebabe",
        );

        let cut = cropped(&deep, crop(1, 1, 4, 2, 0, false, false));
        assert_eq!(cut.pixels().color(), image::ColorType::Rgb16, "a developed RAW was flattened by being cut");

        let turned = cropped(&deep, crop(0, 0, 8, 4, 30_000, false, false));
        assert_eq!(
            turned.pixels().color(),
            image::ColorType::Rgba16,
            "a developed RAW was flattened by being turned"
        );
    }

    #[test]
    fn a_framing_does_not_carry_its_sources_identity() {
        let source = picture_of(100, 50);
        let framed = cropped(&source, crop(10, 10, 20, 20, 0, false, false));

        assert_ne!(framed.identity(), source.identity(), "a framing was named after the photograph it came from");
        assert_eq!(framed.identity(), identity_of(source.identity(), crop(10, 10, 20, 20, 0, false, false)));
        assert_eq!(framed.path(), source.path(), "the framing forgot where its pixels came from");
    }

    #[test]
    fn two_framings_of_one_photograph_are_two_identities_and_one_framing_twice_is_one() {
        let source = picture_of(100, 50);
        let left = cropped(&source, crop(0, 0, 50, 50, 0, false, false));
        let right = cropped(&source, crop(50, 0, 50, 50, 0, false, false));
        assert_ne!(left.identity(), right.identity(), "two framings of one photograph answered one identity");

        for other in [
            crop(0, 0, 50, 50, 1, false, false),
            crop(0, 0, 50, 50, 0, true, false),
            crop(0, 0, 50, 50, 0, false, true),
            crop(0, 1, 50, 50, 0, false, false),
            crop(0, 0, 50, 49, 0, false, false),
        ] {
            assert_ne!(cropped(&source, other).identity(), left.identity(), "two framings answered one identity");
        }

        let once = crop(10, 10, 20, 20, -1_500, true, false);
        assert_eq!(cropped(&source, once).identity(), cropped(&source, once).identity(), "one framing, two names");
    }

    // ── Framing ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The framings the point map is checked at: 0, 90, 30 and -45 degrees, each with every mirror, over a rectangle
    /// that cuts into the turned extent.
    fn framings_checked() -> Vec<Crop> {
        let mut framings = Vec::new();
        for millidegrees in [0, 90_000, 30_000, -45_000] {
            for (fh, fv) in [(false, false), (true, false), (false, true), (true, true)] {
                framings.push(crop(30, 30, 60, 40, millidegrees, fh, fv));
            }
        }
        framings
    }

    #[test]
    fn no_framing_maps_every_point_to_itself() {
        for framing in
            [Framing::of((120, 80), None), Framing::of((120, 80), Some(crop(0, 0, 120, 80, 0, false, false)))]
        {
            assert_eq!(framing.size(), (120, 80));
            for point in [(0.0, 0.0), (37.25, 11.5), (120.0, 80.0)] {
                assert_eq!(framing.to_framed(point), point);
                assert_eq!(framing.to_photo(point), point);
            }
        }
    }

    #[test]
    fn the_map_round_trips() {
        for framed in framings_checked() {
            let framing = Framing::of((120, 80), Some(framed));
            for point in [(0.0, 0.0), (37.25, 11.5), (119.9, 79.1), (-4.0, 300.0)] {
                let (x, y) = framing.to_photo(framing.to_framed(point));
                assert!((x - point.0).abs() < 1e-9 && (y - point.1).abs() < 1e-9, "{framed:?} moved {point:?}");
            }
        }
    }

    #[test]
    fn the_framed_size_is_what_frame_answers() {
        let photo = picture_of(120, 80);
        for framed in framings_checked().into_iter().chain([crop(100, 70, 500, 500, 30_000, true, false)]) {
            let pixels = frame(photo.pixels(), framed);
            assert_eq!(Framing::of((120, 80), Some(framed)).size(), (pixels.width(), pixels.height()), "{framed:?}");
        }
    }

    /// The cross-check against `frame` itself. The photograph is a ramp, so whatever `frame` samples at a framed pixel
    /// is the photograph's own coordinate there: bilinear sampling of a linear picture is exact. Every opaque framed
    /// pixel must read the point `to_photo` sends its centre to.
    #[test]
    fn the_map_agrees_with_frame() {
        const STEP: f64 = 256.0;
        let ramp = ImageBuffer::from_fn(120, 80, |x, y| Rgb([(x as u16) * STEP as u16, (y as u16) * STEP as u16, 0]));
        let ramp = DynamicImage::ImageRgb16(ramp);

        for framed in framings_checked() {
            let framing = Framing::of((120, 80), Some(framed));
            let pixels = frame(&ramp, framed).to_rgba16();
            let mut checked = 0;
            for (i, j, pixel) in pixels.enumerate_pixels() {
                if pixel.0[3] != u16::MAX {
                    continue;
                }
                let (x, y) = framing.to_photo((f64::from(i) + 0.5, f64::from(j) + 0.5));
                // Only where all four neighbours exist: at the photograph's edge `rotate` clamps rather than ramps.
                if !(0.5..=119.5).contains(&x) || !(0.5..=79.5).contains(&y) {
                    continue;
                }
                let (read_x, read_y) = (f64::from(pixel.0[0]) / STEP, f64::from(pixel.0[1]) / STEP);
                assert!(
                    (read_x - (x - 0.5)).abs() < 0.02 && (read_y - (y - 0.5)).abs() < 0.02,
                    "{framed:?}: framed ({i}, {j}) holds the photograph at ({read_x}, {read_y}), the map says ({}, {})",
                    x - 0.5,
                    y - 0.5
                );
                checked += 1;
            }
            assert!(checked > 1_000, "{framed:?}: only {checked} pixels were checked");
        }
    }

    #[test]
    fn a_framing_that_changes_nothing_answers_the_source_untouched() {
        let source = picture_of(100, 50);

        // The rectangle the dialog reports for an untouched photograph, and one larger that the cut clamps back.
        for unchanged in [crop(0, 0, 100, 50, 0, false, false), crop(0, 0, 200, 100, 0, false, false)] {
            let framed = cropped(&source, unchanged);

            assert_eq!(framed.identity(), source.identity(), "a framing that changed nothing minted a new identity");
            assert!(
                Arc::ptr_eq(&framed.shared_pixels(), &source.shared_pixels()),
                "a framing that changed nothing copied the photograph"
            );
        }
    }
}
