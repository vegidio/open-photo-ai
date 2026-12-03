//! The `Cropper` entity and its element: the turned photograph fitted in its pane, and the rectangle over it with its
//! outline, its thirds grid and eight handles, moved and resized by the pointer and magnified by the wheel and the
//! pinch.
//!
//! Raw GPUI (see the module's notes): one `canvas` paints and registers the pointer's window-wide listeners, inside a
//! `div` that takes the wheel and the pinch, as the preview's canvas does. The element only maps pixels to the
//! [`Model`]; every rule about where the rectangle may be is the model's.
//!
//! **Layout** (`gui_tauri`'s `p-1.5` and `ClippedBackground`):
//!
//! | Region | What it is |
//! |--------|------------|
//! | pane | whatever the owner gives the element, filled. |
//! | boundary | the pane inset by [`HANDLE_RING`]; the extent is fitted (contain) and centred inside it at scale 1. |
//! | photograph clip | the boundary, so a magnified photograph never fills the ring and every pixel drawn is reachable. |
//! | stencil clip | the pane, so a handle on the photograph's edge overhangs into the ring and is drawn whole. |
//!
//! **Motion** (design D1, D2). Every operation changes the [`Model`] at once. What is drawn is a [`Pose`], the model's
//! drawing in window pixels, sampled each render through Kit's `transition_with_status`: over [`MOTION`] on GPUI's
//! `ease_in_out` after a mirror, a quarter turn, a reset or a ratio, and at once after anything else. While it moves,
//! the photograph is the latest in-between frame [`Turned`] warped through the pose's map, and no press, wheel or
//! pinch is taken (design D5).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::motion::{MotionStatus, ReducedMotion, Transition, transition_with_status};

use gpui_kit::{
    App, AppContext, Bounds, Context, CursorStyle, DispatchPhase, Entity, EventEmitter, Hitbox, HitboxBehavior, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    PinchEvent, Pixels, Point, Render, RenderImage, ScrollDelta, ScrollEvent, Size, Styled, Subscription, Task,
    WeakEntity, Window, canvas, div, fill, point, px, size, white,
};

use super::geometry::{Grip, Model, Rect};
use super::pose::Pose;
use super::turned::{Transform, Turned};
use crate::images::backend::{self, Keep};
use crate::images::crop::Crop;
use crate::images::{ImageRecord, Rendition};

/// The longest edge of the rendition the cropper turns: the reference's `CROP_DIALOG_BOUND`, which covers the pane at
/// 2x on wide windows and is what a 60-megapixel photograph reduces to.
pub const CROPPER_BOUND: u32 = 3072;

/// The ring inside the pane that keeps the handles whole: the reference's `p-1.5`.
pub const HANDLE_RING: f32 = 6.0;

/// A handle's drawn square.
const HANDLE: f32 = 10.0;

/// A handle's hit square, wider than its drawing, as the widget's handler wrapper is.
const HANDLE_HIT: f32 = 20.0;

/// How far either side of an edge's line the edge takes the pointer.
const EDGE_BAND: f32 = 6.0;

/// How long a mirror, a quarter turn, a reset or a ratio takes to draw: `react-advanced-cropper`'s default transition.
pub const MOTION: Duration = Duration::from_millis(350);

/// How much one wheel or pinch event magnifies, as a ratio of the current scale: `CROP_ZOOM_WHEEL_RATIO`.
const ZOOM_RATIO: f64 = 0.025;

// The stencil's colours, read from `react-advanced-cropper` 0.20.1's own stylesheet (`dist/style.css`), which
// `gui_tauri` imports unmodified: `.advanced-cropper { color: white }` is what `currentColor` resolves to below it.
/// `.advanced-cropper-simple-line`: `rgba(255, 255, 255, 0.3)`.
fn line_colour() -> Hsla {
    white().opacity(0.3)
}

/// `.advanced-cropper-simple-line--hover`: `white`.
fn hover_line_colour() -> Hsla {
    white()
}

/// `.advanced-cropper-stencil-grid`: `rgba(255, 255, 255, 0.4)`, the colour of its cells' `currentColor` borders.
/// Each line is two cells' borders laid over each other, so on screen it composites to `1 - 0.6²` = 0.64 (measured
/// side by side with `gui_tauri`, gui-crop-3 task 5.1).
fn grid_colour() -> Hsla {
    white().opacity(1.0 - 0.6 * 0.6)
}

/// `.advanced-cropper-simple-handler`: `background: currentColor`, white.
fn handle_colour() -> Hsla {
    white()
}

/// The model, the turned picture or the view changed in a way the owner shows: emitted after every operation and every
/// drag event that changed the model. A zoom or a pan never emits it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropperChanged;

/// How closely the cropper is looking: a magnification and the point of the extent drawn at the boundary's middle.
/// A view over the model, never part of it: [`Model::crop`] never reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    /// 1 is the extent fitted inside the boundary.
    pub scale: f64,
    /// In the extent's pixels.
    pub centre: (f64, f64),
}

/// Where the element is laid out and how the model maps onto it.
///
/// `screen = boundary centre + (model − zoom centre) × fit × zoom`. The rendition's size never appears: the turned image
/// is painted into the extent's screen rectangle whatever its own pixel size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub pane: Bounds<Pixels>,
    pub boundary: Bounds<Pixels>,
    extent: (f64, f64),
    /// Screen pixels per model pixel at scale 1.
    fit: f64,
    zoom: Zoom,
}

impl Layout {
    fn new(pane: Bounds<Pixels>, extent: (f64, f64), zoom: Zoom) -> Self {
        let ring = px(HANDLE_RING);
        let boundary = Bounds::new(
            point(pane.origin.x + ring, pane.origin.y + ring),
            size((pane.size.width - ring * 2.0).max(px(0.0)), (pane.size.height - ring * 2.0).max(px(0.0))),
        );
        let (width, height) = (f64::from(f32::from(boundary.size.width)), f64::from(f32::from(boundary.size.height)));
        let fit = if extent.0 <= 0.0 || extent.1 <= 0.0 { 0.0 } else { (width / extent.0).min(height / extent.1) };
        Self { pane, boundary, extent, fit, zoom }
    }

    /// Screen pixels per model pixel.
    pub fn scale(&self) -> f64 {
        self.fit * self.zoom.scale
    }

    fn boundary_centre(&self) -> (f64, f64) {
        let centre = self.boundary.center();
        (f64::from(f32::from(centre.x)), f64::from(f32::from(centre.y)))
    }

    /// The window point a model point is drawn at.
    pub fn to_screen(self, model: (f64, f64)) -> Point<Pixels> {
        let (cx, cy) = self.boundary_centre();
        let scale = self.scale();
        point(
            px((cx + (model.0 - self.zoom.centre.0) * scale) as f32),
            px((cy + (model.1 - self.zoom.centre.1) * scale) as f32),
        )
    }

    /// The model point drawn at a window point.
    pub fn to_model(self, screen: Point<Pixels>) -> (f64, f64) {
        let (cx, cy) = self.boundary_centre();
        let scale = self.scale();
        if scale <= 0.0 {
            return self.zoom.centre;
        }
        (
            self.zoom.centre.0 + (f64::from(f32::from(screen.x)) - cx) / scale,
            self.zoom.centre.1 + (f64::from(f32::from(screen.y)) - cy) / scale,
        )
    }

    /// A model rectangle's screen bounds.
    pub fn to_screen_rect(self, rect: Rect) -> Bounds<Pixels> {
        let origin = self.to_screen((rect.x, rect.y));
        let scale = self.scale();
        Bounds::new(origin, size(px((rect.width * scale) as f32), px((rect.height * scale) as f32)))
    }

    /// Where the turned photograph is drawn.
    pub fn extent_on_screen(&self) -> Bounds<Pixels> {
        self.to_screen_rect(Rect::new(0.0, 0.0, self.extent.0, self.extent.1))
    }

    /// The part of the extent the boundary shows, in model pixels.
    pub fn visible(&self) -> Rect {
        let start = self.to_model(self.boundary.origin);
        let end = self.to_model(self.boundary.bottom_right());
        let (x, y) = (start.0.max(0.0), start.1.max(0.0));
        let (right, bottom) = (end.0.min(self.extent.0).max(x), end.1.min(self.extent.1).max(y));
        Rect::new(x, y, right - x, bottom - y)
    }
}

/// The zoom a request asks for, held so the view stays usable and the rectangle stays reachable.
///
/// - The scale goes no lower than fitted, and no higher than the scale at which the visible area is the rectangle's
///   size on one axis: the widget's restriction that the visible area may not be smaller than the coordinates.
/// - On an axis where the magnified extent overflows the boundary, the extent keeps covering the boundary, and the
///   rectangle stays inside the visible area, since the widget confines it there. Elsewhere the extent is centred.
fn clamp_zoom(zoom: Zoom, extent: (f64, f64), boundary: Size<Pixels>, fit: f64, rect: Rect) -> Zoom {
    let boundary = (f64::from(f32::from(boundary.width)), f64::from(f32::from(boundary.height)));
    if fit <= 0.0 || !zoom.scale.is_finite() {
        return Zoom { scale: 1.0, centre: (extent.0 / 2.0, extent.1 / 2.0) };
    }
    let ceiling = (boundary.0 / (fit * rect.width)).min(boundary.1 / (fit * rect.height)).max(1.0);
    let scale = zoom.scale.clamp(1.0, ceiling);
    let axis = |centre: f64, extent: f64, boundary: f64, low: f64, high: f64| {
        let half = boundary / (2.0 * fit * scale);
        if extent <= 2.0 * half + 1e-9 {
            return extent / 2.0;
        }
        let lowest = half.max(high - half);
        let highest = (extent - half).min(low + half);
        centre.min(highest).max(lowest)
    };
    Zoom {
        scale,
        centre: (
            axis(zoom.centre.0, extent.0, boundary.0, rect.x, rect.right()),
            axis(zoom.centre.1, extent.1, boundary.1, rect.y, rect.bottom()),
        ),
    }
}

