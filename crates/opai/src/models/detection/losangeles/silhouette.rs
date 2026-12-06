//! What a Los Angeles run produces: the silhouette of the object under a point.

use image::GrayImage;
use serde::{Deserialize, Serialize};

use super::postprocess::{self, PixelBox};
use crate::image::Mask;

/// The silhouette of the object under one point of a photograph, as Los Angeles segments it.
///
/// What it keeps is the model's **low-resolution** coverage — at most 256 × 256 — with the model's score, the
/// photograph's size and where the coverage lies. That makes one cheap to produce at pointer rate: the upscale to the
/// photograph's pixels is paid only by [`render`](Self::render), [`add_to`](Self::add_to) and
/// [`subtract_from`](Self::subtract_from), at the size each is asked for.
///
/// A pixel is covered exactly where the model's interpolated logit is above zero, which is coverage of at least 128.
/// An empty silhouette is a legitimate result — the point fell on nothing the model would select, or outside the
/// photograph — and not an error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Silhouette {
    /// The photograph's `(width, height)`, which is the space everything public here reports in.
    size: (u32, u32),
    /// The cropped low-resolution coverage, row-major at `low_size`. Empty for an empty silhouette.
    low: Vec<u8>,
    /// The `(width, height)` of `low`.
    low_size: (u32, u32),
    /// The box of the covered low-resolution pixels, or `None` where nothing is covered.
    low_bounds: Option<PixelBox>,
    /// The model's predicted IoU for the mask chosen.
    score: f32,
}

impl Silhouette {
    /// The silhouette from cropped low-resolution `coverage` of `low_size`, over a photograph of `size`.
    pub(crate) fn new(
        size: (u32, u32),
        coverage: Vec<u8>,
        low_size: (u32, u32),
        low_bounds: Option<PixelBox>,
        score: f32,
    ) -> Self {
        Self { size, low: coverage, low_size, low_bounds, score }
    }

    /// The silhouette that covers nothing, over a photograph of `size`.
    pub(crate) fn empty(size: (u32, u32)) -> Self {
        Self { size, low: Vec::new(), low_size: (0, 0), low_bounds: None, score: 0.0 }
    }

    /// The model's own score for this silhouette: its predicted IoU, highest of the three candidates. `0.0` for a
    /// silhouette that was never decoded.
    pub fn score(&self) -> f32 {
        self.score
    }

    /// Whether it covers nothing.
    pub fn is_empty(&self) -> bool {
        self.low_bounds.is_none()
    }

    /// The photograph's width, in pixels.
    pub fn width(&self) -> u32 {
        self.size.0
    }

    /// The photograph's height, in pixels.
    pub fn height(&self) -> u32 {
        self.size.1
    }

    /// A box in the photograph's pixels that contains every covered pixel, or `None` for an empty silhouette.
    ///
    /// Measured on the low-resolution coverage and grown by the anti-aliased rim and a slack of two pixels, so it is
    /// conservative rather than tight: somewhere to draw, not a measurement.
    pub fn bounds(&self) -> Option<image::math::Rect> {
        self.paint_rect(self.size).map(|rect| image::math::Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        })
    }

    /// The coverage at `width × height`: upscaled bilinearly, then its rim narrowed to about a pixel and a half.
    ///
    /// The photograph's own size is what [`add_to`](Self::add_to) renders at; any other is a view of it — the hover
    /// outline at display size, for instance. The half-coverage contour is the same at every size.
    #[must_use]
    pub fn render(&self, width: u32, height: u32) -> GrayImage {
        if self.is_empty() || width == 0 || height == 0 {
            return GrayImage::new(width, height);
        }

        let mut coverage = postprocess::bilinear(&self.low, self.low_size, (width, height));
        let scale = self.scale_to((width, height));

        if let Some(rect) = self.paint_rect((width, height)) {
            postprocess::sharpen(&mut coverage, width, rect, postprocess::gain(scale));
        }

        GrayImage::from_raw(width, height, coverage).expect("the coverage was rendered at the size it is wrapped at")
    }

    /// Adds this to `mask`, keeping the greater coverage at each pixel. Rendered at the mask's size.
    pub fn add_to(&self, mask: &mut Mask) {
        self.combine(mask, |existing, added| existing.max(added));
    }

    /// Removes this from `mask`, taking its coverage away at each pixel. Rendered at the mask's size.
    ///
    /// No pixel this covers is covered in the mask afterwards: coverage of at least 128 taken from at most 255 leaves
    /// at most 127.
    pub fn subtract_from(&self, mask: &mut Mask) {
        self.combine(mask, u8::saturating_sub);
    }

    /// Applies `combine` to every pixel of `mask` and this rendered at its size.
    fn combine(&self, mask: &mut Mask, combine: impl Fn(u8, u8) -> u8) {
        if self.is_empty() {
            return;
        }

        let rendered = self.render(mask.width(), mask.height());

        for (existing, rendered) in mask.coverage_mut().as_mut().iter_mut().zip(rendered.as_raw()) {
            *existing = combine(*existing, *rendered);
        }
    }

    /// Target pixels per low-resolution pixel on each axis, at `target`.
    fn scale_to(&self, (width, height): (u32, u32)) -> (f64, f64) {
        (f64::from(width) / f64::from(self.low_size.0), f64::from(height) / f64::from(self.low_size.1))
    }

    /// The grown box at `target`, where anything is covered.
    fn paint_rect(&self, target: (u32, u32)) -> Option<PixelBox> {
        let bounds = self.low_bounds?;

        Some(postprocess::scale_bounds(bounds, self.scale_to(target), target)).filter(|rect| rect.width > 0)
    }
}

