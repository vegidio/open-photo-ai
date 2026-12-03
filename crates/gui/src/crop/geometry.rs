//! The cropper's model: the turn, the mirrors, the rectangle and the locked ratio, with every rule about where the
//! rectangle may be. GPUI-free, so each rule is a unit test; the element only maps pixels to it.
//!
//! Everything is in the photograph's own full-resolution pixels, in floating point (design D2): the whole photograph is
//! exactly `0, 0, w, h`, and [`Model::crop`] is the one place the rectangle is rounded. `gui_tauri` keeps the widget's
//! rendition pixels and converts at Apply with a factor, which is how a rectangle covering a whole 2560-wide rendition
//! came out 7910 of a 7911-wide photograph.
//!
//! What a turn and a mirror do to the rectangle re-derives `advanced-cropper`'s `rotateImageAlgorithm` and
//! `flipImageAlgorithm`, and the split of the turn into quarter turns and a fine rotation is the reference controller's
//! `snapToStep` and `signedAngle`.

use crate::images::crop::Crop;

/// The reference's `MIN_CROP_SIZE`: the shortest either edge may be, in *rendition* pixels.
const MIN_RENDITION_EDGE: f64 = 16.0;

/// A quarter turn, in millidegrees.
const QUARTER: i32 = 90_000;

/// A whole turn, in millidegrees.
const FULL_TURN: i32 = 4 * QUARTER;

/// The fine rotation's range either way, in millidegrees: the slider's -90..=90.
const FINE_LIMIT: i32 = QUARTER;

/// How far under a whole pixel an extent may fall and still be read as that pixel when it is floored. The quarter
/// turns are exact; an arbitrary angle's extent carries a float's error of about 1e-13, which must not lose a pixel.
const FLOOR_SLACK: f64 = 1e-6;

/// A rectangle in the turned photograph, in its full-resolution pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    pub fn centre(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// A `width` x `height` rectangle centred on `centre`.
    fn centred(centre: (f64, f64), width: f64, height: f64) -> Self {
        Self::new(centre.0 - width / 2.0, centre.1 - height / 2.0, width, height)
    }
}

/// What a drag holds: the body, an edge or a corner.
///
/// `horizontal` is -1 for the west edge, 1 for the east and 0 for neither; `vertical` the same for north and south.
/// The body is neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Grip {
    pub horizontal: i8,
    pub vertical: i8,
}

impl Grip {
    pub const BODY: Self = Self { horizontal: 0, vertical: 0 };
    pub const NORTH: Self = Self { horizontal: 0, vertical: -1 };
    pub const SOUTH: Self = Self { horizontal: 0, vertical: 1 };
    pub const WEST: Self = Self { horizontal: -1, vertical: 0 };
    pub const EAST: Self = Self { horizontal: 1, vertical: 0 };
    pub const NORTH_WEST: Self = Self { horizontal: -1, vertical: -1 };
    pub const NORTH_EAST: Self = Self { horizontal: 1, vertical: -1 };
    pub const SOUTH_WEST: Self = Self { horizontal: -1, vertical: 1 };
    pub const SOUTH_EAST: Self = Self { horizontal: 1, vertical: 1 };

    /// The four corners, then the four edges: the eight handles, in the order they are drawn and hit-tested.
    pub const HANDLES: [Self; 8] = [
        Self::NORTH_WEST,
        Self::NORTH_EAST,
        Self::SOUTH_WEST,
        Self::SOUTH_EAST,
        Self::NORTH,
        Self::SOUTH,
        Self::WEST,
        Self::EAST,
    ];
}

/// The cropper's state, in the photograph's own pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// The file's dimensions, not the rendition's.
    photo: (u32, u32),
    /// Whole quarter turns clockwise, 0..=3.
    quarters: u8,
    /// The slider's fine rotation, -90 000..=90 000 millidegrees, positive clockwise.
    fine_millidegrees: i32,
    flip_horizontal: bool,
    flip_vertical: bool,
    /// The rectangle, in the turned photograph, always inside [`Model::extent`].
    rect: Rect,
    /// The locked ratio, width over height. `None` is free.
    ratio: Option<f64>,
    /// The shortest either edge may be.
    min_edge: f64,
}

