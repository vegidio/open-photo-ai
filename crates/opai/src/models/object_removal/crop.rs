//! One region's pixels on their way to the model's 512x512 view and back: fitting the crop to the view, growing the mask,
//! reading the fill back to the crop's size, and the alpha the fill is blended through.

use image::imageops::{FilterType, resize};
use image::{ImageBuffer, Rgb};

use super::pipeline::{FEATHER, VIEW};

/// A crop of the photograph in `[0, 1]`.
pub(crate) type Plane = ImageBuffer<Rgb<f32>, Vec<f32>>;

/// The size a `width` by `height` crop is resized to inside the view: its longer side [`VIEW`], the shorter in
/// proportion and at least one pixel.
pub(crate) fn fitted(width: u32, height: u32) -> (u32, u32) {
    let scaled = |short: u32, long: u32| {
        ((f64::from(short) * f64::from(VIEW) / f64::from(long)).round_ties_even() as u32).clamp(1, VIEW)
    };

    if width >= height { (VIEW, scaled(height, width)) } else { (scaled(width, height), VIEW) }
}

/// Writes `crop`, resized to `(fitted_width, fitted_height)` with Catmull-Rom and clamped to `[0, 1]`, into the planar
/// `[3, VIEW, VIEW]` `tensor`, with the rest of the view filled by reflecting the resized crop.
pub(crate) fn image_tensor(crop: &Plane, (fitted_width, fitted_height): (u32, u32), tensor: &mut [f32]) {
    let view = VIEW as usize;
    assert_eq!(tensor.len(), 3 * view * view, "the tensor is not 3x{VIEW}x{VIEW}");

    let resized = resize(crop, fitted_width, fitted_height, FilterType::CatmullRom);

    for y in 0..view {
        let sy = reflect(y, fitted_height as usize) as u32;

        for x in 0..view {
            let sx = reflect(x, fitted_width as usize) as u32;
            let pixel = resized.get_pixel(sx, sy).0;

            for (channel, value) in pixel.iter().enumerate() {
                tensor[channel * view * view + y * view + x] = value.clamp(0.0, 1.0);
            }
        }
    }
}

/// `index` reflected into `[0, length)` without repeating the edge, as many times as it takes: `numpy.pad`'s
/// `reflect`.
fn reflect(index: usize, length: usize) -> usize {
    if length <= 1 {
        return 0;
    }

    let period = 2 * (length - 1);
    let folded = index % period;

    if folded < length { folded } else { period - folded }
}

/// Writes `grown`, `width` by `height` and non-zero where covered, into the `[1, VIEW, VIEW]` `tensor` at
/// `(fitted_width, fitted_height)`: a target pixel is covered (1) when **any** source pixel under it is, so a stroke
/// thinner than the downscale survives it. The rest of the view is uncovered (0).
pub(crate) fn mask_tensor(
    grown: &[u8],
    (width, height): (u32, u32),
    (fitted_width, fitted_height): (u32, u32),
    tensor: &mut [f32],
) {
    let view = VIEW as usize;
    assert_eq!(tensor.len(), view * view, "the tensor is not 1x{VIEW}x{VIEW}");
    assert_eq!(grown.len(), width as usize * height as usize, "the mask is not {width}x{height}");

    tensor.fill(0.0);

    let spans = |target: u32, source: u32| -> Vec<(usize, usize)> {
        (0..u64::from(target))
            .map(|index| {
                let (target, source) = (u64::from(target), u64::from(source));
                let first = index * source / target;
                let last = ((index + 1) * source).div_ceil(target).max(first + 1);
                (first as usize, last as usize)
            })
            .collect()
    };

    let columns = spans(fitted_width, width);
    let rows = spans(fitted_height, height);
    let stride = width as usize;

    // Each source row reduced to the target columns once, then the rows of each target row OR-ed together.
    let mut reduced = vec![false; height as usize * columns.len()];
    for y in 0..height as usize {
        let row = &grown[y * stride..(y + 1) * stride];
        for (column, (first, last)) in columns.iter().enumerate() {
            reduced[y * columns.len() + column] = row[*first..*last].iter().any(|value| *value != 0);
        }
    }

    for (target_row, (first, last)) in rows.iter().enumerate() {
        for column in 0..columns.len() {
            if (*first..*last).any(|y| reduced[y * columns.len() + column]) {
                tensor[target_row * view + column] = 1.0;
            }
        }
    }
}

/// The model's planar `[3, VIEW, VIEW]` `output` with the padding removed, resized back to `(width, height)` with
/// Catmull-Rom and clamped to `[0, 1]`.
pub(crate) fn fill(output: &[f32], (fitted_width, fitted_height): (u32, u32), (width, height): (u32, u32)) -> Plane {
    let view = VIEW as usize;
    assert_eq!(output.len(), 3 * view * view, "the output is not 3x{VIEW}x{VIEW}");

    let unpadded = Plane::from_fn(fitted_width, fitted_height, |x, y| {
        let at = y as usize * view + x as usize;
        Rgb([output[at], output[view * view + at], output[2 * view * view + at]])
    });

    let mut filled = resize(&unpadded, width, height, FilterType::CatmullRom);
    for value in filled.iter_mut() {
        *value = value.clamp(0.0, 1.0);
    }

    filled
}

