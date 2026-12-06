//! The Object Removal canvas: the photograph as the user framed it, the mask over it, and the brush ring, painted and
//! erased with the pointer and magnified with the wheel and the pinch.
//!
//! **Raw GPUI.** `gpui_kit::component` has no paint or canvas component, `gpui_kit::base` has no primitive that takes
//! pointer strokes over an image, and `img()` can neither draw a dashed ring nor take strokes: the finding the cropper
//! records too. One `canvas` paints and registers the pointer's window-wide listeners, inside a `div` that takes the
//! wheel, the pinch and the presses.
//!
//! **What is drawn.**
//! - The photograph: a rendition bounded at [`CROPPER_BOUND`], framed by the backend as the canvas frames it, fitted
//!   (contain) in the pane at 1x. The dotted surface behind shows until it lands.
//! - The mask: a straight-alpha BGRA overlay the rendition's size (GPUI's `RenderImage` holds straight alpha). Each of
//!   its pixels samples the mask's coverage, nearest, at the photograph point [`Framing::to_photo`] sends it to, and is
//!   the mask colour at the mask opacity where that is covered (half coverage or more, the line the mask counts, and
//!   exports, at) and clear elsewhere. A stroke re-samples only the box it dirtied, at most once a frame.
//! - The brush ring, the brush's size on screen, solid in Paint and dashed in Erase, with a dark 1px halo, around the
//!   pointer, which is a crosshair: GPUI 0.3.14 cannot hide the pointer.
//!
//! **Input.** Space is held through [`RemovalCanvas::set_space`], which the dialog calls from the keys reaching its
//! focused body: GPUI delivers a key only along the focused element's path, and the canvas is not on it. A left press
//! paints (or erases) unless Space is held; a left press with Space held, or a middle press,
//! pans. The wheel and the pinch zoom about the pointer, 1x to 8x, through [`views`]' geometry, on a view this canvas
//! holds: zoom is not remembered. Strokes go into the mask through [`brush`] and are recorded by [`History`].

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    App, BorderStyle, Bounds, Context, CursorStyle, DispatchPhase, EventEmitter, HitboxBehavior, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    PinchEvent, Pixels, Point, Render, RenderImage, Rgba, ScrollDelta, ScrollEvent, Size, Styled, Task, Window, canvas,
    div, point, px, quad, size, transparent_black,
};
use image::RgbaImage;
use opai::Mask;

use super::history::History;
use super::prefs::{Colour, RemovalPrefs};
use super::{Mode, Region, Tool, brush};
use crate::crop::cropper::CROPPER_BOUND;
use crate::images::backend::{self, Keep};
use crate::images::crop::{Crop, Framing};
use crate::images::pixels::render_image;
use crate::images::showing::fit_inside;
use crate::images::views::{self, View, ZOOM_WHEEL_STEP};
use crate::images::{ImageRecord, Rendition};

/// The ring's stroke.
const RING: Pixels = px(1.5);

/// The level at and above which a pixel of the mask is covered, and drawn.
const COVERED: u8 = 128;

/// The mask changed: a stroke ended, or an undo, a redo or a Clear changed it. Not emitted per pointer move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskChanged;

/// A pan in progress: where the pointer was pressed, and the view it started from.
#[derive(Debug, Clone, Copy)]
struct Pan {
    press: Point<Pixels>,
    from: View,
}

/// Where the photograph is drawn in the pane, and how its framed pixels map to the screen.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pane: Bounds<Pixels>,
    /// The framed photograph's size, in its own pixels.
    framed: (u32, u32),
    /// Its size drawn whole in the pane (1x).
    fitted: Size<f32>,
    view: View,
}

impl Layout {
    fn new(pane: Bounds<Pixels>, framed: (u32, u32), view: View) -> Self {
        let (width, height) = fit_inside((f32::from(pane.size.width), f32::from(pane.size.height)), framed, true);
        let fitted = size(width, height);
        Self { pane, framed, fitted, view: views::clamp(view, fitted, pane_size(pane)) }
    }

