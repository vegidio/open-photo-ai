//! The canvas: the empty invitation, and the open image in its comparison.
//!
//! Positioned over the canvas region with a 48px bottom inset, and the drawer is drawn over that inset rather than
//! beside it, so the canvas keeps its size whatever the drawer does. With no image open it invites one; with one open
//! it draws it in the stored comparison: the enhanced image alone (Full), the two in halves (Side by Side), or the two
//! superimposed (Split).
//!
//! The region above the drawer takes dropped files, and while a drag is over it draws the mark that says so: one
//! element for both, so what is offered and what is taken are the same rectangle.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::motion::transition;
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::assets::icon;
use crate::drawer::state::{DrawerState, drawer_state};
use crate::drawer::{DRAWER_BLEEDING, DRAWER_HEIGHT};
use crate::enhancements::run::{self, Run};
use crate::images::showing::{Showing, Shown, fit_inside};
use crate::images::views::{self, View, Viewport, Views, ZOOM_BUTTON_STEP, ZOOM_MIN, ZOOM_WHEEL_STEP};
use crate::images::{Files, files, framings, opening, pixels};
use crate::settings;
use crate::theme::{ActiveAppTheme, RADIUS_XL};
use crate::ui::{Button, ShineBorder};

mod background;
mod chip;
mod divider;

pub use background::CanvasBackground;
use chip::progress_chip;
use divider::{divider_after, divider_value, split_clip};

/// The canvas's padding and the gap between its two panes.
const INSET: Pixels = px(2.0);

/// How thick the drop mark's shine is.
const SHINE_WIDTH: Pixels = px(2.0);

/// How long one sweep of the drop mark's shine takes, there and back.
const SHINE_DURATION: Duration = Duration::from_secs(5);

/// How far a pane's label rides above the pane's bottom edge, or above the drawer's body when it is unfolded.
const LABEL_GAP: Pixels = px(10.0);

/// Where the split's divider starts, as a fraction of the canvas: 50%.
const DIVIDER_START: f32 = 0.5;

/// How far the platform key and an arrow move a magnified photograph: a fifth of the pane.
const PAN_STEP: f32 = 0.2;

/// How far an arrow key moves the divider: 2% of the canvas.
const DIVIDER_STEP: f32 = 0.02;

/// The divider's line: 2px wide.
const DIVIDER_WIDTH: Pixels = px(2.0);

/// The divider's round handle: 32px across, with a 2px border.
const HANDLE: Pixels = px(32.0);

/// The handle's chevrons: 16px.
const HANDLE_ICON: Pixels = px(16.0);

/// What a drag of the split's divider carries: nothing, since the canvas holds where the divider is. Its type is what
/// the comparison listens for, so no other drag moves the divider.
struct DividerDrag;

/// What a drag of a pane carries: nothing, since the canvas holds the pan in progress. Its type is what the comparison
/// listens for, as [`DividerDrag`]'s is, so a pan and a move of the divider never answer each other's drag.
struct PanDrag;

/// A pan in progress, from the press on a pane that started it to the release.
struct Pan {
    /// The photograph being moved.
    path: PathBuf,
    /// Where the press was, in the window.
    press: Point<Pixels>,
    /// The view when it was pressed, which each move is measured from.
    from: View,
    /// The view the last move asked for and not yet written: moves are written once a frame, since each write redraws
    /// both panes.
    pending: Option<View>,
}

/// What tells one result `run` holds from another: the photograph and identity it was made from, and its own.
fn held_key(run: &Run) -> Option<(PathBuf, String, String)> {
    run.held()
        .map(|held| (held.path.clone(), held.source_identity.clone(), held.picture.identity().to_string()))
}

/// Whether `run` holds the result `key` names, compared borrowed: asked on every progress report.
fn holds(run: &Run, key: Option<&(PathBuf, String, String)>) -> bool {
    match (run.held(), key) {
        (None, None) => true,
        (Some(held), Some((path, source, own))) => {
            held.path == *path && held.source_identity == *source && held.picture.identity() == own
        }
        _ => false,
    }
}

/// What the canvas draws a view of: the photograph it shows, its size fitted whole in a pane, and the pane's size, in
/// pixels. What [`views`]' geometry takes.
struct Geometry {
    path: PathBuf,
    fitted: Size<f32>,
    pane: Size<f32>,
}

impl Geometry {
    /// The view `views` holds for this photograph, brought inside what this geometry allows.
    fn view(&self, views: &views::Views) -> View {
        views::clamp(views.get(&self.path), self.fitted, self.pane)
    }
}

/// The three ways the canvas compares the current image, in the order the control offers them. Stored in the settings
/// file, and carried by the analytics events, as `"full"`, `"side"` and `"split"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewMode {
    /// The enhanced image alone, across the whole canvas.
    Full,
    /// The original and the enhanced image in two halves: the persisted default.
    #[default]
    Side,
    /// The two superimposed across the whole canvas, the enhanced one uncovered to the right of a divider.
    Split,
}