/// The alpha the fill is blended through, one value per pixel of a `width` by `height` crop:
/// `max(covered, gauss(grown, growth / FEATHER))`.
///
/// Exactly 1 over every pixel the mask covers, so a covered pixel keeps nothing of its original value, and fading out
/// across the grown margin and just beyond it, so no step is left between a replaced and an untouched pixel.
pub(crate) fn alpha(covered: &[u8], grown: &[u8], (width, height): (u32, u32), growth: u32) -> Vec<f32> {
    let mut alpha: Vec<f32> = grown.iter().map(|value| f32::from(u8::from(*value != 0))).collect();
    imaging::filter::gaussian(&mut alpha, width, height, growth as f32 / FEATHER);

    for (value, covered) in alpha.iter_mut().zip(covered) {
        *value = if *covered != 0 { 1.0 } else { value.clamp(0.0, 1.0) };
    }

    alpha
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_is_fitted_by_its_longer_side() {
        assert_eq!(fitted(1112, 1112), (512, 512));
        assert_eq!(fitted(300, 200), (512, 341));
        assert_eq!(fitted(200, 300), (341, 512));
        assert_eq!(fitted(5000, 3), (512, 1));
    }

    #[test]
    fn reflection_mirrors_without_repeating_the_edge_and_folds_as_often_as_it_must() {
        let folded: Vec<usize> = (0..10).map(|index| reflect(index, 3)).collect();
        assert_eq!(folded, [0, 1, 2, 1, 0, 1, 2, 1, 0, 1]);
        assert_eq!(reflect(7, 1), 0);
    }

    #[test]
    fn the_image_tensor_holds_the_resized_crop_and_reflects_it_into_the_padding() {
        let crop = Plane::from_fn(300, 200, |x, _| Rgb([x as f32 / 299.0, 0.5, 1.5]));
        let mut tensor = vec![-1.0_f32; 3 * 512 * 512];
        image_tensor(&crop, fitted(300, 200), &mut tensor);

        let at = |channel: usize, x: usize, y: usize| tensor[channel * 512 * 512 + y * 512 + x];

        assert!(tensor.iter().all(|value| (0.0..=1.0).contains(value)), "a value left [0, 1]");
        assert_eq!(at(2, 10, 10), 1.0, "an out-of-range input was not clamped");
        assert!((at(1, 100, 100) - 0.5).abs() < 1e-6);
        assert!(at(0, 0, 0) < at(0, 511, 0), "the gradient did not survive the resize");
        // Row 341 is the first padded row, the reflection of row 339.
        assert_eq!(at(0, 7, 341), at(0, 7, 339));
        assert_eq!(at(0, 7, 400), at(0, 7, 2 * 340 - 400));
    }

    #[test]
    fn a_stroke_thinner_than_the_downscale_survives_it() {
        // One covered column of a 2048-wide crop, shrunk 4x: the target column under it is covered, the rest are not.
        let (width, height) = (2048_u32, 1024_u32);
        let mut grown = vec![0_u8; (width * height) as usize];
        for y in 0..height as usize {
            grown[y * width as usize + 1001] = 255;
        }

        let mut tensor = vec![0.5_f32; 512 * 512];
        mask_tensor(&grown, (width, height), fitted(width, height), &mut tensor);

        assert!((0..256).all(|y| tensor[y * 512 + 250] == 1.0), "the stroke vanished in the downscale");
        assert!((0..256).all(|y| tensor[y * 512 + 249] == 0.0 && tensor[y * 512 + 251] == 0.0));
        assert!(tensor[256 * 512..].iter().all(|value| *value == 0.0), "the padding is covered");
    }

    #[test]
    fn an_upscaled_mask_covers_every_target_pixel_over_a_covered_source() {
        let mut grown = vec![0_u8; 300 * 200];
        grown[100 * 300 + 150] = 1;

        let mut tensor = vec![0.0_f32; 512 * 512];
        mask_tensor(&grown, (300, 200), fitted(300, 200), &mut tensor);

        let covered: Vec<(usize, usize)> = (0..512 * 512)
            .filter(|index| tensor[*index] == 1.0)
            .map(|index| (index % 512, index / 512))
            .collect();

        assert!(!covered.is_empty() && covered.len() <= 9, "{covered:?}");
        assert!(covered.iter().all(|(x, y)| (255..259).contains(x) && (169..173).contains(y)), "{covered:?}");
    }

    #[test]
    fn the_fill_is_the_unpadded_output_read_back_to_the_crop() {
        let mut output = vec![0.25_f32; 3 * 512 * 512];
        output[..512 * 512].iter_mut().for_each(|value| *value = 2.0);

        let filled = fill(&output, (512, 341), (300, 200));

        assert_eq!(filled.dimensions(), (300, 200));
        assert!(filled.pixels().all(|pixel| pixel.0[0] == 1.0 && (pixel.0[1] - 0.25).abs() < 1e-6));
    }

    #[test]
    fn the_alpha_is_one_over_the_mask_and_fades_out_across_the_grown_margin() {
        let (width, height) = (60_u32, 1_u32);
        let covered: Vec<u8> = (0..60).map(|x| u8::from(x < 20) * 255).collect();
        let grown = imaging::filter::dilate(&covered, width, height, 6);
        let alpha = alpha(&covered, &grown, (width, height), 6);

        assert!(alpha[..20].iter().all(|value| *value == 1.0), "a covered pixel kept some of its value");
        for x in 20..40 {
            assert!(alpha[x + 1] <= alpha[x], "the alpha rose leaving the mask at {x}");
        }
        // Grown to x < 26; the feather (sigma 2) reaches 6 pixels beyond that and no further.
        assert!(alpha[22] > 0.5 && alpha[31] > 0.0);
        assert_eq!(alpha[26 + 6], 0.0, "the alpha reached past the grown margin and the feather");
    }
}