    /// The photograph as drawn: its top-left corner and its size on screen.
    pub fn plate(&self) -> Bounds<Pixels> {
        let offset = views::offset(self.view, self.fitted, pane_size(self.pane));
        Bounds::new(
            self.pane.origin + offset,
            size(px(self.fitted.width * self.view.scale), px(self.fitted.height * self.view.scale)),
        )
    }

    /// Screen pixels per pixel of the photograph, which framing does not scale.
    pub fn screen_per_photo(&self) -> f64 {
        if self.framed.0 == 0 {
            return 0.0;
        }
        f64::from(self.fitted.width * self.view.scale) / f64::from(self.framed.0)
    }

    /// The framed photograph's point under the screen point `at`.
    pub fn to_framed(self, at: Point<Pixels>) -> (f64, f64) {
        let plate = self.plate();
        let per = self.screen_per_photo();
        if per <= 0.0 {
            return (0.0, 0.0);
        }
        (
            f64::from(f32::from(at.x - plate.origin.x)) / per,
            f64::from(f32::from(at.y - plate.origin.y)) / per,
        )
    }

    /// The screen point the framed photograph's point `framed` is drawn at.
    #[cfg(test)]
    pub fn to_screen(self, framed: (f64, f64)) -> Point<Pixels> {
        let plate = self.plate();
        let per = self.screen_per_photo();
        point(plate.origin.x + px((framed.0 * per) as f32), plate.origin.y + px((framed.1 * per) as f32))
    }

    /// The pane's middle-relative anchor of a screen point, as [`views`] takes it.
    fn anchor(&self, at: Point<Pixels>) -> Point<f32> {
        point(f32::from(at.x - self.pane.origin.x), f32::from(at.y - self.pane.origin.y))
    }
}

fn pane_size(pane: Bounds<Pixels>) -> Size<f32> {
    size(f32::from(pane.size.width), f32::from(pane.size.height))
}

/// The Object Removal canvas: the dialog's private copy of the mask, its history, the photograph and the view.
pub struct RemovalCanvas {
    photo: (u32, u32),
    framing: Framing,
    mask: Mask,
    history: History,
    /// Whether the mask covers nothing, kept so a render never scans it.
    empty: bool,
    rendition: Option<Arc<RenderImage>>,
    /// The overlay's pixels, the rendition's size, straight-alpha BGRA.
    overlay_pixels: Option<RgbaImage>,
    overlay: Option<Arc<RenderImage>>,
    /// The photograph pixels changed since the overlay was last sampled, and whether all of it must be.
    dirty: Option<Region>,
    dirty_all: bool,
    view: View,
    /// The pane as last laid out, which the pointer and the wheel map through.
    pane: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The pointer, while it is over the window.
    pointer: Option<Point<Pixels>>,
    /// The last point of the stroke in progress, in the photograph's pixels.
    stroke: Option<(f64, f64)>,
    pan: Option<Pan>,
    /// Whether Space is held.
    space: bool,
    mode: Mode,
    tool: Tool,
    /// The brush's size in screen pixels.
    brush: f32,
    colour: Colour,
    /// The mask's opacity in percent.
    opacity: u8,
    _source: Task<()>,
}

impl EventEmitter<MaskChanged> for RemovalCanvas {}