impl PreviewMode {
    /// The comparison after this one, in the order the control offers them, the last followed by the first: what V
    /// steps through.
    pub const fn next(self) -> Self {
        match self {
            Self::Full => Self::Side,
            Self::Side => Self::Split,
            Self::Split => Self::Full,
        }
    }

    /// The stored spelling, which the analytics events carry too.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Side => "side",
            Self::Split => "split",
        }
    }
}

/// The pane labels' and the plates' places in the two panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Original,
    Enhanced,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Enhanced => "enhanced",
        }
    }
}

/// The canvas's bounds as laid out, and the window's scale factor then.
type Layout = (Bounds<Pixels>, f32);

/// The canvas, which holds the photograph it draws until the next one can be painted.
pub struct Preview {
    files: Entity<Files>,
    /// The current image, which the original pane draws, and the enhanced pane too until a result is shown.
    showing: Showing,
    /// The held result while it belongs to the current image, which the enhanced pane draws.
    result: Showing,
    /// The run of the current image's enhancements: the result it holds and the chip's state.
    run: Entity<Run>,
    /// The canvas's own size, as last laid out, and the window's scale factor then: what the rendition's bound is
    /// derived from. Zero until the first layout.
    measured: Size<Pixels>,
    scale: f32,
    /// Where the canvas was laid out in the window, which a press on the divider is measured from.
    origin: Point<Pixels>,
    /// The bounds and scale factor the canvas last reported from layout, shared with its measuring element so a frame
    /// that lays it out the same as the last schedules no update.
    laid_out: Rc<Cell<Option<Layout>>>,
    /// Where the split's divider sits, as a fraction of the canvas from 0 at the left to 1 at the right.
    ///
    /// The canvas's own state: it is not a property of a photograph, so a change of image or of comparison leaves it
    /// where the user put it, and it is not a preference, so it is not remembered. It goes back to the middle when the
    /// window empties.
    divider: f32,
    /// The divider's place in the tab order.
    divider_focus: FocusHandle,
    /// Whether the drawer's body is unfolded over the canvas, which the labels and the drop region stand clear of.
    drawer: Entity<DrawerState>,
    /// When a drag of files came over the region that takes a drop, while it is over it: what draws the mark, and
    /// where its shine's cycle starts.
    dragged_over: Option<Instant>,
    /// How closely each open image is looked at, which both panes draw the shown photograph at.
    views: Entity<Views>,
    /// The pan in progress, from the press on a pane to the release: what draws the closed hand.
    panning: Option<Pan>,
    /// Which result the run held when it was last followed: its source and its own identity.
    held: Option<(PathBuf, String, String)>,
    /// The stored views [`Self::drawn_views`] found when the canvas was last drawn.
    drawn: [Option<View>; 2],
    /// Whether the enhanced pane draws the original instead, while Backslash is held.
    original_held: bool,
    _files: Subscription,
    _views: Subscription,
    _drawer: Subscription,
    _settings: Subscription,
    _run: Subscription,
    _framings: Subscription,
}

impl Preview {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let subscription = cx.observe(&files, |this, files, cx| {
            this.divider = divider_after(this.divider, files.read(cx).has_images());
            this.refresh(cx);
        });
        let drawer = drawer_state(cx);
        let drawer_changed = cx.observe(&drawer, |_, _, cx| cx.notify());
        // A change of view moves the plates, and a new zoom level asks for a larger rendition.
        let views = views::views(cx);
        // Only a change to a view it draws: the viewport it publishes itself, from `settle`, changes nothing here, so a pan
        // or a zoom redraws the canvas once, not again when the miniature's outline follows.
        let views_changed = cx.observe(&views, |this, views, cx| {
            if this.drawn_views(views.read(cx), cx) != this.drawn {
                this.refresh(cx);
            }
        });
        // A change of comparison changes the pane's size, and so the bound its pixels are asked for at, as a resize does.
        let settings_changed = settings::observe_with(cx, |this, cx| this.refresh(cx));
        // A new framing is a new rendition of the current image, at the framing's shape.
        let framings_changed = cx.observe(&framings::framings(cx), |this, _, cx| this.refresh(cx));

        // A result landing or let go changes what the enhanced pane draws; a report changes the chip.
        let run = run::run(cx);
        let held = held_key(run.read(cx));
        // A progress report changes only the chip, so only a change of the held result follows the run again.
        let run_changed = cx.observe(&run, |this, run, cx| {
            if !holds(run.read(cx), this.held.as_ref()) {
                this.held = held_key(run.read(cx));
                this.refresh(cx);
            } else {
                cx.notify();
            }
        });

