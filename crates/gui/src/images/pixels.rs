//! Turning a decoded photograph into what GPUI draws: reduced to the size it is shown at, 8-bit BGRA, one frame.
//!
//! Reduction lives in the front end: fitting a picture to what draws it is a question about an interface, and `opai`
//! deliberately exports no resize.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, Frame, RgbaImage};

use super::crop::{Crop, frame};

/// How much larger than the bound a large reduction is prefiltered to first, with the fast integer-averaging
/// `thumbnail`, before Lanczos3 runs over it. Measured: about a third of the cost, a decibel short of a straight
/// Lanczos3 pass.
const PREFILTER_FACTOR: u32 = 3;

/// The smallest bound the canvas asks for, so a tiny window does not reduce to a handful of pixels.
const SMALLEST_CANVAS_BOUND: u32 = 256;

/// `pixels` reduced so its longest edge is at most `bound`, as 8-bit BGRA with its alpha kept.
///
/// The aspect ratio is kept and nothing is enlarged: a `bound` at or above the longest edge, or `0`, keeps the
/// photograph's own size. Deep and floating-point pictures are narrowed to 8 bits per channel (a developed RAW is 16),
/// and every picture is swizzled to the BGRA order GPUI's sprite atlas expects. The buffer is still typed `RgbaImage`,
/// because that is the type `image::Frame` carries; its bytes are BGRA.
pub fn reduce(pixels: &DynamicImage, bound: u32) -> RgbaImage {
    // Reduced in the picture's own colour type and narrowed after, so the conversion runs over the small picture.
    let mut reduced = shrink(pixels, bound).to_rgba8();

    for pixel in reduced.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    reduced
}

/// `pixels` reduced so its longest edge is at most `bound`, in its own colour type: borrowed where `bound` is `0` or at
/// least the longest edge, since nothing is enlarged.
fn shrink(pixels: &DynamicImage, bound: u32) -> Cow<'_, DynamicImage> {
    let longest = pixels.width().max(pixels.height());
    if bound == 0 || bound >= longest {
        return Cow::Borrowed(pixels);
    }
    // `thumbnail` and `resize` both fit inside a square box, so the box bounds whichever edge is longer.
    let prefilter = bound.saturating_mul(PREFILTER_FACTOR);
    Cow::Owned(if prefilter < longest {
        pixels.thumbnail(prefilter, prefilter).resize(bound, bound, FilterType::Lanczos3)
    } else {
        pixels.resize(bound, bound, FilterType::Lanczos3)
    })
}

/// `pixels` framed as `crop` describes and reduced so the *framing's* longest edge is at most `bound`, as [`reduce`]
/// answers it.
///
/// The whole photograph is reduced first, by the factor that brings the framing's longest edge to the bound (never
/// enlarged), and the small copy is framed with the rectangle scaled to match: a 60-megapixel photograph is never turned
/// at full size to fill a 144px miniature. Rounding can leave the result a pixel over the bound, so it is bounded once
/// more.
pub fn reduce_framed(pixels: &DynamicImage, crop: Crop, bound: u32) -> RgbaImage {
    let longest = crop.width().max(crop.height());
    let factor = if bound == 0 || bound >= longest { 1.0 } else { f64::from(bound) / f64::from(longest) };

    let whole = if factor < 1.0 {
        // The photograph's longest edge at the same factor, which `shrink` fits inside its box at the photograph's ratio.
        let photo = pixels.width().max(pixels.height());
        let reduced = (f64::from(photo) * factor).round().max(1.0) as u32;
        shrink(pixels, reduced)
    } else {
        Cow::Borrowed(pixels)
    };
    let framed = frame(&whole, crop.scaled(factor));
    reduce(&framed, bound)
}

/// `bgra` as the one-frame image GPUI draws with `img`.
pub fn render_image(bgra: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(bgra)]))
}

/// [`render_image`]'s inverse: a copy of `image`'s first frame, its bytes in the order GPUI holds them. `None` for an
/// image with no frame, or one whose bytes do not fill its size.
pub fn rgba_of(image: &RenderImage) -> Option<RgbaImage> {
    let size = image.size(0);
    RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, image.as_bytes(0)?.to_vec())
}

/// The bytes a rendition's pixels occupy, which is what the rendition cache budgets.
pub fn weight(image: &RenderImage) -> usize {
    (0..image.frame_count()).filter_map(|frame| image.as_bytes(frame)).map(<[u8]>::len).sum()
}

