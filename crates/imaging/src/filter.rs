//! Separable filters over a single plane: a Gaussian blur over `f32` and a square max filter (dilation) over `u8`.
//!
//! Two callers from two families: face recovery feathers its elliptical alpha through [`gaussian`]
//! (`models::face_recovery::mask`), and object removal grows its mask through [`dilate`] and feathers the grown mask
//! through [`gaussian`] (`models::object_removal::dubai`). The blur was written for face recovery's square plane and
//! is generalised here to any width and height, with its summation order unchanged, so face recovery's plane is
//! bit-identical to what it was before the move.

/// How many standard deviations the Gaussian kernel is truncated at. Beyond three the weights are under 1.2% of the
/// peak, and the tail contributes less than the `f32` mantissa carries across a 512-pixel row.
pub const KERNEL_RADIUS_SIGMAS: f32 = 3.0;

/// Blurs `plane`, `width` by `height` and row-major, in place with a separable Gaussian at `sigma`: horizontally, then
/// vertically.
///
/// The edges **clamp** the tap to the plane's own boundary rather than reflecting it, so a plane that is zero at its
/// border stays zero there. A `sigma` of zero or less, or an empty plane, leaves `plane` as it is.
///
/// The kernel is normalised over the taps it keeps, so a constant plane stays exactly that constant wherever the
/// rounding of the weights allows. The result is not clamped: a caller using it as an alpha bounds it itself.
///
/// # Panics
///
/// If `plane` does not hold `width * height` values.
pub fn gaussian(plane: &mut [f32], width: u32, height: u32, sigma: f32) {
    let (columns, rows) = (width as usize, height as usize);
    assert_eq!(plane.len(), columns * rows, "the plane is not {width}x{height}");

    if sigma <= 0.0 || columns == 0 || rows == 0 {
        return;
    }

    let kernel = gaussian_kernel(sigma);
    let radius = (kernel.len() / 2) as isize;
    let reach = radius as usize;

    let mut scratch = vec![0.0_f32; plane.len()];

    // Horizontally, into the scratch: a clamped margin and a branch-free interior. The taps are summed in kernel order
    // in both halves, so the split is bit-identical to the single clamped loop it replaced.
    let last_column = columns as isize - 1;
    let (interior_start, interior_end) = if columns > 2 * reach { (reach, columns - reach) } else { (0, 0) };

    for y in 0..rows {
        let row = y * columns;

        for x in (0..interior_start).chain(interior_end..columns) {
            let mut total = 0.0_f32;

            for (index, weight) in kernel.iter().enumerate() {
                let tap = (x as isize + index as isize - radius).clamp(0, last_column) as usize;
                total += plane[row + tap] * weight;
            }

            scratch[row + x] = total;
        }

        for x in interior_start..interior_end {
            let mut total = 0.0_f32;
            let first = row + x - reach;

            for (index, weight) in kernel.iter().enumerate() {
                total += plane[first + index] * weight;
            }

            scratch[row + x] = total;
        }
    }

    // Vertically, back into the caller's plane, with the clamped row offsets hoisted out of the column loop.
    let last_row = rows as isize - 1;
    let mut offsets = vec![0_usize; kernel.len()];

    for y in 0..rows {
        for (offset, index) in offsets.iter_mut().zip(0..kernel.len()) {
            *offset = (y as isize + index as isize - radius).clamp(0, last_row) as usize * columns;
        }

        for x in 0..columns {
            let mut total = 0.0_f32;

            for (&offset, weight) in offsets.iter().zip(kernel.iter()) {
                total += scratch[offset + x] * weight;
            }

            plane[y * columns + x] = total;
        }
    }
}

/// The normalised 1D Gaussian at `sigma`, truncated at [`KERNEL_RADIUS_SIGMAS`] and of odd length, at least three.
///
/// Normalised over the taps it keeps rather than over the continuous curve, which is what keeps a fully opaque
/// interior fully opaque.
fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    let radius = (sigma * KERNEL_RADIUS_SIGMAS).ceil().max(1.0) as usize;

    let denominator = 2.0 * sigma * sigma;
    let mut weights: Vec<f32> = (0..=2 * radius)
        .map(|index| {
            let offset = index as f32 - radius as f32;

            (-(offset * offset) / denominator).exp()
        })
        .collect();

    let total: f32 = weights.iter().sum();
    for weight in &mut weights {
        *weight /= total;
    }

    weights
}

/// How far [`gaussian`] at `sigma` reaches from a pixel, in pixels: beyond this a non-zero value contributes nothing.
#[cfg(test)]
fn gaussian_reach(sigma: f32) -> u32 {
    if sigma <= 0.0 { 0 } else { (gaussian_kernel(sigma).len() / 2) as u32 }
}

