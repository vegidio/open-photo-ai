//! The brush: a stroke rasterised into a mask's coverage, GPUI-free.
//!
//! A stroke is a polyline of points in the photograph's own pixels. Each segment is a capsule (every point within the
//! radius of the segment), so a pointer that moves fast still leaves no gaps, and a press without movement is one
//! disc. The radius is the brush's on-screen size divided by the screen pixels each photograph pixel is drawn at, so
//! the brush is the same size on screen at any magnification; framing has no scale, so it is the same whatever the
//! photograph's turn.
//!
//! The edge has one photograph pixel of anti-aliasing: a pixel whose centre is `d` from the segment is covered
//! `clamp(r + 0.5 - d, 0, 1)`. So the half-coverage line, which is where a mask counts as covered, is the radius itself.
//! Erasing along a painted path uncovers all of it: the rim it painted under half coverage stays under it.

use image::GrayImage;

use super::{Mode, Region};

/// The part of a `width × height` mask a segment from `from` to `to` of `radius` can touch: its bounding box, grown by
/// the anti-aliased pixel and clipped to the mask. `None` where it misses the mask.
pub fn bounds(from: (f64, f64), to: (f64, f64), radius: f64, (width, height): (u32, u32)) -> Option<Region> {
    if !(radius.is_finite() && radius > 0.0) {
        return None;
    }
    let reach = radius + 1.0;
    let left = (from.0.min(to.0) - reach).floor().max(0.0);
    let top = (from.1.min(to.1) - reach).floor().max(0.0);
    let right = (from.0.max(to.0) + reach).ceil().min(f64::from(width));
    let bottom = (from.1.max(to.1) + reach).ceil().min(f64::from(height));
    if !(left < right && top < bottom) {
        return None;
    }
    Some(Region { left: left as u32, top: top as u32, right: right as u32, bottom: bottom as u32 })
}

