//! The `Cropper` entity and its element: the turned photograph fitted in its pane, and the rectangle over it with its
//! outline, its thirds grid and eight handles, moved and resized by the pointer and magnified by the wheel and the
//! pinch.
//!
//! Raw GPUI (see the module's notes): one `canvas` paints and registers the pointer's window-wide listeners, inside a
//! `div` that takes the wheel and the pinch, as the preview's canvas does. The element only maps pixels to the
//! [`Model`]; every rule about where the rectangle may be is the model's.
//!
//! **Layout**:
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

use super::geometry::{FULL_TURN, Grip, Model, Rect};
use super::pose::Pose;
use super::turned::{Transform, Turned};
use crate::images::backend::{self, Keep};
use crate::images::crop::{Crop, MILLIDEGREES_PER_DEGREE};
use crate::images::{ImageRecord, Rendition};

/// The longest edge of the rendition the cropper turns, which covers the pane at
/// 2x on wide windows and is what a 60-megapixel photograph reduces to.
pub const CROPPER_BOUND: u32 = 3072;

/// The ring inside the pane that keeps the handles whole: 6px on every side.
pub const HANDLE_RING: f32 = 6.0;

/// A handle's drawn square.
const HANDLE: f32 = 10.0;

/// A handle's hit square, wider than its drawing.
const HANDLE_HIT: f32 = 20.0;

/// How far either side of an edge's line the edge takes the pointer.
const EDGE_BAND: f32 = 6.0;

/// How long a mirror, a quarter turn, a reset or a ratio takes to draw.
pub const MOTION: Duration = Duration::from_millis(350);

/// How much one wheel or pinch event magnifies, as a ratio of the current scale.
const ZOOM_RATIO: f64 = 0.025;

// The stencil's colours, all white at some opacity.

/// The model, the turned picture or the view changed in a way the owner shows: emitted after every operation and every
/// drag event that changed the model. A zoom or a pan never emits it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropperChanged;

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
        let delta = (millidegrees - self.millidegrees + FULL_TURN / 2).rem_euclid(FULL_TURN) - FULL_TURN / 2;
        self.degrees += f64::from(delta) / MILLIDEGREES_PER_DEGREE;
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
        // Nothing is taken hold of while the pose moves.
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
            // Every event is one step, whatever its size. Up magnifies.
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

mod hit;
mod layout;
mod paint;

pub use hit::{Target, cursor_for};
use hit::{handle_centre, hit_test};
use layout::clamp_zoom;
pub use layout::{Layout, Zoom};
use paint::{Frame, Picture, paint};
#[cfg(test)]
use paint::{handle_squares, picture_bounds};

#[cfg(test)]
mod tests;