/// `plane`, `width` by `height` and row-major, dilated by a square max filter of `radius`: each value becomes the
/// largest within `radius` pixels of it along both axes, the window cut off at the plane's edge.
///
/// Separable, and linear in the plane's size whatever the radius (van Herk / Gil-Werman): a mask grown by tens of
/// pixels over a full-resolution crop costs the same per pixel as one grown by one.
///
/// # Panics
///
/// If `plane` does not hold `width * height` values.
#[must_use]
pub fn dilate(plane: &[u8], width: u32, height: u32, radius: u32) -> Vec<u8> {
    let (columns, rows) = (width as usize, height as usize);
    assert_eq!(plane.len(), columns * rows, "the plane is not {width}x{height}");

    let mut out = plane.to_vec();
    if radius == 0 || columns == 0 || rows == 0 {
        return out;
    }

    let radius = radius as usize;
    let mut line = Vec::new();
    let mut scratch = Scratch::default();

    for y in 0..rows {
        let row = &mut out[y * columns..(y + 1) * columns];
        line.clear();
        line.extend_from_slice(row);
        scratch.max_line(&line, radius, row);
    }

    let mut column = vec![0_u8; rows];
    let mut dilated = vec![0_u8; rows];

    for x in 0..columns {
        for (y, value) in column.iter_mut().enumerate() {
            *value = out[y * columns + x];
        }

        scratch.max_line(&column, radius, &mut dilated);

        for (y, value) in dilated.iter().enumerate() {
            out[y * columns + x] = *value;
        }
    }

    out
}

/// The buffers one line's max filter needs, kept across lines so a plane allocates them once.
#[derive(Default)]
struct Scratch {
    padded: Vec<u8>,
    forward: Vec<u8>,
    backward: Vec<u8>,
}