impl Model {
    /// The model of a `photo`-sized photograph drawn from a rendition whose longest edge is `rendition_longest_edge`: the
    /// whole of it, unturned, unmirrored, free.
    ///
    /// The minimum is the reference's 16 rendition pixels in the photograph's: `16 × factor`, the factor being how many
    /// of the photograph's pixels one of the rendition's is worth, at least 1. Exactly 16 under the bound.
    pub fn new(photo: (u32, u32), rendition_longest_edge: u32) -> Self {
        let longest = f64::from(photo.0.max(photo.1));
        let factor = if rendition_longest_edge == 0 {
            1.0
        } else {
            (longest / f64::from(rendition_longest_edge)).max(1.0)
        };
        Self {
            photo,
            quarters: 0,
            fine_millidegrees: 0,
            flip_horizontal: false,
            flip_vertical: false,
            rect: Rect::new(0.0, 0.0, f64::from(photo.0), f64::from(photo.1)),
            ratio: None,
            min_edge: MIN_RENDITION_EDGE * factor,
        }
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// The photograph's longest edge, in its own pixels.
    pub fn photo_longest_edge(&self) -> f64 {
        f64::from(self.photo.0.max(self.photo.1))
    }

    pub fn ratio(&self) -> Option<f64> {
        self.ratio
    }

    pub fn min_edge(&self) -> f64 {
        self.min_edge
    }

    pub fn flips(&self) -> (bool, bool) {
        (self.flip_horizontal, self.flip_vertical)
    }

    /// The slider's fine rotation, in degrees.
    pub fn fine_rotation(&self) -> f64 {
        f64::from(self.fine_millidegrees) / 1_000.0
    }

    /// The whole turn as the two controls hold it, unwrapped: in -90 000..=360 000.
    fn total(&self) -> i32 {
        i32::from(self.quarters) * QUARTER + self.fine_millidegrees
    }

    /// The turn as it is recorded: the shortest signed turn, in (-180, 180] degrees. The reference's `signedAngle`,
    /// which keeps the sign a user gave a fine rotation.
    pub fn millidegrees(&self) -> i32 {
        let wrapped = self.total().rem_euclid(FULL_TURN);
        if wrapped > FULL_TURN / 2 { wrapped - FULL_TURN } else { wrapped }
    }

    /// The turned photograph's extent, which grows to hold its turned corners: `w·|cos t| + h·|sin t|` by
    /// `w·|sin t| + h·|cos t|`, the formula `rust_sak::image::rotate` and the widget's `rotateSize` share.
    pub fn extent(&self) -> (f64, f64) {
        let (sin, cos) = sin_cos(self.total());
        let (w, h) = (f64::from(self.photo.0), f64::from(self.photo.1));
        (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs())
    }

    /// Where the point `photo` of the unturned, unmirrored photograph lands in the turned space the rectangle is in:
    /// mirrored, then turned about the centre into the extent, which is `frame`'s order.
    #[cfg(test)]
    pub fn to_turned(&self, photo: (f64, f64)) -> (f64, f64) {
        let (w, h) = (f64::from(self.photo.0), f64::from(self.photo.1));
        let (mut dx, mut dy) = (photo.0 - w / 2.0, photo.1 - h / 2.0);
        if self.flip_horizontal {
            dx = -dx;
        }
        if self.flip_vertical {
            dy = -dy;
        }
        let (x, y) = turn((dx, dy), self.total());
        let extent = self.extent();
        (extent.0 / 2.0 + x, extent.1 / 2.0 + y)
    }

    /// The framing the rectangle describes: rounded to whole pixels, then brought inside the *floored* extent.
    /// `rotate` rounds its canvas outward, so the result is always inside the pixels `frame` cuts from. `None` only for
    /// a photograph with no pixels.
    ///
    /// Whether it changes nothing is not decided here: `Framings::set` records such a framing as none.
    pub fn crop(&self) -> Option<Crop> {
        let extent = self.extent();
        let floor = |value: f64| (value + FLOOR_SLACK).floor().max(0.0) as u32;
        let (limit_x, limit_y) = (floor(extent.0), floor(extent.1));
        let round = |value: f64| value.round().max(0.0) as u32;

        let left = round(self.rect.x).min(limit_x.saturating_sub(1));
        let top = round(self.rect.y).min(limit_y.saturating_sub(1));
        let right = round(self.rect.right()).clamp(left + 1, limit_x.max(left + 1));
        let bottom = round(self.rect.bottom()).clamp(top + 1, limit_y.max(top + 1));
        if limit_x == 0 || limit_y == 0 {
            return None;
        }
        Crop::new(
            left,
            top,
            right - left,
            bottom - top,
            self.millidegrees(),
            self.flip_horizontal,
            self.flip_vertical,
        )
    }

    /// Sets the fine rotation to `degrees`, held to -90..=90, and turns the rectangle with it. Answers whether anything
    /// changed.
    pub fn set_fine_rotation(&mut self, degrees: f64) -> bool {
        if !degrees.is_finite() {
            return false;
        }
        let fine = (degrees * 1_000.0).round().clamp(f64::from(-FINE_LIMIT), f64::from(FINE_LIMIT)) as i32;
        if fine == self.fine_millidegrees {
            return false;
        }
        let before = self.snapshot();
        let delta = fine - self.fine_millidegrees;
        self.fine_millidegrees = fine;
        self.turn_rect(delta, before.extent);
        true
    }

    /// The quarter turn: the turn snapped down to the quarter turn at or below it, plus one, with the fine rotation
    /// zeroed. With 7° in force it lands on 90°, with -7° on 0°, as the reference's `snapToStep` does. Always changes.
    pub fn quarter_turn(&mut self) -> bool {
        let before = self.snapshot();
        let total = self.total();
        let snapped = total.div_euclid(QUARTER) * QUARTER + QUARTER;
        self.quarters = (snapped.rem_euclid(FULL_TURN) / QUARTER) as u8;
        self.fine_millidegrees = 0;
        self.turn_rect(snapped - total, before.extent);
        true
    }

    /// Mirrors the photograph left to right. Always changes.
    pub fn flip_horizontal(&mut self) -> bool {
        self.flip(true, false);
        true
    }

    /// Mirrors the photograph top to bottom. Always changes.
    pub fn flip_vertical(&mut self) -> bool {
        self.flip(false, true);
        true
    }

    /// Locks the ratio to `ratio` (width over height), or releases it for `None`. Answers whether anything changed.
    ///
    /// Locking reshapes the rectangle to the largest rectangle of that ratio that fits the extent, centred where the
    /// rectangle was, then moved inside: `gui-crop`'s rule, not the reference's fit-inside-the-rectangle. Releasing only
    /// releases.
    pub fn set_ratio(&mut self, ratio: Option<f64>) -> bool {
        let ratio = ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.0);
        let before = self.snapshot();
        self.ratio = ratio;
        if let Some(ratio) = ratio {
            let (width, height) = self.extent();
            let (width, height) =
                if width / height > ratio { (height * ratio, height) } else { (width, width / ratio) };
            self.rect = self.inside(Rect::centred(self.rect.centre(), width, height));
        }
        self.snapshot() != before
    }

    /// Opens the model on a recorded framing: its mirrors, its turn and its rectangle, with the ratio free, as the
    /// reference resets it on open. Answers whether anything changed.
    ///
    /// The turn is split back into quarter turns and a fine rotation the reference's `splitAngle` way, truncating toward
    /// zero: -45° stays a fine -45° rather than becoming three quarter turns and +45°, and 135° is one quarter turn and
    /// +45°. [`Model::millidegrees`] then answers the recorded turn exactly, and the rectangle is the recorded integers,
    /// so [`Model::crop`] of a seeded model nobody touched is the framing it was seeded with.
    pub fn seed(&mut self, crop: Crop) -> bool {
        let before = self.clone();
        let (flip_horizontal, flip_vertical) = crop.flips();
        self.flip_horizontal = flip_horizontal;
        self.flip_vertical = flip_vertical;

        let signed = {
            let wrapped = crop.millidegrees().rem_euclid(FULL_TURN);
            if wrapped > FULL_TURN / 2 { wrapped - FULL_TURN } else { wrapped }
        };
        // Integer division truncates toward zero, which is `splitAngle`'s `Math.trunc`.
        let base = signed / QUARTER * QUARTER;
        self.quarters = (base.rem_euclid(FULL_TURN) / QUARTER) as u8;
        self.fine_millidegrees = signed - base;
        self.ratio = None;

        let (width, height) = self.extent();
        let rect = Rect::new(
            f64::from(crop.left()),
            f64::from(crop.top()),
            f64::from(crop.width()).min(width),
            f64::from(crop.height()).min(height),
        );
        self.rect = self.inside(rect);
        *self != before
    }

