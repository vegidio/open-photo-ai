//! The feathered elliptical alpha plane a restored face is composited through.
//!
//! An `f32` plane rather than an image, which is the one place this diverges from the reference by choice rather
//! than by language. The reference builds an NRGBA mask because Go's blur takes an image, so its feathered rim —
//! the one region the mask exists to make smooth — is quantised to 256 levels of alpha and then read back out of a
//! byte. A float plane has nothing to round-trip through, the composite reads a weight rather than a colour, and
//! the separable Gaussian over it is `imaging::filter::gaussian`, shared with object removal's feathered mask.
//!
//! The kernel is that crate's rather than `image::imageops::blur`, which takes an `ImageBuffer` of a
//! pixel type and would mean materialising the mask as an image purely to blur it. It differs from
//! `disintegration/imaging`'s by fractions of a percent at the rim — the same class of difference as New York's
//! resampler, and on the more accurate side of it.
//!
//! Nothing here names a variant: the plane is a function of the square it is built for, with the
//! [`LazyLock`] holding the one size both of the family's models run at beside it.

use std::sync::LazyLock;

/// The square the shipping variants restore at, and the size the cached plane below is built for.
const CACHED_EDGE: u32 = 512;

/// Full opacity within this fraction of the half-extent.
const INNER_RADIUS: f32 = 0.7;

/// Zero opacity beyond this fraction of the half-extent — the ellipse inscribed in the square.
const OUTER_RADIUS: f32 = 1.0;

/// The Gaussian's standard deviation, in pixels, at [`CACHED_EDGE`].
const BLUR_SIGMA: f32 = 15.0;

/// The plane for the square the shipping variants restore at, built once for the process.
///
/// The direct analogue of the reference's package-level `sync.Once`. It is a megabyte, immutable, and outlives any
/// run; building it costs tens of milliseconds of separable convolution, and rebuilding it per face would put that
/// inside every measurement this model is ever benchmarked on and inside every face of every export.
static CACHED: LazyLock<Vec<f32>> = LazyLock::new(|| feathered(CACHED_EDGE, BLUR_SIGMA));

/// The feathered alpha plane for an `edge`-pixel square, row-major, `edge * edge` values in `[0, 1]`.
///
/// The cached plane where `edge` is the size the shipping variants run at, and a freshly built one otherwise — so a
/// variant at another square gets a correct mask rather than the wrong one stretched, and pays for it.
pub(crate) fn plane(edge: u32) -> std::borrow::Cow<'static, [f32]> {
    if edge == CACHED_EDGE {
        return std::borrow::Cow::Borrowed(CACHED.as_slice());
    }

    std::borrow::Cow::Owned(feathered(edge, BLUR_SIGMA))
}

/// The same, at a stated `sigma`.
///
/// Split out for the tests alone, and only because [`BLUR_SIGMA`] is a pixel count tuned against the 512-pixel
/// square: at a 64-pixel one it is most of the plane's half-extent and blurs the ellipse away entirely, so the
/// shape properties below are checked at a sigma in the same proportion to their square. The shipping plane's own
/// sigma is pinned separately.
fn feathered(edge: u32, sigma: f32) -> Vec<f32> {
    let mut alpha = ellipse(edge);
    imaging::filter::gaussian(&mut alpha, edge, edge, sigma);

    // The kernel's weights sum to one to within the `f32` mantissa rather than exactly, so a run of opaque taps can
    // accumulate a hair above it. An alpha over one brightens the restoration it weights and one under zero
    // subtracts the background, neither of which anything downstream checks — so the plane is bounded here, once,
    // rather than at every one of the million reads the composite makes of it.
    for value in &mut alpha {
        *value = value.clamp(0.0, 1.0);
    }

    alpha
}