/// What the pointer is over, or holding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A handle, an edge or the body of the rectangle.
    Grip(Grip),
    /// The photograph outside the rectangle: a drag there pans a magnified view.
    Photograph,
}

/// The cursor for a grip, `dragging` or only hovered.
///
/// GPUI has no `move` cursor, so the body takes the closest it has: a parity gap for the side-by-side.
pub fn cursor_for(target: Option<Target>, dragging: bool) -> CursorStyle {
    let Some(Target::Grip(grip)) = target else { return CursorStyle::Arrow };
    match (grip.horizontal, grip.vertical) {
        (0, 0) if dragging => CursorStyle::ClosedHand,
        (0, 0) => CursorStyle::OpenHand,
        (-1, -1) | (1, 1) => CursorStyle::ResizeUpLeftDownRight,
        (1, -1) | (-1, 1) => CursorStyle::ResizeUpRightDownLeft,
        (0, _) => CursorStyle::ResizeUpDown,
        _ => CursorStyle::ResizeLeftRight,
    }
}

/// Where a handle of `grip` sits on `rect`'s screen bounds.
fn handle_centre(rect: Bounds<Pixels>, grip: Grip) -> Point<Pixels> {
    let along = |start: Pixels, length: Pixels, direction: i8| start + length * ((f32::from(direction) + 1.0) / 2.0);
    point(
        along(rect.origin.x, rect.size.width, grip.horizontal),
        along(rect.origin.y, rect.size.height, grip.vertical),
    )
}

/// What is under `at`: a handle (corners first), then an edge band, then the body, then the photograph.
fn hit_test(layout: &Layout, rect: Rect, at: Point<Pixels>) -> Option<Target> {
    let on_screen = layout.to_screen_rect(rect);
    let half_hit = px(HANDLE_HIT / 2.0);
    for grip in Grip::HANDLES {
        let centre = handle_centre(on_screen, grip);
        if (at.x - centre.x).abs() <= half_hit && (at.y - centre.y).abs() <= half_hit {
            return Some(Target::Grip(grip));
        }
    }

    let band = px(EDGE_BAND);
    let (left, right) = (on_screen.left(), on_screen.right());
    let (top, bottom) = (on_screen.top(), on_screen.bottom());
    let within_x = at.x >= left - band && at.x <= right + band;
    let within_y = at.y >= top - band && at.y <= bottom + band;
    let edge = if within_y && (at.x - left).abs() <= band {
        Some(Grip::WEST)
    } else if within_y && (at.x - right).abs() <= band {
        Some(Grip::EAST)
    } else if within_x && (at.y - top).abs() <= band {
        Some(Grip::NORTH)
    } else if within_x && (at.y - bottom).abs() <= band {
        Some(Grip::SOUTH)
    } else {
        None
    };
    if let Some(edge) = edge {
        return Some(Target::Grip(edge));
    }
    if on_screen.contains(&at) {
        return Some(Target::Grip(Grip::BODY));
    }
    let drawn = layout.extent_on_screen().intersect(&layout.boundary);
    drawn.contains(&at).then_some(Target::Photograph)
}

/// A drag in progress: what it holds, where it began, and the rectangle and zoom it began from.
#[derive(Debug, Clone, Copy)]
struct Drag {
    target: Target,
    start: Point<Pixels>,
    rect: Rect,
    zoom: Zoom,
}

/// The cropper: the model, the turned picture, the zoom, and the pointer's state.
pub struct Cropper {
    model: Model,
    turned: Entity<Turned>,
    zoom: Zoom,
    /// The pane as last laid out, which the pointer and the wheel map through.
    pane: Rc<Cell<Option<Bounds<Pixels>>>>,
    hovered: Option<Target>,
    drag: Option<Drag>,
    /// The photograph's turn as drawn, unwrapped: every change adds the shortest way from the model's previous turn to
    /// its new one, so a reset from 90 runs back to 0 and a quarter turn from 350 runs on to 360 (design D1).
    degrees: f64,
    /// The model's turn when `degrees` was last moved, in millidegrees.
    millidegrees: i32,
    /// Set by a mirror, a quarter turn, a reset or a ratio, and consumed by the next render: that render's change of
    /// pose is animated. Every other change lands at once.
    animate: bool,
    /// Whether the pose was moving at the last render: presses, the wheel and the pinch are ignored meanwhile.
    moving: bool,
    /// The pose drawn at the last render.
    pose: Option<Pose>,
    /// The pose the last render moved towards.
    target: Option<Pose>,
    _source: Task<()>,
    _turned: Subscription,
}

impl EventEmitter<CropperChanged> for Cropper {}

impl Cropper {
    /// The cropper over `record`'s photograph at the defaults: the whole of it, no turn, no mirror, free.
    ///
    /// Asks for an unframed rendition at [`CROPPER_BOUND`], whatever framing is recorded, as `gui-crop` requires, and
    /// keeps the decode, so a photograph the canvas already decoded is not decoded again.
    pub fn new(record: &ImageRecord, cx: &mut Context<Self>) -> Self {
        let photo = record.dimensions.unwrap_or_default();
        // Nothing is enlarged, so the rendition's longest edge is the photograph's up to the bound.
        let model = Model::new(photo, photo.0.max(photo.1).min(CROPPER_BOUND));
        let turned = cx.new(Turned::new);
        let source = Self::request_source(record.path.clone(), record.identity.clone(), turned.downgrade(), cx);
        let observing = cx.observe(&turned, |_, _, cx| cx.notify());
        let extent = model.extent();
        Self {
            model,
            turned,
            zoom: Zoom { scale: 1.0, centre: (extent.0 / 2.0, extent.1 / 2.0) },
            pane: Rc::default(),
            hovered: None,
            drag: None,
            degrees: 0.0,
            millidegrees: 0,
            animate: false,
            moving: false,
            pose: None,
            target: None,
            _source: source,
            _turned: observing,
        }
    }

    fn request_source(
        path: PathBuf,
        identity: Option<String>,
        turned: WeakEntity<Turned>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Some(identity) = identity else { return Task::ready(()) };
        let rendition = Rendition { identity, bound: CROPPER_BOUND, crop: None };
        let rendering = backend::backend(cx).render(path, rendition, Keep::Decoded, cx);
        cx.spawn(async move |_, cx| {
            if let Some(source) = rendering.await {
                let _ = turned.update(cx, |turned, cx| turned.set_source(source, cx));
            }
        })
    }

    // ── Operations ──────────────────────────────────────────────────────────────────────────────────────────────────

    /// Sets the fine rotation, in degrees, held to -90..=90.
    pub fn set_fine_rotation(&mut self, degrees: f64, cx: &mut Context<Self>) {
        let changed = self.model.set_fine_rotation(degrees);
        self.changed(changed, true, false, cx);
    }

    /// Turns a quarter clockwise from the quarter turn at or below the current turn, zeroing the fine rotation.
    pub fn quarter_turn(&mut self, cx: &mut Context<Self>) {
        let changed = self.model.quarter_turn();
        self.changed(changed, true, true, cx);
    }

    /// Mirrors the photograph left to right.
    pub fn flip_horizontal(&mut self, cx: &mut Context<Self>) {
        let changed = self.model.flip_horizontal();
        self.changed(changed, true, true, cx);
    }

    /// Mirrors the photograph top to bottom.
    pub fn flip_vertical(&mut self, cx: &mut Context<Self>) {
        let changed = self.model.flip_vertical();
        self.changed(changed, true, true, cx);
    }

    /// Locks the ratio (width over height), or releases it for `None`.
    pub fn set_ratio(&mut self, ratio: Option<f64>, cx: &mut Context<Self>) {
        let changed = self.model.set_ratio(ratio);
        self.changed(changed, false, true, cx);
    }

    /// Opens the cropper on a recorded framing: its mirrors, its turn and its rectangle, the ratio free.
    pub fn seed(&mut self, crop: Crop, cx: &mut Context<Self>) {
        let before = self.transform();
        let changed = self.model.seed(crop);
        let turned = self.transform() != before;
        self.changed(changed, turned, false, cx);
    }

    /// Swaps the rectangle's width and height, locking `ratio` (the inverse of the one in force) or none.
    pub fn swap(&mut self, ratio: Option<f64>, cx: &mut Context<Self>) {
        let changed = self.model.swap(ratio);
        self.changed(changed, false, false, cx);
    }

    /// Sets the rectangle's width to `pixels` of the photograph; under a lock the height follows.
    pub fn set_width(&mut self, pixels: u32, cx: &mut Context<Self>) {
        let changed = self.model.set_width(pixels);
        self.changed(changed, false, false, cx);
    }

    /// Sets the rectangle's height to `pixels` of the photograph; under a lock the width follows.
    pub fn set_height(&mut self, pixels: u32, cx: &mut Context<Self>) {
        let changed = self.model.set_height(pixels);
        self.changed(changed, false, false, cx);
    }