        Self {
            files,
            showing: Showing::default(),
            result: Showing::default(),
            run,
            measured: Size::default(),
            scale: 1.0,
            origin: Point::default(),
            laid_out: Rc::default(),
            divider: DIVIDER_START,
            divider_focus: cx.focus_handle().tab_stop(true),
            drawer,
            dragged_over: None,
            views,
            panning: None,
            held,
            drawn: [None, None],
            original_held: false,
            _files: subscription,
            _views: views_changed,
            _drawer: drawer_changed,
            _settings: settings_changed,
            _run: run_changed,
            _framings: framings_changed,
        }
    }

    /// The stored views of what the canvas draws a view of: the current image, and the photograph it shows while the
    /// current one is still on its way.
    fn drawn_views(&self, views: &Views, cx: &App) -> [Option<View>; 2] {
        let current = self.files.read(cx).current().map(|record| views.get(&record.path));
        let shown = self.showing.shown().map(|shown| views.get(&shown.path));
        [current, shown]
    }

    /// [`Self::follow`] and redraw: what every input the canvas watches answers a change with.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.follow(cx);
        cx.notify();
    }

    /// Asks for the current image at the size the canvas draws it at its zoom level, once the canvas has a size: one
    /// rung of [`pixels::ladder_bound`]'s whole levels. A bound no larger than the photograph already shown asks for
    /// nothing, so returning to a smaller pane, or zooming out, never decodes.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let record = self.files.read(cx).current().cloned();
        let pane = pane_size(self.measured, settings::get(cx).preview_mode);
        if record.is_some() && pane.width <= px(0.0) {
            return;
        }

        let crop = record.as_ref().and_then(|record| framings::get(&record.path, cx));
        // The ladder is measured against what is drawn: the framing, where the photograph has one.
        let (scale, photo) = record.as_ref().map_or((1.0, (0, 0)), |record| {
            (
                self.views.read(cx).get(&record.path).scale,
                framings::dimensions(record, cx).unwrap_or_default(),
            )
        });
        let device = f32::from(pane.width.max(pane.height)) * self.scale;
        self.showing.follow(
            record.as_ref(),
            crop,
            pixels::ladder_bound(device, scale, photo),
            |this: &mut Self| &mut this.showing,
            cx,
        );

        // The held result, while it was made from the current photograph as it is now. Asked for at its own
        // dimensions, so a 4x upscale is zoomed into at its real detail.
        let held = record.as_ref().and_then(|record| {
            self.run.read(cx).held_shared().filter(|held| {
                held.path == record.path && record.identity.as_ref() == Some(&held.source_identity) && held.crop == crop
            })
        });
        let bound = held.as_ref().map_or(0, |held| pixels::ladder_bound(device, scale, held.picture.dimensions()));
        self.result.follow_result(held.as_deref(), bound, |this: &mut Self| &mut this.result, cx);
    }

    /// The enhanced pane's label: named for what it draws, so Enhanced only while it draws a result.
    fn enhanced_label(&self) -> String {
        if self.result.shown().is_some() && !self.original_held {
            t!("preview.pane.enhanced")
        } else {
            t!("preview.pane.original")
        }
        .to_string()
    }

    /// What the enhanced pane draws: the result once one is shown, the photograph otherwise, and the photograph while
    /// the original is held.
    fn enhanced_shown(&self) -> Option<&Shown> {
        if self.original_held {
            return self.showing.shown();
        }
        self.result.shown().or(self.showing.shown())
    }

    /// What a pane draws a view of in `mode`: the shown photograph and its fitted size, once the canvas has a size.
    fn geometry(&self, mode: PreviewMode) -> Option<Geometry> {
        self.geometry_of(self.showing.shown()?, mode)
    }

    /// [`Self::geometry`], only while the photograph shown is the current image's: what the keyboard's zoom and pan act
    /// on. `None` while the image before is still shown as the current one decodes, so a key pressed then never moves
    /// the image the user has just left.
    fn current_geometry(&self, cx: &App) -> Option<Geometry> {
        let current = self.files.read(cx).current()?;
        let shown = self.showing.shown().filter(|shown| shown.path == current.path)?;
        self.geometry_of(shown, settings::get(cx).preview_mode)
    }

    /// Whether the split's divider has the keyboard, which takes the arrows.
    pub fn divider_focused(&self, window: &Window) -> bool {
        self.divider_focus.is_focused(window)
    }

    /// What a pane draws `shown` at in `mode`: its fitted size at its own dimensions, and the pane's size.
    fn geometry_of(&self, shown: &Shown, mode: PreviewMode) -> Option<Geometry> {
        let pane = pane_size(self.measured, mode);
        let pane = size(f32::from(pane.width), f32::from(pane.height));
        let (width, height) = fit_inside((pane.width, pane.height), shown.dimensions, true);
        (width > 0.0 && height > 0.0).then(|| Geometry { path: shown.path.clone(), fitted: size(width, height), pane })
    }

    /// Reports what is drawn into [`Views`]: the shown photograph's view as clamped to this pane, which the drawer
    /// zooms from, and the part of it in view, for the sidebar's miniature to outline. Both panes are the same size in
    /// every comparison, so one clamp and one viewport serve both, and the enhanced pane's is the one reported.
    ///
    /// The stored view is never rewritten here: a centre a smaller pane clamped comes back when the pane grows again,
    /// since a resize writes nothing. Deferred, since it is found while drawing, and written only when it changed, so
    /// the write it causes draws nothing new.
    fn settle(&self, mode: PreviewMode, cx: &mut Context<Self>) {
        let published = self.geometry(mode).map(|geometry| {
            let drawn = geometry.view(self.views.read(cx));
            let bounds = views::viewport(drawn, geometry.fitted, geometry.pane);
            Viewport { path: geometry.path, bounds, drawn }
        });
        if self.views.read(cx).viewport() == published.as_ref() {
            return;
        }

        let views = self.views.clone();
        cx.defer(move |cx| {
            views.update(cx, |views, cx| {
                if views.publish(published) {
                    cx.notify();
                }
            });
        });
    }

    /// Where `side`'s pane sits in the window in `mode`: inside the canvas's padding, and past the original's pane and
    /// the gap side by side.
    fn pane_origin(&self, side: Side, mode: PreviewMode) -> Point<Pixels> {
        let inset = self.origin + point(INSET, INSET);
        match (mode, side) {
            (PreviewMode::Side, Side::Enhanced) => inset + point(pane_size(self.measured, mode).width + INSET, px(0.0)),
            _ => inset,
        }
    }

    /// One wheel or pinch event at `position` over `side`'s pane: the shown photograph magnified by one
    /// [`ZOOM_WHEEL_STEP`] in the direction of `delta`'s sign, whatever its size, about the point under the pointer. Up
    /// and a pinch out zoom in. An event that moves neither way changes nothing.
    fn zoom_by(&mut self, delta: f32, position: Point<Pixels>, side: Side, cx: &mut Context<Self>) {
        if delta == 0.0 || !delta.is_finite() {
            return;
        }
        let mode = settings::get(cx).preview_mode;
        let Some(geometry) = self.geometry(mode) else { return };

        let origin = self.pane_origin(side, mode);
        let anchor = point(f32::from(position.x - origin.x), f32::from(position.y - origin.y));
        let view = geometry.view(self.views.read(cx));
        let scale = view.scale + delta.signum() * ZOOM_WHEEL_STEP;
        let next = views::zoom_about(view, scale, anchor, geometry.fitted, geometry.pane);
        views::update(cx, |views| views.set(&geometry.path, next));
    }

    /// What the keyboard's zoom in and zoom out do: the shown photograph magnified by `steps` of the drawer's
    /// [`ZOOM_BUTTON_STEP`], about the middle of the pane, as its − and + buttons do.
    pub fn zoom_step(&mut self, steps: f32, cx: &mut Context<Self>) {
        let Some(geometry) = self.current_geometry(cx) else { return };
        let path = geometry.path;
        views::update(cx, |views| {
            let scale = views.get(&path).scale + steps * ZOOM_BUTTON_STEP;
            views.zoom_to(&path, scale)
        });
    }

    /// The shown photograph drawn whole and centred: what the keyboard's fit to window does.
    pub fn zoom_fit(&mut self, cx: &mut Context<Self>) {
        let Some(geometry) = self.current_geometry(cx) else { return };
        views::update(cx, |views| views.set(&geometry.path, View::FITTED));
    }

    /// The shown photograph at one of its pixels to one of the display's, about the middle of the pane: what the
    /// keyboard's actual pixels does. Held to the zoom's range, so a photograph smaller than the pane stays fitted.
    pub fn zoom_actual(&mut self, cx: &mut Context<Self>) {
        let Some((path, scale)) = self.actual_scale(cx) else { return };
        views::update(cx, |views| views.zoom_to(&path, scale));
    }

    /// Moves a magnified photograph a [`PAN_STEP`] of the pane the way `direction` points, -1, 0 or 1 along each axis:
    /// right shows more of its right side. Kept inside the pane, so a fitted photograph does not move. What the
    /// platform key and an arrow do.
    pub fn pan_step(&mut self, direction: Point<f32>, cx: &mut Context<Self>) {
        let Some(geometry) = self.current_geometry(cx) else { return };
        let view = geometry.view(self.views.read(cx));
        // The photograph moves against the view: showing more of its right side moves it left.
        let delta =
            point(-direction.x * PAN_STEP * geometry.pane.width, -direction.y * PAN_STEP * geometry.pane.height);
        let next = views::pan(view, delta, geometry.fitted, geometry.pane);
        views::update(cx, |views| views.set(&geometry.path, next));
    }

    /// Fitted to actual pixels, or anything else back to fitted: what Z does.
    pub fn toggle_zoom(&mut self, cx: &mut Context<Self>) {
        let Some(geometry) = self.current_geometry(cx) else { return };
        if geometry.view(self.views.read(cx)).scale > ZOOM_MIN {
            self.zoom_fit(cx);
        } else {
            self.zoom_actual(cx);
        }
    }

    /// The shown photograph's path, and the magnification that draws it at actual pixels in the pane now. `None`
    /// while it is not yet the current image's, as [`Self::current_geometry`].
    fn actual_scale(&self, cx: &App) -> Option<(PathBuf, f32)> {
        let geometry = self.current_geometry(cx)?;
        let width = self.showing.shown()?.dimensions.0;
        Some((geometry.path, actual_scale(width, geometry.fitted.width, self.scale)))
    }

    /// Draws the original in the enhanced pane while `held`, so the result can be compared with what it was made
    /// from in place: what holding Backslash does.
    pub fn hold_original(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.original_held != held {
            self.original_held = held;
            cx.notify();
        }
    }

    /// A press on a pane: the start of a pan of the shown photograph, from its view now. The closed hand is drawn from
    /// here, before the drag starts, so the drag carries it.
    fn press_pane(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(geometry) = self.geometry(settings::get(cx).preview_mode) else { return };
        let from = geometry.view(self.views.read(cx));
        self.panning = Some(Pan { path: geometry.path, press: position, from, pending: None });
        cx.notify();
    }

    /// A move of a pan to `position`: the photograph follows the pointer from where it was pressed, kept inside the
    /// pane, written on the next frame with any later move of this one.
    fn pan_to(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(geometry) = self.geometry(settings::get(cx).preview_mode) else { return };
        let Some(pan) = self.panning.as_mut().filter(|pan| pan.path == geometry.path) else { return };

        let delta = point(f32::from(position.x - pan.press.x), f32::from(position.y - pan.press.y));
        let scheduled = pan.pending.is_some();
        pan.pending = Some(views::pan(pan.from, delta, geometry.fitted, geometry.pane));
        if !scheduled {
            cx.on_next_frame(window, |this, _, cx| this.flush_pan(cx));
        }
    }

    /// Writes the pan's last move, if one is waiting.
    fn flush_pan(&mut self, cx: &mut Context<Self>) {
        if let Some(pan) = self.panning.as_mut()
            && let Some(view) = pan.pending.take()
        {
            let path = pan.path.clone();
            views::update(cx, |views| views.set(&path, view));
        }
    }

    /// The release that ends a pan, wherever the pointer is: its last move is written at once rather than dropped.
    fn end_pan(&mut self, cx: &mut Context<Self>) {
        self.flush_pan(cx);
        if self.panning.take().is_some() {
            cx.notify();
        }
    }

    /// Records where the canvas was laid out, and follows the current image again if its size changed.
    fn measure(&mut self, bounds: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        self.origin = bounds.origin;
        let measured = bounds.size;
        if measured == self.measured && scale == self.scale {
            return;
        }
        self.measured = measured;
        self.scale = scale;
        self.follow(cx);
        cx.notify();
    }

    /// Follows a drag of files across the window: over the drop region or not. GPUI reports a drag's every move to
    /// every element listening for its kind, wherever the pointer is, so the region asks whether the move is inside it.
    fn drag_moved(&mut self, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let over = event.bounds.contains(&event.event.position);
        if over != self.dragged_over.is_some() {
            self.dragged_over = over.then(Instant::now);
            cx.notify();
        }
    }

    /// Moves the divider to `fraction` of the canvas, kept between its two edges.
    fn set_divider(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction != self.divider {
            self.divider = fraction;
            cx.notify();
        }
    }

    /// Moves the divider to where the pointer is across `bounds`, the comparison's box. An empty box leaves it where
    /// it is rather than answering with a guess.
    fn point_divider(&mut self, x: Pixels, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        if bounds.size.width > px(0.0) {
            self.set_divider((x - bounds.left()) / bounds.size.width, cx);
        }
    }

    /// A press on the divider's line or handle: the divider jumps to the press at once, before any drag. Measured
    /// across the canvas, where the comparison is laid out.
    fn press_divider(&mut self, x: Pixels, cx: &mut Context<Self>) {
        self.point_divider(x, Bounds::new(self.origin, self.measured), cx);
    }

    /// Moves the divider by `steps` of [`DIVIDER_STEP`], as an arrow key or an assistive technology does.
    fn step_divider(&mut self, steps: f32, cx: &mut Context<Self>) {
        self.set_divider(self.divider + steps * DIVIDER_STEP, cx);
    }
}