/// The unblurred feathered ellipse: 1.0 inside [`INNER_RADIUS`] of the half-extent, falling linearly to 0.0 at
/// [`OUTER_RADIUS`].
///
/// The radii are fractions of the half-extent rather than pixels, so the shape is inscribed in the square rather
/// than being a true circle on one that is not square. Elliptical rather than rectangular because the corners of an
/// aligned face hold background, hair and whatever else the transform swept in, and they should contribute nothing.
fn ellipse(edge: u32) -> Vec<f32> {
    let extent = edge as usize;
    let mut alpha = vec![0.0_f32; extent * extent];

    let centre = edge as f32 / 2.0;
    let inverse_centre = 1.0 / centre;

    let falloff = OUTER_RADIUS - INNER_RADIUS;
    let inner_squared = INNER_RADIUS * INNER_RADIUS;
    let outer_squared = OUTER_RADIUS * OUTER_RADIUS;

    for y in 0..extent {
        let dy = (y as f32 - centre) * inverse_centre;
        let dy_squared = dy * dy;

        for x in 0..extent {
            let dx = (x as f32 - centre) * inverse_centre;
            let distance_squared = dx * dx + dy_squared;

            alpha[y * extent + x] = if distance_squared <= inner_squared {
                1.0
            } else if distance_squared <= outer_squared {
                // The square root only where the falloff needs it, which is the reference's own arrangement.
                (OUTER_RADIUS - distance_squared.sqrt()) / falloff
            } else {
                0.0
            };
        }
    }

    alpha
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The square blur this file ran before it moved to `imaging::filter`, in its single-loop form: every tap
    /// clamped, in kernel order. That file's optimised blur was proven bit-identical to this one before the move, so
    /// it is the definition the shared blur is held to here.
    fn blur_unoptimised(alpha: &mut [f32], edge: u32, sigma: f32) {
        if sigma <= 0.0 || edge == 0 {
            return;
        }

        let extent = edge as usize;
        let kernel = gaussian_kernel_before(sigma);
        let radius = (kernel.len() / 2) as isize;
        let last = extent as isize - 1;

        let mut scratch = vec![0.0_f32; alpha.len()];

        for y in 0..extent {
            let row = y * extent;

            for x in 0..extent {
                let mut total = 0.0_f32;

                for (index, weight) in kernel.iter().enumerate() {
                    let tap = (x as isize + index as isize - radius).clamp(0, last) as usize;
                    total += alpha[row + tap] * weight;
                }

                scratch[row + x] = total;
            }
        }

        for y in 0..extent {
            for x in 0..extent {
                let mut total = 0.0_f32;

                for (index, weight) in kernel.iter().enumerate() {
                    let tap = (y as isize + index as isize - radius).clamp(0, last) as usize;
                    total += scratch[tap * extent + x] * weight;
                }

                alpha[y * extent + x] = total;
            }
        }
    }

    /// The kernel this file built before the blur moved to `imaging::filter`, kept as the other half of the definition
    /// above.
    fn gaussian_kernel_before(sigma: f32) -> Vec<f32> {
        let radius = (sigma * imaging::filter::KERNEL_RADIUS_SIGMAS).ceil().max(1.0) as usize;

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

    #[test]
    fn the_shipping_plane_is_bit_identical_to_the_one_built_before_the_blur_moved_to_imaging() {
        // The move generalised a square blur to width by height. The plane every restored face is composited through
        // must not have changed by a single bit, or every cached face-recovery image would disagree with a rerun.
        let mut before = ellipse(CACHED_EDGE);
        blur_unoptimised(&mut before, CACHED_EDGE, BLUR_SIGMA);
        for value in &mut before {
            *value = value.clamp(0.0, 1.0);
        }

        assert_eq!(plane(CACHED_EDGE).as_ref(), before.as_slice());
    }

    /// The alpha at `(x, y)` of an `edge`-square plane.
    fn at(alpha: &[f32], edge: u32, x: u32, y: u32) -> f32 {
        alpha[(y * edge + x) as usize]
    }

    /// [`BLUR_SIGMA`] scaled to a square other than the one it was tuned for, so a small test plane feathers in the
    /// same proportion the shipping one does rather than being blurred away.
    fn proportional_sigma(edge: u32) -> f32 {
        BLUR_SIGMA * edge as f32 / CACHED_EDGE as f32
    }

    #[test]
    fn the_unblurred_plane_is_opaque_at_the_centre_empty_at_the_corners_and_symmetric() {
        // The shape the blur then softens. Opaque over the middle so a restored face is the restoration rather than
        // a blend of it with what was there; empty at the corners because an aligned square's corners hold
        // background and hair rather than face.
        let edge = 64;
        let alpha = ellipse(edge);

        assert_eq!(at(&alpha, edge, edge / 2, edge / 2), 1.0, "the centre is not fully opaque");

        for (x, y) in [(0, 0), (edge - 1, 0), (0, edge - 1), (edge - 1, edge - 1)] {
            assert_eq!(at(&alpha, edge, x, y), 0.0, "({x}, {y}) is a corner and contributes");
        }

        // Symmetric about both axes, which is what makes the ellipse inscribed rather than offset: a mask half a
        // pixel off centre feathers one side of every face more than the other.
        //
        // The centre is the square's own midpoint — `edge / 2`, which lands on a pixel *boundary* — so the mirror of
        // column `x` is column `edge - x`, and column 0 has none. That is the reference's arithmetic, and the
        // alternative reading of "symmetric" would quietly require a different formula.
        for y in 1..edge {
            for x in 1..edge {
                assert!(
                    (at(&alpha, edge, x, y) - at(&alpha, edge, edge - x, y)).abs() < 1e-6,
                    "({x}, {y}) is not the mirror of ({}, {y})",
                    edge - x
                );
                assert!(
                    (at(&alpha, edge, x, y) - at(&alpha, edge, x, edge - y)).abs() < 1e-6,
                    "({x}, {y}) is not the mirror of ({x}, {})",
                    edge - y
                );
            }
        }
    }

    #[test]
    fn the_blur_preserves_the_symmetry_and_leaves_nothing_outside_the_unit_range() {
        // An alpha above one brightens the restoration it weights and one below zero subtracts the background,
        // neither of which is an error anything reports — they are a bright rim and a dark one around every
        // restored face.
        let edge = 48;
        let alpha = feathered(edge, proportional_sigma(edge));

        for value in &alpha {
            assert!((0.0..=1.0).contains(value), "the blurred plane holds {value}");
        }

        // The ellipse is centred on the square's midpoint, which lands on a pixel *boundary*, so its symmetry pairs
        // column `x` with column `edge - x` and leaves column 0 unpaired. The blur's own edge rule is symmetric
        // about the pixel grid's centre instead, which is half a pixel away — so no edge rule can carry the
        // ellipse's symmetry exactly all the way to the border, and what is asserted is that the blur does not
        // *introduce* an asymmetry anywhere it has two real taps to work with.
        let radius = (proportional_sigma(edge) * imaging::filter::KERNEL_RADIUS_SIGMAS).ceil() as u32;

        for y in radius + 1..edge - radius {
            for x in radius + 1..edge - radius {
                assert!(
                    (at(&alpha, edge, x, y) - at(&alpha, edge, edge - x, y)).abs() < 1e-5,
                    "the blur broke the horizontal symmetry at ({x}, {y})"
                );
                assert!(
                    (at(&alpha, edge, x, y) - at(&alpha, edge, x, edge - y)).abs() < 1e-5,
                    "the blur broke the vertical symmetry at ({x}, {y})"
                );
            }
        }

        // And at the border, where the two centres are half a pixel apart, the disagreement is that half pixel of
        // the ramp and nothing more. Measured on the **shipping** plane, because that is where a half pixel is a
        // real quantity: the ramp spans some 77 pixels there, so half of one is well under a percent of the alpha,
        // while on a 48-pixel square the same half pixel is a tenth of the whole falloff.
        let shipping = plane(CACHED_EDGE);

        for y in 1..CACHED_EDGE {
            for x in 1..CACHED_EDGE {
                assert!(
                    (at(&shipping, CACHED_EDGE, x, y) - at(&shipping, CACHED_EDGE, CACHED_EDGE - x, y)).abs() < 0.01,
                    "the asymmetry at ({x}, {y}) is more than the half pixel between the two centres"
                );
            }
        }
    }

    #[test]
    fn the_blurred_rim_falls_away_monotonically_from_the_centre_outwards() {
        // What the mask is for: the restoration differs from the surrounding skin in colour and in detail, and a
        // weight that rose again anywhere on the way out would draw a ring around every restored face.
        //
        // Driven over the **shipping** plane rather than a small one, because this is the one property whose numbers
        // are the sigma's own rather than the shape's: at 512 pixels a 15-pixel Gaussian feathers the ramp, and at
        // 64 it would be most of the half-extent.
        let edge = CACHED_EDGE;
        let alpha = plane(edge);
        let middle = edge / 2;

        for x in middle..edge - 1 {
            let here = at(&alpha, edge, x, middle);
            let next = at(&alpha, edge, x + 1, middle);

            assert!(next <= here + 1e-6, "the alpha rose from {here} to {next} going outwards at x = {x}");
        }

        for y in middle..edge - 1 {
            let here = at(&alpha, edge, middle, y);
            let next = at(&alpha, edge, middle, y + 1);

            assert!(next <= here + 1e-6, "the alpha rose from {here} to {next} going outwards at y = {y}");
        }

        // And it has actually feathered rather than staying flat or being washed away: the interior is opaque, the
        // ramp's own start still carries most of its weight, and the rim has nearly given it up. The ellipse is
        // *inscribed*, so it reaches exactly zero at the square's boundary rather than at its last pixel — the
        // corners are where it is zero on the grid.
        assert_eq!(at(&alpha, edge, middle, middle), 1.0, "the blur washed the opaque interior out");
        assert!(
            at(&alpha, edge, middle + middle * 7 / 10, middle) > 0.8,
            "the ramp's start lost most of its weight"
        );
        assert!(at(&alpha, edge, edge - 1, middle) < 0.1, "the rim still carries real weight at the boundary");
        assert_eq!(at(&alpha, edge, edge - 1, edge - 1), 0.0, "the corner contributes after the blur");
    }

    #[test]
    fn the_plane_for_the_shipping_square_is_built_once_and_handed_out_borrowed() {
        // A megabyte of separable convolution per face would land inside every measurement this model is ever
        // benchmarked on. The cache is what the reference's package-level `sync.Once` is, and what makes it checkable
        // is that the borrowed plane is literally the same memory each time rather than an equal copy.
        let first = plane(CACHED_EDGE);
        let second = plane(CACHED_EDGE);

        assert!(matches!(first, std::borrow::Cow::Borrowed(_)), "the shipping square's plane was rebuilt");
        assert_eq!(first.as_ptr(), second.as_ptr(), "two calls produced two planes");
        assert_eq!(first.len(), (CACHED_EDGE * CACHED_EDGE) as usize);

        // A square the cache was not built for is built rather than being served the wrong size, which is what makes
        // the file a function of its square rather than of Athens.
        let other = plane(64);
        assert!(matches!(other, std::borrow::Cow::Owned(_)), "another square was served the cached plane");
        assert_eq!(other.len(), 64 * 64);
    }
}