/// Whether `value` counts as covered.
#[cfg(test)]
pub(crate) fn covered(value: u8) -> bool {
    value >= postprocess::COVERED
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::postprocess::{LOW_RES, coverage};

    /// A silhouette over a 1000 × 750 photograph of a disc of logits around `(cx, cy)` on the low-resolution grid.
    fn disc(cx: f32, cy: f32, radius: f32) -> Silhouette {
        let mut logits = vec![0.0_f32; LOW_RES * LOW_RES];

        for y in 0..LOW_RES {
            for x in 0..LOW_RES {
                let distance = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                // About ten logits per low-resolution pixel, the steepness SlimSAM's edges have: the ramp's ±8 band is
                // then under a pixel wide either side of the boundary, as the reference's comments assume.
                logits[y * LOW_RES + x] = (radius - distance) * 10.0;
            }
        }

        // 1000 × 750 resizes to 1024 × 768, which crops to 256 × 192.
        let (low, bounds) = coverage(&logits, 256, 192);

        Silhouette::new((1000, 750), low, (256, 192), bounds, 0.93)
    }

    #[test]
    fn a_silhouette_reports_its_score_and_the_photographs_size() {
        let silhouette = disc(100.0, 80.0, 20.0);

        assert_eq!(silhouette.score(), 0.93);
        assert_eq!((silhouette.width(), silhouette.height()), (1000, 750));
        assert!(!silhouette.is_empty());
        assert_eq!(silhouette.render(1000, 750).dimensions(), (1000, 750));
    }

    #[test]
    fn the_bounds_contain_every_covered_rendered_pixel() {
        let silhouette = disc(100.0, 80.0, 20.0);
        let bounds = silhouette.bounds().expect("a covered silhouette has bounds");
        let rendered = silhouette.render(1000, 750);

        let mut any = false;
        for (x, y, pixel) in rendered.enumerate_pixels() {
            if covered(pixel.0[0]) {
                any = true;
                assert!(
                    x >= bounds.x && x < bounds.x + bounds.width && y >= bounds.y && y < bounds.y + bounds.height,
                    "({x}, {y}) is covered outside {bounds:?}"
                );
            }
        }

        assert!(any, "the disc rendered to nothing");
    }

    #[test]
    fn the_rendered_rim_is_narrow() {
        // The rim (neither 0 nor 255) across one horizontal line through the centre is a couple of pixels at each
        // edge, not the ten or so an unsharpened 4x stretch of the ramp would give.
        let rendered = disc(100.0, 80.0, 20.0).render(1000, 750);
        let centre_row = (80.0 * 750.0 / 192.0) as u32;

        let rim = (0..1000).filter(|x| !matches!(rendered.get_pixel(*x, centre_row).0[0], 0 | 255)).count();

        assert!(rim <= 6, "{rim} soft pixels across the row");
        assert!(rim >= 1, "the edge was binarised");
    }

    #[test]
    fn adding_to_an_empty_mask_gives_the_silhouettes_coverage() {
        let silhouette = disc(60.0, 60.0, 15.0);
        let mut mask = Mask::new(1000, 750);

        silhouette.add_to(&mut mask);

        assert_eq!(mask.coverage(), &silhouette.render(1000, 750));
    }

    #[test]
    fn adding_then_subtracting_clears_what_was_covered() {
        let silhouette = disc(60.0, 60.0, 15.0);
        let rendered = silhouette.render(1000, 750);

        let mut mask = Mask::new(1000, 750);
        // Something already selected elsewhere, which must survive.
        mask.coverage_mut().put_pixel(999, 749, image::Luma([255]));

        silhouette.add_to(&mut mask);
        silhouette.subtract_from(&mut mask);

        for (x, y, pixel) in rendered.enumerate_pixels() {
            if covered(pixel.0[0]) {
                assert!(!covered(mask.coverage().get_pixel(x, y).0[0]), "({x}, {y}) is still covered");
            }
        }
        assert_eq!(mask.coverage().get_pixel(999, 749).0[0], 255, "a pixel it never covered was taken away");
    }

    #[test]
    fn an_empty_silhouette_covers_nothing_and_changes_no_mask() {
        let empty = Silhouette::empty((40, 30));
        let mut mask = Mask::new(40, 30);
        mask.coverage_mut().put_pixel(3, 3, image::Luma([200]));
        let before = mask.clone();

        assert!(empty.is_empty());
        assert_eq!(empty.bounds(), None);
        assert!(empty.render(40, 30).as_raw().iter().all(|value| *value == 0));

        empty.add_to(&mut mask);
        empty.subtract_from(&mut mask);
        assert_eq!(mask, before);
    }

    #[test]
    fn a_silhouette_round_trips_through_its_serialized_form() {
        let silhouette = disc(30.0, 40.0, 10.0);
        let json = serde_json::to_string(&silhouette).expect("serializes");

        assert_eq!(serde_json::from_str::<Silhouette>(&json).expect("deserializes"), silhouette);
    }
}