/// Paints (or erases) the segment from `from` to `to` at `radius` into `coverage`, visiting only its clipped bounding
/// box. Answers the box it visited, or `None` where the segment misses the mask.
///
/// Paint keeps the larger of the coverage there and the brush's, so stroking over a painted area never lightens it;
/// Erase keeps the smaller of the coverage and the brush's complement.
pub fn stroke(coverage: &mut GrayImage, from: (f64, f64), to: (f64, f64), radius: f64, mode: Mode) -> Option<Region> {
    let region = bounds(from, to, radius, coverage.dimensions())?;
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length_squared = dx * dx + dy * dy;
    let width = coverage.width() as usize;
    let raw: &mut [u8] = coverage.as_mut();

    for y in region.top..region.bottom {
        let py = f64::from(y) + 0.5;
        let row = &mut raw[y as usize * width..(y as usize + 1) * width];
        for x in region.left..region.right {
            let px = f64::from(x) + 0.5;
            // The distance from the pixel's centre to the nearest point of the segment.
            let along = if length_squared > 0.0 {
                (((px - from.0) * dx + (py - from.1) * dy) / length_squared).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (nx, ny) = (from.0 + along * dx - px, from.1 + along * dy - py);
            let distance = (nx * nx + ny * ny).sqrt();
            let brush = ((radius + 0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u8;
            if brush == 0 {
                continue;
            }
            let value = &mut row[x as usize];
            *value = match mode {
                Mode::Paint => (*value).max(brush),
                Mode::Erase => (*value).min(255 - brush),
            };
        }
    }
    Some(region)
}

/// The brush's radius in the photograph's pixels: half its on-screen `size`, over the screen pixels each photograph
/// pixel is drawn at.
pub fn radius(size: f32, screen_per_photo: f64) -> f64 {
    if screen_per_photo <= 0.0 || !screen_per_photo.is_finite() {
        return 0.0;
    }
    f64::from(size) / 2.0 / screen_per_photo
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covered(coverage: &GrayImage) -> usize {
        coverage.as_raw().iter().filter(|value| **value >= 128).count()
    }

    #[test]
    fn a_segment_drawn_as_many_events_leaves_no_gaps() {
        let mut coverage = GrayImage::new(400, 100);
        let radius = 3.0;
        // Events far apart: forty pixels between pointer positions, ten times the brush's radius.
        let points: Vec<(f64, f64)> = (0..=8).map(|step| (20.0 + f64::from(step) * 40.0, 50.0)).collect();
        for pair in points.windows(2) {
            stroke(&mut coverage, pair[0], pair[1], radius, Mode::Paint);
        }
        for x in 20..340 {
            assert!(coverage.get_pixel(x, 50).0[0] >= 128, "a gap at x = {x}");
        }
    }

    #[test]
    fn paint_then_erase_along_one_path_empties_it() {
        let mut coverage = GrayImage::new(200, 200);
        let path = [(30.0, 40.0), (120.0, 90.0), (170.0, 160.0)];
        for pair in path.windows(2) {
            stroke(&mut coverage, pair[0], pair[1], 9.5, Mode::Paint);
        }
        assert!(covered(&coverage) > 1_000);
        for pair in path.windows(2) {
            stroke(&mut coverage, pair[0], pair[1], 9.5, Mode::Erase);
        }
        // Nothing is left covered. The anti-aliased rim keeps what it was painted at below half coverage, which is
        // under the line a mask counts, draws and exports at.
        assert_eq!(covered(&coverage), 0, "erasing the same path left coverage behind");
    }

    #[test]
    fn the_covered_width_is_twice_the_radius() {
        for radius in [2.0, 5.5, 20.0] {
            let mut coverage = GrayImage::new(200, 200);
            stroke(&mut coverage, (20.0, 100.0), (180.0, 100.0), radius, Mode::Paint);
            let across = (0..200).filter(|y| coverage.get_pixel(100, *y).0[0] >= 128).count() as f64;
            assert!((across - 2.0 * radius).abs() <= 1.0, "radius {radius} covered {across} pixels across");
        }
    }

    #[test]
    fn nothing_outside_the_box_changes() {
        let mut coverage = GrayImage::from_pixel(300, 300, image::Luma([77]));
        let before = coverage.clone();
        let region = stroke(&mut coverage, (100.0, 120.0), (160.0, 140.0), 12.0, Mode::Paint).expect("on the mask");
        for (x, y, pixel) in coverage.enumerate_pixels() {
            if !region.contains(x, y) {
                assert_eq!(pixel, before.get_pixel(x, y), "({x}, {y}) is outside {region:?} and changed");
            }
        }
        assert!(coverage != before);
    }

    #[test]
    fn a_press_without_movement_makes_one_disc() {
        let mut coverage = GrayImage::new(100, 100);
        stroke(&mut coverage, (50.0, 50.0), (50.0, 50.0), 10.0, Mode::Paint);
        let area = covered(&coverage) as f64;
        let disc = std::f64::consts::PI * 100.0;
        assert!((area - disc).abs() / disc < 0.05, "a press covered {area} pixels, a disc is {disc}");
        // Round: as far across as down.
        let across = (0..100).filter(|x| coverage.get_pixel(*x, 50).0[0] >= 128).count();
        let down = (0..100).filter(|y| coverage.get_pixel(50, *y).0[0] >= 128).count();
        assert_eq!(across, down);
    }

    #[test]
    fn a_stroke_off_the_mask_touches_nothing() {
        let mut coverage = GrayImage::new(50, 50);
        assert_eq!(stroke(&mut coverage, (-100.0, -100.0), (-60.0, -80.0), 5.0, Mode::Paint), None);
        assert!(coverage.as_raw().iter().all(|value| *value == 0));
    }

    #[test]
    fn the_radius_is_half_the_screen_size_over_the_magnification() {
        assert!((radius(40.0, 1.0) - 20.0).abs() < 1e-9);
        assert!((radius(40.0, 2.0) - 10.0).abs() < 1e-9, "zooming in did not shrink the brush on the photograph");
        assert_eq!(radius(40.0, 0.0), 0.0);
    }
}
