//! How a photograph and a point are presented to Los Angeles: the letterbox, the normalisation and the point mapping.
//!
//! A port of `react-canvas-ai`'s `internal/sam/preprocess.ts` (`imageToEncoderInput`, `normalizeToTensor`,
//! `imagePointToInputSpace`). The one divergence is the resampler: a browser canvas there, `image`'s Triangle filter
//! here — the filter slice 1's harness validated the published graphs against, which differs from a canvas by at most
//! 3/255 per channel.

use std::borrow::Cow;

use image::DynamicImage;
use image::imageops::FilterType;

use crate::models::face::Point;

/// The square frame the image encoder takes. The reference's `SAM_INPUT_SIZE`.
pub(crate) const SAM_INPUT_SIZE: u32 = 1024;

/// The ImageNet channel means SlimSAM was trained with, in RGB order. The reference's `MEAN`.
const MEAN: [f32; 3] = [123.675, 116.28, 103.53];

/// The ImageNet channel standard deviations, in RGB order. The reference's `STD`.
const STD: [f32; 3] = [58.395, 57.12, 57.375];

/// The size the photograph is resampled to before it is placed in the frame: its longer side at
/// [`SAM_INPUT_SIZE`], its aspect ratio kept.
///
/// `round` and the floor of one are the reference's — the rule every fixed-square family shares through
/// [`imaging::present::plan`] — so a sliver of a photograph still occupies a pixel.
pub(crate) fn resized_size(width: u32, height: u32) -> (u32, u32) {
    let plan = imaging::present::plan(width, height, SAM_INPUT_SIZE);

    (plan.scaled_width, plan.scaled_height)
}

/// What the encoder is shown: the planar CHW tensor, and the size the photograph occupies at its top left.
pub(crate) struct Presented {
    /// `3 × 1024 × 1024` floats.
    pub(crate) tensor: Vec<f32>,
    /// `(width, height)` of the photograph inside the frame, before the padding.
    pub(crate) resized: (u32, u32),
}

/// Letterboxes `input` into the 1024² frame and normalises it.
///
/// The caller refuses a photograph with no area first; this does not.
pub(crate) fn present(input: &DynamicImage) -> Presented {
    let (width, height) = resized_size(input.width(), input.height());
    // An eight-bit RGB photograph is borrowed: `to_rgb8` over it would be a full-resolution copy made only to shrink.
    let rgb = match input {
        DynamicImage::ImageRgb8(buffer) => Cow::Borrowed(buffer),
        other => Cow::Owned(other.to_rgb8()),
    };
    let resampled = image::imageops::resize(rgb.as_ref(), width, height, FilterType::Triangle);

    Presented { tensor: normalise(resampled.as_raw(), width, height), resized: (width, height) }
}

/// Normalises `width × height` packed RGB pixels into a zeroed 1024² CHW tensor, at its top left.
///
/// The padding is left at the buffer's own zero fill, which is the reference's: SAM pads with the mean **before**
/// normalising, and that is zero after it. Normalising the padding as content would feed the encoder a dark band of
/// about −2.1 per channel that it treats as part of the scene.
pub(crate) fn normalise(pixels: &[u8], width: u32, height: u32) -> Vec<f32> {
    let side = SAM_INPUT_SIZE as usize;
    let plane = side * side;
    let mut tensor = vec![0.0_f32; 3 * plane];

    for y in 0..height as usize {
        let row = &pixels[y * width as usize * 3..(y + 1) * width as usize * 3];

        for (x, rgb) in row.as_chunks::<3>().0.iter().enumerate() {
            let at = y * side + x;

            for (channel, value) in rgb.iter().enumerate() {
                tensor[channel * plane + at] = (f32::from(*value) - MEAN[channel]) / STD[channel];
            }
        }
    }

    tensor
}

