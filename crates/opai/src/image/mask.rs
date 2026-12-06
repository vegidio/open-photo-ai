//! A selection over a photograph: 8-bit coverage in its own pixels, and the black-and-white image it exports as.

// Under `image/` rather than beside the model whose silhouettes fill it: a mask is a picture-shaped value in the
// photograph's pixels, not one model's output, and a removal model consumes it as readily as a selector produces it.
// So the dependency points from `models` to here — `Silhouette::add_to` takes a `Mask` — and never back.

use image::{DynamicImage, GrayImage};

/// A selection over a photograph, as 8-bit coverage with the photograph's own width, height and orientation.
///
/// Independent of any framing: a front end frames, scales and draws [`coverage`](Self::coverage) exactly as it does
/// the photograph's own pixels, and a change of framing changes nothing here.
///
/// A pixel is **covered** where its coverage is at least 128. That is the rule [`is_empty`](Self::is_empty) and
/// [`to_binary`](Self::to_binary) both use, so what a mask reports and what it exports cannot disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    /// One byte of coverage per pixel.
    coverage: GrayImage,
}

impl Mask {
    /// The level at and above which a pixel is covered: half coverage.
    pub const COVERED: u8 = 128;

    /// Whether a coverage value counts as covered: at least [`COVERED`](Self::COVERED).
    #[must_use]
    pub const fn is_covered(value: u8) -> bool {
        value >= Self::COVERED
    }

    /// An empty mask over a `width × height` photograph.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self { coverage: GrayImage::new(width, height) }
    }

    /// A mask holding `coverage` as it is.
    pub(crate) fn from_coverage(coverage: GrayImage) -> Self {
        Self { coverage }
    }

    /// The photograph's width, in pixels.
    pub fn width(&self) -> u32 {
        self.coverage.width()
    }

    /// The photograph's height, in pixels.
    pub fn height(&self) -> u32 {
        self.coverage.height()
    }

    /// Whether nothing is covered: no pixel is at 128 or above.
    pub fn is_empty(&self) -> bool {
        !self.coverage.as_raw().iter().any(|value| Self::is_covered(*value))
    }

    /// Uncovers every pixel.
    pub fn clear(&mut self) {
        self.coverage.as_mut().fill(0);
    }

    /// The coverage, as an 8-bit grayscale picture at the photograph's size.
    pub fn coverage(&self) -> &GrayImage {
        &self.coverage
    }

    /// The coverage, for a caller painting into it directly — a brush stroke, for instance.
    pub fn coverage_mut(&mut self) -> &mut GrayImage {
        &mut self.coverage
    }

    /// The mask as a black-and-white image: 255 where the coverage is at least 128, 0 everywhere else, at the mask's
    /// own size.
    ///
    /// 8-bit grayscale holding only those two values, which [`save`](fn@crate::image::save) and
    /// [`encode`](fn@crate::image::encode) write losslessly as PNG.
    #[must_use]
    pub fn to_binary(&self) -> DynamicImage {
        let raw = self
            .coverage
            .as_raw()
            .iter()
            .map(|value| if Self::is_covered(*value) { 255 } else { 0 })
            .collect();
        let binary = GrayImage::from_raw(self.width(), self.height(), raw).expect("the buffer matches the mask's size");

        DynamicImage::ImageLuma8(binary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use image::Luma;

    use crate::image::{ImageFormat, encode_blocking};

    #[test]
    fn a_new_mask_is_empty_and_the_size_it_was_made_at() {
        let mask = Mask::new(40, 30);

        assert!(mask.is_empty());
        assert_eq!((mask.width(), mask.height()), (40, 30));
        assert_eq!(mask.coverage().dimensions(), (40, 30));
    }

    #[test]
    fn half_coverage_is_the_threshold_for_both_emptiness_and_the_export() {
        let mut mask = Mask::new(2, 1);
        mask.coverage_mut().put_pixel(0, 0, Luma([127]));

        assert!(mask.is_empty(), "127 counted as covered");

        mask.coverage_mut().put_pixel(1, 0, Luma([128]));
        assert!(!mask.is_empty(), "128 did not count as covered");

        let binary = mask.to_binary().into_luma8();
        assert_eq!(binary.as_raw(), &vec![0, 255]);
    }

    #[test]
    fn the_export_holds_only_black_and_white_at_the_masks_size() {
        let mut mask = Mask::new(64, 48);
        for (x, y, pixel) in mask.coverage_mut().enumerate_pixels_mut() {
            *pixel = Luma([((x * 4 + y) % 256) as u8]);
        }

        let binary = mask.to_binary();

        assert_eq!((binary.width(), binary.height()), (64, 48));
        assert!(matches!(binary, DynamicImage::ImageLuma8(_)), "the export is not 8-bit grayscale");
        assert!(binary.as_bytes().iter().all(|value| *value == 0 || *value == 255), "a soft value survived");
    }

    #[test]
    fn clearing_uncovers_everything() {
        let mut mask = Mask::new(8, 8);
        mask.coverage_mut().as_mut().fill(255);

        mask.clear();

        assert!(mask.is_empty());
        assert!(mask.coverage().as_raw().iter().all(|value| *value == 0));
    }

    #[test]
    fn the_png_round_trip_through_the_crates_own_writer_is_lossless() {
        let mut mask = Mask::new(33, 17);
        for (x, y, pixel) in mask.coverage_mut().enumerate_pixels_mut() {
            *pixel = Luma([if (x + y) % 3 == 0 { 200 } else { 20 }]);
        }

        let exported = mask.to_binary();
        let bytes = encode_blocking(&exported, ImageFormat::Png, None).expect("PNG encodes");
        let back = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).expect("PNG decodes");

        assert_eq!(back.into_luma8(), exported.into_luma8(), "the PNG round trip changed a pixel");
    }
}