    /// Every control back at its default, and the view back to fitted. A rectangle covering the whole photograph
    /// already pins the zoom's ceiling at 1; this only says so.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        let before = self.transform();
        let changed = self.model.reset();
        let turned = self.transform() != before;
        let extent = self.model.extent();
        let fitted = Zoom { scale: 1.0, centre: (extent.0 / 2.0, extent.1 / 2.0) };
        if std::mem::replace(&mut self.zoom, fitted) != fitted {
            self.animate = true;
            cx.notify();
        }
        self.changed(changed, turned, true, cx);
    }

    /// After an operation: moves the drawn turn, asks for a new turned picture where the turn or a mirror may have
    /// moved, keeps the zoom valid for the new extent and rectangle, and tells the owner. `animate` says whether the
    /// next render moves the pose over [`MOTION`] or at once.
    fn changed(&mut self, changed: bool, transform: bool, animate: bool, cx: &mut Context<Self>) {
        if !changed {
            return;
        }
        self.animate = animate;
        let millidegrees = self.model.millidegrees();
        let delta = (millidegrees - self.millidegrees + 180_000).rem_euclid(360_000) - 180_000;
        self.degrees += f64::from(delta) / 1_000.0;
        self.millidegrees = millidegrees;
        if transform {
            let wanted = self.transform();
            let moving = animate && !cx.reduce_motion();
            self.turned.update(cx, |turned, cx| {
                // The picture on screen becomes the motion's first frame before the settled turn is asked for.
                if moving {
                    turned.start_motion();
                }
                turned.request(wanted, cx);
            });
        }
        self.zoom = self.clamped(self.zoom);
        cx.emit(CropperChanged);
        cx.notify();
    }

    fn transform(&self) -> Transform {
        let (flip_horizontal, flip_vertical) = self.model.flips();
        Transform { flip_horizontal, flip_vertical, millidegrees: self.model.millidegrees() }
    }

    // ── Readers ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The rectangle's dimensions in the photograph's pixels, as the framing would record them.
    pub fn rectangle(&self) -> (u32, u32) {
        self.model.crop().map_or((0, 0), |crop| (crop.width(), crop.height()))
    }

    /// The fine rotation, in degrees.
    pub fn fine_rotation(&self) -> f64 {
        self.model.fine_rotation()
    }

    /// The locked ratio, width over height, or `None` while free.
    pub fn ratio(&self) -> Option<f64> {
        self.model.ratio()
    }

    /// Whether the photograph is mirrored left to right and top to bottom.
    pub fn flips(&self) -> (bool, bool) {
        self.model.flips()
    }

    /// The shortest either edge of the rectangle may be, in the photograph's pixels: what an emptied field commits.
    pub fn min_edge(&self) -> f64 {
        self.model.min_edge()
    }

    /// The framing the cropper describes.
    pub fn crop(&self) -> Option<Crop> {
        self.model.crop()
    }

    /// The pose drawn at the last render, and whether it was moving.
    #[cfg(test)]
    pub fn drawn_pose(&self) -> Option<(Pose, bool)> {
        self.pose.map(|pose| (pose, self.moving))
    }

    /// The pose the model is drawn at, at rest: what a motion ends on.
    fn target_pose(&self, layout: &Layout) -> Pose {
        let extent = self.model.extent();
        let centre = layout.to_screen((extent.0 / 2.0, extent.1 / 2.0));
        let (flip_horizontal, flip_vertical) = self.model.flips();
        let sign = |mirrored: bool| if mirrored { -1.0 } else { 1.0 };
        Pose {
            degrees: self.degrees,
            mirror: (sign(flip_horizontal), sign(flip_vertical)),
            centre: (f64::from(f32::from(centre.x)), f64::from(f32::from(centre.y))),
            scale: layout.scale(),
            rect: layout.to_screen_rect(self.model.rect()),
        }
    }

    /// The layout as last measured, at the current zoom.
    pub fn layout(&self) -> Option<Layout> {
        self.pane.get().map(|pane| Layout::new(pane, self.model.extent(), self.zoom))
    }

    // ── Zoom ────────────────────────────────────────────────────────────────────────────────────────────────────────

    fn clamped(&self, zoom: Zoom) -> Zoom {
        let extent = self.model.extent();
        match self.layout() {
            Some(layout) => clamp_zoom(zoom, extent, layout.boundary.size, layout.fit, self.model.rect()),
            None => Zoom { scale: 1.0, centre: (extent.0 / 2.0, extent.1 / 2.0) },
        }
    }

    /// One step of magnification about `at`, in for a positive `direction` and out for a negative one, whatever its
    /// magnitude: the point of the photograph under `at` stays under it, unless the clamp has to move it.
    fn zoom_by(&mut self, direction: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(layout) = self.layout() else { return };
        if direction == 0.0 || !direction.is_finite() || self.drag.is_some() || self.moving {
            return;
        }
        let factor = if direction > 0.0 { 1.0 + ZOOM_RATIO } else { 1.0 - ZOOM_RATIO };
        let held = layout.to_model(at);
        let scale = self.zoom.scale * factor;
        let (cx_, cy_) = layout.boundary_centre();
        let screen = (f64::from(f32::from(at.x)), f64::from(f32::from(at.y)));
        let centre = (
            held.0 - (screen.0 - cx_) / (layout.fit * scale),
            held.1 - (screen.1 - cy_) / (layout.fit * scale),
        );
        let zoom = self.clamped(Zoom { scale, centre });
        if zoom != self.zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    // ── Pointer ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// What the pointer at `at` would take.
    pub fn target_at(&self, at: Point<Pixels>) -> Option<Target> {
        hit_test(&self.layout()?, self.model.rect(), at)
    }

    /// The cursor the pointer at `at` shows.
    #[cfg(test)]
    pub fn cursor_at(&self, at: Point<Pixels>) -> CursorStyle {
        match self.drag {
            Some(drag) => cursor_for(Some(drag.target), true),
            None => cursor_for(self.target_at(at), false),
        }
    }

    fn press(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        // `gui_tauri`'s `disabled: transitions.active`: nothing is taken hold of while the pose moves.
        if self.moving {
            return;
        }
        let Some(target) = self.target_at(at) else { return };
        self.drag = Some(Drag { target, start: at, rect: self.model.rect(), zoom: self.zoom });
        cx.notify();
    }

    fn moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else {
            let hovered = self.target_at(at);
            if hovered != self.hovered {
                self.hovered = hovered;
                cx.notify();
            }
            return;
        };
        let Some(layout) = self.layout() else { return };
        let scale = layout.scale();
        if scale <= 0.0 {
            return;
        }
        let delta = (
            f64::from(f32::from(at.x - drag.start.x)) / scale,
            f64::from(f32::from(at.y - drag.start.y)) / scale,
        );
        match drag.target {
            Target::Grip(grip) => {
                if self.model.drag_within(grip, drag.rect, delta, layout.visible()) {
                    cx.emit(CropperChanged);
                    cx.notify();
                }
            }
            Target::Photograph => {
                // The photograph follows the pointer, so the view's centre moves the other way.
                let centre = (drag.zoom.centre.0 - delta.0, drag.zoom.centre.1 - delta.1);
                let zoom = self.clamped(Zoom { scale: drag.zoom.scale, centre });
                if zoom != self.zoom {
                    self.zoom = zoom;
                    cx.notify();
                }
            }
        }
    }

    fn release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.hovered = self.target_at(at);
            cx.notify();
        }
    }

    /// The edge drawn white: the one being dragged, or else the one hovered. A corner lights its two edges.
    fn lit(&self) -> Option<Grip> {
        let target = self.drag.map(|drag| drag.target).or(self.hovered);
        match target {
            Some(Target::Grip(grip)) if grip != Grip::BODY => Some(grip),
            _ => None,
        }
    }
}

/// The photograph to paint: a settled turn filling the extent, or a frame placed by the pose.
enum Picture {
    /// Painted into the extent's screen rectangle, whatever its own pixel size.
    Fitted(Arc<RenderImage>),
    /// Centred on the pose's centre, `per_pixel` window pixels for each of its own.
    Posed { image: Arc<RenderImage>, per_pixel: f64 },
}

/// What one frame paints, captured when it is rendered.
struct Frame {
    entity: WeakEntity<Cropper>,
    measured: Rc<Cell<Option<Bounds<Pixels>>>>,
    extent: (f64, f64),
    zoom: Zoom,
    rect: Rect,
    /// The pose to draw, once the pane has been measured; `None` draws the model as it stands.
    pose: Option<Pose>,
    picture: Option<Picture>,
    lit: Option<Grip>,
    /// The cursor a drag holds, whatever the pointer is over now.
    held: Option<CursorStyle>,
}

impl Render for Cropper {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let animate = std::mem::take(&mut self.animate);
        let pose = self.layout().map(|layout| {
            let target = self.target_pose(&layout);
            // Zero only for a render whose target moved without an action asking for motion: Kit's zero-duration
            // policy adopts the target whenever the motion's start differs from it, so passing it on a render that
            // changed nothing (a frame landing, a hover) would cut a running motion short. While the target stands
            // still Kit keeps the policy the motion started with, whatever is passed.
            let policy = if self.target == Some(target) || animate {
                Transition::new(MOTION).ease(gpui_kit::ease_in_out).reduced_motion(ReducedMotion::Finish)
            } else {
                Transition::new(Duration::ZERO)
            };
            self.target = Some(target);
            transition_with_status("crop-pose", target, policy, window, cx)
        });
        self.moving = pose.is_some_and(|pose| matches!(pose.status, MotionStatus::Running | MotionStatus::Delayed));
        let pose = pose.map(|pose| pose.value);
        self.pose = pose;

