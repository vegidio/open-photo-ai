//! What Los Angeles's decoder output becomes: the best mask, cropped, ramped into coverage, and upscaled with a sharp
//! rim.
//!
//! A port of `react-canvas-ai`'s `internal/sam/postprocess.ts`. Each constant is named after the one it copies, and
//! carries the reference's reason in short. The steps are pure, so each is tested against hand-computed values without
//! a model.

use super::preprocess::SAM_INPUT_SIZE;

/// Positive logits are the object: the model's own decision boundary, not a tunable. The reference's
/// `LOGIT_THRESHOLD`.
const LOGIT_THRESHOLD: f32 = 0.0;

/// Half-width, in logits, of the band the 256 coverage levels are spent on. The reference's `LOGIT_RAMP`.
///
/// Encoding the logit field rather than a binary silhouette is what lets the upscale reconstruct a sub-pixel edge
/// instead of stretching the 256-pixel grid into a staircase.
const LOGIT_RAMP: f32 = 8.0;

/// Coverage per logit, so ±[`LOGIT_RAMP`] lands on the ends of the 8-bit range. The reference's `ALPHA_PER_LOGIT`.
const ALPHA_PER_LOGIT: f32 = 128.0 / LOGIT_RAMP;

/// How wide, in target pixels, the upscaled rim is sharpened back to. The reference's `EDGE_SOFTNESS_PX`.
const EDGE_SOFTNESS_PX: f64 = 1.5;

/// How far a box measured on the low-resolution coverage is grown once scaled. The reference's
/// `PAINT_RECT_SLACK_PX`.
const PAINT_RECT_SLACK_PX: i64 = 2;

/// The level at and above which a pixel is covered, which is what a binary export cuts at.
#[cfg(test)]
pub(crate) const COVERED: u8 = 128;

/// The side of the low-resolution logits the decoder returns.
pub(crate) const LOW_RES: usize = 256;

/// The index of the highest of `scores`. The reference's `pickBestMask`: the first of equals wins.
pub(crate) fn pick_best(scores: &[f32]) -> usize {
    let mut best = 0;
    let mut best_score = f32::NEG_INFINITY;

    for (index, score) in scores.iter().enumerate() {
        if *score > best_score {
            best = index;
            best_score = *score;
        }
    }

    best
}

/// The region of the `LOW_RES²` logits covering the photograph rather than the padding: `round(256 · resized / 1024)`
/// on each axis, at least one.
pub(crate) fn cropped_size((resized_w, resized_h): (u32, u32)) -> (u32, u32) {
    let side = |resized: u32| {
        ((LOW_RES as f64 * f64::from(resized) / f64::from(SAM_INPUT_SIZE)).round() as u32).clamp(1, LOW_RES as u32)
    };

    (side(resized_w), side(resized_h))
}

/// A box of pixels: its top left, and its extent. Never empty where one is reported at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) struct PixelBox {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// One logit ramped into coverage: `ceil(127 + 16 · logit)`, clamped.
///
/// `ceil` about 127 rather than `round` about 128 puts the step from 127 to 128 exactly at logit 0, so a binary export
/// at half coverage cuts along the model's own boundary rather than half a level off it.
///
/// The reference relies on the arithmetic alone for that, which holds for every logit but the tiniest: one below about
/// 4e-6 adds less than half an ulp to 127 and ceils back to it. Pinning the two sides of zero here makes "covered
/// exactly where the logit is positive" hold for every value rather than nearly every one.
pub(crate) fn ramp(logit: f32) -> u8 {
    let ramped = (127.0 + logit * ALPHA_PER_LOGIT).ceil().clamp(0.0, 255.0) as u8;

    if logit > LOGIT_THRESHOLD { ramped.max(128) } else { ramped.min(127) }
}

/// The top-left `width × height` of a `LOW_RES`-wide logit plane, ramped into coverage, with the box of the logits
/// above zero. The reference's `logitsToAlpha`, over the cropped region only.
pub(crate) fn coverage(logits: &[f32], width: u32, height: u32) -> (Vec<u8>, Option<PixelBox>) {
    let mut coverage = Vec::with_capacity(width as usize * height as usize);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0, 0);
    let mut any = false;

    for y in 0..height {
        for x in 0..width {
            let logit = logits[y as usize * LOW_RES + x as usize];
            coverage.push(ramp(logit));

            // `!(<=)` rather than `>`, so a logit that is not a number covers nothing, as it ramps to 0.
            if logit.is_nan() || logit <= LOGIT_THRESHOLD {
                continue;
            }

            any = true;
            (min_x, min_y, max_x, max_y) = (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y));
        }
    }

    let bounds = any.then(|| PixelBox { x: min_x, y: min_y, width: max_x - min_x + 1, height: max_y - min_y + 1 });

    (coverage, bounds)
}