    /// Swaps the rectangle's width and height, keeping its top-left, and locks `ratio` in place of the one in force:
    /// the inverse the dialog looked up, or `None`. Answers whether anything changed.
    ///
    /// A transposed rectangle that no longer fits the extent shrinks, keeping its new proportions and its top-left, and
    /// is then moved inside. It is never reshaped to the largest rectangle of the new ratio: that is choosing a ratio,
    /// which a swap is not.
    pub fn swap(&mut self, ratio: Option<f64>) -> bool {
        let before = self.clone();
        self.ratio = ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.0);
        let (width, height) = self.fitted(self.rect.height, self.rect.width);
        self.rect = self.inside(Rect::new(self.rect.x, self.rect.y, width, height));
        *self != before
    }

    /// Sets the rectangle's width to `pixels` of the photograph, held between the minimum and the extent. Under a locked
    /// ratio the height follows, and where it would pass the extent both edges shrink together so the ratio holds; free,
    /// the height is unchanged. The top-left is kept, then the rectangle is moved inside. Answers whether it changed.
    pub fn set_width(&mut self, pixels: u32) -> bool {
        let (extent, _) = self.extent();
        let width = self.typed(pixels, extent);
        let height = self.ratio.map_or(self.rect.height, |ratio| width / ratio);
        self.resize_to(width, height)
    }

    /// [`Model::set_width`] for the height: under a lock, the width follows.
    pub fn set_height(&mut self, pixels: u32) -> bool {
        let (_, extent) = self.extent();
        let height = self.typed(pixels, extent);
        let width = self.ratio.map_or(self.rect.width, |ratio| height * ratio);
        self.resize_to(width, height)
    }

    /// Every control back at its default: no turn, no mirror, a free ratio and the whole photograph. Answers `false` when
    /// the model already stands there.
    pub fn reset(&mut self) -> bool {
        let before = self.clone();
        self.quarters = 0;
        self.fine_millidegrees = 0;
        self.flip_horizontal = false;
        self.flip_vertical = false;
        self.ratio = None;
        self.rect = self.whole();
        *self != before
    }

    /// A typed edge of `pixels`, held between the minimum and `extent`.
    fn typed(&self, pixels: u32, extent: f64) -> f64 {
        f64::from(pixels).min(extent).max(self.min_edge.min(extent))
    }

    /// The rectangle resized to `width` x `height` (fitted to the extent), keeping its top-left, then moved inside.
    fn resize_to(&mut self, width: f64, height: f64) -> bool {
        let before = self.rect;
        let (width, height) = self.fitted(width, height);
        self.rect = self.inside(Rect::new(self.rect.x, self.rect.y, width, height));
        self.rect != before
    }

    /// `width` x `height` made to fit the extent and to stay above the minimum: under a locked ratio both edges scale
    /// together, so the ratio holds; free, each edge is held on its own.
    fn fitted(&self, width: f64, height: f64) -> (f64, f64) {
        let (extent_w, extent_h) = self.extent();
        let min = self.min_edge;
        match self.ratio {
            Some(ratio) => {
                // The width, as the edge the ratio derives the height from: no larger than either axis allows, and no
                // smaller than what keeps the short edge at the minimum.
                let largest = extent_w.min(extent_h * ratio);
                let smallest = min.max(min * ratio).min(largest);
                let width = (height * ratio).min(width).max(smallest).min(largest);
                (width, width / ratio)
            }
            None => (width.max(min).min(extent_w), height.max(min).min(extent_h)),
        }
    }

    /// [`Model::drag_within`] the whole extent.
    #[cfg(test)]
    pub fn drag(&mut self, grip: Grip, from: Rect, delta: (f64, f64)) -> bool {
        self.drag_within(grip, from, delta, self.whole())
    }

    /// Moves `grip` of the rectangle `from` by `delta`, both in the photograph's pixels, keeping it inside `area` and
    /// the extent, and makes the result the rectangle. Answers whether it changed.
    ///
    /// `area` is what the cropper shows of the photograph: the whole extent fitted, and less of it magnified, since the
    /// widget confines the rectangle to the visible area rather than following it out of view. `from` is the rectangle
    /// when the drag began and `delta` the pointer's whole travel since, rather than a step per event: a pointer that
    /// went past a limit and came back moves the rectangle again only once it is back where the rectangle stopped.
    ///
    /// - The body moves the rectangle and never changes its size.
    /// - An edge moves itself and a corner its two edges; the opposite edge or corner stays put. Each moving edge stops at
    ///   the area and at the minimum from its anchor, so a drag across the opposite edge stops rather than flipping.
    /// - Under a locked ratio, see [`Model::drag_locked`].
    pub fn drag_within(&mut self, grip: Grip, from: Rect, delta: (f64, f64), area: Rect) -> bool {
        let area = intersect(area, self.whole());
        let before = self.rect;
        self.rect = match (grip == Grip::BODY, self.ratio) {
            (true, _) => within(Rect::new(from.x + delta.0, from.y + delta.1, from.width, from.height), area),
            (false, None) => self.drag_free(grip, from, delta, area),
            (false, Some(ratio)) => self.drag_locked(grip, from, delta, ratio, area),
        };
        self.rect != before
    }

    /// The whole extent, as a rectangle.
    pub fn whole(&self) -> Rect {
        let (width, height) = self.extent();
        Rect::new(0.0, 0.0, width, height)
    }

    /// An edge or a corner with no ratio: each moving edge on its own axis.
    fn drag_free(&self, grip: Grip, from: Rect, delta: (f64, f64), area: Rect) -> Rect {
        let (x, w) = resize_axis(from.x, from.width, grip.horizontal, delta.0, (area.x, area.right()), self.min_edge);
        let (y, h) = resize_axis(from.y, from.height, grip.vertical, delta.1, (area.y, area.bottom()), self.min_edge);
        Rect::new(x, y, w, h)
    }

    /// An edge or a corner under `ratio`.
    ///
    /// - A corner follows whichever edge the pointer moved proportionally further and derives the other, about the
    ///   opposite corner.
    /// - An edge drives its own dimension and derives the other, centred on the rectangle's centre line, as the widget's
    ///   edge handles do under `aspectRatio`.
    /// - The size is then held, keeping the ratio and the anchor, between the minimum and what fits the area. Where the
    ///   ratio cannot give the short edge the minimum, the short edge is held at it and the long edge derived.
    fn drag_locked(&self, grip: Grip, from: Rect, delta: (f64, f64), ratio: f64, area: Rect) -> Rect {
        let proposed_w = from.width + f64::from(grip.horizontal) * delta.0;
        let proposed_h = from.height + f64::from(grip.vertical) * delta.1;
        let width = if grip.horizontal == 0 {
            proposed_h * ratio
        } else if grip.vertical == 0 {
            proposed_w
        } else {
            // The edge the pointer moved further, relative to its own length.
            let by_width = (proposed_w / from.width - 1.0).abs();
            let by_height = (proposed_h / from.height - 1.0).abs();
            if by_width >= by_height { proposed_w } else { proposed_h * ratio }
        };

        // The room on each axis from the anchor: up to the area on a moving edge's side, and either side of the centre
        // line on an axis the grip does not move.
        let (centre_x, centre_y) = from.centre();
        let room = |low: f64, high: f64, centre: f64, (start, end): (f64, f64), direction: i8| match direction {
            1 => end - low,
            -1 => high - start,
            _ => 2.0 * (centre - start).min(end - centre),
        };
        let room_w = room(from.x, from.right(), centre_x, (area.x, area.right()), grip.horizontal);
        let room_h = room(from.y, from.bottom(), centre_y, (area.y, area.bottom()), grip.vertical);
        let largest = room_w.min(room_h * ratio);
        let smallest = self.min_edge.max(self.min_edge * ratio);
        let width = width.max(smallest).min(largest).max(0.0);
        let height = width / ratio;

        let place = |low: f64, high: f64, centre: f64, length: f64, direction: i8| match direction {
            1 => low,
            -1 => high - length,
            _ => centre - length / 2.0,
        };
        Rect::new(
            place(from.x, from.right(), centre_x, width, grip.horizontal),
            place(from.y, from.bottom(), centre_y, height, grip.vertical),
            width,
            height,
        )
    }

    /// The parts of the state a change is judged by.
    fn snapshot(&self) -> Snapshot {
        Snapshot { extent: self.extent(), rect: self.rect, ratio: self.ratio }
    }

    /// What a turn by `delta` millidegrees does to the rectangle, the extent having been `before` (the reference's
    /// `rotateImageAlgorithm`):
    ///
    /// 1. its centre turns by `delta` about the photograph's centre, re-based into the new extent;
    /// 2. its size is kept, reduced only where it no longer fits the new extent, both edges together under a ratio;
    /// 3. it is moved inside.
    fn turn_rect(&mut self, delta: i32, before: (f64, f64)) {
        let (cx, cy) = self.rect.centre();
        let (x, y) = turn((cx - before.0 / 2.0, cy - before.1 / 2.0), delta);
        let extent = self.extent();
        let centre = (extent.0 / 2.0 + x, extent.1 / 2.0 + y);

        let (mut width, mut height) = (self.rect.width, self.rect.height);
        if self.ratio.is_some() {
            let shrink = (extent.0 / width).min(extent.1 / height).min(1.0);
            width *= shrink;
            height *= shrink;
        } else {
            width = width.min(extent.0);
            height = height.min(extent.1);
        }
        self.rect = self.inside(Rect::centred(centre, width, height));
    }

    /// The reference's `flipImageAlgorithm`: the mirror toggles, and the rectangle's centre is reflected about the
    /// photograph's centre in the *unturned* frame (turned back by the whole turn, reflected, turned forward). Its size
    /// is unchanged, so a second identical mirror returns it.
    fn flip(&mut self, horizontal: bool, vertical: bool) {
        let extent = self.extent();
        let (cx, cy) = self.rect.centre();
        let (x, y) = turn((cx - extent.0 / 2.0, cy - extent.1 / 2.0), -self.total());
        let reflected = (if horizontal { -x } else { x }, if vertical { -y } else { y });
        let (x, y) = turn(reflected, self.total());

        self.flip_horizontal ^= horizontal;
        self.flip_vertical ^= vertical;
        self.rect =
            self.inside(Rect::centred((extent.0 / 2.0 + x, extent.1 / 2.0 + y), self.rect.width, self.rect.height));
    }

    /// `rect` moved, never resized, until it lies inside the extent.
    fn inside(&self, rect: Rect) -> Rect {
        within(rect, self.whole())
    }
}