/// The bound the canvas asks for, for a pane whose longest edge is `device_pixels` long: rounded up to the next power of
/// two, so dragging a window's edge does not ask for a new reduction for every pixel of the drag. The excess is always
/// under a factor of two, and GPUI's sampler does the last step.
pub fn canvas_bound(device_pixels: f32) -> u32 {
    // Saturating: a pane is never 4 billion pixels long, and the cast is the guard if one ever claims to be.
    let pixels = device_pixels.max(0.0).ceil() as u32;
    pixels.max(SMALLEST_CANVAS_BOUND).checked_next_power_of_two().unwrap_or(u32::MAX)
}

/// The deepest whole zoom level the canvas asks a rendition for: `ZOOM_MAX`.
const LEVELS: u32 = 8;

/// The whole zoom level `scale` is drawn from: its ceiling, from 1 to [`LEVELS`]. Ceiling rather than floor, so the
/// photograph is never drawn larger than the rendition behind it once that level's has arrived.
fn level(scale: f32) -> u32 {
    if !scale.is_finite() {
        return 1;
    }
    // Rounded to the same four decimals the zoom is held to, so 2.0 reached by twenty wheel steps is level 2, not 3.
    let scale = super::views::round_scale(scale);
    (scale.ceil().max(1.0) as u32).min(LEVELS)
}

/// The longest edge a rendition of a `photo`-sized photograph can have and still weigh no more than one rendition's
/// [`SHARE`](super::renditions::SHARE) of the cache, at four bytes a pixel and the photograph's own ratio.
fn share_cap(photo: (u32, u32)) -> u32 {
    let (long, short) = (u64::from(photo.0.max(photo.1)), u64::from(photo.0.min(photo.1)));
    if long == 0 || short == 0 {
        return u32::MAX;
    }
    let pixels = (super::renditions::SHARE / 4) as u64;
    // The short edge a rendition whose long edge is `edge` has, rounded up as a resize may round it.
    let weight = |edge: u64| edge * (edge * short).div_ceil(long);
    let mut edge = ((pixels * long) as f64 / short as f64).sqrt() as u64;
    while edge > 0 && weight(edge) > pixels {
        edge -= 1;
    }
    u32::try_from(edge).unwrap_or(u32::MAX)
}