/// The magnification at which a photograph `width` pixels wide, drawn `fitted` pane pixels wide at 1x, has one of its
/// pixels on each of the display's at `device_scale` device pixels per pane pixel. Not clamped: [`views`] holds it to
/// the zoom's range when it is written.
pub(crate) fn actual_scale(width: u32, fitted: f32, device_scale: f32) -> f32 {
    let drawn = fitted * device_scale;
    if drawn <= 0.0 || !drawn.is_finite() { ZOOM_MIN } else { width as f32 / drawn }
}

/// Each pane's size in a canvas of `canvas` drawn in `mode`: half of what is inside the padding, less the gap between the
/// two, side by side; the whole of it in Full and in Split, where the one pane, or the two superimposed, fill it.
///
/// What a pane's plate is fitted into and what its pixels are asked for at, so the two cannot disagree.
fn pane_size(canvas: Size<Pixels>, mode: PreviewMode) -> Size<Pixels> {
    let height = (canvas.height - INSET * 2.0).max(px(0.0));
    let width = match mode {
        PreviewMode::Side => (canvas.width - INSET * 3.0) / 2.0,
        PreviewMode::Full | PreviewMode::Split => canvas.width - INSET * 2.0,
    };
    size(width.max(px(0.0)), height)
}

/// How far the pane labels sit above a pane's bottom edge: above the drawer's body when it is unfolded over the canvas,
/// which is the one thing on the canvas that has to know the drawer moved.
pub fn label_bottom(drawer_open: bool) -> Pixels {
    (if drawer_open { DRAWER_HEIGHT } else { px(0.0) }) + LABEL_GAP
}

