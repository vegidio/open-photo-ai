//! The hover outline's shape: a [`Silhouette`] traced into closed rings in the framed picture's pixels. GPUI-free.
//!
//! 1. The silhouette is rendered at the **trace size**: the photograph scaled so its longer side is [`TRACE_SIDE`], or
//!    its own size where that is smaller. The model's own grid is 256, so 1024 loses nothing, and the render costs
//!    about a megapixel.
//! 2. Marching squares at the covered level ([`LEVEL`]) gives closed rings, holes included. Every ring keeps the
//!    covered side on the same hand, so an outer edge and a hole wind opposite ways and a nonzero fill leaves the hole
//!    empty.
//! 3. Each ring is simplified with Douglas–Peucker at [`TOLERANCE`] trace pixels.
//! 4. The rings are scaled to the photograph's pixels and mapped through [`Framing::to_framed`], so zoom and pan move
//!    them at paint time without tracing again.
//!
//! Local rather than a crate's: `contour` or `imageproc` would bring a dependency for one function, and a screen
//! outline is no infrastructure for `rust-sak`.

use std::collections::HashMap;

use image::GrayImage;
use opai::Silhouette;

use crate::images::crop::Framing;

/// The trace size's longer side, in pixels.
pub const TRACE_SIDE: u32 = 1024;

/// The coverage at and above which a pixel is covered: the line the mask counts at.
pub const LEVEL: u8 = opai::Mask::COVERED;

/// How far, in trace pixels, simplification may move the edge.
pub const TOLERANCE: f64 = 0.5;

/// A closed ring of points, its last point joined back to its first.
pub type Ring = Vec<(f64, f64)>;

/// A traced outline, in the framed picture's pixels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    pub rings: Vec<Ring>,
}

impl Outline {
    /// Whether it outlines nothing.
    pub fn is_empty(&self) -> bool {
        self.rings.is_empty()
    }

    /// The box around every ring, as `(left, top, right, bottom)`, or `None` for an empty outline.
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let mut points = self.rings.iter().flatten();
        let &(x, y) = points.next()?;
        Some(points.fold((x, y, x, y), |(left, top, right, bottom), &(x, y)| {
            (left.min(x), top.min(y), right.max(x), bottom.max(y))
        }))
    }

    /// How many vertices its rings hold together.
    #[cfg(test)]
    pub fn vertices(&self) -> usize {
        self.rings.iter().map(Vec::len).sum()
    }
}