impl RemovalCanvas {
    /// The canvas over `record`'s photograph framed by `crop`, editing a copy of `mask` (or an empty one) with `prefs`'
    /// tool settings.
    pub fn new(
        record: &ImageRecord,
        crop: Option<Crop>,
        mask: Option<&Mask>,
        prefs: RemovalPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        let photo = record.dimensions.unwrap_or_default();
        let mask = mask.filter(|mask| (mask.width(), mask.height()) == photo).cloned();
        let mask = mask.unwrap_or_else(|| Mask::new(photo.0, photo.1));
        let source = Self::request(record.path.clone(), record.identity.clone(), crop, cx);
        cx.on_release(|this: &mut Self, cx| {
            if let Some(overlay) = this.overlay.take() {
                cx.drop_image(overlay, None);
            }
        })
        .detach();
        Self {
            photo,
            framing: Framing::of(photo, crop),
            empty: mask.is_empty(),
            mask,
            history: History::default(),
            rendition: None,
            overlay_pixels: None,
            overlay: None,
            dirty: None,
            dirty_all: true,
            view: View::FITTED,
            pane: Rc::default(),
            pointer: None,
            stroke: None,
            pan: None,
            space: false,
            mode: prefs.mode,
            tool: prefs.opened_tool(),
            brush: f32::from(prefs.brush),
            colour: prefs.colour,
            opacity: prefs.opacity,
            _source: source,
        }
    }

    /// Asks for the framed rendition, on the backend's background work, and lands it when it arrives.
    fn request(path: PathBuf, identity: Option<String>, crop: Option<Crop>, cx: &mut Context<Self>) -> Task<()> {
        let Some(identity) = identity else { return Task::ready(()) };
        let rendition = Rendition { identity, bound: CROPPER_BOUND, crop };
        let rendering = backend::backend(cx).render(path, rendition, Keep::Decoded, cx);
        cx.spawn(async move |this, cx| {
            if let Some(image) = rendering.await {
                let _ = this.update(cx, |this, cx| {
                    this.rendition = Some(image);
                    this.overlay_pixels = None;
                    this.dirty_all = true;
                    cx.notify();
                });
            }
        })
    }

    // ── Readers ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The mask as it stands.
    pub fn mask(&self) -> &Mask {
        &self.mask
    }

    /// Whether the mask covers nothing.
    pub fn is_empty(&self) -> bool {
        self.empty
    }

    /// Whether a stroke is in progress.
    pub fn is_stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// The layout as last measured, at the current view.
    pub fn layout(&self) -> Option<Layout> {
        self.pane.get().map(|pane| Layout::new(pane, self.framing.size(), self.view))
    }

    /// The view: its magnification and the point at the pane's middle.
    #[cfg(test)]
    pub fn view(&self) -> View {
        self.view
    }

    /// The framing the photograph is drawn through.
    #[cfg(test)]
    pub fn framing(&self) -> Framing {
        self.framing
    }

