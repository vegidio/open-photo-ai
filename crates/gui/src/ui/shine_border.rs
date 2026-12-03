//! A shine travelling around the border of whatever it is placed over: `gui_tauri`'s `components/ui/shine-border.tsx`.
//!
//! Raw GPUI, the one control here that is. Kit has no styled component for it and no base primitive (a border is a
//! single colour in both, with no gradient along it), and GPUI's `drag_over` can only swap that colour. So the ring is
//! painted here, segment by segment, each in the colour the reference's CSS gives that point of it.
//!
//! The reference draws a radial gradient (`transparent, transparent, <colours>, transparent, transparent`) sized to
//! 300% of the box, masks it to the ring the box's padding leaves, and walks `background-position` from `0% 0%` to
//! `100% 100%` and back once per cycle, linearly. In coordinates where the box is the unit square, that puts the
//! gradient's centre at `(c, c)` with `c = 1.5 - 2p` for position `p`, and its ray (CSS's `farthest-corner` ellipse of a
//! box 3 units across) is `1.5√2` long, so a point's place along the gradient is its distance from the centre over
//! that. [`color_at`] is that arithmetic; [`position`] is the keyframes.

use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, PI, SQRT_2};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;

/// How many pixels of a straight edge one segment covers. The colour changes little over this, and it keeps a full
/// canvas's ring to about a thousand quads a frame.
const STEP: f32 = 3.0;

/// How many pieces each rounded corner is painted in.
const CORNER_PIECES: usize = 6;

/// The ring, on the edge of its parent, which must be positioned. Decorative: it takes no pointer and no focus.
#[derive(IntoElement)]
pub struct ShineBorder {
    width: Pixels,
    radius: Pixels,
    duration: Duration,
    colors: [Hsla; 2],
    /// When the shine started, which is where its cycle is measured from.
    started: Instant,
}

impl ShineBorder {
    /// A shine of `colors`, in the order the gradient runs through them, that started at `started`.
    pub fn new(colors: [Hsla; 2], started: Instant) -> Self {
        Self { width: px(1.0), radius: px(0.0), duration: Duration::from_secs(14), colors, started }
    }

    /// The ring's thickness: the reference's `borderWidth`.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// The radius of the box it runs around, which the reference inherits from its parent.
    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// How long one cycle, there and back, takes: the reference's `duration`.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }
}

impl RenderOnce for ShineBorder {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                // `motion-safe:` in the reference: with less motion asked for, the ring holds its first frame.
                let still = cx.reduce_motion();
                let at = if still { 0.0 } else { position(self.started.elapsed(), self.duration) };
                for (piece, (u, v)) in ring(bounds, self.radius, self.width).iter() {
                    let Some(color) = color_at(*u, *v, at, self.colors) else { continue };
                    match piece {
                        Piece::Quad(quad) => window.paint_quad(fill(*quad, color)),
                        Piece::Path(path) => window.paint_path(path.clone(), color),
                    }
                }
                if !still {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .size_full()
    }
}

/// A piece of the ring ready to paint, in window coordinates: a straight edge's quad, or a corner's stroked path.
enum Piece {
    Quad(Bounds<Pixels>),
    Path(Path),
}

/// What the ring is made of, keyed by where it is drawn and its shape.
type Ring = ((Bounds<Pixels>, Pixels, Pixels), Rc<[(Piece, (f32, f32))]>);

thread_local! {
    /// The ring drawn last. Only its colours change from one frame to the next, so the pieces (about a thousand quads on
    /// a canvas-sized box, and 24 tessellated corner paths) are made again only when the box moves or changes size.
    /// One entry: a window draws one shine at a time.
    static RING: RefCell<Option<Ring>> = const { RefCell::new(None) };
}

/// The pieces of the ring around `bounds`, made once per place and shape and reused while those hold.
fn ring(bounds: Bounds<Pixels>, radius: Pixels, width: Pixels) -> Rc<[(Piece, (f32, f32))]> {
    let key = (bounds, radius, width);
    RING.with_borrow_mut(|ring| {
        if let Some((cached, pieces)) = ring.as_ref()
            && *cached == key
        {
            return pieces.clone();
        }
        let pieces: Rc<[_]> = segments(bounds.size, radius, width)
            .into_iter()
            .filter_map(|(segment, centre)| {
                let piece = match segment {
                    Segment::Quad(quad) => Piece::Quad(quad + bounds.origin),
                    Segment::Arc { from, to, radius } => {
                        let mut path = PathBuilder::stroke(width);
                        path.move_to(from + bounds.origin);
                        path.arc_to(point(radius, radius), px(0.0), false, true, to + bounds.origin);
                        Piece::Path(path.build().ok()?)
                    }
                };
                Some((piece, centre))
            })
            .collect();
        *ring = Some((key, pieces.clone()));
        pieces
    })
}