/// The size a `photo`-sized photograph's silhouette is traced at: its longer side [`TRACE_SIDE`], or its own size where
/// that is smaller.
pub fn trace_size((width, height): (u32, u32)) -> (u32, u32) {
    let longer = width.max(height);
    if longer <= TRACE_SIDE || longer == 0 {
        return (width, height);
    }
    let scale = f64::from(TRACE_SIDE) / f64::from(longer);
    let side = |value: u32| ((f64::from(value) * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// `silhouette`'s outline, traced and drawn through `framing`.
pub fn outline(silhouette: &Silhouette, framing: Framing) -> Outline {
    if silhouette.is_empty() {
        return Outline::default();
    }
    let photo = (silhouette.width(), silhouette.height());
    let (width, height) = trace_size(photo);
    outline_of(&silhouette.render(width, height), photo, framing)
}

/// The outline of `coverage`, a `photo`-sized photograph's coverage at some trace size, drawn through `framing`.
pub fn outline_of(coverage: &GrayImage, photo: (u32, u32), framing: Framing) -> Outline {
    let (width, height) = coverage.dimensions();
    if width == 0 || height == 0 {
        return Outline::default();
    }
    let scale = (f64::from(photo.0) / f64::from(width), f64::from(photo.1) / f64::from(height));
    let rings = rings(coverage)
        .iter()
        .map(|ring| simplify(ring, TOLERANCE))
        .filter(|ring| ring.len() >= 3)
        .map(|ring| ring.into_iter().map(|(x, y)| framing.to_framed((x * scale.0, y * scale.1))).collect())
        .collect();
    Outline { rings }
}

/// Where a crossing lies: on the horizontal edge from sample `(i, j)` to `(i + 1, j)`, or the vertical one from `(i, j)`
/// to `(i, j + 1)`. Each is shared by the two cells on either side of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Edge {
    Across(i32, i32),
    Down(i32, i32),
}

/// The closed rings along `coverage`'s [`LEVEL`] contour, in its pixels, a pixel's sample at its centre.
///
/// Outside the image is uncovered, so every ring closes. The cells' corners are walked clockwise (on screen, y down),
/// and each segment runs from the edge where that walk enters the covered side to the edge where it leaves: the covered
/// side is always on the same hand, so outer edges and holes wind opposite ways. A saddle is joined where its centre,
/// the mean of its corners, is covered.
pub fn rings(coverage: &GrayImage) -> Vec<Ring> {
    let (width, height) = (coverage.width() as i32, coverage.height() as i32);
    let raw = coverage.as_raw();
    let sample = |i: i32, j: i32| -> f64 {
        if i < 0 || j < 0 || i >= width || j >= height {
            0.0
        } else {
            f64::from(raw[(j * width + i) as usize])
        }
    };
    let level = f64::from(LEVEL) - 0.5;
    let inside = |value: f64| value > level;

    // A segment's start crossing, keyed by where it lies, to its end crossing.
    let mut next: HashMap<Edge, (Edge, (f64, f64))> = HashMap::new();
    for j in -1..height {
        for i in -1..width {
            // Clockwise: top left, top right, bottom right, bottom left.
            let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            let values = corners.map(|(x, y)| sample(x, y));
            let covered = values.map(inside);
            if covered.iter().all(|&c| c) || covered.iter().all(|&c| !c) {
                continue;
            }
            // The edges in the same clockwise order: top, right, bottom, left.
            let edges = [Edge::Across(i, j), Edge::Down(i + 1, j), Edge::Across(i, j + 1), Edge::Down(i, j)];
            // Each crossing: its edge, where it lies, and whether the walk enters the covered side there.
            let crossings: Vec<(Edge, (f64, f64), bool)> = (0..4)
                .filter(|&k| covered[k] != covered[(k + 1) % 4])
                .map(|k| {
                    let (a, b) = (k, (k + 1) % 4);
                    let t = (level - values[a]) / (values[b] - values[a]);
                    let (ax, ay) = (f64::from(corners[a].0) + 0.5, f64::from(corners[a].1) + 0.5);
                    let (bx, by) = (f64::from(corners[b].0) + 0.5, f64::from(corners[b].1) + 0.5);
                    (edges[k], (ax + (bx - ax) * t, ay + (by - ay) * t), covered[b])
                })
                .collect();
            let joined = crossings.len() == 4 && inside(values.iter().sum::<f64>() / 4.0);
            let count = crossings.len();
            for (at, &(edge, point, enters)) in crossings.iter().enumerate() {
                if !enters {
                    continue;
                }
                // An entry pairs with the exit after it, clockwise; at a joined saddle, with the one before it.
                let exit = if joined { (at + count - 1) % count } else { (at + 1) % count };
                next.insert(edge, (crossings[exit].0, point));
            }
        }
    }

    let mut rings = Vec::new();
    while let Some(&start) = next.keys().next() {
        let mut ring = Vec::new();
        let mut at = start;
        while let Some((to, point)) = next.remove(&at) {
            ring.push(point);
            at = to;
            if at == start {
                break;
            }
        }
        if ring.len() >= 3 {
            rings.push(ring);
        }
    }
    rings
}

/// `ring` simplified with Douglas–Peucker: no point of `ring` is further than `tolerance` from the result. The ring is
/// split at its first point and the point furthest from it, and each half simplified as a polyline.
pub fn simplify(ring: &Ring, tolerance: f64) -> Ring {
    if ring.len() <= 3 {
        return ring.clone();
    }
    let first = ring[0];
    let far = (1..ring.len())
        .max_by(|&a, &b| distance2(ring[a], first).total_cmp(&distance2(ring[b], first)))
        .unwrap_or(1);
    let mut closed = ring.clone();
    closed.push(first);
    let mut keep = vec![false; closed.len()];
    keep[0] = true;
    keep[far] = true;
    keep[closed.len() - 1] = true;
    peucker(&closed, 0, far, tolerance, &mut keep);
    peucker(&closed, far, closed.len() - 1, tolerance, &mut keep);
    // The closing point repeats the first.
    closed.pop();
    closed.into_iter().zip(keep).filter(|(_, keep)| *keep).map(|(point, _)| point).collect()
}

/// Marks in `keep` the points of `points[from..=to]` that Douglas–Peucker keeps at `tolerance`.
fn peucker(points: &[(f64, f64)], from: usize, to: usize, tolerance: f64, keep: &mut [bool]) {
    // A stack rather than recursion: a long ring would otherwise recurse once per point.
    let mut spans = vec![(from, to)];
    while let Some((from, to)) = spans.pop() {
        if to <= from + 1 {
            continue;
        }
        let (worst, distance) = (from + 1..to)
            .map(|at| (at, to_segment(points[at], points[from], points[to])))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("a span with a point inside");
        if distance > tolerance {
            keep[worst] = true;
            spans.push((from, worst));
            spans.push((worst, to));
        }
    }
}

fn distance2(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

/// How far `point` is from the segment from `a` to `b`.
pub fn to_segment(point: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    if length2 == 0.0 {
        return distance2(point, a).sqrt();
    }
    let t = (((point.0 - a.0) * dx + (point.1 - a.1) * dy) / length2).clamp(0.0, 1.0);
    distance2(point, (a.0 + t * dx, a.1 + t * dy)).sqrt()
}

/// The ring's signed area by the shoelace formula: positive for one winding, negative for the other.
#[cfg(test)]
pub fn signed_area(ring: &Ring) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
}

/// A silhouette for the tests, whose low-resolution coverage is `low` (row-major at `low_size`) over a `photo`-sized
/// photograph. Built through its serialized form, as `opai` keeps its constructor to itself.
#[cfg(test)]
pub fn test_silhouette(photo: (u32, u32), low: &GrayImage) -> Silhouette {
    let (width, height) = low.dimensions();
    let covered: Vec<(u32, u32)> = low
        .enumerate_pixels()
        .filter(|(_, _, pixel)| pixel.0[0] >= LEVEL)
        .map(|(x, y, _)| (x, y))
        .collect();
    let bounds = (!covered.is_empty()).then(|| {
        let left = covered.iter().map(|p| p.0).min().unwrap();
        let top = covered.iter().map(|p| p.1).min().unwrap();
        let right = covered.iter().map(|p| p.0).max().unwrap();
        let bottom = covered.iter().map(|p| p.1).max().unwrap();
        serde_json::json!({ "x": left, "y": top, "width": right - left + 1, "height": bottom - top + 1 })
    });
    let json = serde_json::json!({
        "size": [photo.0, photo.1],
        "low": if bounds.is_some() { low.as_raw().clone() } else { Vec::new() },
        "low_size": if bounds.is_some() { [width, height] } else { [0, 0] },
        "low_bounds": bounds,
        "score": 0.9,
    });
    serde_json::from_value(json).expect("a silhouette's serialized form")
}

/// A `width × height` coverage, 255 where `covered` says and 0 elsewhere, at pixel centres.
#[cfg(test)]
pub fn test_coverage(width: u32, height: u32, covered: impl Fn(f64, f64) -> bool) -> GrayImage {
    GrayImage::from_fn(width, height, |x, y| {
        image::Luma([if covered(f64::from(x) + 0.5, f64::from(y) + 0.5) { 255 } else { 0 }])
    })
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::images::crop::tests::crop;

    fn disc(cx: f64, cy: f64, r: f64) -> impl Fn(f64, f64) -> bool {
        move |x, y| (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    }

    #[test]
    fn a_disc_traces_to_one_ring_whose_area_is_its_own() {
        let r = 50.0;
        let rings = rings(&test_coverage(160, 140, disc(80.0, 70.0, r)));
        assert_eq!(rings.len(), 1, "{} rings", rings.len());
        let area = signed_area(&rings[0]).abs();
        let expected = PI * r * r;
        assert!((area - expected).abs() / expected < 0.02, "area {area} against {expected}");

        let simplified = simplify(&rings[0], TOLERANCE);
        let area = signed_area(&simplified).abs();
        assert!((area - expected).abs() / expected < 0.02, "simplified area {area} against {expected}");
    }

    #[test]
    fn a_ring_with_a_hole_traces_to_two_rings_wound_opposite_ways() {
        let annulus = |x: f64, y: f64| {
            let d = (x - 60.0).powi(2) + (y - 60.0).powi(2);
            (20.0 * 20.0..=45.0 * 45.0).contains(&d)
        };
        let rings = rings(&test_coverage(120, 120, annulus));
        assert_eq!(rings.len(), 2, "{} rings", rings.len());
        let (a, b) = (signed_area(&rings[0]), signed_area(&rings[1]));
        assert!(a * b < 0.0, "the hole winds the way the outer edge does: {a} and {b}");
        let (outer, hole) = if a.abs() > b.abs() { (a, b) } else { (b, a) };
        assert!((outer.abs() - PI * 45.0 * 45.0).abs() / (PI * 45.0 * 45.0) < 0.02);
        assert!((hole.abs() - PI * 20.0 * 20.0).abs() / (PI * 20.0 * 20.0) < 0.05);
    }

    #[test]
    fn simplification_keeps_every_point_within_the_tolerance() {
        // An irregular blob: a disc with a wavy edge.
        let blob = |x: f64, y: f64| {
            let (dx, dy) = (x - 100.0, y - 90.0);
            let angle = dy.atan2(dx);
            dx.hypot(dy) <= 60.0 + 8.0 * (angle * 7.0).sin()
        };
        let rings = rings(&test_coverage(200, 180, blob));
        assert_eq!(rings.len(), 1);
        let ring = &rings[0];
        let simplified = simplify(ring, TOLERANCE);
        assert!(simplified.len() < ring.len(), "nothing was simplified away");
        let n = simplified.len();
        for &point in ring {
            let nearest = (0..n)
                .map(|i| to_segment(point, simplified[i], simplified[(i + 1) % n]))
                .fold(f64::MAX, f64::min);
            assert!(nearest <= TOLERANCE + 1e-9, "{point:?} is {nearest} from the simplified ring");
        }
    }

    #[test]
    fn an_empty_silhouette_gives_no_rings() {
        let silhouette = test_silhouette((400, 300), &GrayImage::new(64, 48));
        assert!(silhouette.is_empty());
        assert!(outline(&silhouette, Framing::of((400, 300), None)).is_empty());
        assert!(rings(&GrayImage::new(20, 20)).is_empty());
    }

    #[test]
    fn a_silhouette_traces_at_the_trace_size() {
        assert_eq!(trace_size((6000, 4000)), (1024, 683));
        assert_eq!(trace_size((300, 200)), (300, 200));
        let low = test_coverage(64, 48, disc(32.0, 24.0, 12.0));
        let silhouette = test_silhouette((640, 480), &low);
        let outline = outline(&silhouette, Framing::of((640, 480), None));
        assert_eq!(outline.rings.len(), 1);
        let (left, top, right, bottom) = outline.bounds().unwrap();
        // The disc is 120 photograph pixels in radius about (320, 240).
        for (value, expected) in [(left, 200.0), (top, 120.0), (right, 440.0), (bottom, 360.0)] {
            assert!((value - expected).abs() < 6.0, "{:?}", outline.bounds());
        }
    }

    #[test]
    fn the_rings_land_where_the_framing_sends_the_shapes_own_pixels() {
        // A 200×100 photograph, a block in its top-left quarter, turned a quarter and mirrored.
        let photo = (200, 100);
        let framing = Framing::of(photo, Some(crop(0, 0, 100, 200, 90_000, true, false)));
        let block = |x: f64, y: f64| x < 60.0 && y < 40.0;
        let coverage = test_coverage(photo.0, photo.1, block);
        let outline = outline_of(&coverage, photo, framing);
        assert_eq!(outline.rings.len(), 1);

        // Every vertex lies on the block's edge, carried through the framing: mapped back, it is on the edge.
        for &framed in &outline.rings[0] {
            let (x, y) = framing.to_photo(framed);
            let on_edge = ((x - 60.0).abs() < 0.6 && y <= 40.6) || ((y - 40.0).abs() < 0.6 && x <= 60.6);
            let at_border = x < 0.6 || y < 0.6;
            assert!(on_edge || at_border, "framed {framed:?} is photograph {:?}, off the block's edge", (x, y));
        }
        // And the outline covers where the framing sends the block's centre.
        let centre = framing.to_framed((30.0, 20.0));
        let (left, top, right, bottom) = outline.bounds().unwrap();
        assert!((left..=right).contains(&centre.0) && (top..=bottom).contains(&centre.1));
        // The turned block is 40 wide and 60 tall in the framed picture.
        assert!(
            ((right - left) - 40.0).abs() < 1.5 && ((bottom - top) - 60.0).abs() < 1.5,
            "{:?}",
            outline.bounds()
        );
    }
}