    // ── Settings ────────────────────────────────────────────────────────────────────────────────────────────────────

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.mode = mode;
            cx.notify();
        }
    }

    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if self.tool != tool {
            self.tool = tool;
            cx.notify();
        }
    }

    /// Sets the brush's size in screen pixels.
    pub fn set_brush(&mut self, brush: f32, cx: &mut Context<Self>) {
        if self.brush != brush {
            self.brush = brush;
            cx.notify();
        }
    }

    /// Sets the colour the mask is drawn in: every pixel of the overlay is drawn again.
    pub fn set_colour(&mut self, colour: Colour, cx: &mut Context<Self>) {
        if self.colour != colour {
            self.colour = colour;
            self.dirty_all = true;
            cx.notify();
        }
    }

    /// Sets the opacity the mask is drawn at, in percent: every pixel of the overlay is drawn again.
    pub fn set_opacity(&mut self, opacity: u8, cx: &mut Context<Self>) {
        if self.opacity != opacity {
            self.opacity = opacity;
            self.dirty_all = true;
            cx.notify();
        }
    }

    /// Holds Space, or lets it go: while it is held a left press pans.
    pub fn set_space(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.space != held {
            self.space = held;
            cx.notify();
        }
    }

    // ── Edits ───────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Empties the mask, as one step. Nothing while it is empty or a stroke is in progress.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let region = self.history.clear(self.mask.coverage_mut());
        self.edited(region, cx);
    }

    /// Undoes the latest step. Refused while a stroke is in progress.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let region = self.history.undo(self.mask.coverage_mut());
        self.edited(region, cx);
    }

    /// Redoes the latest undone step. Refused while a stroke is in progress.
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        let region = self.history.redo(self.mask.coverage_mut());
        self.edited(region, cx);
    }

    /// After a step was applied to `region`: the overlay follows and the owner hears of it.
    fn edited(&mut self, region: Option<Region>, cx: &mut Context<Self>) {
        let Some(region) = region else { return };
        self.dirty(region);
        self.empty = self.mask.is_empty();
        cx.emit(MaskChanged);
        cx.notify();
    }

    fn dirty(&mut self, region: Region) {
        self.dirty = Some(self.dirty.map_or(region, |dirty| dirty.union(region)));
    }

    // ── Pointer ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A press of `button` at `at`: a stroke, or a pan.
    pub fn press(&mut self, button: MouseButton, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.stroke.is_some() || self.pan.is_some() {
            return;
        }
        match button {
            MouseButton::Middle => self.pan = Some(Pan { press: at, from: self.view }),
            MouseButton::Left if self.space => self.pan = Some(Pan { press: at, from: self.view }),
            MouseButton::Left if self.tool == Tool::Brush => {
                let Some(layout) = self.layout() else { return };
                let point = self.framing.to_photo(layout.to_framed(at));
                self.history.begin();
                self.stroke = Some(point);
                self.segment(point, point, &layout);
            }
            _ => return,
        }
        cx.notify();
    }

    /// The pointer moved to `at`: the ring follows it, and a stroke or a pan in progress goes on.
    pub fn moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.pointer = Some(at);
        if let Some(pan) = self.pan {
            if let Some(layout) = self.layout() {
                let delta = point(f32::from(at.x - pan.press.x), f32::from(at.y - pan.press.y));
                self.view = views::pan(pan.from, delta, layout.fitted, pane_size(layout.pane));
            }
        } else if let Some(last) = self.stroke
            && let Some(layout) = self.layout()
        {
            let point = self.framing.to_photo(layout.to_framed(at));
            self.segment(last, point, &layout);
            self.stroke = Some(point);
        }
        cx.notify();
    }

    /// A release of `button`: the stroke or the pan it was holding ends.
    pub fn release(&mut self, button: MouseButton, cx: &mut Context<Self>) {
        let pan_button = self.pan.is_some() && matches!(button, MouseButton::Left | MouseButton::Middle);
        if pan_button {
            self.pan = None;
            cx.notify();
            return;
        }
        if button == MouseButton::Left && self.stroke.take().is_some() {
            let changed = self.history.end(self.mask.coverage());
            if changed {
                self.empty = self.mask.is_empty();
                cx.emit(MaskChanged);
            }
            cx.notify();
        }
    }

    /// One segment of the stroke in progress, from `from` to `to` in the photograph's pixels.
    fn segment(&mut self, from: (f64, f64), to: (f64, f64), layout: &Layout) {
        let radius = brush::radius(self.brush, layout.screen_per_photo());
        let Some(region) = brush::bounds(from, to, radius, self.photo) else { return };
        self.history.touch(self.mask.coverage(), region);
        if let Some(region) = brush::stroke(self.mask.coverage_mut(), from, to, radius, self.mode) {
            self.dirty(region);
            if self.mode == Mode::Paint {
                self.empty = false;
            }
        }
    }

    /// One step of magnification about `at`, in for a positive `direction` and out for a negative one.
    pub fn zoom_by(&mut self, direction: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        if direction == 0.0 || !direction.is_finite() || self.stroke.is_some() {
            return;
        }
        let Some(layout) = self.layout() else { return };
        let scale = layout.view.scale + direction.signum() * ZOOM_WHEEL_STEP;
        let view = views::zoom_about(layout.view, scale, layout.anchor(at), layout.fitted, pane_size(layout.pane));
        if view != self.view {
            self.view = view;
            cx.notify();
        }
    }

    // ── Overlay ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Brings the overlay up to date with the mask: the dirty box re-sampled, or all of it, and a new image made in
    /// place of the old one. Once a frame at most, from the render.
    fn refresh_overlay(&mut self, cx: &mut App) {
        let Some(rendition) = &self.rendition else { return };
        if self.dirty.is_none() && !self.dirty_all && self.overlay.is_some() {
            return;
        }
        let rendition_size = rendition.size(0);
        let (width, height) = (rendition_size.width.0.max(0) as u32, rendition_size.height.0.max(0) as u32);
        let pixels = self.overlay_pixels.get_or_insert_with(|| RgbaImage::new(width, height));
        if pixels.dimensions() != (width, height) {
            *pixels = RgbaImage::new(width, height);
            self.dirty_all = true;
        }
        let sampler = Sampler::new(&self.framing, (width, height), self.colour, self.opacity);
        let target = if self.dirty_all { None } else { self.dirty };
        sampler.sample(self.mask.coverage(), pixels, target);
        self.dirty = None;
        self.dirty_all = false;

        let image = render_image(pixels.clone());
        if let Some(old) = self.overlay.replace(image) {
            cx.drop_image(old, None);
        }
    }
}

