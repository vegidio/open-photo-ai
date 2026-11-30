//! The dotted surface: a 1px `surface-dot` dot every 48px over `background`. `gui_tauri`'s `DOTTED_SURFACE` in
//! `lib/canvas.tsx`.
//!
//! Shared rather than the canvas's, as the reference's is: the Crop/Rotate dialog draws the same surface whatever the
//! canvas is set to.
//!
//! CSS draws it as `radial-gradient(var(--surface-dot) 1px, transparent 1px)` over a 48px tile, which puts a dot of 1px
//! radius at the centre of every tile, measured from the element's origin. This paints the same dots as quads from the
//! same origin, so the grid lines up with the reference's.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::theme::ActiveAppTheme;

/// `bg-size-[3rem_3rem]`.
const TILE: f32 = 48.0;
/// The gradient's 1px stop: the dot's radius.
const RADIUS: f32 = 1.0;

/// The surface, filling its parent. Draw it under the content it is the ground for.
pub fn dotted(cx: &App) -> impl IntoElement {
    let background = cx.theme().background;
    let dot = cx.app_theme().surface_dot;

    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.paint_quad(fill(bounds, background));
            for centre in dot_centres(bounds.size) {
                let origin = bounds.origin + point(px(centre.0 - RADIUS), px(centre.1 - RADIUS));
                let square = Bounds::new(origin, size(px(2.0 * RADIUS), px(2.0 * RADIUS)));
                window.paint_quad(fill(square, dot).corner_radii(px(RADIUS)));
            }
        },
    )
    .absolute()
    .size_full()
}

/// The centre of every dot that shows within a surface of `size`, relative to its origin: one per 48px tile, at the
/// tile's centre, for each tile whose dot is at least partly inside.
fn dot_centres(size: Size<Pixels>) -> impl Iterator<Item = (f32, f32)> {
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    let along = |extent: f32| (0..).map(|n| n as f32 * TILE + TILE / 2.0).take_while(move |c| c - RADIUS < extent);

    along(height).flat_map(move |y| along(width).map(move |x| (x, y)))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, size};

    use super::dot_centres;

    #[test]
    fn a_hundred_pixel_square_has_four_dots_at_the_tile_centres() {
        let dots: Vec<_> = dot_centres(size(px(100.0), px(100.0))).collect();

        assert_eq!(dots, [(24.0, 24.0), (72.0, 24.0), (24.0, 72.0), (72.0, 72.0)]);
    }

    #[test]
    fn a_dot_cut_by_the_edge_is_still_drawn() {
        // The third column's dot spans 119-121: a 120px surface shows its left half.
        let dots: Vec<_> = dot_centres(size(px(120.0), px(48.0))).collect();

        assert_eq!(dots, [(24.0, 24.0), (72.0, 24.0), (120.0, 24.0)]);
    }
}
