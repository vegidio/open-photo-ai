//! The dotted surface: a 1px `surface-dot` dot every 48px over `background`. The Settings page's sample of it draws the
//! same dot at a 16px pitch, which reads as a grid in a 52px tile where 48px would show one row.
//!
//! Shared rather than the canvas's own: the Crop/Rotate dialog draws the same surface whatever the canvas is set to.
//!
//! A dot of 1px radius sits at the centre of every 48px tile, measured from the element's origin, painted as quads.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::theme::ActiveAppTheme;

/// The canvas's pitch.
pub const CANVAS_PITCH: Pixels = px(48.0);
/// The Settings tile's pitch.
pub const SAMPLE_PITCH: Pixels = px(16.0);
/// The gradient's 1px stop: the dot's radius.
const RADIUS: f32 = 1.0;

/// The surface with a dot every `pitch`, filling its parent. Draw it under the content it is the ground for.
pub fn dotted(pitch: Pixels, cx: &App) -> impl IntoElement {
    let background = cx.theme().background;
    let dot = cx.app_theme().surface_dot;

    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.paint_quad(fill(bounds, background));
            for centre in dot_centres(bounds.size, f32::from(pitch)) {
                let origin = bounds.origin + point(px(centre.0 - RADIUS), px(centre.1 - RADIUS));
                let square = Bounds::new(origin, size(px(2.0 * RADIUS), px(2.0 * RADIUS)));
                window.paint_quad(fill(square, dot).corner_radii(px(RADIUS)));
            }
        },
    )
    .absolute()
    .size_full()
}

/// The centre of every dot that shows within a surface of `size`, relative to its origin: one per `tile`-sized tile, at
/// the tile's centre, for each tile whose dot is at least partly inside.
fn dot_centres(size: Size<Pixels>, tile: f32) -> impl Iterator<Item = (f32, f32)> {
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    // A pitch that is not positive would never pass the extent: no dots rather than an endless walk.
    let along = move |extent: f32| {
        (0..)
            .take_while(move |_| tile > 0.0)
            .map(move |n| n as f32 * tile + tile / 2.0)
            .take_while(move |c| c - RADIUS < extent)
    };

    along(height).flat_map(move |y| along(width).map(move |x| (x, y)))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, size};

    use super::dot_centres;

    #[test]
    fn a_pitch_that_is_not_positive_draws_no_dots() {
        for pitch in [0.0, -48.0, f32::NAN] {
            assert_eq!(dot_centres(size(px(100.0), px(100.0)), pitch).count(), 0, "pitch {pitch}");
        }
    }

    #[test]
    fn a_hundred_pixel_square_has_four_dots_at_the_tile_centres() {
        let dots: Vec<_> = dot_centres(size(px(100.0), px(100.0)), 48.0).collect();

        assert_eq!(dots, [(24.0, 24.0), (72.0, 24.0), (24.0, 72.0), (72.0, 72.0)]);
    }

    #[test]
    fn a_dot_cut_by_the_edge_is_still_drawn() {
        // The third column's dot spans 119-121: a 120px surface shows its left half.
        let dots: Vec<_> = dot_centres(size(px(120.0), px(48.0)), 48.0).collect();

        assert_eq!(dots, [(24.0, 24.0), (72.0, 24.0), (120.0, 24.0)]);
    }

    #[test]
    fn the_sample_pitch_puts_a_dot_every_sixteen_pixels() {
        let dots: Vec<_> = dot_centres(size(px(48.0), px(16.0)), 16.0).collect();

        assert_eq!(dots, [(8.0, 8.0), (24.0, 8.0), (40.0, 8.0)]);
    }
}