/// How the overlay's pixels sample the mask: the rendition-to-framed scale, the framing, and the colour drawn.
struct Sampler<'a> {
    framing: &'a Framing,
    /// Framed pixels per overlay pixel, on each axis.
    step: (f64, f64),
    /// The overlay's size.
    size: (u32, u32),
    /// The covered colour, straight-alpha BGRA.
    covered: [u8; 4],
}

impl<'a> Sampler<'a> {
    fn new(framing: &'a Framing, size: (u32, u32), colour: Colour, opacity: u8) -> Self {
        let framed = framing.size();
        let step = |framed: u32, drawn: u32| if drawn == 0 { 0.0 } else { f64::from(framed) / f64::from(drawn) };
        let [red, green, blue] = colour.0;
        let alpha = (f64::from(opacity.min(100)) * 255.0 / 100.0).round() as u8;
        Self {
            framing,
            step: (step(framed.0, size.0), step(framed.1, size.1)),
            size,
            covered: [blue, green, red, alpha],
        }
    }

    /// The overlay box that can show the photograph's `region`: its corners mapped to the framed picture, then to the
    /// overlay, grown by a pixel and clipped.
    fn overlay_box(&self, region: Region) -> Option<Region> {
        let corners = [
            (region.left, region.top),
            (region.right, region.top),
            (region.left, region.bottom),
            (region.right, region.bottom),
        ]
        .map(|(x, y)| self.framing.to_framed((f64::from(x), f64::from(y))));
        let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in corners {
            let (x, y) = (x / self.step.0.max(f64::MIN_POSITIVE), y / self.step.1.max(f64::MIN_POSITIVE));
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
        }
        let clip = |value: f64, limit: u32| value.clamp(0.0, f64::from(limit)) as u32;
        let found = Region {
            left: clip(left.floor() - 1.0, self.size.0),
            top: clip(top.floor() - 1.0, self.size.1),
            right: clip(right.ceil() + 1.0, self.size.0),
            bottom: clip(bottom.ceil() + 1.0, self.size.1),
        };
        (found.left < found.right && found.top < found.bottom).then_some(found)
    }