impl Scratch {
    /// Writes into `out` the max of `line` over a window of `radius` either side, treating everything outside the line
    /// as zero, which no `u8` exceeds.
    fn max_line(&mut self, line: &[u8], radius: usize, out: &mut [u8]) {
        let window = 2 * radius + 1;
        let length = (line.len() + 2 * radius).div_ceil(window) * window;

        self.padded.clear();
        self.padded.resize(length, 0);
        self.padded[radius..radius + line.len()].copy_from_slice(line);

        // The running max from each block's start, and the running max to each block's end.
        self.forward.clear();
        self.forward.resize(length, 0);
        self.backward.clear();
        self.backward.resize(length, 0);

        for index in 0..length {
            self.forward[index] = if index % window == 0 {
                self.padded[index]
            } else {
                self.forward[index - 1].max(self.padded[index])
            };
        }

        for index in (0..length).rev() {
            self.backward[index] = if index % window == window - 1 {
                self.padded[index]
            } else {
                self.backward[index + 1].max(self.padded[index])
            };
        }

        // The window for output `x` is padded `[x, x + window - 1]`, which spans at most two blocks: the tail of the
        // first, which `backward` holds at its start, and the head of the second, which `forward` holds at its end.
        for (x, value) in out.iter_mut().enumerate() {
            *value = self.backward[x].max(self.forward[x + window - 1]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `gaussian`'s single-loop form: every tap clamped, in kernel order, with no margin split and no hoisted rows. The
    /// definition the optimised pass is measured against.
    fn gaussian_unoptimised(plane: &mut [f32], width: u32, height: u32, sigma: f32) {
        if sigma <= 0.0 || width == 0 || height == 0 {
            return;
        }

        let (columns, rows) = (width as usize, height as usize);
        let kernel = gaussian_kernel(sigma);
        let radius = (kernel.len() / 2) as isize;
        let mut scratch = vec![0.0_f32; plane.len()];

        for y in 0..rows {
            for x in 0..columns {
                let mut total = 0.0_f32;
                for (index, weight) in kernel.iter().enumerate() {
                    let tap = (x as isize + index as isize - radius).clamp(0, columns as isize - 1) as usize;
                    total += plane[y * columns + tap] * weight;
                }
                scratch[y * columns + x] = total;
            }
        }

        for y in 0..rows {
            for x in 0..columns {
                let mut total = 0.0_f32;
                for (index, weight) in kernel.iter().enumerate() {
                    let tap = (y as isize + index as isize - radius).clamp(0, rows as isize - 1) as usize;
                    total += scratch[tap * columns + x] * weight;
                }
                plane[y * columns + x] = total;
            }
        }
    }

    /// A deterministic plane with no symmetry, so a tap read from the wrong side shows up rather than cancelling out.
    fn asymmetric(width: u32, height: u32) -> Vec<f32> {
        (0..width * height).map(|index| ((index as f32) * 0.7).sin().mul_add(0.5, 0.5)).collect()
    }

    #[test]
    fn the_split_and_hoisted_blur_is_bit_identical_to_the_single_loop_on_squares_and_rectangles() {
        // Sigmas either side of the plane's half-width, so the case where the kernel is wider than the plane — where
        // the interior span is empty and every column takes the clamped path — is covered as well as the ordinary one.
        for (width, height) in [(1, 1), (2, 2), (7, 7), (33, 33), (1, 9), (9, 1), (16, 5), (5, 40), (61, 23)] {
            for sigma in [0.5_f32, 1.5, 4.0, 15.0] {
                let mut optimised = asymmetric(width, height);
                let mut reference = optimised.clone();

                gaussian(&mut optimised, width, height, sigma);
                gaussian_unoptimised(&mut reference, width, height, sigma);

                assert_eq!(optimised, reference, "the blur drifted at {width}x{height}, sigma {sigma}");
            }
        }
    }

    #[test]
    fn the_blur_runs_along_each_axis_by_that_axis_s_own_length() {
        // A rectangle is where a square's one extent would have read the wrong row: a vertical stripe stays a function
        // of the column alone, and a horizontal one of the row alone.
        let (width, height) = (40_u32, 11_u32);
        let mut stripe: Vec<f32> = (0..width * height).map(|index| f32::from(u8::from(index % width == 20))).collect();
        gaussian(&mut stripe, width, height, 2.0);

        for y in 1..height as usize {
            assert_eq!(stripe[y * 40..(y + 1) * 40], stripe[..40], "row {y} differs from row 0");
        }
        assert!(stripe[20] > stripe[22] && stripe[22] > stripe[25] && stripe[30] == 0.0);
    }

    #[test]
    fn a_constant_plane_stays_constant_and_a_non_positive_sigma_changes_nothing() {
        let mut plane = vec![0.25_f32; 30 * 17];
        gaussian(&mut plane, 30, 17, 3.0);
        assert!(plane.iter().all(|value| (value - 0.25).abs() < 1e-6));

        let mut untouched = asymmetric(9, 4);
        let before = untouched.clone();
        gaussian(&mut untouched, 9, 4, 0.0);
        assert_eq!(untouched, before);
    }

    #[test]
    fn the_kernel_sums_to_one_is_symmetric_and_falls_outwards_and_its_reach_is_its_radius() {
        for sigma in [0.3_f32, 1.0, 5.0, 15.0] {
            let kernel = gaussian_kernel(sigma);

            assert_eq!(kernel.len() % 2, 1, "the kernel has no centre tap at sigma {sigma}");
            assert!((kernel.iter().sum::<f32>() - 1.0).abs() < 1e-6, "the kernel does not sum to one at {sigma}");
            assert_eq!(gaussian_reach(sigma) as usize, kernel.len() / 2);

            let centre = kernel.len() / 2;
            for offset in 1..=centre {
                assert!((kernel[centre - offset] - kernel[centre + offset]).abs() < 1e-9, "the kernel is lopsided");
                assert!(kernel[centre - offset] <= kernel[centre - offset + 1], "the kernel does not fall outwards");
            }
        }

        assert_eq!(gaussian_reach(0.0), 0);
    }

    /// The definition: each value the largest within `radius` along both axes, inside the plane.
    fn dilate_naive(plane: &[u8], width: u32, height: u32, radius: u32) -> Vec<u8> {
        let (w, h, r) = (width as i64, height as i64, i64::from(radius));
        let mut out = vec![0_u8; plane.len()];

        for y in 0..h {
            for x in 0..w {
                let mut best = 0;
                for yy in (y - r).max(0)..=(y + r).min(h - 1) {
                    for xx in (x - r).max(0)..=(x + r).min(w - 1) {
                        best = best.max(plane[(yy * w + xx) as usize]);
                    }
                }
                out[(y * w + x) as usize] = best;
            }
        }

        out
    }

    /// A deterministic pseudo-random plane: an LCG, so the test needs no dependency.
    fn random(width: u32, height: u32, seed: u64) -> Vec<u8> {
        let mut state = seed;
        (0..width * height)
            .map(|_| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (state >> 56) as u8
            })
            .collect()
    }

    #[test]
    fn the_dilation_equals_a_naive_square_max_filter_on_random_planes() {
        for (seed, (width, height)) in [(1, 13), (13, 1), (8, 8), (31, 17), (17, 31), (50, 3)].into_iter().enumerate() {
            let plane = random(width, height, seed as u64 + 7);

            for radius in [0, 1, 2, 3, 6, 15, 60] {
                assert_eq!(
                    dilate(&plane, width, height, radius),
                    dilate_naive(&plane, width, height, radius),
                    "{width}x{height} at radius {radius}"
                );
            }
        }
    }

    #[test]
    fn the_dilation_is_cut_off_at_the_edges_rather_than_wrapping() {
        // One value in each corner of a sparse plane: the growth stays inside, reaches exactly `radius`, and nothing
        // from the left edge appears on the right.
        let (width, height) = (12_u32, 9_u32);
        let mut plane = vec![0_u8; 12 * 9];
        plane[0] = 200;
        plane[12 * 9 - 1] = 90;

        let grown = dilate(&plane, width, height, 2);
        let at = |x: usize, y: usize| grown[y * 12 + x];

        assert_eq!((at(2, 2), at(3, 0), at(0, 3)), (200, 0, 0));
        assert_eq!((at(9, 6), at(8, 8), at(11, 5)), (90, 0, 0));
        assert_eq!(at(11, 0), 0, "a value wrapped across the row");
        assert_eq!(grown, dilate_naive(&plane, width, height, 2));
    }
}