        let moving = self.moving;
        self.turned.update(cx, |turned, cx| match pose {
            Some(pose) if moving => turned.request_frame(pose.linear_map(), cx),
            _ => turned.end_motion(cx),
        });
        let picture = self.picture(pose, cx);

        let frame = Frame {
            entity: cx.entity().downgrade(),
            measured: self.pane.clone(),
            extent: self.model.extent(),
            zoom: self.zoom,
            rect: self.model.rect(),
            pose,
            picture,
            lit: self.lit(),
            held: self.drag.map(|drag| cursor_for(Some(drag.target), true)),
        };

        div()
            .id("cropper")
            .debug_selector(|| "cropper".into())
            .relative()
            .size_full()
            // Every event is one step, whatever its size, as the widget's wheel is. Up magnifies.
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let delta = match event.delta {
                    ScrollDelta::Pixels(delta) => f32::from(delta.y),
                    ScrollDelta::Lines(delta) => delta.y,
                };
                this.zoom_by(delta, event.position, cx);
                cx.stop_propagation();
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                this.zoom_by(event.delta, event.position, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.press(event.position, cx)),
            )
            .child(
                canvas(
                    |bounds, window, _| (bounds, window.insert_hitbox(bounds, HitboxBehavior::Normal)),
                    move |_, (pane, hitbox), window, cx| paint(&frame, pane, &hitbox, window, cx),
                )
                .absolute()
                .size_full(),
            )
    }
}

impl Cropper {
    /// What to paint the photograph with: the in-between frame while one is up (moving, or waiting for the settled
    /// turn), placed by the pose; otherwise the settled turn, filling the extent.
    fn picture(&self, pose: Option<Pose>, cx: &App) -> Option<Picture> {
        let turned = self.turned.read(cx);
        let photo = self.model.photo_longest_edge();
        if let (Some(pose), Some((image, base))) = (pose, turned.frame())
            && base > 0
        {
            let per_pixel = pose.scale * photo / f64::from(base);
            return Some(Picture::Posed { image: image.clone(), per_pixel });
        }
        turned.drawn().map(|(image, _)| Picture::Fitted(image.clone()))
    }
}

/// Where `picture` is painted, in window pixels. Both kinds follow the pose once there is one, so the photograph moves
/// with the rectangle even when no in-between frame is up: a reset that only returns the magnification, or a ratio
/// whose clamp moves the view, slides the settled picture rather than snapping it. A settled picture fills the extent
/// at the pose's scale, centred on the pose's centre; at rest that is the layout's own placement of the extent.
fn picture_bounds(
    picture: &Picture,
    pose: Option<Pose>,
    extent: (f64, f64),
    layout: &Layout,
) -> Option<Bounds<Pixels>> {
    let centred = |pose: Pose, width: f64, height: f64| {
        Bounds::new(
            point(px((pose.centre.0 - width / 2.0) as f32), px((pose.centre.1 - height / 2.0) as f32)),
            gpui_kit::size(px(width as f32), px(height as f32)),
        )
    };
    match (picture, pose) {
        (Picture::Fitted(_), None) => Some(layout.extent_on_screen()),
        (Picture::Fitted(_), Some(pose)) => Some(centred(pose, extent.0 * pose.scale, extent.1 * pose.scale)),
        (Picture::Posed { image, per_pixel }, Some(pose)) => {
            let size = image.size(0);
            Some(centred(pose, f64::from(size.width.0) * per_pixel, f64::from(size.height.0) * per_pixel))
        }
        (Picture::Posed { .. }, None) => None,
    }
}

/// Paints one frame; see the module's layout table for the two clips.
fn paint(frame: &Frame, pane: Bounds<Pixels>, hitbox: &Hitbox, window: &mut Window, cx: &mut App) {
    if frame.measured.replace(Some(pane)) != Some(pane) {
        // The first frame, or a resize: the zoom is held again against the new boundary.
        let entity = frame.entity.clone();
        cx.defer(move |cx| {
            let _ = entity.update(cx, |this, cx| {
                let zoom = this.clamped(this.zoom);
                if zoom != this.zoom {
                    this.zoom = zoom;
                }
                cx.notify();
            });
        });
    }
    let layout = Layout::new(pane, frame.extent, frame.zoom);

    // Clipped to the boundary, not the pane: `ClippedBackground`.
    if let Some(picture) = &frame.picture
        && let Some(placed) = picture_bounds(picture, frame.pose, frame.extent, &layout)
    {
        let image = match picture {
            Picture::Fitted(image) | Picture::Posed { image, .. } => image.clone(),
        };
        let _ = window.paint_image(layout.boundary, placed, Default::default(), image, 0, false);
    }
    let stencil = frame.pose.map_or_else(|| layout.to_screen_rect(frame.rect), |pose| pose.rect);
    paint_stencil(stencil, frame.lit, window);

    let cursor = frame
        .held
        .unwrap_or_else(|| cursor_for(hit_test(&layout, frame.rect, window.mouse_position()), false));
    window.set_cursor_style(cursor, hitbox);

    // Window-wide, so a drag carried past the pane keeps going and its release ends it wherever it is.
    let entity = frame.entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            let _ = entity.update(cx, |this, cx| this.moved(event.position, cx));
        }
    });
    let entity = frame.entity.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
            let _ = entity.update(cx, |this, cx| this.release(event.position, cx));
        }
    });
}

/// The outline, the thirds grid and the handles, under the pane's mask (the element's own). Nothing outside the
/// rectangle is painted: the surround is not dimmed.
fn paint_stencil(on_screen: Bounds<Pixels>, lit: Option<Grip>, window: &mut Window) {
    let (left, top) = (on_screen.left(), on_screen.top());
    let (width, height) = (on_screen.size.width, on_screen.size.height);
    let one = px(1.0);
    let vertical = |x: Pixels| Bounds::new(point(x, top), size(one, height));
    let horizontal = |y: Pixels| Bounds::new(point(left, y), size(width, one));

    // The thirds grid first, so the outline sits over its ends. Each line is centred on its third, as the widget's
    // cell borders are, rather than starting at it.
    let half = px(0.5);
    for third in [1.0 / 3.0, 2.0 / 3.0] {
        window.paint_quad(fill(vertical(left + width * third - half), grid_colour()));
        window.paint_quad(fill(horizontal(top + height * third - half), grid_colour()));
    }

    let colour = |on: bool| if on { hover_line_colour() } else { line_colour() };
    let lit = lit.unwrap_or(Grip::BODY);
    window.paint_quad(fill(horizontal(top), colour(lit.vertical == -1)));
    window.paint_quad(fill(horizontal(on_screen.bottom() - one), colour(lit.vertical == 1)));
    window.paint_quad(fill(vertical(left), colour(lit.horizontal == -1)));
    window.paint_quad(fill(vertical(on_screen.right() - one), colour(lit.horizontal == 1)));

    for square in handle_squares(on_screen) {
        window.paint_quad(fill(square, handle_colour()));
    }
}

