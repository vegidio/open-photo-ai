//! The drawing of the model, in window pixels: what the cropper animates while the [`Model`](super::geometry::Model)
//! itself jumps at once (design D1).
//!
//! Window pixels rather than the model's own: the rectangle's model coordinates are in the turned extent, and a turn
//! changes the extent, so halfway through a quarter turn there is no model space in which both ends are rectangles.
//! The window is stable across the turn, and it is what `gui_tauri` interpolates too: CSS translates and the stencil's
//! `left/top/width/height`.
//!
//! **No shear, by construction.** The drawn linear map is always composed from interpolated scalars, as
//! `rotate(degrees) · scale(sx, sy)`, so the mirror is applied in the photograph's own frame, which is the order
//! `Model::to_turned` uses. A matrix is never interpolated: that is what shears the photograph mid-turn in WebKit.

use gpui_kit::base::motion::Interpolate;
use gpui_kit::{Bounds, Pixels};

/// Where and how the photograph and the rectangle are drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// The photograph's whole turn, clockwise, *unwrapped*: the previous drawn angle plus the delta each change
    /// applied, so a reset from 90 runs back to 0 and a quarter turn from 350 runs on to 360.
    pub degrees: f64,
    /// The mirror scales, each in -1..=1: -1 mirrored, 1 not. Interpolated per axis, so a mirror passes through 0.
    pub mirror: (f64, f64),
    /// The photograph's centre, in window pixels.
    pub centre: (f64, f64),
    /// Window pixels per photograph pixel: the fit times the zoom.
    pub scale: f64,
    /// The rectangle's window bounds.
    pub rect: Bounds<Pixels>,
}

impl Pose {
    /// The linear map the photograph is drawn through, about its centre and at unit scale: `rotate(degrees) ·
    /// scale(sx, sy)`, mirrored in the photograph's own frame and then turned clockwise (y pointing down). In the
    /// `[[a, b], [c, d]]` form `rust_sak::image::transform` takes.
    pub fn linear_map(&self) -> [[f64; 2]; 2] {
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        let (sx, sy) = self.mirror;
        [[cos * sx, -sin * sy], [sin * sx, cos * sy]]
    }
}

impl Interpolate for Pose {
    fn interpolate(&self, target: &Self, progress: f32) -> Self {
        // The ends exactly, so a finished motion lands on the model's drawing rather than a rounding away from it.
        if progress <= 0.0 {
            return *self;
        }
        if progress >= 1.0 {
            return *target;
        }
        let t = f64::from(progress);
        let lerp = |from: f64, to: f64| (to - from).mul_add(t, from);
        Self {
            degrees: lerp(self.degrees, target.degrees),
            mirror: (lerp(self.mirror.0, target.mirror.0), lerp(self.mirror.1, target.mirror.1)),
            centre: (lerp(self.centre.0, target.centre.0), lerp(self.centre.1, target.centre.1)),
            scale: lerp(self.scale, target.scale),
            rect: self.rect.interpolate(&target.rect, progress),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::motion::Interpolate;
    use gpui_kit::{Bounds, point, px, size};

    use super::Pose;

    fn pose(degrees: f64, mirror: (f64, f64)) -> Pose {
        Pose {
            degrees,
            mirror,
            centre: (400.0, 300.0),
            scale: 0.5,
            rect: Bounds::new(point(px(100.0), px(50.0)), size(px(600.0), px(400.0))),
        }
    }

    #[test]
    fn the_ends_are_exact() {
        let from = pose(12.345, (1.0, -1.0));
        let to = Pose { centre: (401.7, 299.9), scale: 0.3333, ..pose(90.0, (-1.0, 1.0)) };
        assert_eq!(from.interpolate(&to, 0.0), from);
        assert_eq!(from.interpolate(&to, 1.0), to);
    }

    #[test]
    fn the_angle_runs_the_way_it_was_given() {
        // The pose interpolates the unwrapped angle as it stands: 90 to 0 passes 45, 350 to 360 passes 355.
        assert_eq!(pose(90.0, (1.0, 1.0)).interpolate(&pose(0.0, (1.0, 1.0)), 0.5).degrees, 45.0);
        assert_eq!(pose(350.0, (1.0, 1.0)).interpolate(&pose(360.0, (1.0, 1.0)), 0.5).degrees, 355.0);
    }

    #[test]
    fn a_mirror_passes_through_zero() {
        let halfway = pose(0.0, (1.0, 1.0)).interpolate(&pose(0.0, (-1.0, 1.0)), 0.5);
        assert_eq!(halfway.mirror, (0.0, 1.0));
        assert_eq!(halfway.linear_map(), [[0.0, -0.0], [0.0, 1.0]]);
    }

    #[test]
    fn the_map_is_a_turn_of_a_mirror() {
        // Mirrored left to right and turned a quarter: the photograph's right edge (1, 0) is mirrored to (-1, 0),
        // then turned clockwise to (0, -1), the top.
        let [[a, _], [c, _]] = pose(90.0, (-1.0, 1.0)).linear_map();
        assert!((a - 0.0).abs() < 1e-12 && (c + 1.0).abs() < 1e-12, "({a}, {c})");
    }

    #[test]
    fn halfway_through_a_turn_with_both_mirrors_on_nothing_shears() {
        let from = pose(0.0, (-1.0, -1.0));
        let to = pose(90.0, (-1.0, -1.0));
        for progress in [0.25, 0.5, 0.75] {
            let [[a, b], [c, d]] = from.interpolate(&to, progress).linear_map();
            // Orthogonal columns of equal length: a turn and a uniform mirror, never a parallelogram.
            let dot = a.mul_add(b, c * d);
            assert!(dot.abs() < 1e-12, "the columns are not orthogonal at {progress}: {dot}");
            assert!((a.hypot(c) - b.hypot(d)).abs() < 1e-12, "the axes were scaled unequally at {progress}");
        }
    }
}