/// `rect` moved, never resized, until it lies inside `area`. A rectangle larger than the area on an axis is put at the
/// area's start on that axis.
fn within(rect: Rect, area: Rect) -> Rect {
    Rect::new(
        rect.x.min(area.right() - rect.width).max(area.x),
        rect.y.min(area.bottom() - rect.height).max(area.y),
        rect.width,
        rect.height,
    )
}

/// The overlap of `a` and `b`, empty (zero-sized at `a`'s clamped origin) where they do not meet.
fn intersect(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (right, bottom) = (a.right().min(b.right()).max(x), a.bottom().min(b.bottom()).max(y));
    Rect::new(x, y, right - x, bottom - y)
}

/// The parts of the state an operation's answer ("did anything change?") compares.
#[derive(Debug, PartialEq)]
struct Snapshot {
    extent: (f64, f64),
    rect: Rect,
    ratio: Option<f64>,
}

/// One axis of a free resize: the edge `direction` names (-1 the low one, 1 the high one, 0 neither) moved by `delta`,
/// stopped at `start..end` and at `min` from the edge that stays. Answers the new origin and length.
fn resize_axis(origin: f64, length: f64, direction: i8, delta: f64, (start, end): (f64, f64), min: f64) -> (f64, f64) {
    let far = origin + length;
    match direction {
        1 => {
            let edge = (far + delta).min(end).max(origin + min);
            (origin, edge - origin)
        }
        -1 => {
            let edge = (origin + delta).max(start).min(far - min);
            (edge, far - edge)
        }
        _ => (origin, length),
    }
}

/// `millidegrees`' sine and cosine, exact at the quarter turns, where a float's `cos 90°` is 6e-17 rather than zero.
fn sin_cos(millidegrees: i32) -> (f64, f64) {
    match millidegrees.rem_euclid(FULL_TURN) {
        0 => (0.0, 1.0),
        QUARTER => (1.0, 0.0),
        180_000 => (0.0, -1.0),
        270_000 => (-1.0, 0.0),
        angle => (f64::from(angle) / 1_000.0).to_radians().sin_cos(),
    }
}