/// Where the gradient is in its cycle after `elapsed`: `background-position` as a fraction, 0 to 1 and back.
pub fn position(elapsed: Duration, duration: Duration) -> f32 {
    if duration.is_zero() {
        return 0.0;
    }
    let phase = (elapsed.as_secs_f64() % duration.as_secs_f64() / duration.as_secs_f64()) as f32;
    if phase < 0.5 { phase * 2.0 } else { 2.0 - phase * 2.0 }
}

/// The colour the shine gives the point `(u, v)` of the box, in fractions of its width and height, with the gradient
/// at `at`, or `None` where it is transparent.
///
/// The stops are evenly spaced: transparent to 0.2, the first colour fading in to 0.4, blending into the second to 0.6,
/// that fading out to 0.8. CSS interpolates premultiplied, so a fade keeps its colour and changes only its alpha.
pub fn color_at(u: f32, v: f32, at: f32, [first, second]: [Hsla; 2]) -> Option<Hsla> {
    let centre = 1.5 - 2.0 * at;
    let along = (u - centre).hypot(v - centre) / (1.5 * SQRT_2);

    let (color, alpha) = match along {
        t if t <= 0.2 || t >= 0.8 => return None,
        t if t < 0.4 => (Rgba::from(first), (t - 0.2) / 0.2),
        t if t <= 0.6 => (mix(first.into(), second.into(), (t - 0.4) / 0.2), 1.0),
        t => (Rgba::from(second), (0.8 - t) / 0.2),
    };
    Some(Hsla::from(Rgba { a: color.a * alpha, ..color }))
}

/// `from` and `to` mixed in sRGB, `amount` of the way to `to`.
fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let lerp = |a: f32, b: f32| a + (b - a) * amount;
    Rgba { r: lerp(from.r, to.r), g: lerp(from.g, to.g), b: lerp(from.b, to.b), a: lerp(from.a, to.a) }
}

/// One piece of the ring, relative to the box's origin.
#[derive(Debug, Clone, PartialEq)]
pub enum Segment {
    /// A piece of a straight edge.
    Quad(Bounds<Pixels>),
    /// A piece of a rounded corner, as a stroke along the ring's centre line.
    Arc { from: Point<Pixels>, to: Point<Pixels>, radius: Pixels },
}

