//! Turning a decoded photograph into what GPUI draws: reduced to the size it is shown at, 8-bit BGRA, one frame.
//!
//! Reduction lives in the front end, as `gui_tauri`'s `serve.rs` keeps it: fitting a picture to what draws it is a
//! question about an interface, and `opai` deliberately exports no resize.

use std::sync::Arc;

use gpui_kit::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, Frame, RgbaImage};

/// How much larger than the bound a large reduction is prefiltered to first, with the fast integer-averaging
/// `thumbnail`, before Lanczos3 runs over it. `gui_tauri`'s measurement: about a third of the cost, a decibel short of a
/// straight Lanczos3 pass.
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
    let longest = pixels.width().max(pixels.height());

    let mut reduced = if bound == 0 || bound >= longest {
        pixels.to_rgba8()
    } else {
        // Reduced in the picture's own colour type and narrowed after, so the conversion runs over the small picture.
        // `thumbnail` and `resize` both fit inside a square box, so the box bounds whichever edge is longer.
        let prefilter = bound.saturating_mul(PREFILTER_FACTOR);
        let resized = if prefilter < longest {
            pixels.thumbnail(prefilter, prefilter).resize(bound, bound, FilterType::Lanczos3)
        } else {
            pixels.resize(bound, bound, FilterType::Lanczos3)
        };
        resized.to_rgba8()
    };

    for pixel in reduced.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    reduced
}

/// `bgra` as the one-frame image GPUI draws with `img`.
pub fn render_image(bgra: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(bgra)]))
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

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageBuffer, Rgba, RgbaImage};

    use super::{canvas_bound, reduce, render_image, weight};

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
}