/// `offset` turned clockwise by `millidegrees` on a screen whose y axis points down: `rotate`'s own direction.
fn turn(offset: (f64, f64), millidegrees: i32) -> (f64, f64) {
    let (sin, cos) = sin_cos(millidegrees);
    (offset.0 * cos - offset.1 * sin, offset.0 * sin + offset.1 * cos)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use image::{DynamicImage, GenericImageView, Rgb, RgbImage};

    use super::{Grip, Model, Rect};
    use crate::images::Files;
    use crate::images::crop::frame;
    use crate::images::files::tests::record;
    use crate::images::framings::Framings;

    /// A photograph under the bound, so the minimum is 16.
    fn model(width: u32, height: u32) -> Model {
        Model::new((width, height), width.max(height))
    }

    fn near(actual: f64, expected: f64, tolerance: f64, what: &str) {
        assert!((actual - expected).abs() <= tolerance, "{what}: {actual} is not {expected}");
    }

    fn rect_near(actual: Rect, expected: Rect, tolerance: f64) {
        near(actual.x, expected.x, tolerance, "x");
        near(actual.y, expected.y, tolerance, "y");
        near(actual.width, expected.width, tolerance, "width");
        near(actual.height, expected.height, tolerance, "height");
    }

    fn assert_inside(model: &Model) {
        let (width, height) = model.extent();
        let rect = model.rect();
        let slack = 1e-9;
        assert!(rect.x >= -slack && rect.y >= -slack, "{rect:?} starts outside");
        assert!(
            rect.right() <= width + slack && rect.bottom() <= height + slack,
            "{rect:?} ends outside {width}x{height}"
        );
        assert!(
            rect.width >= model.min_edge() - slack && rect.height >= model.min_edge() - slack,
            "{rect:?} is under the minimum"
        );
    }

    // 1.1

    #[test]
    fn a_new_model_is_the_whole_photograph_unturned_and_unmirrored() {
        let model = model(800, 400);
        assert_eq!(model.rect(), Rect::new(0.0, 0.0, 800.0, 400.0));
        assert_eq!(model.millidegrees(), 0);
        assert_eq!(model.flips(), (false, false));
        assert_eq!(model.ratio(), None);
        assert_eq!(model.extent(), (800.0, 400.0));
    }

    #[test]
    fn the_extent_grows_to_hold_the_turned_corners() {
        let mut model = model(800, 400);
        model.set_fine_rotation(30.0);
        let (width, height) = model.extent();
        near(width, 892.820_323_027_551, 1e-9, "width at 30 degrees");
        near(height, 746.410_161_513_775_4, 1e-9, "height at 30 degrees");

        model.quarter_turn();
        assert_eq!(model.extent(), (400.0, 800.0), "a quarter turn is not exact");
    }

    #[test]
    fn the_turn_records_as_the_shortest_signed_angle() {
        let mut model = model(800, 400);
        model.quarter_turn();
        model.set_fine_rotation(-10.0);
        assert_eq!(model.millidegrees(), 80_000, "one quarter turn and -10 is +80, not -280");

        let mut model = super::Model { quarters: 3, fine_millidegrees: -10_000, ..model };
        assert_eq!(model.millidegrees(), -100_000, "three quarter turns and -10 is -100, not +260");

        model.quarters = 0;
        model.set_fine_rotation(-45.0);
        assert_eq!(model.millidegrees(), -45_000, "a fine -45 lost its sign");
        model.quarters = 2;
        model.fine_millidegrees = 0;
        assert_eq!(model.millidegrees(), 180_000, "a half turn is +180");
    }

    #[test]
    fn the_minimum_is_sixteen_under_the_bound_and_scales_over_it() {
        assert_eq!(Model::new((3000, 2000), 3000).min_edge(), 16.0);
        assert_eq!(Model::new((6144, 4096), 3072).min_edge(), 32.0);
        assert_eq!(Model::new((100, 50), 3072).min_edge(), 16.0, "a rendition never enlarges, so the factor is 1");
    }

    // 1.2

    #[test]
    fn the_default_crop_covers_the_photograph_and_records_as_none() {
        let crop = model(40, 30).crop().expect("a photograph has a crop");
        assert!(crop.changes_nothing((40, 30)), "{crop:?}");

        let mut files = Files::default();
        files.admit(vec![record("/photos/a.jpg", 40, 30)]);
        let mut framings = Framings::default();
        assert!(
            !framings.set(&files, Path::new("/photos/a.jpg"), Some(crop)),
            "the untouched cropper recorded a framing"
        );
        assert_eq!(framings.get(Path::new("/photos/a.jpg")), None);
    }

    /// A picture whose every pixel is black except a white mark at `mark`.
    fn marked(width: u32, height: u32, mark: (u32, u32)) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
            if (x, y) == mark { Rgb([255, 255, 255]) } else { Rgb([0, 0, 0]) }
        }))
    }

    #[test]
    fn a_turned_crop_stays_inside_the_canvas_frame_cuts_from() {
        let source = DynamicImage::ImageRgb8(RgbImage::new(120, 70));
        for degrees in [1.0, 12.0, 30.0, 45.0, 67.5, 89.0, -3.3, -89.9] {
            let mut model = model(120, 70);
            model.set_fine_rotation(degrees);
            // The rectangle dragged out past every edge of the extent, which it clamps to.
            model.drag(Grip::SOUTH_EAST, model.rect(), (1e6, 1e6));
            model.drag(Grip::NORTH_WEST, model.rect(), (-1e6, -1e6));
            let crop = model.crop().unwrap();

            let framed = frame(&source, crop);
            assert_eq!(
                (framed.width(), framed.height()),
                (crop.width(), crop.height()),
                "at {degrees} the crop ran past the canvas and was clamped"
            );
        }
    }

    #[test]
    fn the_crop_cuts_the_pixels_the_rectangle_names_under_each_mirror_and_turn() {
        let mark = (30, 12);
        let source = marked(80, 50, mark);
        for (horizontal, vertical) in [(false, false), (true, false), (false, true), (true, true)] {
            for degrees in [0.0, 12.0, -30.0] {
                let mut model = model(80, 50);
                if horizontal {
                    model.flip_horizontal();
                }
                if vertical {
                    model.flip_vertical();
                }
                model.set_fine_rotation(degrees);
                // A 9x9 rectangle centred on where the model says the mark's centre lands.
                let (x, y) = model.to_turned((f64::from(mark.0) + 0.5, f64::from(mark.1) + 0.5));
                model.rect = Rect::centred((x, y), 9.0, 9.0);

                let framed = frame(&source, model.crop().unwrap());
                let brightest = framed
                    .pixels()
                    .max_by_key(|(_, _, pixel)| pixel[0])
                    .map(|(x, y, pixel)| (x, y, pixel[0]))
                    .unwrap();
                assert!(brightest.2 > 60, "flips {horizontal}/{vertical} at {degrees}: the mark is not in the cut");
                assert!(
                    (3..=5).contains(&brightest.0) && (3..=5).contains(&brightest.1),
                    "flips {horizontal}/{vertical} at {degrees}: the mark is at {brightest:?}, not the middle"
                );
            }
        }
    }

    // 1.3

    #[test]
    fn a_fine_rotation_grows_the_extent_and_keeps_the_rectangles_size() {
        let mut model = model(800, 400);
        model.rect = Rect::new(300.0, 100.0, 200.0, 150.0);
        model.set_fine_rotation(20.0);
        assert!(model.extent().0 > 800.0 && model.extent().1 > 400.0);
        near(model.rect().width, 200.0, 1e-9, "width");
        near(model.rect().height, 150.0, 1e-9, "height");

        model.set_fine_rotation(30.0);
        model.set_fine_rotation(0.0);
        near(model.rect().width, 200.0, 1e-9, "width after a sweep");
        near(model.rect().height, 150.0, 1e-9, "height after a sweep");
        rect_near(model.rect(), Rect::new(300.0, 100.0, 200.0, 150.0), 1e-9);
        assert_inside(&model);
    }

    #[test]
    fn a_quarter_turn_snaps_down_then_steps_and_zeroes_the_fine_rotation() {
        let mut model = model(800, 400);
        model.set_fine_rotation(7.0);
        model.quarter_turn();
        assert_eq!((model.millidegrees(), model.fine_rotation()), (90_000, 0.0));

        let mut model = super::tests::model(800, 400);
        model.set_fine_rotation(-7.0);
        model.quarter_turn();
        assert_eq!((model.millidegrees(), model.fine_rotation()), (0, 0.0));
    }

    #[test]
    fn four_quarter_turns_return_to_the_start() {
        let mut model = model(800, 400);
        model.rect = Rect::new(100.0, 50.0, 300.0, 200.0);
        for _ in 0..4 {
            model.quarter_turn();
            assert_inside(&model);
        }
        assert_eq!(model.millidegrees(), 0);
        rect_near(model.rect(), Rect::new(100.0, 50.0, 300.0, 200.0), 1e-9);
    }

    #[test]
    fn a_quarter_turn_turns_the_rectangles_centre_and_keeps_its_size() {
        // The centre of the top-left 100x50 of an 800x400 photograph, (50, 25), is (375, 50) once turned clockwise into
        // the 400x800 extent. The size is kept, as `rotateImageAlgorithm` keeps it, and the 25px its right edge overhangs
        // the extent by is taken back by moving it inside.
        let mut model = model(800, 400);
        model.rect = Rect::new(0.0, 0.0, 100.0, 50.0);
        model.quarter_turn();
        rect_near(model.rect(), Rect::new(300.0, 25.0, 100.0, 50.0), 1e-9);
    }

    #[test]
    fn each_mirror_applied_twice_restores_the_rectangle() {
        for degrees in [0.0, 17.0, -40.0] {
            let mut model = model(800, 400);
            model.set_fine_rotation(degrees);
            let start = Rect::new(model.extent().0 / 2.0 - 30.0, model.extent().1 / 2.0 - 80.0, 120.0, 90.0);
            model.rect = start;

            model.flip_horizontal();
            assert_ne!(model.rect(), start, "a mirror at {degrees} did not move an off-centre rectangle");
            model.flip_horizontal();
            rect_near(model.rect(), start, 1e-9);
            assert_eq!(model.flips(), (false, false));

            model.flip_vertical();
            model.flip_vertical();
            rect_near(model.rect(), start, 1e-9);
        }
        // Unturned, a mirror reflects the rectangle exactly.
        let mut model = model(800, 400);
        model.rect = Rect::new(10.0, 20.0, 100.0, 50.0);
        model.flip_horizontal();
        assert_eq!(model.rect(), Rect::new(690.0, 20.0, 100.0, 50.0));
    }

    #[test]
    fn a_rectangle_too_large_for_the_turned_extent_shrinks_and_keeps_its_ratio() {
        let mut model = model(800, 400);
        model.set_ratio(Some(2.0));
        assert_eq!(model.rect(), Rect::new(0.0, 0.0, 800.0, 400.0));

        model.quarter_turn();
        let rect = model.rect();
        near(rect.width / rect.height, 2.0, 1e-9, "the ratio after a quarter turn");
        near(rect.width, 400.0, 1e-9, "the shrunk width");
        assert_inside(&model);

        // Free, each edge is only cut to the extent.
        let mut model = super::tests::model(800, 400);
        model.quarter_turn();
        assert_eq!(model.rect(), Rect::new(0.0, 200.0, 400.0, 400.0));
        assert_inside(&model);
    }

    #[test]
    fn a_no_op_rotation_reports_no_change() {
        let mut model = model(800, 400);
        assert!(!model.set_fine_rotation(0.0));
        assert!(model.set_fine_rotation(120.0), "a turn past the slider's end is held to it");
        assert_eq!(model.fine_rotation(), 90.0);
        assert!(!model.set_fine_rotation(f64::NAN));
    }

    // 1.4

    #[test]
    fn the_body_moves_and_stops_at_every_edge_without_resizing() {
        let mut model = model(800, 400);
        let from = Rect::new(100.0, 100.0, 200.0, 100.0);
        model.rect = from;

        assert!(model.drag(Grip::BODY, from, (50.0, -20.0)));
        assert_eq!(model.rect(), Rect::new(150.0, 80.0, 200.0, 100.0));

        for (delta, expected) in [
            ((-1e4, 0.0), (0.0, 100.0)),
            ((1e4, 0.0), (600.0, 100.0)),
            ((0.0, -1e4), (100.0, 0.0)),
            ((0.0, 1e4), (100.0, 300.0)),
        ] {
            model.drag(Grip::BODY, from, delta);
            assert_eq!((model.rect().x, model.rect().y), expected, "{delta:?}");
            assert_eq!((model.rect().width, model.rect().height), (200.0, 100.0), "the body resized the rectangle");
        }
    }

    #[test]
    fn each_edge_and_corner_resizes_against_its_anchor() {
        let from = Rect::new(100.0, 100.0, 200.0, 100.0);
        let cases = [
            (Grip::EAST, Rect::new(100.0, 100.0, 210.0, 100.0)),
            (Grip::WEST, Rect::new(110.0, 100.0, 190.0, 100.0)),
            (Grip::SOUTH, Rect::new(100.0, 100.0, 200.0, 110.0)),
            (Grip::NORTH, Rect::new(100.0, 110.0, 200.0, 90.0)),
            (Grip::SOUTH_EAST, Rect::new(100.0, 100.0, 210.0, 110.0)),
            (Grip::NORTH_WEST, Rect::new(110.0, 110.0, 190.0, 90.0)),
            (Grip::NORTH_EAST, Rect::new(100.0, 110.0, 210.0, 90.0)),
            (Grip::SOUTH_WEST, Rect::new(110.0, 100.0, 190.0, 110.0)),
        ];
        for (grip, expected) in cases {
            let mut model = model(800, 400);
            model.rect = from;
            assert!(model.drag(grip, from, (10.0, 10.0)));
            assert_eq!(model.rect(), expected, "{grip:?}");
        }
    }

    #[test]
    fn no_edge_passes_the_extent_or_shrinks_under_the_minimum() {
        let from = Rect::new(100.0, 100.0, 200.0, 100.0);
        for grip in Grip::HANDLES {
            for delta in [(1e4, 1e4), (-1e4, -1e4), (1e4, -1e4), (-1e4, 1e4)] {
                let mut model = model(800, 400);
                model.rect = from;
                model.drag(grip, from, delta);
                assert_inside(&model);
            }
        }
    }

    #[test]
    fn a_drag_across_the_opposite_edge_stops_at_the_minimum() {
        let from = Rect::new(100.0, 100.0, 200.0, 100.0);
        let mut model = model(800, 400);
        model.rect = from;

        model.drag(Grip::EAST, from, (-500.0, 0.0));
        assert_eq!(model.rect(), Rect::new(100.0, 100.0, 16.0, 100.0), "the east edge crossed the west one");
        model.drag(Grip::NORTH, from, (0.0, 500.0));
        assert_eq!(model.rect(), Rect::new(100.0, 184.0, 200.0, 16.0), "the north edge crossed the south one");
    }

    // 1.5

    #[test]
    fn choosing_a_ratio_fits_the_largest_of_it_centred_where_the_rectangle_was() {
        let mut model = model(800, 400);
        model.rect = Rect::new(500.0, 100.0, 100.0, 100.0);
        assert!(model.set_ratio(Some(16.0 / 9.0)));
        let rect = model.rect();
        near(rect.height, 400.0, 1e-9, "height");
        near(rect.width, 400.0 * 16.0 / 9.0, 1e-9, "width");
        // Centred on 550, then moved inside: its right edge is the photograph's.
        near(rect.right(), 800.0, 1e-9, "moved inside");

        let mut model = super::tests::model(800, 400);
        model.rect = Rect::new(350.0, 150.0, 100.0, 100.0);
        model.set_ratio(Some(1.0));
        assert_eq!(model.rect(), Rect::new(200.0, 0.0, 400.0, 400.0), "the square is not centred where it was");
    }

    #[test]
    fn sixteen_nine_then_three_two_then_sixteen_nine_lands_the_same_size() {
        let mut model = model(3000, 2000);
        model.set_ratio(Some(16.0 / 9.0));
        let first = model.rect();
        model.set_ratio(Some(1.5));
        model.set_ratio(Some(16.0 / 9.0));
        near(model.rect().width, first.width, 1e-9, "width");
        near(model.rect().height, first.height, 1e-9, "height");
    }

    #[test]
    fn releasing_the_ratio_only_releases_it() {
        let mut model = model(800, 400);
        model.set_ratio(Some(1.0));
        let rect = model.rect();
        assert!(model.set_ratio(None));
        assert_eq!((model.rect(), model.ratio()), (rect, None));
        assert!(!model.set_ratio(None), "releasing twice changed something");
    }

    #[test]
    fn every_grip_keeps_a_locked_ratio_at_the_extent_and_at_the_minimum() {
        let ratio = 4.0 / 3.0;
        for grip in Grip::HANDLES {
            for delta in [(37.0, 21.0), (-29.0, -44.0), (1e4, 1e4), (-1e4, -1e4), (1e4, -1e4), (-1e4, 1e4)] {
                let mut model = model(1600, 900);
                model.set_ratio(Some(ratio));
                let from = Rect::new(600.0, 300.0, 400.0, 300.0);
                model.rect = from;
                model.drag(grip, from, delta);

                let rect = model.rect();
                assert!((rect.width - rect.height * ratio).abs() <= 1.0, "{grip:?} by {delta:?} broke 4:3: {rect:?}");
                assert_inside(&model);
                // The anchor stays put.
                match grip.horizontal {
                    1 => near(rect.x, from.x, 1e-9, "the west anchor"),
                    -1 => near(rect.right(), from.right(), 1e-9, "the east anchor"),
                    _ => near(rect.centre().0, from.centre().0, 1e-9, "the vertical centre line"),
                }
            }
        }
    }

    #[test]
    fn a_corner_follows_the_edge_the_pointer_moved_further() {
        let mut model = model(1600, 900);
        model.set_ratio(Some(2.0));
        let from = Rect::new(100.0, 100.0, 400.0, 200.0);
        model.rect = from;
        // 10% wider against 50% taller: the height leads.
        model.drag(Grip::SOUTH_EAST, from, (40.0, 100.0));
        assert_eq!(model.rect(), Rect::new(100.0, 100.0, 600.0, 300.0));
    }

    #[test]
    fn a_ratio_whose_short_edge_would_fall_under_the_minimum_holds_it_there() {
        let mut model = model(1600, 900);
        model.set_ratio(Some(4.0));
        let from = model.rect();
        model.drag(Grip::SOUTH_EAST, from, (-1e5, -1e5));
        let rect = model.rect();
        assert_eq!((rect.width, rect.height), (64.0, 16.0), "the short edge went under the minimum");
    }

    // gui-crop-3, 1.1: seeding from a recorded framing

    use crate::images::crop::tests::crop;

    #[test]
    fn a_seeded_minus_forty_five_is_a_fine_rotation_and_no_quarter_turn() {
        let mut model = model(800, 400);
        model.set_fine_rotation(-45.0);
        let recorded = model.crop().unwrap();

        let mut seeded = super::tests::model(800, 400);
        assert!(seeded.seed(recorded));
        assert_eq!((seeded.quarters, seeded.fine_rotation()), (0, -45.0));
        assert_eq!(seeded.millidegrees(), -45_000);
    }

    #[test]
    fn a_seeded_one_thirty_five_is_one_quarter_turn_and_plus_forty_five() {
        let mut model = model(800, 400);
        model.seed(crop(0, 0, 100, 100, 135_000, false, false));
        assert_eq!((model.quarters, model.fine_rotation()), (1, 45.0));
        assert_eq!(model.millidegrees(), 135_000);
    }

    #[test]
    fn three_quarter_turns_and_minus_ten_round_trip() {
        let mut model = model(800, 400);
        for _ in 0..3 {
            model.quarter_turn();
        }
        model.set_fine_rotation(-10.0);
        let recorded = model.crop().unwrap();
        assert_eq!(recorded.millidegrees(), -100_000);

        let mut seeded = super::tests::model(800, 400);
        seeded.seed(recorded);
        assert_eq!(seeded.millidegrees(), -100_000);
        assert_eq!(seeded.crop(), Some(recorded));
    }

    #[test]
    fn a_seeded_model_gives_back_the_framing_it_was_seeded_with() {
        for (horizontal, vertical) in [(false, false), (true, false), (false, true), (true, true)] {
            for degrees in [0.0, 12.0, -45.0, 89.0] {
                for quarters in 0..4 {
                    let mut model = model(1201, 803);
                    for _ in 0..quarters {
                        model.quarter_turn();
                    }
                    model.set_fine_rotation(degrees);
                    if horizontal {
                        model.flip_horizontal();
                    }
                    if vertical {
                        model.flip_vertical();
                    }
                    // A rectangle in the middle, and one dragged out to the extent's far edges.
                    let middle = Rect::new(37.25, 41.75, 300.5, 200.25);
                    for dragged in [false, true] {
                        model.rect = middle;
                        if dragged {
                            model.drag(Grip::SOUTH_EAST, model.rect(), (1e6, 1e6));
                        }
                        let recorded = model.crop().unwrap();

                        let mut seeded = super::tests::model(1201, 803);
                        seeded.seed(recorded);
                        assert_eq!(
                            seeded.crop(),
                            Some(recorded),
                            "{quarters} quarters, {degrees}°, flips {horizontal}/{vertical}, dragged {dragged}"
                        );
                        assert_eq!(seeded.ratio(), None, "seeding locked a ratio");
                    }
                }
            }
        }
    }

    // gui-crop-3, 1.2: swap and reset

    #[test]
    fn a_swap_under_sixteen_nine_yields_nine_sixteen_with_the_lock_still_on() {
        let mut model = model(3000, 2000);
        model.set_ratio(Some(16.0 / 9.0));
        assert!(model.swap(Some(9.0 / 16.0)));
        let rect = model.rect();
        near(rect.width / rect.height, 9.0 / 16.0, 1e-9, "the swapped ratio");
        assert_eq!(model.ratio(), Some(9.0 / 16.0), "the lock came off");
        assert_inside(&model);
    }

    #[test]
    fn a_free_swap_exchanges_width_and_height_exactly() {
        let mut model = model(3000, 2000);
        model.rect = Rect::new(100.0, 200.0, 640.0, 480.0);
        assert!(model.swap(None));
        assert_eq!(model.rect(), Rect::new(100.0, 200.0, 480.0, 640.0));
        assert_eq!(model.ratio(), None);
    }

    #[test]
    fn a_swap_that_would_pass_the_extent_shrinks_and_keeps_its_new_proportions() {
        let mut model = model(3000, 2000);
        model.rect = Rect::new(0.0, 0.0, 3000.0, 1500.0);
        model.ratio = Some(2.0);
        model.swap(Some(0.5));
        let rect = model.rect();
        assert_eq!((rect.width, rect.height), (1000.0, 2000.0), "not shrunk to the extent's height");
        assert_eq!((rect.x, rect.y), (0.0, 0.0), "the top-left moved");
        assert_inside(&model);

        // Free, the same: each edge held to the extent.
        let mut model = super::tests::model(3000, 2000);
        model.rect = Rect::new(500.0, 0.0, 2500.0, 1000.0);
        model.swap(None);
        assert_eq!(model.rect(), Rect::new(500.0, 0.0, 1000.0, 2000.0));
    }

    #[test]
    fn reset_after_everything_records_as_no_framing() {
        let mut model = model(1200, 800);
        model.quarter_turn();
        model.set_fine_rotation(12.0);
        model.flip_horizontal();
        model.flip_vertical();
        model.set_ratio(Some(4.0 / 3.0));
        model.drag(Grip::BODY, model.rect(), (10.0, 10.0));
        model.drag(Grip::SOUTH_EAST, model.rect(), (-100.0, -50.0));

        assert!(model.reset());
        assert_eq!((model.millidegrees(), model.flips(), model.ratio()), (0, (false, false), None));

        let mut files = Files::default();
        files.admit(vec![record("/photos/a.jpg", 1200, 800)]);
        let mut framings = Framings::default();
        assert!(
            !framings.set(&files, Path::new("/photos/a.jpg"), model.crop()),
            "a reset model recorded a framing"
        );
        assert!(!model.reset(), "a reset model reset again");
    }

    // gui-crop-3, 1.3: typed dimensions

    #[test]
    fn a_typed_width_is_exact() {
        let mut model = model(6000, 4000);
        assert!(model.set_width(2560));
        assert_eq!(model.crop().map(|crop| crop.width()), Some(2560));
        // Offset by a fraction, the rounding still lands on the typed width.
        model.rect.x = 10.4;
        model.set_width(2559);
        model.set_width(2560);
        assert_eq!(model.crop().map(|crop| crop.width()), Some(2560));
    }

    #[test]
    fn a_width_larger_than_the_photograph_is_clamped_to_it() {
        let mut model = model(6000, 4000);
        model.rect = Rect::new(100.0, 0.0, 1000.0, 1000.0);
        model.set_width(9000);
        assert_eq!((model.rect().x, model.rect().width), (0.0, 6000.0));
        model.set_height(1);
        assert_eq!(model.rect().height, model.min_edge(), "a height under the minimum was kept");
    }

    #[test]
    fn sixteen_nine_typed_at_1920_gives_1080() {
        let mut model = model(6000, 4000);
        model.set_ratio(Some(16.0 / 9.0));
        model.set_width(1920);
        assert_eq!(model.crop().map(|crop| (crop.width(), crop.height())), Some((1920, 1080)));
        model.set_height(720);
        assert_eq!(model.crop().map(|crop| (crop.width(), crop.height())), Some((1280, 720)));
    }

    #[test]
    fn a_locked_width_whose_height_passes_the_extent_shrinks_both() {
        let mut model = model(3000, 1000);
        model.set_ratio(Some(16.0 / 9.0));
        model.set_width(3000);
        let rect = model.rect();
        assert!(rect.height <= 1000.0 + 1e-9, "{rect:?} passes the extent");
        let crop = model.crop().unwrap();
        assert!(
            (f64::from(crop.width()) - f64::from(crop.height()) * 16.0 / 9.0).abs() <= 1.0,
            "{crop:?} is not 16:9 within a pixel"
        );
        assert_inside(&model);
    }

    #[test]
    fn a_free_width_leaves_the_height_unchanged() {
        let mut model = model(6000, 4000);
        model.rect = Rect::new(0.0, 0.0, 3000.0, 1234.0);
        assert!(model.set_width(2000));
        assert_eq!(model.rect().height, 1234.0);
        assert!(!model.set_width(2000), "the same width again changed something");
    }
}