/// The ring around a box of `area` with corners of `radius`, `width` thick, in pieces, each with the point of the box
/// (in fractions of its width and height) its colour is taken from.
pub fn segments(area: Size<Pixels>, radius: Pixels, width: Pixels) -> Vec<(Segment, (f32, f32))> {
    let (w, h) = (f32::from(area.width), f32::from(area.height));
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let thick = f32::from(width);
    let r = f32::from(radius).min(w / 2.0).min(h / 2.0).max(thick);
    let at = |x: f32, y: f32| (x / w, y / h);
    let mut pieces = Vec::new();

    // The four straight edges, between the corners.
    let mut edge = |from: f32, to: f32, quad: &dyn Fn(f32, f32) -> (Bounds<Pixels>, (f32, f32))| {
        let mut start = from;
        while start < to {
            let end = (start + STEP).min(to);
            let (bounds, centre) = quad(start, end);
            pieces.push((Segment::Quad(bounds), centre));
            start = end;
        }
    };
    let bounds =
        |x: f32, y: f32, width: f32, height: f32| Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
    edge(r, w - r, &|a, b| (bounds(a, 0.0, b - a, thick), at((a + b) / 2.0, thick / 2.0)));
    edge(r, w - r, &|a, b| (bounds(a, h - thick, b - a, thick), at((a + b) / 2.0, h - thick / 2.0)));
    edge(r, h - r, &|a, b| (bounds(0.0, a, thick, b - a), at(thick / 2.0, (a + b) / 2.0)));
    edge(r, h - r, &|a, b| (bounds(w - thick, a, thick, b - a), at(w - thick / 2.0, (a + b) / 2.0)));

    // The four corners, along the ring's centre line, clockwise in screen coordinates (y down).
    let centre_line = r - thick / 2.0;
    for (cx, cy, start) in [(r, r, PI), (w - r, r, 3.0 * FRAC_PI_2), (w - r, h - r, 0.0), (r, h - r, FRAC_PI_2)] {
        let on_arc = |angle: f32| (cx + centre_line * angle.cos(), cy + centre_line * angle.sin());
        for piece in 0..CORNER_PIECES {
            let step = FRAC_PI_2 / CORNER_PIECES as f32;
            let (a, b) = (start + step * piece as f32, start + step * (piece + 1) as f32);
            let ((fx, fy), (tx, ty), (mx, my)) = (on_arc(a), on_arc(b), on_arc((a + b) / 2.0));
            pieces.push((
                Segment::Arc { from: point(px(fx), px(fy)), to: point(px(tx), px(ty)), radius: px(centre_line) },
                at(mx, my),
            ));
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{Hsla, Rgba, px, rgb, size};

    use super::{Segment, color_at, position, segments};

    const GREEN: u32 = 0x4ade80;
    const CYAN: u32 = 0x22d3ee;

    fn colors() -> [Hsla; 2] {
        [rgb(GREEN).into(), rgb(CYAN).into()]
    }

    fn rgba(color: Option<Hsla>) -> Option<(u8, u8, u8, u8)> {
        color.map(|color| {
            let Rgba { r, g, b, a } = color.into();
            let byte = |c: f32| (c * 255.0).round() as u8;
            (byte(r), byte(g), byte(b), byte(a))
        })
    }

    #[test]
    fn the_cycle_goes_out_and_back_linearly() {
        let cycle = Duration::from_secs(5);
        let at = |millis| position(Duration::from_millis(millis), cycle);

        assert_eq!(at(0), 0.0);
        assert_eq!(at(1250), 0.5);
        assert_eq!(at(2500), 1.0);
        assert_eq!(at(3750), 0.5);
        assert_eq!(at(5000), 0.0, "a cycle does not wrap back to where it started");
        assert_eq!(position(Duration::from_secs(3), Duration::ZERO), 0.0);
    }

    #[test]
    fn the_gradient_is_transparent_at_its_ends_and_runs_through_both_colours_between() {
        // At position 0 the centre is at (1.5, 1.5) and the ray is 1.5√2, so the point (a, a) sits (1.5 - a) / 1.5 of
        // the way along the gradient: `along(t)` is the `a` that sits at `t`.
        let along = |t: f32| 1.5 - 1.5 * t;
        assert_eq!(rgba(color_at(along(0.4), along(0.4), 0.0, colors())), Some((0x4a, 0xde, 0x80, 255)));
        assert_eq!(rgba(color_at(along(0.6), along(0.6), 0.0, colors())), Some((0x22, 0xd3, 0xee, 255)));

        // Halfway through a fade the colour is the stop's own, at half its alpha.
        assert_eq!(rgba(color_at(along(0.3), along(0.3), 0.0, colors())), Some((0x4a, 0xde, 0x80, 128)));
        assert_eq!(rgba(color_at(along(0.7), along(0.7), 0.0, colors())), Some((0x22, 0xd3, 0xee, 128)));

        // Before the first colour and after the second, nothing.
        assert_eq!(color_at(1.5, 1.5, 0.0, colors()), None);
        assert_eq!(color_at(along(0.9), along(0.9), 0.0, colors()), None);
    }

    #[test]
    fn halfway_through_the_cycle_the_corners_glow_and_the_edges_barely_do() {
        // At position 0.5 the centre is the box's own, and no point of it is further than 0.707 from it: only the fade
        // into the first colour reaches the ring, brightest at the corners.
        let corner = rgba(color_at(0.0, 0.0, 0.5, colors())).expect("a corner is lit");
        let edge = rgba(color_at(0.5, 0.0, 0.5, colors())).expect("an edge's middle is lit, faintly");

        assert_eq!((corner.0, corner.1, corner.2), (0x4a, 0xde, 0x80));
        assert!(corner.3 > 160 && edge.3 < 60, "corner alpha {}, edge alpha {}", corner.3, edge.3);
    }

    #[test]
    fn the_ring_covers_every_edge_inside_the_box_and_rounds_each_corner() {
        let ring = segments(size(px(100.0), px(60.0)), px(12.0), px(2.0));
        let quads: Vec<_> = ring
            .iter()
            .filter_map(|(segment, _)| match segment {
                Segment::Quad(quad) => Some(*quad),
                Segment::Arc { .. } => None,
            })
            .collect();
        let arcs = ring.iter().filter(|(segment, _)| matches!(segment, Segment::Arc { .. })).count();

        // Straight runs of 76 and 36px, twice each, all 2px thick.
        let length: f32 = quads.iter().map(|quad| f32::from(quad.size.width) * f32::from(quad.size.height) / 2.0).sum();
        assert_eq!(length, 2.0 * 76.0 + 2.0 * 36.0);
        assert!(quads.iter().all(|quad| quad.size.width == px(2.0) || quad.size.height == px(2.0)));
        assert!(quads.iter().all(|quad| quad.left() >= px(0.0) && quad.right() <= px(100.0)));
        assert!(quads.iter().all(|quad| quad.top() >= px(0.0) && quad.bottom() <= px(60.0)));
        assert_eq!(arcs, 4 * super::CORNER_PIECES);

        // Every piece takes its colour from a point inside the box.
        assert!(ring.iter().all(|(_, (u, v))| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v)));
    }

    #[test]
    fn an_empty_box_has_no_ring() {
        assert!(segments(size(px(0.0), px(60.0)), px(12.0), px(2.0)).is_empty());
    }
}