    /// Samples `coverage` into `pixels` over `region` of the photograph, or over the whole overlay for `None`.
    fn sample(&self, coverage: &image::GrayImage, pixels: &mut RgbaImage, region: Option<Region>) {
        let target = match region {
            None => Region { left: 0, top: 0, right: self.size.0, bottom: self.size.1 },
            Some(region) => match self.overlay_box(region) {
                Some(target) => target,
                None => return,
            },
        };
        let (photo_width, photo_height) = coverage.dimensions();
        let raw = coverage.as_raw();
        // The map is affine, so a row is a start and a step.
        let origin = self.framing.to_photo((0.0, 0.0));
        let across = self.framing.to_photo((self.step.0, 0.0));
        let down = self.framing.to_photo((0.0, self.step.1));
        let dx = (across.0 - origin.0, across.1 - origin.1);
        let dy = (down.0 - origin.0, down.1 - origin.1);
        let width = self.size.0 as usize;
        let out: &mut [u8] = pixels.as_mut();
        for j in target.top..target.bottom {
            let (fj, fi) = (f64::from(j) + 0.5, f64::from(target.left) + 0.5);
            let mut x = origin.0 + fi * dx.0 + fj * dy.0;
            let mut y = origin.1 + fi * dx.1 + fj * dy.1;
            for i in target.left..target.right {
                let covered = x >= 0.0
                    && y >= 0.0
                    && (x as u32) < photo_width
                    && (y as u32) < photo_height
                    && raw[y as usize * photo_width as usize + x as usize] >= COVERED;
                let at = (j as usize * width + i as usize) * 4;
                out[at..at + 4].copy_from_slice(if covered { &self.covered } else { &[0; 4] });
                x += dx.0;
                y += dx.1;
            }
        }
    }
}

/// What one frame paints.
struct Frame {
    entity: gpui_kit::WeakEntity<RemovalCanvas>,
    measured: Rc<Cell<Option<Bounds<Pixels>>>>,
    framed: (u32, u32),
    view: View,
    rendition: Option<Arc<RenderImage>>,
    overlay: Option<Arc<RenderImage>>,
    /// The ring: its size and whether it is dashed, while the brush is the tool and nothing is panning.
    ring: Option<(f32, bool)>,
    cursor: CursorStyle,
    /// Whether the cursor turns into the crosshair, with the ring, over the photograph.
    brushing: bool,
}

impl Render for RemovalCanvas {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_overlay(cx);
        let brushing = self.tool == Tool::Brush && self.pan.is_none() && !self.space;
        let cursor = match (self.pan.is_some(), self.space) {
            (true, _) => CursorStyle::ClosedHand,
            (false, true) => CursorStyle::OpenHand,
            _ => CursorStyle::Arrow,
        };
        let frame = Frame {
            entity: cx.entity().downgrade(),
            measured: self.pane.clone(),
            framed: self.framing.size(),
            view: self.view,
            rendition: self.rendition.clone(),
            overlay: self.overlay.clone(),
            ring: brushing.then_some((self.brush, self.mode == Mode::Erase)),
            cursor,
            brushing,
        };

        div()
            .id("removal-canvas")
            .debug_selector(|| "removal-canvas".into())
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
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.press(MouseButton::Left, event.position, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.press(MouseButton::Middle, event.position, cx)),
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

/// Paints one frame: the photograph and the overlay clipped to the pane, then the ring.
fn paint(frame: &Frame, pane: Bounds<Pixels>, hitbox: &gpui_kit::Hitbox, window: &mut Window, cx: &mut App) {
    if frame.measured.replace(Some(pane)) != Some(pane) {
        // The first frame, or a resize: the canvas has a layout to map through now.
        let entity = frame.entity.clone();
        cx.defer(move |cx| {
            let _ = entity.update(cx, |_, cx| cx.notify());
        });
    }
    let layout = Layout::new(pane, frame.framed, frame.view);
    let plate = layout.plate();
    for image in [&frame.rendition, &frame.overlay].into_iter().flatten() {
        let _ = window.paint_image(pane, plate, Default::default(), image.clone(), 0, false);
    }

    let pointer = window.mouse_position();
    let over = frame.brushing && hitbox.is_hovered(window) && plate.contains(&pointer);
    window.set_cursor_style(if over { CursorStyle::Crosshair } else { frame.cursor }, hitbox);
    // Over the photograph only: the dotted surface around it is not something a stroke covers.
    if let Some((diameter, dashed)) = frame.ring.filter(|_| over) {
        paint_ring(pointer, diameter, dashed, pane, window);
    }

    // Window-wide, so a stroke or a pan carried past the pane keeps going and its release ends it wherever it is.
    let entity = frame.entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            let _ = entity.update(cx, |this, cx| this.moved(event.position, cx));
        }
    });
    let entity = frame.entity.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            let _ = entity.update(cx, |this, cx| this.release(event.button, cx));
        }
    });
}