/// Where the canvas, and the background under it, sit in the region they share with the drawer: all of it, down to the
/// drawer's top while it is folded. The shell draws [`Preview`] as a cached view in this place.
pub fn place() -> StyleRefinement {
    StyleRefinement::default().absolute().top_0().left_0().right_0().bottom(DRAWER_BLEEDING)
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The drag is over once nothing is in the air: dropped, or carried out of the window (GPUI clears it and redraws).
        if !cx.has_active_drag() {
            self.dragged_over = None;
        }
        let has_image = self.files.read(cx).has_images();
        let drawer_open = self.drawer.read(cx).is_open();
        // The labels travel with the drawer: the drawer's own transition, started by the same change of its state, so
        // the two move together and a fold during an unfold turns both back from where they are.
        let labels_bottom =
            transition("preview-label-bottom", label_bottom(drawer_open), crate::drawer::slide(), window, cx);
        let mode = settings::get(cx).preview_mode;
        self.settle(mode, cx);
        self.drawn = self.drawn_views(self.views.read(cx), cx);
        // How much of the canvas the drawer's body stands on: the region that takes a drop stops at the drawer's top.
        let covered = if drawer_open { DRAWER_HEIGHT } else { px(0.0) };
        let entity = cx.entity().downgrade();
        let shine = [cx.app_theme().success_bright, cx.app_theme().activity];
        let laid_out = self.laid_out.clone();

        // Fills the place [`place`] gives it, over the [`CanvasBackground`] the shell draws under it.
        div()
            .debug_selector(|| "preview".into())
            .relative()
            .size_full()
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    // Measures the canvas as laid out, which is what the rendition's bound comes from.
                    .child(
                        canvas(
                            move |bounds, window, cx| {
                                let scale = window.scale_factor();
                                if laid_out.replace(Some((bounds, scale))) != Some((bounds, scale)) {
                                    cx.defer(move |cx| {
                                        let _ = entity.update(cx, |this, cx| this.measure(bounds, scale, cx));
                                    });
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .map(|this| {
                        if has_image {
                            this.child(self.comparison(mode, labels_bottom, cx))
                        } else {
                            this.child(empty(cx))
                        }
                    })
                    // Over the panes, from the moment a run is asked for until it ends.
                    .children(self.run.read(cx).indicator().filter(|_| has_image).map(progress_chip)),
            )
            // The region that takes a drop, and the mark drawn on it while a drag is over it: a shine, two colours
            // sweeping around its border. On the region's own edge, so what is offered is what is taken.
            .child(
                div()
                    .id("preview-drop-region")
                    .debug_selector(|| "preview-drop-region".into())
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom(covered)
                    .on_drag_move(
                        cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| this.drag_moved(event, cx)),
                    )
                    .on_drop(|paths: &ExternalPaths, window, cx| opening::drop_paths(paths.paths(), window, cx))
                    .children(self.dragged_over.map(|started| {
                        div().debug_selector(|| "preview-drop-mark".into()).absolute().size_full().child(
                            ShineBorder::new(shine, started)
                                .width(SHINE_WIDTH)
                                .radius(RADIUS_XL)
                                .duration(SHINE_DURATION),
                        )
                    })),
            )
    }
}

impl Preview {
    /// The current image in `mode`: one container, with a 2px inset and a 2px gap between its panes.
    ///
    /// - Side by Side: the source on the left and the result on the right, as flex halves.
    /// - Full: the result alone, as the container's one flex child.
    /// - Split: the source as the one flex child, so it fills the inset box, and the result over that same box.
    ///
    /// With nothing enhanced the result is the source, and both panes are labelled Original: a pane is named for what
    /// it draws. `preview.pane.enhanced` labels the right-hand pane once it draws an enhancement's result.
    ///
    /// Both panes draw the shown photograph at its one [`View`], so they are looked at together. A drag that starts on
    /// either pans it, and its moves and release are heard here, wherever the pointer goes.
    fn comparison(&self, mode: PreviewMode, labels_bottom: Pixels, cx: &Context<Self>) -> impl IntoElement {
        let original = || t!("preview.pane.original").to_string();
        let enhanced_label = self.enhanced_label();
        let source = self.showing.shown();
        let geometry = self.geometry(mode);
        let geometry = geometry.as_ref();
        let result = self.enhanced_shown();
        let result_geometry = result.and_then(|shown| self.geometry_of(shown, mode));

        div()
            .debug_selector(|| "preview-comparison".into())
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .gap(INSET)
            .p(INSET)
            .when(mode != PreviewMode::Full, |this| {
                this.child(self.pane(Side::Original, original(), labels_bottom, source, geometry, cx).flex_1().h_full())
            })
            .map(|this| {
                let enhanced =
                    self.pane(Side::Enhanced, enhanced_label, labels_bottom, result, result_geometry.as_ref(), cx);
                match mode {
                    PreviewMode::Split => this.child(self.split_overlay(enhanced)).child(self.divider(cx)),
                    PreviewMode::Full | PreviewMode::Side => this.child(enhanced.flex_1().h_full()),
                }
            })
            // Every move of a drag the divider started, wherever the pointer is: GPUI reports it to each element
            // listening for its kind, so the divider follows a pointer carried past the canvas's edge, kept at it.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DividerDrag>, _, cx| {
                this.point_divider(event.event.position.x, event.bounds, cx);
            }))
            // The same for a pan, heard once here rather than by each pane, and ended by the release wherever it is.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<PanDrag>, window, cx| {
                this.pan_to(event.event.position, window, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_pan(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_pan(cx)))
    }

    /// The enhanced pane in Split, over the box the panes are laid out in (`absolute inset-0.5`, the container's own
    /// padding, so it covers exactly the original rather than being a second half-width copy), and shown only from the
    /// divider rightwards. Laid out at the box's full width inside a clip box whose left edge is the divider.
    fn split_overlay(&self, enhanced: Stateful<Div>) -> impl IntoElement {
        let inset = Bounds::new(point(INSET, INSET), pane_size(self.measured, PreviewMode::Split));
        let (clip, offset) = split_clip(inset, self.divider);

        div()
            .debug_selector(|| "preview-split-clip".into())
            .absolute()
            .left(clip.left())
            .top(clip.top())
            .w(clip.size.width)
            .h(clip.size.height)
            .overflow_hidden()
            .child(enhanced.absolute().top_0().left(offset).w(inset.size.width).h(inset.size.height))
    }

    /// The split's divider: a 2px `foreground` line at the divider's fraction of the canvas, over both panes, with a
    /// 32px round handle on its middle, both taking a drag with the east-west resize cursor.
    ///
    /// Application-drawn rather than Kit's base `Slider`: its track would have to span the canvas and would take every
    /// press on it, and the divider is the only thing on the canvas a drag moves. It keeps the base slider's
    /// accessibility instead: a slider named Divider from 0 to 100 in steps of 2, moved by Left and Right.
    ///
    /// No focus ring: the design draws none.
    fn divider(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let focus = self.divider_focus.clone();
        let entity = cx.entity().downgrade();
        let step = move |steps: f32| {
            let entity = entity.clone();
            move |_: Option<&gpui_kit::accesskit::ActionData>, _: &mut Window, cx: &mut App| {
                let _ = entity.update(cx, |this, cx| this.step_divider(steps, cx));
            }
        };

        let handle = div()
            .id("preview-divider-handle")
            .debug_selector(|| "preview-divider-handle".into())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(HANDLE)
            .rounded_full()
            .border_2()
            .border_color(theme.foreground)
            .bg(theme.background.opacity(0.75))
            .text_color(theme.foreground)
            .cursor(CursorStyle::ResizeLeftRight)
            // A press here is the divider's, not a pan of the pane under it; the wheel still reaches the pane.
            .block_mouse_except_scroll()
            // A press on the handle is a press on the divider: it takes the focus the line would, and starts a drag.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.divider_focus, cx);
                    this.press_divider(event.position.x, cx);
                }),
            )
            .on_drag(DividerDrag, |_, _, _, cx| cx.new(|_| EmptyView))
            .child(Icon::default().path(icon::CHEVRONS_LEFT_RIGHT).size(HANDLE_ICON));

        div()
            .id("preview-divider")
            .debug_selector(|| "preview-divider".into())
            .track_focus(&focus)
            .role(Role::Slider)
            .aria_label(t!("preview.divider").to_string())
            .aria_numeric_value(divider_value(self.divider))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .aria_numeric_value_step(f64::from(DIVIDER_STEP * 100.0))
            .aria_orientation(Orientation::Horizontal)
            .on_a11y_action(AccessibleAction::Increment, step(1.0))
            .on_a11y_action(AccessibleAction::Decrement, step(-1.0))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let steps = match event.keystroke.key.as_str() {
                    "left" => -1.0,
                    "right" => 1.0,
                    _ => return,
                };
                this.step_divider(steps, cx);
                cx.stop_propagation();
            }))
            .absolute()
            .top_0()
            .bottom_0()
            .left(self.measured.width * self.divider)
            .w(DIVIDER_WIDTH)
            .bg(theme.foreground)
            .cursor(CursorStyle::ResizeLeftRight)
            .block_mouse_except_scroll()
            // The handle is centred on the line by laying it out in it: a flex item wider than its box overflows both
            // sides equally.
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.press_divider(event.position.x, cx)),
            )
            .on_drag(DividerDrag, |_, _, _, cx| cx.new(|_| EmptyView))
            .child(handle)
    }

    /// One pane: the plate, the shown photograph at its view, and the pane's label. The caller places it.
    ///
    /// The plate is `fitted × scale`, at [`views::offset`] of the view clamped to the pane: centred at 1x, and with no
    /// edge inside the pane once magnified. Until a larger rendition arrives, the one shown is drawn at the new size.
    ///
    /// The pane zooms on the wheel and the pinch, about the pointer, and a press on it starts a pan, with the open-hand
    /// and closed-hand cursors.
    fn pane(
        &self,
        side: Side,
        label: String,
        labels_bottom: Pixels,
        shown: Option<&Shown>,
        geometry: Option<&Geometry>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let plate = shown.zip(geometry).map(|(shown, geometry)| {
            let view = geometry.view(self.views.read(cx));
            let at = views::offset(view, geometry.fitted, geometry.pane);
            img(ImageSource::Render(shown.image.clone()))
                .debug_selector(move || format!("preview-plate-{}", side.name()))
                .absolute()
                .left(at.x)
                .top(at.y)
                .w(px(geometry.fitted.width * view.scale))
                .h(px(geometry.fitted.height * view.scale))
        });
        let cursor = if self.panning.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand };

        div()
            .id(match side {
                Side::Original => "preview-pane-original",
                Side::Enhanced => "preview-pane-enhanced",
            })
            .debug_selector(move || format!("preview-pane-{}", side.name()))
            .relative()
            .min_w_0()
            .overflow_hidden()
            .cursor(cursor)
            // Every event zooms by one step, whatever its size: a two-finger scroll on a trackpad magnifies too.
            // Stopped here, so in Split the pane beneath does not zoom a second time.
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                let delta = match event.delta {
                    ScrollDelta::Pixels(delta) => f32::from(delta.y),
                    ScrollDelta::Lines(delta) => delta.y,
                };
                this.zoom_by(delta, event.position, side, cx);
                cx.stop_propagation();
            }))
            .on_pinch(cx.listener(move |this, event: &PinchEvent, _, cx| {
                this.zoom_by(event.delta, event.position, side, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.press_pane(event.position, cx)),
            )
            .on_drag(PanDrag, |_, _, _, cx| cx.new(|_| EmptyView))
            .children(plate)
            // The pane's label: a bordered pill on the background at 80%.
            .child(
                div()
                    .debug_selector(move || format!("preview-label-{}", side.name()))
                    .absolute()
                    .bottom(labels_bottom)
                    .map(|this| match side {
                        Side::Original => this.left(px(10.0)),
                        Side::Enhanced => this.right(px(10.0)),
                    })
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background.opacity(0.8))
                    .px_2()
                    .py(px(2.0))
                    .text_size(px(11.0))
                    .line_height(px(16.5))
                    .text_color(theme.foreground)
                    .child(label),
            )
    }
}