/// `point` on a `width × height` photograph mapped into the frame, or `None` where it lies outside the photograph.
///
/// The reference's `imagePointToInputSpace`, with the target being the photograph itself: `x · resized_w / w`.
/// Outside is a coordinate below zero or at or beyond the width or height, and so is one that is not a number.
pub(crate) fn map_point(
    point: Point,
    (width, height): (u32, u32),
    (resized_w, resized_h): (u32, u32),
) -> Option<[f32; 2]> {
    let inside = |value: f32, extent: u32| value >= 0.0 && value < extent as f32;

    if !inside(point.x, width) || !inside(point.y, height) {
        return None;
    }

    Some([point.x / width as f32 * resized_w as f32, point.y / height as f32 * resized_h as f32])
}

#[cfg(test)]
mod tests {
    use super::*;

    use image::{ImageBuffer, Rgb};

    fn solid(width: u32, height: u32, rgb: [u8; 3]) -> DynamicImage {
        DynamicImage::ImageRgb8(ImageBuffer::from_pixel(width, height, Rgb(rgb)))
    }

    #[test]
    fn the_longer_side_is_resized_to_the_frame_and_the_aspect_ratio_is_kept() {
        assert_eq!(resized_size(4000, 3000), (1024, 768));
        assert_eq!(resized_size(3000, 4000), (768, 1024));
        assert_eq!(resized_size(512, 512), (1024, 1024));
        // A sliver keeps a pixel rather than vanishing.
        assert_eq!(resized_size(10_000, 2), (1024, 1));
    }

    #[test]
    fn a_two_to_one_photograph_fills_the_top_half_of_the_frame_and_the_rest_is_zero() {
        let presented = present(&solid(2000, 1000, [200, 10, 90]));
        let side = SAM_INPUT_SIZE as usize;
        let plane = side * side;

        assert_eq!(presented.resized, (1024, 512));
        assert_eq!(presented.tensor.len(), 3 * plane);

        for channel in 0..3 {
            let plane = &presented.tensor[channel * plane..(channel + 1) * plane];

            for (index, value) in plane.iter().enumerate() {
                let (x, y) = (index % side, index / side);

                if y < 512 && x < 1024 {
                    assert_ne!(*value, 0.0, "channel {channel} at ({x}, {y}) inside the photograph was left at zero");
                } else {
                    assert_eq!(*value, 0.0, "channel {channel} at ({x}, {y}) in the padding was not zero");
                }
            }
        }
    }

    #[test]
    fn one_pixels_channels_are_the_hand_computed_normalisation() {
        // (200 - 123.675) / 58.395, (10 - 116.28) / 57.12, (90 - 103.53) / 57.375.
        let expected = [1.307_046_8_f32, -1.860_644_3, -0.235_816_99];
        let tensor = normalise(&[200, 10, 90], 1, 1);
        let plane = (SAM_INPUT_SIZE * SAM_INPUT_SIZE) as usize;

        for (channel, expected) in expected.into_iter().enumerate() {
            assert!(
                (tensor[channel * plane] - expected).abs() < 1e-5,
                "channel {channel}: {}",
                tensor[channel * plane]
            );
        }
    }

    #[test]
    fn the_centre_of_a_4000_by_3000_photograph_maps_to_512_384() {
        let mapped = map_point(Point::new(2000.0, 1500.0), (4000, 3000), resized_size(4000, 3000));

        assert_eq!(mapped, Some([512.0, 384.0]));
    }

    #[test]
    fn a_point_outside_the_photograph_maps_to_nothing() {
        let size = (640, 480);
        let resized = resized_size(640, 480);

        for point in [
            Point::new(-0.01, 10.0),
            Point::new(10.0, -1.0),
            Point::new(640.0, 10.0),
            Point::new(10.0, 480.0),
            Point::new(f32::NAN, 10.0),
        ] {
            assert_eq!(map_point(point, size, resized), None, "{point:?}");
        }

        assert!(map_point(Point::new(0.0, 0.0), size, resized).is_some(), "the origin is on the photograph");
        assert!(map_point(Point::new(639.9, 479.9), size, resized).is_some(), "the far corner is on it");
    }
}