/// The brush ring: `diameter` across, centred on `at`, a 1.5px white stroke (dashed in Erase) over a 1px dark halo,
/// clipped to the pane.
fn paint_ring(at: Point<Pixels>, diameter: f32, dashed: bool, pane: Bounds<Pixels>, window: &mut Window) {
    let ring = |diameter: f32| {
        let radius = px(diameter / 2.0);
        Bounds::new(point(at.x - radius, at.y - radius), size(px(diameter), px(diameter)))
    };
    let halo: Hsla = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.6 }.into();
    let white: Hsla = Rgba { r: 0.98, g: 0.98, b: 0.98, a: 1.0 }.into();
    let style = if dashed { BorderStyle::Dashed } else { BorderStyle::Solid };
    window.with_content_mask(Some(gpui_kit::ContentMask { bounds: pane }), |window| {
        let outer = ring(diameter + 2.0);
        window.paint_quad(quad(
            outer,
            px((diameter + 2.0) / 2.0),
            transparent_black(),
            px(1.0),
            halo,
            BorderStyle::Solid,
        ));
        let inner = ring(diameter);
        window.paint_quad(quad(inner, px(diameter / 2.0), transparent_black(), RING, white, style));
    });
}

#[cfg(test)]
mod tests {
    use image::{GrayImage, Luma};

    use super::*;
    use crate::images::crop::tests::crop;

    #[test]
    fn the_layout_fits_the_framed_photograph_and_maps_points_both_ways() {
        let pane = Bounds::new(point(px(100.0), px(50.0)), size(px(800.0), px(600.0)));
        let layout = Layout::new(pane, (1600, 800), View::FITTED);
        let plate = layout.plate();
        assert_eq!(plate.size, size(px(800.0), px(400.0)));
        assert_eq!(plate.origin, point(px(100.0), px(150.0)), "the fitted photograph is not centred");
        assert!((layout.screen_per_photo() - 0.5).abs() < 1e-9);
        let framed = layout.to_framed(point(px(500.0), px(350.0)));
        assert!((framed.0 - 800.0).abs() < 1e-3 && (framed.1 - 400.0).abs() < 1e-3, "{framed:?}");
        let back = layout.to_screen(framed);
        assert!((f32::from(back.x) - 500.0).abs() < 1e-3 && (f32::from(back.y) - 350.0).abs() < 1e-3);

        let zoomed = Layout::new(pane, (1600, 800), View { scale: 2.0, centre: point(0.5, 0.5) });
        assert!((zoomed.screen_per_photo() - 1.0).abs() < 1e-9, "zooming in did not magnify");
    }

    #[test]
    fn the_overlay_draws_what_the_mask_covers_through_the_framing() {
        // A 40×20 photograph turned a quarter and mirrored, drawn at half size: the overlay is 10×20.
        let framed = crop(0, 0, 20, 40, 90_000, true, false);
        let framing = Framing::of((40, 20), Some(framed));
        assert_eq!(framing.size(), (20, 40));
        let mut coverage = GrayImage::new(40, 20);
        // The photograph's top-left 10×10 block.
        for y in 0..10 {
            for x in 0..10 {
                coverage.put_pixel(x, y, Luma([255]));
            }
        }
        let sampler = Sampler::new(&framing, (10, 20), Colour([255, 0, 0]), 50);
        let mut pixels = RgbaImage::new(10, 20);
        sampler.sample(&coverage, &mut pixels, None);

        for (i, j, pixel) in pixels.enumerate_pixels() {
            let photo = framing.to_photo(((f64::from(i) + 0.5) * 2.0, (f64::from(j) + 0.5) * 2.0));
            let expected = photo.0 < 10.0 && photo.1 < 10.0;
            assert_eq!(pixel.0 == [0, 0, 255, 128], expected, "overlay ({i}, {j}) for photograph {photo:?}");
        }
        // Only the incremental box changes, and to the same pixels a full pass draws.
        let full = pixels.clone();
        let mut partial = RgbaImage::new(10, 20);
        sampler.sample(&coverage, &mut partial, Some(Region { left: 0, top: 0, right: 10, bottom: 10 }));
        assert_eq!(partial, full, "re-sampling the dirty box did not draw what a full pass draws");
    }