/// The bound the canvas asks for to draw a `photo`-sized photograph at `scale` in a pane whose longest edge is
/// `device_pixels` long: one rung of a ladder of whole zoom levels from 1x to 8x.
///
/// - The base is [`canvas_bound`], the fitted size rounded up to a power of two, so level 1 is the fitted bound.
/// - Each level is the base times the ceiling of the scale, so between two levels the closest rendition already made is
///   drawn, scaled, until the larger one arrives.
/// - It is capped at the photograph's own longest edge, so the deepest levels of a small photograph are the original
///   rather than an enlargement, and at the largest rendition the cache keeps ([`share_cap`]). The cap is applied before
///   the bound becomes a key, so every level past it is the same key, asked for once.
pub fn ladder_bound(device_pixels: f32, scale: f32, photo: (u32, u32)) -> u32 {
    let bound = canvas_bound(device_pixels).saturating_mul(level(scale));
    let long = photo.0.max(photo.1);
    let bound = if long == 0 { bound } else { bound.min(long) };
    bound.min(share_cap(photo))
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageBuffer, Rgba, RgbaImage};

    use super::{canvas_bound, ladder_bound, level, reduce, render_image, share_cap, weight};

    fn rgb(width: u32, height: u32) -> DynamicImage {
        DynamicImage::new_rgb8(width, height)
    }

    #[test]
    fn a_large_landscape_is_bounded_on_its_width_with_the_ratio_kept() {
        let reduced = reduce(&rgb(3000, 2000), 100);

        assert_eq!(reduced.dimensions(), (100, 67));
    }

    #[test]
    fn a_portrait_is_bounded_on_its_height() {
        assert_eq!(reduce(&rgb(2000, 3000), 100).dimensions(), (67, 100));
    }

    #[test]
    fn a_bound_above_the_longest_edge_never_enlarges() {
        assert_eq!(reduce(&rgb(640, 480), 2000).dimensions(), (640, 480));
        assert_eq!(reduce(&rgb(640, 480), 0).dimensions(), (640, 480), "no bound is the picture's own size");
    }

    #[test]
    fn a_sixteen_bit_picture_with_alpha_is_narrowed_and_keeps_its_alpha_in_bgra_order() {
        // Red 0xFFFF, green 0x8080, blue 0x0000, alpha half: a 16-bit RGBA picture, as a developed RAW with an alpha would
        // be.
        let deep: ImageBuffer<Rgba<u16>, Vec<u16>> =
            ImageBuffer::from_pixel(40, 20, Rgba([0xFFFF, 0x8080, 0x0000, 0x8080]));
        let reduced = reduce(&DynamicImage::ImageRgba16(deep), 10);

        assert_eq!(reduced.dimensions(), (10, 5));
        let pixel = reduced.get_pixel(3, 2).0;
        assert_eq!(pixel, [0x00, 0x80, 0xFF, 0x80], "expected BGRA with the alpha kept");
    }

    #[test]
    fn a_float_picture_is_narrowed_to_eight_bits() {
        let float = DynamicImage::ImageRgba32F(ImageBuffer::from_pixel(4, 4, Rgba([0.0, 0.0, 1.0, 1.0])));

        assert_eq!(reduce(&float, 0).get_pixel(0, 0).0, [0xFF, 0x00, 0x00, 0xFF]);
    }

    #[test]
    fn a_rendition_weighs_four_bytes_a_pixel() {
        assert_eq!(weight(&render_image(RgbaImage::new(10, 5))), 200);
    }

    #[test]
    fn the_canvas_bound_rounds_up_to_a_power_of_two_and_never_by_twice_or_more() {
        assert_eq!(canvas_bound(1000.0), 1024);
        assert_eq!(canvas_bound(1024.0), 1024);
        assert_eq!(canvas_bound(1025.0), 2048);
        assert_eq!(canvas_bound(10.0), 256, "a tiny pane still asks for a usable picture");
        for pixels in [300.0_f32, 777.0, 1500.0, 2561.0, 5120.0] {
            let bound = canvas_bound(pixels) as f32;
            assert!(bound >= pixels && bound < pixels * 2.0, "{pixels} -> {bound}");
        }
    }

    #[test]
    fn each_whole_level_is_the_ceiling_of_the_scale() {
        for (scale, expected) in [(1.0, 1), (1.05, 2), (2.0, 2), (2.4, 3), (7.99, 8), (8.0, 8), (12.0, 8), (0.5, 1)] {
            assert_eq!(level(scale), expected, "at {scale}");
        }
        let twenty_steps = (0..20).fold(1.0_f32, |scale, _| scale + 0.05);
        assert_eq!(level(twenty_steps), 2, "a float's breath above 2 asked for level 3");
    }

    #[test]
    fn the_ladder_multiplies_the_fitted_bound_by_the_level() {
        // A 1000 device pixel pane, so the fitted bound is 1024, and a photograph far larger than any level.
        let photo = (9000, 6000);
        assert_eq!(ladder_bound(1000.0, 1.0, photo), canvas_bound(1000.0), "level 1 is not the fitted bound");
        assert_eq!(ladder_bound(1000.0, 1.05, photo), 2048);
        assert_eq!(ladder_bound(1000.0, 2.0, photo), 2048);
        assert_eq!(ladder_bound(1000.0, 2.4, photo), 3072);
    }

    #[test]
    fn the_ladder_stops_at_the_photographs_own_size() {
        let photo = (3000, 2000);
        assert_eq!(ladder_bound(1000.0, 2.0, photo), 2048);
        assert_eq!(ladder_bound(1000.0, 7.99, photo), 3000);
        assert_eq!(ladder_bound(1000.0, 8.0, photo), 3000);
        assert_eq!(ladder_bound(1000.0, 1.0, (640, 480)), 640, "a small photograph is asked for at its own size");
    }

    #[test]
    fn the_ladder_stops_at_the_caches_share_and_every_level_past_it_is_one_bound() {
        // 50 MP at 3:2: its share cap is under its own long edge.
        let photo = (8660, 5774);
        let cap = share_cap(photo);
        assert!(cap < 8660, "the share does not cap a 50 MP photograph: {cap}");
        let short = (u64::from(cap) * 5774).div_ceil(8660);
        assert!(
            u64::from(cap) * short * 4 <= super::super::renditions::SHARE as u64,
            "the cap overflows the share"
        );
        let bounds: Vec<u32> = (1..=8).map(|level| ladder_bound(2048.0, level as f32, photo)).collect();
        // 2048, 4096 and 6144 are under the cap of about 7100; 8192 and every level after it are the cap itself.
        assert_eq!(bounds[..3], [2048, 4096, 6144]);
        assert!(bounds[3..].iter().all(|&bound| bound == cap), "the levels past the cap differ: {bounds:?}");
        // A square photograph's cap is the share's square, about 5800 pixels.
        assert_eq!(share_cap((20_000, 20_000)), 5792);
    }
}