/// The eight drawn handles on a rectangle's screen bounds: squares centred on its corners and its edges' midpoints.
fn handle_squares(on_screen: Bounds<Pixels>) -> impl Iterator<Item = Bounds<Pixels>> {
    let half = px(HANDLE / 2.0);
    Grip::HANDLES.into_iter().map(move |grip| {
        let centre = handle_centre(on_screen, grip);
        Bounds::new(point(centre.x - half, centre.y - half), size(px(HANDLE), px(HANDLE)))
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::Duration;

    use gpui_kit as gpui;
    use gpui_kit::{
        Bounds, CursorStyle, Entity, Modifiers, MouseButton, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent,
        TestAppContext, VisualTestContext, point, px, size,
    };

    use super::{
        CROPPER_BOUND, Cropper, CropperChanged, HANDLE_RING, Layout, MOTION, Picture, Zoom, handle_centre,
        handle_squares, picture_bounds,
    };
    use crate::crop::geometry::{Grip, Model, Rect};
    use crate::crop::pose::Pose;
    use crate::images::backend::Keep;
    use crate::images::backend::scripted::Scripted;
    use crate::images::crop::tests::crop;
    use crate::images::files::tests::record;
    use crate::images::{ImageRecord, files, framings};

    const PATH: &str = "/photos/a.jpg";

    /// A 1200x800 photograph's cropper in an 800x600 window, its source rendition landed.
    fn open(cx: &mut TestAppContext) -> (Entity<Cropper>, Scripted, &mut VisualTestContext) {
        open_record(record(PATH, 1200, 800), cx)
    }

    fn open_record(
        record: ImageRecord,
        cx: &mut TestAppContext,
    ) -> (Entity<Cropper>, Scripted, &mut VisualTestContext) {
        cx.update(|cx| {
            files::init(cx);
            framings::init(cx);
        });
        let scripted = cx.update(Scripted::install);
        let opened = record.clone();
        let (cropper, cx) = cx.add_window_view(move |_, cx| Cropper::new(&opened, cx));
        cx.simulate_resize(size(px(800.0), px(600.0)));
        cx.run_until_parked();
        let identity = record.identity.clone().unwrap();
        scripted.land(&identity, Some((1200, 800)));
        cx.run_until_parked();
        (cropper, scripted, cx)
    }

    fn layout(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Layout {
        cropper.read_with(cx, |cropper, _| cropper.layout()).expect("the cropper was laid out")
    }

    fn rect(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Rect {
        cropper.read_with(cx, |cropper, _| cropper.model.rect())
    }

    fn drawn(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Option<Arc<gpui_kit::RenderImage>> {
        cropper.read_with(cx, |cropper, cx| cropper.turned.read(cx).drawn().map(|(image, _)| image.clone()))
    }

    fn count_changes(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Rc<Cell<usize>> {
        let changes = Rc::new(Cell::new(0));
        let counting = changes.clone();
        cx.update(|_, cx| {
            cx.subscribe(cropper, move |_, _: &CropperChanged, _| counting.set(counting.get() + 1)).detach();
        });
        changes
    }

    fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(from, None, Modifiers::default());
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    fn near(actual: f64, expected: f64, tolerance: f64, what: &str) {
        assert!((actual - expected).abs() <= tolerance, "{what}: {actual} is not {expected}");
    }

    fn handle(layout: &Layout, rect: Rect, grip: Grip) -> Point<Pixels> {
        handle_centre(layout.to_screen_rect(rect), grip)
    }

    /// Drags the south-east handle inwards so the rectangle is a third of the photograph, centred, so the zoom has room.
    fn shrink_to_middle(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) {
        let layout = layout(cropper, cx);
        let whole = rect(cropper, cx);
        drag(handle(&layout, whole, Grip::NORTH_WEST), layout.to_screen((400.0, 266.0)), cx);
        let layout = super::tests::layout(cropper, cx);
        drag(handle(&layout, rect(cropper, cx), Grip::SOUTH_EAST), layout.to_screen((800.0, 533.0)), cx);
    }

    // 3.1

    #[gpui::test]
    fn it_asks_for_one_unframed_rendition_even_when_the_image_is_framed(cx: &mut TestAppContext) {
        cx.update(|cx| {
            files::init(cx);
            framings::init(cx);
            files::files(cx).update(cx, |files, _| {
                files.admit(vec![record(PATH, 1200, 800)]);
            });
            framings::set(Path::new(PATH), Some(crop(10, 10, 100, 100, 5_000, true, false)), cx);
        });
        assert!(cx.update(|cx| framings::get(Path::new(PATH), cx)).is_some(), "the fixture has no framing");
        let scripted = cx.update(Scripted::install);
        let (_, cx) = cx.add_window_view(|_, cx| Cropper::new(&record(PATH, 1200, 800), cx));
        cx.run_until_parked();

        let asked = scripted.state().asked.borrow().clone();
        assert_eq!(asked.len(), 1, "{asked:?}");
        let (rendition, keep) = &asked[0];
        assert_eq!((rendition.bound, rendition.crop, *keep), (CROPPER_BOUND, None, Keep::Decoded));
    }

    #[gpui::test]
    fn each_operation_emits_once_and_a_no_op_emits_nothing(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let changes = count_changes(&cropper, cx);
        let expect = |cx: &mut VisualTestContext,
                      operate: &dyn Fn(&mut Cropper, &mut gpui_kit::Context<Cropper>),
                      emitted: usize,
                      what: &str| {
            let before = changes.get();
            cropper.update(cx, |cropper, cx| operate(cropper, cx));
            cx.run_until_parked();
            assert_eq!(changes.get() - before, emitted, "{what}");
        };

        expect(cx, &|c, cx| c.set_fine_rotation(10.0, cx), 1, "a fine rotation");
        expect(cx, &|c, cx| c.set_fine_rotation(10.0, cx), 0, "the same fine rotation again");
        assert_eq!(cropper.read_with(cx, |c, _| c.fine_rotation()), 10.0);
        expect(cx, &|c, cx| c.quarter_turn(cx), 1, "a quarter turn");
        assert_eq!(cropper.read_with(cx, |c, _| c.fine_rotation()), 0.0, "a quarter turn kept the fine rotation");
        expect(cx, &|c, cx| c.flip_horizontal(cx), 1, "a horizontal mirror");
        expect(cx, &|c, cx| c.flip_vertical(cx), 1, "a vertical mirror");
        expect(cx, &|c, cx| c.set_ratio(Some(1.5), cx), 1, "a ratio");
        expect(cx, &|c, cx| c.set_ratio(Some(1.5), cx), 0, "the same ratio again");
        expect(cx, &|c, cx| c.set_ratio(None, cx), 1, "releasing the ratio");
        expect(cx, &|c, cx| c.set_ratio(None, cx), 0, "releasing it again");
    }

    #[gpui::test]
    fn a_turn_or_a_mirror_asks_for_a_new_picture_and_a_ratio_does_not(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let source = drawn(&cropper, cx).expect("the source is drawn");

        cropper.update(cx, |cropper, cx| cropper.set_ratio(Some(1.0), cx));
        cx.run_until_parked();
        assert!(Arc::ptr_eq(&drawn(&cropper, cx).unwrap(), &source), "a ratio turned the picture");

        let mut last = source;
        for operation in 0..4 {
            cropper.update(cx, |cropper, cx| match operation {
                0 => cropper.set_fine_rotation(3.0, cx),
                1 => cropper.quarter_turn(cx),
                2 => cropper.flip_horizontal(cx),
                _ => cropper.flip_vertical(cx),
            });
            cx.run_until_parked();
            let now = drawn(&cropper, cx).unwrap();
            assert!(!Arc::ptr_eq(&now, &last), "an operation did not turn the picture again");
            last = now;
        }
    }

    // 4.1

    #[gpui::test]
    fn the_photograph_is_fitted_as_large_as_the_boundary_allows(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let layout = layout(&cropper, cx);
        let pane = cx.debug_bounds("cropper").expect("the cropper is drawn");
        assert_eq!(layout.pane, pane, "the element does not fill its pane");

        let ring = px(HANDLE_RING);
        assert_eq!(layout.boundary.origin, point(pane.origin.x + ring, pane.origin.y + ring));
        let drawn = layout.extent_on_screen();
        // 1200x800 in a 788x588 boundary: the width binds.
        assert!((drawn.size.width - layout.boundary.size.width).abs() < px(0.01), "{drawn:?} is not fitted");
        assert!(drawn.size.height < layout.boundary.size.height);
        assert!((drawn.center().y - layout.boundary.center().y).abs() < px(0.01), "{drawn:?} is not centred");
    }

    #[gpui::test]
    fn every_handle_at_the_photographs_edge_is_drawn_whole(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        // Square, so the extent touches the boundary on both axes.
        cropper.update(cx, |cropper, cx| cropper.set_ratio(Some(1.5), cx));
        let layout = layout(&cropper, cx);
        for square in handle_squares(layout.to_screen_rect(rect(&cropper, cx))) {
            assert!(
                square.left() >= layout.pane.left()
                    && square.top() >= layout.pane.top()
                    && square.right() <= layout.pane.right()
                    && square.bottom() <= layout.pane.bottom(),
                "{square:?} is cut by the pane {:?}",
                layout.pane
            );
        }
    }

    #[test]
    fn screen_and_model_round_trip_within_a_pixel() {
        let pane = Bounds::new(point(px(40.0), px(30.0)), size(px(812.0), px(612.0)));
        for scale in [1.0, 3.0] {
            let layout = Layout::new(pane, (1200.0, 800.0), Zoom { scale, centre: (500.0, 420.0) });
            for model in [(0.0, 0.0), (500.0, 420.0), (731.25, 99.5), (1200.0, 800.0)] {
                let back = layout.to_model(layout.to_screen(model));
                assert!(
                    (back.0 - model.0).abs() * layout.scale() < 1.0 && (back.1 - model.1).abs() * layout.scale() < 1.0,
                    "{model:?} came back as {back:?} at {scale}"
                );
            }
        }
    }

    // 4.2

    #[gpui::test]
    fn dragging_the_south_east_handle_resizes_from_the_north_west(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let layout = layout(&cropper, cx);
        let at = handle(&layout, rect(&cropper, cx), Grip::SOUTH_EAST);

        drag(at, point(at.x - px(100.0), at.y - px(50.0)), cx);

        let rect = rect(&cropper, cx);
        assert_eq!((rect.x, rect.y), (0.0, 0.0), "the north-west anchor moved");
        let per_pixel = 1.0 / layout.scale();
        near(rect.width, 1200.0 - 100.0 * per_pixel, 1e-3, "width");
        near(rect.height, 800.0 - 50.0 * per_pixel, 1e-3, "height");
        let reported = cropper.read_with(cx, |cropper, _| cropper.rectangle());
        assert_eq!(reported, (rect.width.round() as u32, rect.height.round() as u32), "rectangle() lags the drag");
    }

    #[gpui::test]
    fn dragging_the_body_moves_it_and_stops_at_the_photographs_edge(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let before = rect(&cropper, cx);
        let layout = layout(&cropper, cx);
        let middle = layout.to_screen(before.centre());

        drag(middle, point(middle.x + px(30.0), middle.y), cx);
        let moved = rect(&cropper, cx);
        near(moved.x - before.x, 30.0 / layout.scale(), 1e-3, "the body did not follow the pointer");
        assert_eq!((moved.width, moved.height), (before.width, before.height));

        let middle = layout.to_screen(moved.centre());
        drag(middle, point(middle.x + px(2_000.0), middle.y - px(2_000.0)), cx);
        let stopped = rect(&cropper, cx);
        assert_eq!((stopped.right(), stopped.y), (1200.0, 0.0), "the body went past the photograph");
        assert_eq!((stopped.width, stopped.height), (before.width, before.height), "the body resized the rectangle");
    }

    #[gpui::test]
    fn a_drag_under_a_locked_ratio_keeps_it(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        cropper.update(cx, |cropper, cx| cropper.set_ratio(Some(4.0 / 3.0), cx));
        cx.run_until_parked();
        for grip in [Grip::SOUTH_EAST, Grip::NORTH, Grip::WEST] {
            let layout = layout(&cropper, cx);
            let at = handle(&layout, rect(&cropper, cx), grip);
            drag(at, point(at.x + px(37.0), at.y + px(61.0)), cx);
            let rect = rect(&cropper, cx);
            assert!((rect.width - rect.height * 4.0 / 3.0).abs() <= 1.0, "{grip:?} broke 4:3: {rect:?}");
        }
    }

    #[gpui::test]
    fn each_grip_reports_its_cursor(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let layout = layout(&cropper, cx);
        let rect = rect(&cropper, cx);
        let cursor = |at: Point<Pixels>, cx: &mut VisualTestContext| cropper.read_with(cx, |c, _| c.cursor_at(at));

        for (grip, expected) in [
            (Grip::NORTH_WEST, CursorStyle::ResizeUpLeftDownRight),
            (Grip::SOUTH_EAST, CursorStyle::ResizeUpLeftDownRight),
            (Grip::NORTH_EAST, CursorStyle::ResizeUpRightDownLeft),
            (Grip::SOUTH_WEST, CursorStyle::ResizeUpRightDownLeft),
            (Grip::NORTH, CursorStyle::ResizeUpDown),
            (Grip::SOUTH, CursorStyle::ResizeUpDown),
            (Grip::EAST, CursorStyle::ResizeLeftRight),
            (Grip::WEST, CursorStyle::ResizeLeftRight),
        ] {
            assert_eq!(cursor(handle(&layout, rect, grip), cx), expected, "{grip:?}");
        }
        // An edge away from its handle, inside the band.
        let on_screen = layout.to_screen_rect(rect);
        let along_top = point(on_screen.left() + on_screen.size.width / 4.0, on_screen.top() + px(4.0));
        assert_eq!(cursor(along_top, cx), CursorStyle::ResizeUpDown);
        assert_eq!(cursor(layout.to_screen(rect.centre()), cx), CursorStyle::OpenHand);
        assert_eq!(cursor(layout.to_screen((50.0, 50.0)), cx), CursorStyle::Arrow, "the photograph outside");
    }

    // 4.3

    fn wheel(at: Point<Pixels>, up: bool, cx: &mut VisualTestContext) {
        let delta = if up { 3.0 } else { -3.0 };
        cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(delta))),
            ..Default::default()
        });
        cx.run_until_parked();
    }

    fn zoom(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Zoom {
        cropper.read_with(cx, |cropper, _| cropper.zoom)
    }

    #[gpui::test]
    fn a_wheel_event_magnifies_about_the_pointer_and_changes_no_framing(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let changes = count_changes(&cropper, cx);
        let (rectangle, crop) = cropper.read_with(cx, |c, _| (c.rectangle(), c.crop()));
        let before = layout(&cropper, cx);
        let at = before.to_screen((600.0, 400.0));
        let held = before.to_model(at);

        wheel(at, true, cx);

        let after = layout(&cropper, cx);
        near(zoom(&cropper, cx).scale, 1.025, 1e-12, "one step");
        let still = after.to_model(at);
        near(still.0, held.0, 1e-6, "the point under the pointer moved in x");
        near(still.1, held.1, 1e-6, "the point under the pointer moved in y");
        assert_eq!(
            cropper.read_with(cx, |c, _| (c.rectangle(), c.crop())),
            (rectangle, crop),
            "a zoom changed the framing"
        );
        assert_eq!(changes.get(), 0, "a zoom emitted CropperChanged");
    }

    #[gpui::test]
    fn zoom_stops_at_fitted_and_at_the_rectangle_filling_ceiling(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let at = layout(&cropper, cx).boundary.center();
        wheel(at, true, cx);
        assert_eq!(zoom(&cropper, cx).scale, 1.0, "the whole photograph's rectangle left room to magnify");

        shrink_to_middle(&cropper, cx);
        wheel(at, false, cx);
        assert_eq!(zoom(&cropper, cx).scale, 1.0, "zoomed out past fitted");

        for _ in 0..400 {
            wheel(at, true, cx);
        }
        let layout = layout(&cropper, cx);
        let rect = layout.to_screen_rect(rect(&cropper, cx));
        let fills = (rect.size.width - layout.boundary.size.width).abs() < px(0.01)
            || (rect.size.height - layout.boundary.size.height).abs() < px(0.01);
        assert!(
            fills,
            "the ceiling is not where the rectangle fills the boundary: {rect:?} in {:?}",
            layout.boundary
        );
        let ceiling = zoom(&cropper, cx).scale;
        wheel(at, true, cx);
        assert_eq!(zoom(&cropper, cx).scale, ceiling, "zoomed past the ceiling");
    }

    #[gpui::test]
    fn magnified_until_it_fills_the_boundary_the_rectangle_reaches_the_drawn_edge(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let at = layout(&cropper, cx).boundary.center();
        // Magnified until the drawn photograph overflows the boundary on both axes.
        for _ in 0..30 {
            wheel(at, true, cx);
        }
        let layout = layout(&cropper, cx);
        let drawn = layout.extent_on_screen();
        assert!(drawn.size.height > layout.boundary.size.height, "the photograph does not fill the boundary");

        // Every edge dragged outwards as far as it will go reaches the boundary, which is the drawn photograph's edge.
        for grip in [Grip::NORTH_WEST, Grip::SOUTH_EAST] {
            let at = handle(&layout, rect(&cropper, cx), grip);
            let far = px(5_000.0) * f32::from(grip.horizontal);
            drag(at, point(at.x + far, at.y + far), cx);
        }
        let reached = layout.to_screen_rect(rect(&cropper, cx));
        for (edge, boundary) in [
            (reached.left(), layout.boundary.left()),
            (reached.top(), layout.boundary.top()),
            (reached.right(), layout.boundary.right()),
            (reached.bottom(), layout.boundary.bottom()),
        ] {
            assert!(
                (edge - boundary).abs() < px(0.5),
                "a strip is drawn the rectangle cannot reach: {reached:?} in {:?}",
                layout.boundary
            );
        }
        assert_eq!(zoom(&cropper, cx), layout.zoom, "dragging the rectangle moved the view");
    }

    #[gpui::test]
    fn a_drag_on_the_photograph_outside_the_rectangle_pans_and_keeps_the_rectangle_in_view(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let at = layout(&cropper, cx).boundary.center();
        for _ in 0..10 {
            wheel(at, true, cx);
        }
        let changes = count_changes(&cropper, cx);
        let before = zoom(&cropper, cx);
        let layout = layout(&cropper, cx);
        let outside = point(layout.boundary.left() + px(10.0), layout.boundary.top() + px(10.0));
        assert_eq!(cropper.read_with(cx, |c, _| c.target_at(outside)), Some(super::Target::Photograph));

        drag(outside, point(outside.x + px(5_000.0), outside.y + px(5_000.0)), cx);

        let after = zoom(&cropper, cx);
        assert!(after.centre.0 < before.centre.0 && after.centre.1 < before.centre.1, "the view did not pan");
        let visible = super::tests::layout(&cropper, cx).visible();
        let rect = rect(&cropper, cx);
        assert!(
            rect.x >= visible.x - 1e-9 && rect.y >= visible.y - 1e-9,
            "the pan pushed the rectangle out of view"
        );
        assert_eq!(changes.get(), 0, "a pan emitted CropperChanged");
    }

    // gui-crop-3, 1.4

    #[gpui::test]
    fn the_dialogs_operations_emit_once_and_a_no_op_emits_nothing(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let changes = count_changes(&cropper, cx);
        let expect = |cx: &mut VisualTestContext,
                      operate: &dyn Fn(&mut Cropper, &mut gpui_kit::Context<Cropper>),
                      emitted: usize,
                      what: &str| {
            let before = changes.get();
            cropper.update(cx, |cropper, cx| operate(cropper, cx));
            cx.run_until_parked();
            assert_eq!(changes.get() - before, emitted, "{what}");
        };
        let framing = crop(100, 50, 600, 400, 7_000, true, false);

        expect(cx, &|c, cx| c.seed(framing, cx), 1, "a seed");
        expect(cx, &|c, cx| c.seed(framing, cx), 0, "the same seed again");
        assert_eq!(cropper.read_with(cx, |c, _| (c.crop(), c.flips())), (Some(framing), (true, false)));
        expect(cx, &|c, cx| c.swap(None, cx), 1, "a swap");
        expect(cx, &|c, cx| c.set_width(500, cx), 1, "a width");
        expect(cx, &|c, cx| c.set_width(500, cx), 0, "the same width again");
        expect(cx, &|c, cx| c.set_height(300, cx), 1, "a height");
        expect(cx, &|c, cx| c.set_height(300, cx), 0, "the same height again");
        assert_eq!(cropper.read_with(cx, |c, _| c.rectangle()), (500, 300));
        expect(cx, &|c, cx| c.set_ratio(Some(1.5), cx), 1, "a ratio");
        assert_eq!(cropper.read_with(cx, |c, _| c.ratio()), Some(1.5));
        expect(cx, &|c, cx| c.reset(cx), 1, "a reset");
        expect(cx, &|c, cx| c.reset(cx), 0, "a reset at the defaults");
        assert_eq!(
            cropper.read_with(cx, |c, _| (c.ratio(), c.flips(), c.fine_rotation())),
            (None, (false, false), 0.0)
        );
    }

    #[gpui::test]
    fn a_seed_with_a_turn_asks_for_one_turned_picture(cx: &mut TestAppContext) {
        cx.update(|cx| {
            files::init(cx);
            framings::init(cx);
        });
        let scripted = cx.update(Scripted::install);
        let opened = record(PATH, 1200, 800);
        let (cropper, cx) = cx.add_window_view(move |_, cx| Cropper::new(&opened, cx));
        cx.simulate_resize(size(px(800.0), px(600.0)));
        cx.run_until_parked();

        // Seeded as the shell seeds it, before the source has landed.
        let framing = crop(10, 10, 500, 300, 33_000, false, true);
        cropper.update(cx, |cropper, cx| cropper.seed(framing, cx));
        scripted.land(&record(PATH, 1200, 800).identity.unwrap(), Some((1200, 800)));
        cx.run_until_parked();

        assert_eq!(scripted.state().asked.borrow().len(), 1, "the seed asked for a second rendition");
        let drawn = cropper.read_with(cx, |cropper, cx| cropper.turned.read(cx).drawn().map(|(_, turn)| turn));
        let wanted = super::Transform { flip_horizontal: false, flip_vertical: true, millidegrees: 33_000 };
        assert_eq!(drawn, Some(wanted), "the picture is not turned as seeded");

        // A seed that moves only the rectangle turns nothing again.
        let before = drawn_image(&cropper, cx);
        cropper.update(cx, |cropper, cx| cropper.seed(crop(20, 20, 400, 300, 33_000, false, true), cx));
        cx.run_until_parked();
        assert!(
            Arc::ptr_eq(&drawn_image(&cropper, cx), &before),
            "a seed of the same turn turned the picture again"
        );
    }

    fn drawn_image(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Arc<gpui_kit::RenderImage> {
        drawn(cropper, cx).expect("a picture is drawn")
    }

    #[gpui::test]
    fn a_reset_from_a_magnified_view_returns_to_fitted(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let at = layout(&cropper, cx).boundary.center();
        for _ in 0..10 {
            wheel(at, true, cx);
        }
        assert!(zoom(&cropper, cx).scale > 1.0, "the fixture is not magnified");

        cropper.update(cx, |cropper, cx| cropper.reset(cx));
        cx.run_until_parked();
        assert_eq!(zoom(&cropper, cx).scale, 1.0);
        assert_eq!(rect(&cropper, cx), Rect::new(0.0, 0.0, 1200.0, 800.0));
    }

    #[gpui::test]
    fn a_pinch_takes_the_same_step_as_a_wheel_event(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let at = layout(&cropper, cx).boundary.center();
        cx.simulate_event(PinchEvent { position: at, delta: 0.4, ..Default::default() });
        cx.run_until_parked();
        near(zoom(&cropper, cx).scale, 1.025, 1e-12, "a pinch in, whatever its size");
        cx.simulate_event(PinchEvent { position: at, delta: 0.01, ..Default::default() });
        cx.simulate_event(PinchEvent { position: at, delta: -0.3, ..Default::default() });
        cx.run_until_parked();
        near(zoom(&cropper, cx).scale, 1.025 * 1.025 * 0.975, 1e-12, "a pinch out, whatever its size");
    }

    // gui-crop-motion

    fn next_frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
    }

    /// The pose drawn at the last render, and whether it was moving.
    fn drawn_pose(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> (Pose, bool) {
        cropper.read_with(cx, |cropper, _| cropper.drawn_pose()).expect("the cropper was rendered")
    }

    /// The pose the model is drawn at, at rest.
    fn target(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Pose {
        cropper.read_with(cx, |cropper, _| cropper.target_pose(&cropper.layout().unwrap()))
    }

    /// Operates, renders, and moves the clock `after` on to draw the frame there.
    fn act(
        cropper: &Entity<Cropper>,
        operate: impl FnOnce(&mut Cropper, &mut gpui_kit::Context<Cropper>),
        after: Duration,
        cx: &mut VisualTestContext,
    ) -> (Pose, bool) {
        cropper.update(cx, operate);
        cx.run_until_parked();
        step(cropper, after, cx)
    }

    fn step(cropper: &Entity<Cropper>, by: Duration, cx: &mut VisualTestContext) -> (Pose, bool) {
        cx.executor().advance_clock(by);
        next_frame(cx);
        cx.run_until_parked();
        drawn_pose(cropper, cx)
    }

    const HALFWAY: Duration = Duration::from_millis(175);

    type Operation = fn(&mut Cropper, &mut gpui_kit::Context<Cropper>);

    #[gpui::test]
    fn each_animated_action_is_on_its_way_at_half_time_and_lands_on_the_models_drawing(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let actions: [(&str, Operation); 4] = [
            ("a horizontal mirror", |c, cx| c.flip_horizontal(cx)),
            ("a quarter turn", |c, cx| c.quarter_turn(cx)),
            ("a ratio", |c, cx| c.set_ratio(Some(0.8), cx)),
            ("a reset", |c, cx| c.reset(cx)),
        ];
        for (what, operate) in actions {
            let before = drawn_pose(&cropper, cx).0;
            let (halfway, moving) = act(&cropper, operate, HALFWAY, cx);
            let end = target(&cropper, cx);
            assert!(moving, "{what} was not moving at 175 ms");
            assert_ne!(halfway, before, "{what} had not started");
            assert_ne!(halfway, end, "{what} had already landed");

            let (landed, moving) = step(&cropper, MOTION - HALFWAY + Duration::from_millis(1), cx);
            assert!(!moving, "{what} was still moving after 350 ms");
            assert_eq!(landed, end, "{what} did not land on the model's drawing");
        }
    }

    #[gpui::test]
    fn the_slider_a_drag_typing_the_swap_and_the_zoom_land_at_once(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let immediate: [(&str, Operation); 5] = [
            ("the slider", |c, cx| c.set_fine_rotation(12.0, cx)),
            ("a typed width", |c, cx| c.set_width(500, cx)),
            ("a typed height", |c, cx| c.set_height(300, cx)),
            ("the swap", |c, cx| c.swap(None, cx)),
            ("the slider back", |c, cx| c.set_fine_rotation(0.0, cx)),
        ];
        for (what, operate) in immediate {
            cropper.update(cx, operate);
            cx.run_until_parked();
            let (pose, moving) = drawn_pose(&cropper, cx);
            assert!(!moving, "{what} animated");
            assert_eq!(pose, target(&cropper, cx), "{what} did not land at once");
        }

        // A drag.
        let layout = layout(&cropper, cx);
        let at = handle(&layout, rect(&cropper, cx), Grip::SOUTH_EAST);
        drag(at, point(at.x - px(40.0), at.y - px(20.0)), cx);
        let (pose, moving) = drawn_pose(&cropper, cx);
        assert!(!moving, "a drag animated");
        assert_eq!(pose, target(&cropper, cx), "a drag did not land at once");

        // The zoom.
        let at = layout.boundary.center();
        wheel(at, true, cx);
        assert!(zoom(&cropper, cx).scale > 1.0, "the fixture did not magnify");
        let (pose, moving) = drawn_pose(&cropper, cx);
        assert!(!moving, "a zoom animated");
        assert_eq!(pose, target(&cropper, cx), "a zoom did not land at once");
    }

    #[gpui::test]
    fn the_drawn_angle_runs_the_way_the_action_took_it(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        act(&cropper, |c, cx| c.quarter_turn(cx), MOTION * 2, cx);
        assert_eq!(drawn_pose(&cropper, cx).0.degrees, 90.0);

        // A reset from 90 turns back to 0, not on to 360.
        let (halfway, _) = act(&cropper, |c, cx| c.reset(cx), HALFWAY, cx);
        assert!(
            halfway.degrees > 0.0 && halfway.degrees < 90.0,
            "a reset from 90 ran through {}",
            halfway.degrees
        );
        assert_eq!(step(&cropper, MOTION, cx).0.degrees, 0.0);

        // Three quarter turns and 80 more is 350; a quarter turn from there runs on to 360, not back to 0.
        for _ in 0..3 {
            act(&cropper, |c, cx| c.quarter_turn(cx), MOTION * 2, cx);
        }
        act(&cropper, |c, cx| c.set_fine_rotation(80.0, cx), Duration::ZERO, cx);
        assert_eq!(drawn_pose(&cropper, cx).0.degrees, 350.0);
        let (halfway, _) = act(&cropper, |c, cx| c.quarter_turn(cx), HALFWAY, cx);
        assert!(
            halfway.degrees > 350.0 && halfway.degrees < 360.0,
            "a quarter turn from 350 ran through {}",
            halfway.degrees
        );
        assert_eq!(step(&cropper, MOTION, cx).0.degrees, 360.0);
    }

    #[gpui::test]
    fn the_settled_picture_is_not_drawn_while_moving(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        act(&cropper, |c, cx| c.quarter_turn(cx), HALFWAY, cx);
        let (settled, painted) = cropper.read_with(cx, |c, cx| {
            let settled = c.turned.read(cx).drawn().map(|(image, transform)| (image.clone(), transform));
            (settled, c.picture(c.pose, cx))
        });
        let (settled, transform) = settled.expect("the settled turn landed");
        assert_eq!(transform.millidegrees, 90_000, "the fixture's settled turn has not landed");
        let Some(Picture::Posed { image, .. }) = painted else {
            panic!("a moving photograph is painted fitted")
        };
        assert!(!Arc::ptr_eq(&image, &settled), "the settled turn is drawn while moving");

        step(&cropper, MOTION, cx);
        let painted = cropper.read_with(cx, |c, cx| c.picture(c.pose, cx));
        let Some(Picture::Fitted(image)) = painted else {
            panic!("the settled turn is not drawn after the motion")
        };
        assert!(Arc::ptr_eq(&image, &settled));
    }

    #[gpui::test]
    fn halfway_through_a_ratio_the_stencil_is_between_the_two_rectangles(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let from = drawn_pose(&cropper, cx).0.rect;
        let (halfway, _) = act(&cropper, |c, cx| c.set_ratio(Some(0.8), cx), HALFWAY, cx);
        let to = target(&cropper, cx).rect;
        let photograph = drawn_pose(&cropper, cx).0;
        let (fx, tx, hx) = (from.left(), to.left(), halfway.rect.left());
        let (fw, tw, hw) = (from.size.width, to.size.width, halfway.rect.size.width);
        assert!(fx < hx && hx < tx, "the left edge {hx:?} is not between {fx:?} and {tx:?}");
        assert!(tw < hw && hw < fw, "the width {hw:?} is not between {tw:?} and {fw:?}");
        assert_eq!((halfway.rect.top(), halfway.rect.size.height), (to.top(), to.size.height));
        assert_eq!(
            (photograph.degrees, photograph.mirror, photograph.centre, photograph.scale),
            (0.0, (1.0, 1.0), target(&cropper, cx).centre, target(&cropper, cx).scale),
            "a ratio moved the photograph"
        );
    }

    #[gpui::test]
    fn a_press_while_moving_starts_no_drag_and_the_same_press_after_it_does(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        act(&cropper, |c, cx| c.quarter_turn(cx), Duration::from_millis(100), cx);
        let turned_rect = rect(&cropper, cx);
        let at = handle(&layout(&cropper, cx), turned_rect, Grip::SOUTH_EAST);
        let to = point(at.x - px(60.0), at.y - px(60.0));

        drag(at, to, cx);
        assert_eq!(rect(&cropper, cx), turned_rect, "a press during the turn dragged the rectangle");
        let changes = count_changes(&cropper, cx);
        let at_rest = step(&cropper, MOTION, cx).0;
        assert_eq!(at_rest.rect, layout(&cropper, cx).to_screen_rect(turned_rect), "the turn did not end in place");
        assert_eq!(changes.get(), 0);

        drag(at, to, cx);
        assert_ne!(rect(&cropper, cx), turned_rect, "the same press after the turn did not drag");
    }

    #[gpui::test]
    fn the_wheel_and_the_pinch_are_ignored_while_moving(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        shrink_to_middle(&cropper, cx);
        let at = layout(&cropper, cx).boundary.center();
        act(&cropper, |c, cx| c.flip_vertical(cx), Duration::from_millis(100), cx);
        wheel(at, true, cx);
        cx.simulate_event(PinchEvent { position: at, delta: 0.4, ..Default::default() });
        cx.run_until_parked();
        assert_eq!(zoom(&cropper, cx).scale, 1.0, "the view magnified mid-motion");
    }

    #[gpui::test]
    fn a_second_quarter_turn_mid_motion_carries_on_to_a_half_turn(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let (first, _) = act(&cropper, |c, cx| c.quarter_turn(cx), HALFWAY, cx);
        assert!(first.degrees > 0.0 && first.degrees < 90.0);

        // Pressed again at this instant: the drawing carries on from where it is.
        cropper.update(cx, |c, cx| c.quarter_turn(cx));
        cx.run_until_parked();
        let (carried, moving) = drawn_pose(&cropper, cx);
        assert!(moving);
        assert!(
            (carried.degrees - first.degrees).abs() < 1e-9,
            "the angle jumped from {} to {}",
            first.degrees,
            carried.degrees
        );

        let mut last = carried.degrees;
        for _ in 0..7 {
            let (now, _) = step(&cropper, Duration::from_millis(50), cx);
            assert!(
                now.degrees >= last && now.degrees - last < 45.0,
                "the angle jumped from {last} to {}",
                now.degrees
            );
            last = now.degrees;
        }
        assert_eq!(step(&cropper, MOTION, cx).0.degrees, 180.0);
    }

    #[gpui::test]
    fn applying_mid_motion_records_the_actions_result(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        let (_, moving) = act(&cropper, |c, cx| c.set_ratio(Some(16.0 / 9.0), cx), HALFWAY, cx);
        assert!(moving);
        let mut model = Model::new((1200, 800), 1200);
        model.set_ratio(Some(16.0 / 9.0));
        assert_eq!(cropper.read_with(cx, |c, _| c.crop()), model.crop());
        assert_eq!(cropper.read_with(cx, |c, _| c.rectangle()), (1200, 675));
    }

    #[gpui::test]
    fn under_reduced_motion_every_action_lands_in_one_render(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let actions: [(&str, Operation); 5] = [
            ("a horizontal mirror", |c, cx| c.flip_horizontal(cx)),
            ("a vertical mirror", |c, cx| c.flip_vertical(cx)),
            ("a quarter turn", |c, cx| c.quarter_turn(cx)),
            ("a ratio", |c, cx| c.set_ratio(Some(0.8), cx)),
            ("a reset", |c, cx| c.reset(cx)),
        ];
        for (what, operate) in actions {
            cropper.update(cx, operate);
            cx.run_until_parked();
            let (pose, moving) = drawn_pose(&cropper, cx);
            assert!(!moving, "{what} moved under reduced motion");
            assert_eq!(pose, target(&cropper, cx), "{what} did not land at once");
        }
    }

    /// Where the photograph was painted at the last render.
    fn painted(cropper: &Entity<Cropper>, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cropper
            .read_with(cx, |c, cx| {
                let picture = c.picture(c.pose, cx)?;
                picture_bounds(&picture, c.pose, c.model.extent(), &c.layout()?)
            })
            .expect("the photograph was painted")
    }

    #[gpui::test]
    fn a_reset_that_only_returns_the_magnification_slides_the_photograph_with_the_rectangle(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        // Magnifying needs a rectangle smaller than the photograph. Nothing here turns or mirrors it, so the reset
        // starts no in-between frames: the settled picture itself has to follow the pose.
        shrink_to_middle(&cropper, cx);
        let at = layout(&cropper, cx).boundary.center();
        for _ in 0..8 {
            wheel(at, true, cx);
        }
        assert!(zoom(&cropper, cx).scale > 1.0, "the fixture did not magnify");
        let zoomed = painted(&cropper, cx);

        let (halfway, moving) = act(&cropper, |c, cx| c.reset(cx), HALFWAY, cx);
        assert!(moving, "the reset did not animate");
        let fitted = layout(&cropper, cx).extent_on_screen();
        let drawn = painted(&cropper, cx);
        let (wz, wf, wd) = (zoomed.size.width, fitted.size.width, drawn.size.width);
        assert!(wf < wd && wd < wz, "the photograph is {wd:?} wide halfway, not between {wf:?} and {wz:?}");
        assert!(halfway.rect.size.width < wz, "the rectangle did not move with the photograph");

        step(&cropper, MOTION, cx);
        let rest = painted(&cropper, cx);
        for (got, want) in [
            (rest.left(), fitted.left()),
            (rest.top(), fitted.top()),
            (rest.size.width, fitted.size.width),
            (rest.size.height, fitted.size.height),
        ] {
            assert!((got - want).abs() < px(0.01), "at rest the photograph is at {rest:?}, not {fitted:?}");
        }
    }

    #[gpui::test]
    fn resetting_a_turned_photograph_mirrored_both_ways_narrows_it_to_a_point_midway(cx: &mut TestAppContext) {
        let (cropper, _, cx) = open(cx);
        for operate in [
            (|c, cx| c.quarter_turn(cx)) as Operation,
            |c, cx| c.flip_horizontal(cx),
            |c, cx| c.flip_vertical(cx),
            |c, cx| c.set_ratio(Some(0.8), cx),
        ] {
            act(&cropper, operate, MOTION * 2, cx);
        }
        let before = drawn_pose(&cropper, cx).0;
        assert_eq!((before.degrees, before.mirror), (90.0, (-1.0, -1.0)));

        let (halfway, moving) = act(&cropper, |c, cx| c.reset(cx), HALFWAY, cx);
        let end = target(&cropper, cx);
        assert!(moving);
        let (sx, sy) = halfway.mirror;
        assert!(sx.abs() < 0.2 && sy.abs() < 0.2, "the photograph is not near a point midway: ({sx}, {sy})");
        assert!(halfway.degrees > 0.0 && halfway.degrees < 90.0, "the turn ran through {}", halfway.degrees);
        assert!(halfway.rect != before.rect && halfway.rect != end.rect, "the rectangle is not on its way");

        let (landed, moving) = step(&cropper, MOTION, cx);
        assert!(!moving);
        assert_eq!((landed.degrees, landed.mirror, landed.rect), (0.0, (1.0, 1.0), end.rect));
    }
}