    #[test]
    fn a_mask_outside_the_rectangle_is_not_drawn_and_a_wider_crop_draws_it_again() {
        // A 40×20 photograph with its left 10 columns masked.
        let mut coverage = GrayImage::new(40, 20);
        for y in 0..20 {
            for x in 0..10 {
                coverage.put_pixel(x, y, Luma([255]));
            }
        }
        let drawn = |framed: Crop| {
            let framing = Framing::of((40, 20), Some(framed));
            let size = framing.size();
            let sampler = Sampler::new(&framing, size, Colour([255, 0, 0]), 50);
            let mut pixels = RgbaImage::new(size.0, size.1);
            sampler.sample(&coverage, &mut pixels, None);
            pixels.pixels().filter(|pixel| pixel.0[3] > 0).count()
        };

        // Cropped to the right half: the masked columns are outside it, so nothing is drawn.
        assert_eq!(drawn(crop(20, 0, 20, 20, 0, false, false)), 0, "a mask outside the rectangle was drawn");
        // Widened to the whole photograph: all 10×20 masked pixels are drawn again.
        assert_eq!(drawn(crop(0, 0, 40, 20, 0, false, false)), 200, "widening the crop did not draw the mask");
        assert!(coverage.pixels().filter(|pixel| pixel.0[0] == 255).count() == 200, "sampling changed the mask");
    }

    /// The per-frame cost of a stroke on a 24 MP photograph (6000×4000), drawn through a 3072×2048 rendition: each
    /// pointer event's segment and history capture, then the overlay's dirty box re-sampled and copied into a new
    /// image, as one frame does. Run with `cargo test --release -p gui overlay_speed -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn overlay_speed() {
        use std::time::Instant;

        use crate::removal::history::History;

        let photo = (6000, 4000);
        let framing = Framing::of(photo, Some(crop(0, 0, 6000, 4000, 30_000, true, false)));
        let mut mask = GrayImage::new(photo.0, photo.1);
        let mut history = History::default();
        let rendition = (3072, (3072.0 * f64::from(framing.size().1) / f64::from(framing.size().0)) as u32);
        let sampler = Sampler::new(&framing, rendition, Colour([0xEF, 0x44, 0x44]), 50);
        let mut pixels = RgbaImage::new(rendition.0, rendition.1);
        // A 40px brush at the fitted magnification of a 1200px pane: about 200 photograph pixels across.
        let radius = 100.0;
        let events = 120;
        let mut frames = Vec::new();
        history.begin();
        let mut last = (0.0, 0.0);
        for step in 1..=events {
            let t = f64::from(step) / f64::from(events);
            let point = (t * f64::from(photo.0), t * f64::from(photo.1));
            let started = Instant::now();
            let region = brush::bounds(last, point, radius, photo).unwrap();
            history.touch(&mask, region);
            let dirty = brush::stroke(&mut mask, last, point, radius, Mode::Paint).unwrap();
            sampler.sample(&mask, &mut pixels, Some(dirty));
            let image = render_image(pixels.clone());
            frames.push(started.elapsed());
            drop(image);
            last = point;
        }
        let released = Instant::now();
        history.end(&mask);
        let release = released.elapsed();
        let started = Instant::now();
        sampler.sample(&mask, &mut pixels, None);
        let full = started.elapsed();
        frames.sort();
        let median = frames[frames.len() / 2];
        let p95 = frames[frames.len() * 95 / 100];
        let worst = frames[frames.len() - 1];
        println!(
            "per frame: median {median:?}, p95 {p95:?}, worst {worst:?}; release {release:?}; full overlay pass {full:?}"
        );
    }
}
