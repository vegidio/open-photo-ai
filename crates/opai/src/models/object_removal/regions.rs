//! Which parts of a photograph an object removal model is shown: the covered pixels' 8-connected components, each given a context box
//! around it, merged where those boxes meet, in reading order.
//!
//! Two far-apart objects are two crops, each at its own scale, rather than one crop the size of the photograph that
//! shrinks both to a few pixels of the model's view.

use super::pipeline::{CONTEXT, VIEW, growth};

/// A rectangle of the photograph, `[x0, x1) x [y0, y1)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub(crate) x0: u32,
    pub(crate) y0: u32,
    pub(crate) x1: u32,
    pub(crate) y1: u32,
}

impl Rect {
    pub(crate) const fn width(self) -> u32 {
        self.x1 - self.x0
    }

    pub(crate) const fn height(self) -> u32 {
        self.y1 - self.y0
    }

    const fn union(self, other: Self) -> Self {
        Self {
            x0: if self.x0 < other.x0 { self.x0 } else { other.x0 },
            y0: if self.y0 < other.y0 { self.y0 } else { other.y0 },
            x1: if self.x1 > other.x1 { self.x1 } else { other.x1 },
            y1: if self.y1 > other.y1 { self.y1 } else { other.y1 },
        }
    }

    /// Whether the two share any area.
    const fn intersects(self, other: Self) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }
}

/// The regions of a `width` by `height` mask whose covered pixels are the non-zero values of `plane`: each one's
/// context box, in reading order (top, then left).
///
/// # Panics
///
/// If `plane` does not hold `width * height` values.
pub(crate) fn plan(plane: &[u8], width: u32, height: u32) -> Vec<Rect> {
    assert_eq!(plane.len(), width as usize * height as usize, "the mask is not {width}x{height}");

    let mut groups: Vec<(Rect, Rect)> = components(plane, width, height)
        .into_iter()
        .map(|bounds| (bounds, context(bounds, width, height)))
        .collect();

    // Merged until no two boxes meet. Merging only ever grows a box, so the order merges happen in cannot change the
    // groups this settles on.
    let mut changed = true;
    while changed {
        changed = false;
        let mut index = 0;

        while index < groups.len() {
            let mut other = index + 1;

            while other < groups.len() {
                if groups[index].1.intersects(groups[other].1) {
                    let bounds = groups[index].0.union(groups.swap_remove(other).0);
                    groups[index] = (bounds, context(bounds, width, height));
                    changed = true;
                    other = index + 1;
                } else {
                    other += 1;
                }
            }

            index += 1;
        }
    }

    let mut regions: Vec<Rect> = groups.into_iter().map(|(_, context)| context).collect();
    regions.sort_unstable_by_key(|region| (region.y0, region.x0));

    regions
}

/// The context box of the covered pixels bounded by `bounds`, in a `width` by `height` photograph.
///
/// `bounds` grown by the growth margin, then a square of [`CONTEXT`] times its longer side, and at least [`VIEW`],
/// centred on it and moved inside the photograph; along an axis the photograph is shorter than the square, the box is
/// the photograph's whole extent.
///
/// The margin is the growth the crop will apply, estimated before the crop is known: at the box's unclamped size, which
/// clamping only shrinks, so the growth a region actually gets always lies inside its box.
fn context(bounds: Rect, width: u32, height: u32) -> Rect {
    let longer = f64::from(bounds.width().max(bounds.height()));
    let margin = i64::from(growth((CONTEXT * longer).max(f64::from(VIEW))));

    let (x0, x1) = (i64::from(bounds.x0) - margin, i64::from(bounds.x1) + margin);
    let (y0, y1) = (i64::from(bounds.y0) - margin, i64::from(bounds.y1) + margin);
    let side = ((CONTEXT * (x1 - x0).max(y1 - y0) as f64).ceil() as i64).max(i64::from(VIEW));

    let axis = |start: i64, end: i64, extent: u32| -> (u32, u32) {
        let extent = i64::from(extent);

        if side >= extent {
            return (0, extent as u32);
        }

        let first = ((start + end).div_euclid(2) - side / 2).clamp(0, extent - side);
        (first as u32, (first + side) as u32)
    };

    let ((x0, x1), (y0, y1)) = (axis(x0, x1, width), axis(y0, y1, height));
    Rect { x0, y0, x1, y1 }
}