/// `source` (`width × height`) resampled bilinearly to `target_w × target_h`, sampling at pixel centres and clamping at
/// the edges — what a canvas `drawImage` with smoothing does, and SAM's own `F.interpolate(..., 'bilinear')`.
pub(crate) fn bilinear(source: &[u8], (width, height): (u32, u32), (target_w, target_h): (u32, u32)) -> Vec<u8> {
    let mut output = vec![0_u8; target_w as usize * target_h as usize];
    let scale_x = f64::from(width) / f64::from(target_w);
    let scale_y = f64::from(height) / f64::from(target_h);
    let at = |x: usize, y: usize| f64::from(source[y * width as usize + x]);

    // The horizontal taps are the same for every row, so they are worked out once.
    let columns: Vec<(usize, usize, f64)> = (0..target_w).map(|tx| taps(tx, scale_x, width)).collect();

    for ty in 0..target_h {
        let (y0, y1, fy) = taps(ty, scale_y, height);
        let row = &mut output[ty as usize * target_w as usize..(ty as usize + 1) * target_w as usize];

        for (value, &(x0, x1, fx)) in row.iter_mut().zip(&columns) {
            let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
            let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
            *value = (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8;
        }
    }

    output
}

/// The two source samples a target pixel `t` sits between at `scale` source pixels per target pixel, and how far
/// toward the second.
fn taps(t: u32, scale: f64, extent: u32) -> (usize, usize, f64) {
    let last = f64::from(extent - 1);
    let position = ((f64::from(t) + 0.5) * scale - 0.5).clamp(0.0, last);
    let first = position.floor();

    (first as usize, (first + 1.0).min(last) as usize, position - first)
}

/// A low-resolution box stretched into a `target_w × target_h` surface, grown by the rim and the slack and clipped to
/// the surface. The reference's `scaleBounds`.
pub(crate) fn scale_bounds(
    bounds: PixelBox,
    (scale_x, scale_y): (f64, f64),
    (target_w, target_h): (u32, u32),
) -> PixelBox {
    // The ramp reaches about a source pixel past the covered logits, and that partial coverage is the anti-aliased
    // rim, so the rim is added to the slack rather than left to it.
    let margin_x = scale_x.ceil() as i64 + PAINT_RECT_SLACK_PX;
    let margin_y = scale_y.ceil() as i64 + PAINT_RECT_SLACK_PX;

    let left = ((f64::from(bounds.x) * scale_x).floor() as i64 - margin_x).max(0);
    let top = ((f64::from(bounds.y) * scale_y).floor() as i64 - margin_y).max(0);
    let right = ((f64::from(bounds.x + bounds.width) * scale_x).ceil() as i64 + margin_x).min(i64::from(target_w));
    let bottom = ((f64::from(bounds.y + bounds.height) * scale_y).ceil() as i64 + margin_y).min(i64::from(target_h));

    PixelBox {
        x: left as u32,
        y: top as u32,
        width: (right - left).max(0) as u32,
        height: (bottom - top).max(0) as u32,
    }
}

/// How much the rim is steepened at `(scale_x, scale_y)` target pixels per low-resolution one: the mean scale over
/// [`EDGE_SOFTNESS_PX`].
pub(crate) fn gain((scale_x, scale_y): (f64, f64)) -> f64 {
    (scale_x + scale_y) / 2.0 / EDGE_SOFTNESS_PX
}

/// Narrows the rim of a `width`-wide coverage buffer inside `rect`, by rescaling about 127.5. The reference's
/// `sharpenEdges`.
///
/// 127 and 128 are fixed points of the rescale, so no pixel crosses the half level and the contour the interpolation
/// drew does not move; only the width of the ramp around it changes. Skipped where the mask is not being enlarged.
pub(crate) fn sharpen(coverage: &mut [u8], width: u32, rect: PixelBox, gain: f64) {
    if gain <= 1.0 || rect.width == 0 || rect.height == 0 {
        return;
    }

    for y in rect.y..rect.y + rect.height {
        let start = y as usize * width as usize + rect.x as usize;

        for value in &mut coverage[start..start + rect.width as usize] {
            // The saturated interior and exterior are most of the box and cannot move.
            if *value == 0 || *value == 255 {
                continue;
            }

            let scaled = 127.5 + (f64::from(*value) - 127.5) * gain;
            *value = scaled.round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_scored_candidate_wins_and_the_first_of_equals() {
        assert_eq!(pick_best(&[0.1, 0.9, 0.5]), 1);
        assert_eq!(pick_best(&[0.7, 0.2, 0.7]), 0);
        assert_eq!(pick_best(&[-3.0, -1.0, -2.0]), 1);
    }

    #[test]
    fn the_crop_is_the_photographs_share_of_the_low_resolution_grid() {
        assert_eq!(cropped_size((1024, 768)), (256, 192));
        assert_eq!(cropped_size((1024, 512)), (256, 128));
        assert_eq!(cropped_size((1024, 1)), (256, 1));
        // 256 · 333 / 1024 = 83.25.
        assert_eq!(cropped_size((333, 1024)), (83, 256));
    }

    #[test]
    fn every_positive_logit_is_covered_and_every_other_is_not() {
        let mut logit = -12.0_f32;

        while logit <= 12.0 {
            let covered = ramp(logit) >= COVERED;
            assert_eq!(covered, logit > 0.0, "logit {logit} ramped to {}", ramp(logit));
            logit += 0.001;
        }

        for logit in [0.0, -0.0, f32::MIN_POSITIVE, -f32::MIN_POSITIVE, 1e-7, -1e-7] {
            assert_eq!(ramp(logit) >= COVERED, logit > 0.0, "logit {logit}");
        }
    }

    #[test]
    fn the_ramp_saturates_outside_eight_logits() {
        assert_eq!(ramp(-8.0), 0);
        assert_eq!(ramp(-100.0), 0);
        assert_eq!(ramp(8.0), 255);
        assert_eq!(ramp(100.0), 255);
        assert_eq!(ramp(0.0), 127);
        assert_eq!(ramp(0.01), 128);
    }

    #[test]
    fn the_coverage_is_cropped_and_its_box_bounds_the_positive_logits() {
        let mut logits = vec![-10.0_f32; LOW_RES * LOW_RES];
        logits[3 * LOW_RES + 5] = 4.0;
        logits[7 * LOW_RES + 2] = 0.5;
        // Outside the crop: never seen.
        logits[100 * LOW_RES + 100] = 9.0;

        let (coverage, bounds) = coverage(&logits, 10, 10);

        assert_eq!(coverage.len(), 100);
        assert_eq!(bounds, Some(PixelBox { x: 2, y: 3, width: 4, height: 5 }));
        assert_eq!(coverage[3 * 10 + 5], ramp(4.0));

        let (_, none) = super::coverage(&vec![-1.0; LOW_RES * LOW_RES], 10, 10);
        assert_eq!(none, None, "nothing positive reported a box");
    }

    #[test]
    fn bilinear_keeps_a_constant_and_interpolates_between_samples() {
        assert_eq!(bilinear(&[77; 4], (2, 2), (5, 3)), vec![77; 15]);

        // Two samples, 0 and 200, stretched to four: centres at -0.25, 0.25, 0.75, 1.25 of the source.
        assert_eq!(bilinear(&[0, 200], (2, 1), (4, 1)), vec![0, 50, 150, 200]);
    }

    #[test]
    fn sharpening_moves_no_pixel_across_the_half_level() {
        let mut coverage: Vec<u8> = (0..=255).collect();
        let original = coverage.clone();

        sharpen(&mut coverage, 256, PixelBox { x: 0, y: 0, width: 256, height: 1 }, 127.5);

        for (before, after) in original.iter().zip(&coverage) {
            assert_eq!(*before >= COVERED, *after >= COVERED, "{before} became {after}");
        }
        // 127 and 128 sit half a level from the pivot, so they move by half the gain; one level further out saturates.
        assert_eq!((coverage[127], coverage[128]), (64, 191), "the rim was not steepened about 127.5");
        assert_eq!((coverage[126], coverage[129]), (0, 255), "the rim was not steepened");
    }

    #[test]
    fn sharpening_touches_nothing_outside_its_box_or_when_the_mask_is_shrunk() {
        let mut coverage = vec![100_u8; 16];
        sharpen(&mut coverage, 4, PixelBox { x: 1, y: 1, width: 2, height: 2 }, 4.0);

        for (index, value) in coverage.iter().enumerate() {
            let inside = matches!((index % 4, index / 4), (1..=2, 1..=2));
            assert_eq!(*value == 100, !inside, "pixel {index} is {value}");
        }

        let mut shrunk = vec![100_u8; 16];
        sharpen(&mut shrunk, 4, PixelBox { x: 0, y: 0, width: 4, height: 4 }, 0.5);
        assert_eq!(shrunk, vec![100; 16]);
    }

    #[test]
    fn a_scaled_box_is_grown_by_the_rim_and_the_slack_and_clipped() {
        let scaled = scale_bounds(PixelBox { x: 10, y: 20, width: 5, height: 5 }, (4.0, 4.0), (1024, 1024));

        // 40 - (4 + 2), 80 - 6; right 60 + 6, bottom 100 + 6.
        assert_eq!(scaled, PixelBox { x: 34, y: 74, width: 32, height: 32 });

        let clipped = scale_bounds(PixelBox { x: 0, y: 0, width: 256, height: 256 }, (4.0, 4.0), (1024, 1024));
        assert_eq!(clipped, PixelBox { x: 0, y: 0, width: 1024, height: 1024 });
    }

    #[test]
    fn the_gain_is_the_mean_scale_over_a_pixel_and_a_half() {
        assert!((gain((191.25, 191.25)) - 127.5).abs() < 1e-9);
        assert!((gain((3.0, 1.5)) - 1.5).abs() < 1e-9);
    }
}