/// The invitation to supply an image.
fn empty(cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .child(Icon::default().path(icon::FOLDER_OPEN).size(px(72.0)).text_color(theme.primary))
        .child(
            div()
                .mt_4()
                .mb(px(18.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.0))
                .text_center()
                // On the two lines the catalogue breaks it into.
                .child(div().text_size(px(15.0)).line_height(px(22.5)).child(t!("preview.empty.title").to_string()))
                // GPUI has no letter spacing, so the design's 0.05em tracking is not reproduced.
                .child(
                    div()
                        .text_xs()
                        .line_height(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted_foreground)
                        .child(t!("common.or").to_string()),
                ),
        )
        .child(
            div().debug_selector(|| "browse-images".into()).child(
                Button::new("browse-images")
                    .label(t!("preview.empty.browse").to_string())
                    .on_click(|_, _, cx| opening::browse(crate::events::Source::Empty, cx)),
            ),
        )
}

#[cfg(test)]
impl Preview {
    /// Where the split's divider sits, for a test outside the canvas.
    pub(crate) fn test_divider(&self) -> f32 {
        self.divider
    }

    /// Whether the original is held, for a test outside the canvas.
    pub(crate) fn test_original_held(&self) -> bool {
        self.original_held
    }
}

#[cfg(test)]
mod tests;