/// The bounding box of each 8-connected component of the non-zero values of `plane`, in no particular order.
///
/// One pass over the plane with a union-find whose roots carry their component's box. Only the previous row's labels
/// are kept, so the memory is two rows of labels and one entry per provisional label, never a label per pixel.
fn components(plane: &[u8], width: u32, height: u32) -> Vec<Rect> {
    const NONE: u32 = u32::MAX;

    let columns = width as usize;
    let mut parent: Vec<u32> = Vec::new();
    let mut bounds: Vec<Rect> = Vec::new();

    let mut previous = vec![NONE; columns];
    let mut current = vec![NONE; columns];

    fn root(parent: &mut [u32], mut label: u32) -> u32 {
        while parent[label as usize] != label {
            let grand = parent[parent[label as usize] as usize];
            parent[label as usize] = grand;
            label = grand;
        }
        label
    }

    for y in 0..height as usize {
        let row = &plane[y * columns..(y + 1) * columns];

        for x in 0..columns {
            if row[x] == 0 {
                current[x] = NONE;
                continue;
            }

            let neighbours = [
                if x > 0 { current[x - 1] } else { NONE },
                if x > 0 { previous[x - 1] } else { NONE },
                previous[x],
                if x + 1 < columns { previous[x + 1] } else { NONE },
            ];

            let mut label = NONE;
            for neighbour in neighbours.into_iter().filter(|label| *label != NONE) {
                let found = root(&mut parent, neighbour);

                if label == NONE {
                    label = found;
                } else if found != label {
                    let (keep, drop) = (label.min(found), label.max(found));
                    parent[drop as usize] = keep;
                    bounds[keep as usize] = bounds[keep as usize].union(bounds[drop as usize]);
                    label = keep;
                }
            }

            let pixel = Rect { x0: x as u32, y0: y as u32, x1: x as u32 + 1, y1: y as u32 + 1 };

            if label == NONE {
                label = parent.len() as u32;
                parent.push(label);
                bounds.push(pixel);
            } else {
                bounds[label as usize] = bounds[label as usize].union(pixel);
            }

            current[x] = label;
        }

        std::mem::swap(&mut previous, &mut current);
    }

    (0..parent.len() as u32)
        .filter(|label| parent[*label as usize] == *label)
        .map(|label| bounds[label as usize])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `width` by `height` plane covering each `(x, y, side)` square.
    fn squares(width: u32, height: u32, squares: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut plane = vec![0_u8; width as usize * height as usize];
        for &(x, y, side) in squares {
            for yy in y..y + side {
                for xx in x..x + side {
                    plane[(yy * width + xx) as usize] = 255;
                }
            }
        }
        plane
    }

    #[test]
    fn two_far_apart_squares_are_two_regions_in_reading_order() {
        let plane = squares(4000, 3000, &[(3700, 2700, 40), (100, 120, 40)]);
        let regions = plan(&plane, 4000, 3000);

        assert_eq!(regions.len(), 2, "{regions:?}");
        assert!(regions[0].y0 < regions[1].y0, "not in reading order: {regions:?}");
        for region in &regions {
            assert_eq!((region.width(), region.height()), (VIEW, VIEW), "a small object's view is the minimum");
        }
    }

    #[test]
    fn two_neighbours_are_one_region() {
        let plane = squares(4000, 3000, &[(1000, 1000, 40), (1300, 1050, 40)]);
        let regions = plan(&plane, 4000, 3000);

        assert_eq!(regions.len(), 1, "{regions:?}");
        let region = regions[0];
        assert!(region.x0 <= 1000 && region.x1 >= 1340 && region.y0 <= 1000 && region.y1 >= 1090);
    }

    #[test]
    fn a_chain_that_meets_only_through_its_middle_is_one_region() {
        // The outer two boxes do not meet; each meets the middle one's, so they merge only transitively.
        let plane = squares(6000, 1000, &[(500, 400, 20), (1000, 400, 20), (1500, 400, 20)]);
        let alone = |x: u32| plan(&squares(6000, 1000, &[(x, 400, 20)]), 6000, 1000)[0];

        assert!(!alone(500).intersects(alone(1500)), "the outer boxes meet directly");
        assert!(alone(500).intersects(alone(1000)) && alone(1000).intersects(alone(1500)));
        assert_eq!(plan(&plane, 6000, 1000).len(), 1);
    }

    #[test]
    fn eight_connected_pixels_are_one_component_and_four_apart_are_two() {
        let mut plane = vec![0_u8; 10 * 10];
        for (x, y) in [(1, 1), (2, 2), (3, 3), (2, 4)] {
            plane[y * 10 + x] = 255;
        }
        plane[9 * 10 + 9] = 255;

        let mut found = components(&plane, 10, 10);
        found.sort_unstable_by_key(|rect| (rect.y0, rect.x0));

        assert_eq!(found, [Rect { x0: 1, y0: 1, x1: 4, y1: 5 }, Rect { x0: 9, y0: 9, x1: 10, y1: 10 }]);
    }

    #[test]
    fn a_u_shape_whose_arms_join_below_is_one_component() {
        // The two arms get different provisional labels and are united on the bottom row.
        let mut plane = vec![0_u8; 7 * 6];
        for y in 0..6 {
            plane[y * 7 + 1] = 255;
            plane[y * 7 + 5] = 255;
        }
        for x in 1..6 {
            plane[5 * 7 + x] = 255;
        }

        assert_eq!(components(&plane, 7, 6), [Rect { x0: 1, y0: 0, x1: 6, y1: 6 }]);
    }

    #[test]
    fn a_mask_touching_the_edge_is_clamped_to_the_photograph() {
        let plane = squares(3000, 2000, &[(0, 1990, 10), (2950, 0, 50)]);

        for region in plan(&plane, 3000, 2000) {
            assert!(region.x1 <= 3000 && region.y1 <= 2000, "{region:?}");
            assert_eq!((region.width(), region.height()), (VIEW, VIEW));
        }
    }

    #[test]
    fn a_large_object_gets_twice_its_side_of_context() {
        let plane = squares(5000, 5000, &[(2000, 2000, 1000)]);
        let [region] = plan(&plane, 5000, 5000)[..] else { panic!("one region") };

        // 1000 grown by round(8 * 2000 / 512) = 31 on each side, doubled.
        assert_eq!(region.width(), 2 * (1000 + 2 * 31));
        assert_eq!(region.width(), region.height());
    }

    #[test]
    fn a_photograph_smaller_than_the_view_is_one_region_of_the_whole() {
        let plane = squares(300, 200, &[(100, 80, 30)]);
        assert_eq!(plan(&plane, 300, 200), [Rect { x0: 0, y0: 0, x1: 300, y1: 200 }]);
    }

    #[test]
    fn the_reference_photographs_plan_where_the_python_reference_planned_them() {
        // The two references the export was checked against: a centred 160-px square on 640x640 and the Desktop
        // photograph's one object, whose box the PyTorch spike also chose.
        assert_eq!(
            plan(&squares(640, 640, &[(240, 240, 160)]), 640, 640),
            [Rect { x0: 64, y0: 64, x1: 576, y1: 576 }]
        );
    }

    #[test]
    fn an_empty_mask_has_no_regions() {
        assert!(plan(&vec![0; 64 * 48], 64, 48).is_empty());
        assert!(plan(&[], 0, 0).is_empty());
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "a timing bound, meaningful only in release")]
    fn a_4096_square_mask_plans_in_under_200_ms() {
        let mut plane = vec![0_u8; 4096 * 4096];
        let mut state = 7_u64;
        for value in &mut plane {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            *value = u8::from(state >> 61 == 0) * 255;
        }

        let started = std::time::Instant::now();
        let regions = plan(&plane, 4096, 4096);
        let took = started.elapsed();

        assert!(!regions.is_empty());
        assert!(took.as_millis() < 200, "planning a 4096x4096 mask took {took:?}");
    }
}
