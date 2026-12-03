//! The canvas: `gui_tauri`'s `features/preview/Preview.tsx`, `PreviewEmpty.tsx` and `PreviewImage.tsx`.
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

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::assets::icon;
use crate::drawer::state::{DrawerState, drawer_state};
use crate::drawer::{DRAWER_BLEEDING, DRAWER_HEIGHT};
use crate::enhancements::progress::Indicator;
use crate::enhancements::run::{self, Run};
use crate::images::showing::{Showing, Shown, fit_inside};
use crate::images::views::{self, View, Viewport, Views, ZOOM_WHEEL_STEP};
use crate::images::{Files, files, opening, pixels};
use crate::settings::Background;
use crate::theme::{ActiveAppTheme, RADIUS_XL};
use crate::ui::{Button, Particles, Progress, ShineBorder};
use crate::{settings, surface};

/// The canvas's padding and the gap between its two panes: `p-0.5` and `gap-0.5`.
const INSET: Pixels = px(2.0);

/// How thick the drop mark's shine is: `SHINE_WIDTH`.
const SHINE_WIDTH: Pixels = px(2.0);

/// How long one sweep of the drop mark's shine takes, there and back: `SHINE_DURATION`.
const SHINE_DURATION: Duration = Duration::from_secs(5);

/// How far a pane's label rides above the pane's bottom edge, or above the drawer's body when it is unfolded.
const LABEL_GAP: Pixels = px(10.0);

/// Where the split's divider starts, as a fraction of the canvas: `DIVIDER_START`, 50%.
const DIVIDER_START: f32 = 0.5;

/// How far an arrow key moves the divider: `DIVIDER_STEP`, 2% of the canvas.
const DIVIDER_STEP: f32 = 0.02;

/// The divider's line: `w-0.5`.
const DIVIDER_WIDTH: Pixels = px(2.0);

/// The progress chip's box: `w-37 h-8`, `top-4 right-4`, `rounded-lg`.
const CHIP_SIZE: Size<Pixels> = size(px(148.0), px(32.0));
const CHIP_INSET: Pixels = px(16.0);
const CHIP_RADIUS: Pixels = px(8.0);

/// The divider's round handle: `size-8`, with a `border-2`.
const HANDLE: Pixels = px(32.0);

/// The handle's chevrons: `size-4`.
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
    /// The view when it was pressed, which each move is measured from, as the reference measures from the press.
    from: View,
    /// The view the last move asked for and not yet written: moves are written once a frame, as the reference coalesces
    /// them to one store write per animation frame, since each write redraws both panes.
    pending: Option<View>,
}

/// What tells one result `run` holds from another: the photograph and identity it was made from, and its own.
fn held_key(run: &Run) -> Option<(PathBuf, String, String)> {
    run.held()
        .map(|held| (held.path.clone(), held.source_identity.clone(), held.picture.identity().to_string()))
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

/// The three ways the canvas compares the current image, in the order the control offers them: `gui_tauri`'s
/// `PREVIEW_MODES`. Stored in the settings file in the reference's own spellings, `"full"`, `"side"` and `"split"`.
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
    /// The canvas's own state, as it is `PreviewImage`'s: it is not a property of a photograph, so a change of image or
    /// of comparison leaves it where the user put it, and it is not a preference, so it is not remembered. It goes back
    /// to the middle when the window empties, which is when the reference's component unmounts.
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
    _files: Subscription,
    _views: Subscription,
    _drawer: Subscription,
    _settings: Subscription,
    _run: Subscription,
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

        // A result landing or let go changes what the enhanced pane draws; a report changes the chip.
        let run = run::run(cx);
        let held = held_key(run.read(cx));
        // A progress report changes only the chip, so only a change of the held result follows the run again.
        let run_changed = cx.observe(&run, |this, run, cx| {
            let held = held_key(run.read(cx));
            if held != this.held {
                this.held = held;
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
            _files: subscription,
            _views: views_changed,
            _drawer: drawer_changed,
            _settings: settings_changed,
            _run: run_changed,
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

        let (scale, photo) = record.as_ref().map_or((1.0, (0, 0)), |record| {
            (self.views.read(cx).get(&record.path).scale, record.dimensions.unwrap_or_default())
        });
        let device = f32::from(pane.width.max(pane.height)) * self.scale;
        self.showing.follow(
            record.as_ref(),
            pixels::ladder_bound(device, scale, photo),
            |this: &mut Self| &mut this.showing,
            cx,
        );

        // The held result, while it was made from the current photograph as it is now. Asked for at its own
        // dimensions, so a 4x upscale is zoomed into at its real detail.
        let held = record.as_ref().and_then(|record| {
            self.run
                .read(cx)
                .held()
                .filter(|held| held.path == record.path && record.identity.as_ref() == Some(&held.source_identity))
                .cloned()
        });
        let bound = held.as_ref().map_or(0, |held| pixels::ladder_bound(device, scale, held.picture.dimensions()));
        self.result.follow_result(held.as_ref(), bound, |this: &mut Self| &mut this.result, cx);
    }

    /// The enhanced pane's label: named for what it draws, so Enhanced only while it draws a result.
    fn enhanced_label(&self) -> String {
        if self.result.shown().is_some() {
            t!("preview.pane.enhanced")
        } else {
            t!("preview.pane.original")
        }
        .to_string()
    }

    /// What the enhanced pane draws: the result once one is shown, the photograph otherwise.
    fn enhanced_shown(&self) -> Option<&Shown> {
        self.result.shown().or(self.showing.shown())
    }

    /// What a pane draws a view of in `mode`: the shown photograph and its fitted size, once the canvas has a size.
    fn geometry(&self, mode: PreviewMode) -> Option<Geometry> {
        self.geometry_of(self.showing.shown()?, mode)
    }

    /// What a pane draws `shown` at in `mode`: its fitted size at its own dimensions, and the pane's size.
    fn geometry_of(&self, shown: &Shown, mode: PreviewMode) -> Option<Geometry> {
        let pane = pane_size(self.measured, mode);
        let pane = size(f32::from(pane.width), f32::from(pane.height));
        let (width, height) = fit_inside((pane.width, pane.height), shown.dimensions, true);
        (width > 0.0 && height > 0.0).then(|| Geometry { path: shown.path.clone(), fitted: size(width, height), pane })
    }

    /// Reports what is drawn into [`Views`]: the shown photograph's view as clamped to this pane, which the drawer zooms
    /// from, and the part of it in view, for the sidebar's miniature to outline. Both panes are the same size in every
    /// comparison, so one clamp and one viewport serve both, and the enhanced pane's is the one reported, as the
    /// reference's is.
    ///
    /// The stored view is never rewritten here: a centre a smaller pane clamped comes back when the pane grows again, as
    /// in the reference, where a resize writes nothing. Deferred, since it is found while drawing, and written only when
    /// it changed, so the write it causes draws nothing new.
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

    /// A press on the divider's line or handle: the divider jumps to the press at once, as the reference's
    /// `onPointerDown` does, before any drag. Measured across the canvas, where the comparison is laid out.
    fn press_divider(&mut self, x: Pixels, cx: &mut Context<Self>) {
        self.point_divider(x, Bounds::new(self.origin, self.measured), cx);
    }

    /// Moves the divider by `steps` of [`DIVIDER_STEP`], as an arrow key or an assistive technology does.
    fn step_divider(&mut self, steps: f32, cx: &mut Context<Self>) {
        self.set_divider(self.divider + steps * DIVIDER_STEP, cx);
    }
}

/// The divider after the window's images changed: back at the start once none is open, where it was otherwise.
fn divider_after(divider: f32, has_images: bool) -> f32 {
    if has_images { divider } else { DIVIDER_START }
}

/// The divider's position as it is announced: a whole percentage from 0 to 100, `Math.round(divider)`.
fn divider_value(divider: f32) -> f64 {
    f64::from((divider * 100.0).round())
}

/// The split's clip, for the box the panes are laid out in, `inset`, with the divider at `divider` of it: the box the
/// enhanced pane shows through, from the divider to the right edge, and how far left the pane is moved inside it.
///
/// The pane moves back by exactly as far as the box's left edge moves on, so the photograph stays where the original's
/// is: moving the divider uncovers more or less of the enhanced image, and moves neither photograph. GPUI has no
/// `clip-path`, which is how the reference does it.
fn split_clip(inset: Bounds<Pixels>, divider: f32) -> (Bounds<Pixels>, Pixels) {
    let covered = inset.size.width * divider.clamp(0.0, 1.0);
    let clip =
        Bounds::new(point(inset.left() + covered, inset.top()), size(inset.size.width - covered, inset.size.height));
    (clip, px(0.0) - covered)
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

/// What the canvas draws behind everything on it: the saved background, never a draft.
///
/// Its own view, drawn by the shell under [`Preview`] rather than by it: the particle field asks for a frame every frame
/// while the window is active, which redraws the view drawing it and every view around it. Here that is this view and
/// the shell alone, while the canvas, the drawer, the navbar and the sidebar are cached views the shell reuses.
pub struct CanvasBackground {
    #[cfg(test)]
    pub(crate) renders: usize,
    _settings: Subscription,
}

impl CanvasBackground {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            #[cfg(test)]
            renders: 0,
            _settings: settings::observe(cx),
        }
    }
}

impl Render for CanvasBackground {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let mut root = div();
        root.style().refine(&place());
        root.child(background(settings::get(cx).background, cx))
    }
}

/// The particle field's parameters on the canvas, `gui_tauri`'s `lib/canvas.tsx`: 120 white particles at size 0.6
/// drifting at 0.2 pixels a frame.
const FIELD_QUANTITY: usize = 120;
const FIELD_SIZE: f32 = 0.6;
const FIELD_SPEED: f32 = 0.2;

/// What the canvas draws behind the image: the saved background, never a draft. Both are on `background`; the particle
/// field draws over it, the dots are drawn with it.
fn background(background: Background, cx: &App) -> AnyElement {
    match background {
        Background::Particles => div()
            .debug_selector(|| "preview-particles".into())
            .absolute()
            .inset_0()
            .bg(cx.theme().background)
            .child(
                Particles::new("preview-particles")
                    .quantity(FIELD_QUANTITY)
                    .color(white())
                    .size(FIELD_SIZE)
                    .speed(FIELD_SPEED),
            )
            .into_any_element(),
        Background::Dotted => div()
            .debug_selector(|| "preview-dotted".into())
            .absolute()
            .inset_0()
            .child(surface::dotted(surface::CANVAS_PITCH, cx))
            .into_any_element(),
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The drag is over once nothing is in the air: dropped, or carried out of the window (GPUI clears it and redraws).
        if !cx.has_active_drag() {
            self.dragged_over = None;
        }
        let has_image = self.files.read(cx).has_images();
        let drawer_open = self.drawer.read(cx).is_open();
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
                            this.child(self.comparison(mode, drawer_open, cx))
                        } else {
                            this.child(empty(cx))
                        }
                    })
                    // Over the panes, from the moment a run is asked for until it ends.
                    .children(self.run.read(cx).indicator().filter(|_| has_image).map(progress_chip)),
            )
            // The region that takes a drop, and the mark drawn on it while a drag is over it: `gui_tauri`'s shine, two
            // colours sweeping around its border. On the region's own edge, so what is offered is what is taken.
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
    /// The current image in `mode`: `gui_tauri`'s one container, `p-0.5` with a `gap-0.5` between its panes.
    ///
    /// - Side by Side: the source on the left and the result on the right, as flex halves.
    /// - Full: the result alone, as the container's one flex child.
    /// - Split: the source as the one flex child, so it fills the inset box, and the result over that same box.
    ///
    /// With nothing enhanced the result is the source, and both panes are labelled Original, as `gui_tauri` labels
    /// them: a pane is named for what it draws. `preview.pane.enhanced` labels the right-hand pane once it draws an
    /// enhancement's result.
    ///
    /// Both panes draw the shown photograph at its one [`View`], so they are looked at together. A drag that starts on
    /// either pans it, and its moves and release are heard here, wherever the pointer goes.
    fn comparison(&self, mode: PreviewMode, drawer_open: bool, cx: &Context<Self>) -> impl IntoElement {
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
                this.child(self.pane(Side::Original, original(), drawer_open, source, geometry, cx).flex_1().h_full())
            })
            .map(|this| {
                let enhanced =
                    self.pane(Side::Enhanced, enhanced_label, drawer_open, result, result_geometry.as_ref(), cx);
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

    /// The split's divider: `gui_tauri`'s 2px `foreground` line at the divider's fraction of the canvas, over both
    /// panes, with a 32px round handle on its middle, both taking a drag with the east-west resize cursor.
    ///
    /// Application-drawn rather than Kit's base `Slider`: its track would have to span the canvas and would take every
    /// press on it, and the divider is the only thing on the canvas a drag moves. It keeps the base slider's
    /// accessibility instead: a slider named Divider from 0 to 100 in steps of 2, moved by Left and Right.
    ///
    /// No focus ring: the reference's divider is `outline-hidden`, and the design draws none.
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
    /// The pane zooms on the wheel and the pinch, about the pointer, and a press on it starts a pan, with the reference's
    /// `grab` and `grabbing` cursors.
    fn pane(
        &self,
        side: Side,
        label: String,
        drawer_open: bool,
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
            // Every event zooms by one step, whatever its size, as the reference's wheel does: a two-finger scroll on a
            // trackpad magnifies too. Stopped here, so in Split the pane beneath does not zoom a second time.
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
            // `rounded-full border border-border bg-background/80 px-2 py-0.5 text-[11px]`.
            .child(
                div()
                    .debug_selector(move || format!("preview-label-{}", side.name()))
                    .absolute()
                    .bottom(label_bottom(drawer_open))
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

/// The progress chip: `gui_tauri`'s `ProgressBar`, 148x32px at 16px from the canvas's top-right corner.
///
/// - Three stacked drop shadows, a hairline contact shadow and two wider, softer casts, so it reads as raised over any
///   photograph.
/// - The track is the app's [`Progress`] (Kit's base primitive, which makes it a progress indicator to a screen reader)
///   filling the box, at the chain's fraction. Kit's styled bar has a fixed height, so it cannot be 32px.
/// - The bevel is drawn over the track and its fill: a 1px light top edge, a 1px dark bottom edge and an 8% white
///   hairline. GPUI has no inset shadow, so each is a bordered overlay.
/// - The label, centred, 13px medium white, on one line.
fn progress_chip(indicator: Indicator) -> impl IntoElement {
    let overlay = || div().absolute().top_0().left_0().size_full().rounded(CHIP_RADIUS);

    div()
        .debug_selector(|| "preview-progress".into())
        .absolute()
        .top(CHIP_INSET)
        .right(CHIP_INSET)
        .w(CHIP_SIZE.width)
        .h(CHIP_SIZE.height)
        .rounded(CHIP_RADIUS)
        .overflow_hidden()
        .shadow(vec![
            BoxShadow::new(px(0.0), px(1.0), black().opacity(0.35)).blur_radius(px(2.0)),
            BoxShadow::new(px(0.0), px(4.0), black().opacity(0.45))
                .blur_radius(px(10.0))
                .spread_radius(px(-2.0)),
            BoxShadow::new(px(0.0), px(12.0), black().opacity(0.5))
                .blur_radius(px(28.0))
                .spread_radius(px(-8.0)),
        ])
        .child(
            Progress::new("preview-progress-bar", indicator.fraction)
                .height(CHIP_SIZE.height)
                .radius(CHIP_RADIUS)
                .debug_selector(|| "preview-progress-bar".into()),
        )
        .child(overlay().border_t_1().border_color(white().opacity(0.3)))
        .child(overlay().border_b_1().border_color(black().opacity(0.35)))
        .child(overlay().border_1().border_color(white().opacity(0.08)))
        .child(
            overlay()
                .debug_selector(|| "preview-progress-label".into())
                .flex()
                .items_center()
                .justify_center()
                .px_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(white())
                .whitespace_nowrap()
                .child(indicator.text()),
        )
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
        // `size-18`, at the stroke 1.25 the reference overrides the app's 1.5 with here.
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
                // `text-[15px]/[1.5]`, on the two lines the catalogue breaks it into.
                .child(div().text_size(px(15.0)).line_height(px(22.5)).child(t!("preview.empty.title").to_string()))
                // `text-xs font-medium tracking-wider`. GPUI has no letter spacing, so the 0.05em tracking is not
                // reproduced.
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
                    .on_click(|_, _, cx| opening::browse(cx)),
            ),
        )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui_kit as gpui;
    use gpui_kit::{
        Bounds, ExternalPaths, FileDropEvent, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
        px,
    };

    use super::{DIVIDER_START, PreviewMode, divider_after, divider_value, label_bottom, pane_size, split_clip};
    use crate::app::{test_frame, test_preview};
    use crate::images::{files, pixels, test_admit, test_record};
    use crate::settings;

    /// The paths of what the window has open, and the current one's.
    fn open(cx: &mut VisualTestContext) -> (Vec<PathBuf>, Option<PathBuf>) {
        cx.update(|_, cx| {
            let files = files::files(cx);
            let files = files.read(cx);
            (
                files.records().iter().map(|record| record.path.clone()).collect(),
                files.current().map(|record| record.path.clone()),
            )
        })
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    /// Drags `paths` in from outside the window to `at` and lets go there.
    fn drop_at(at: Point<Pixels>, paths: &[&str], cx: &mut VisualTestContext) {
        let paths = ExternalPaths(paths.iter().map(PathBuf::from).collect());
        cx.simulate_event(FileDropEvent::Entered { position: at, paths });
        cx.simulate_event(FileDropEvent::Pending { position: at });
        cx.simulate_event(FileDropEvent::Submit { position: at });
        cx.run_until_parked();
    }

    fn canvas_centre(cx: &mut VisualTestContext) -> Point<Pixels> {
        cx.debug_bounds("preview").expect("the canvas is drawn").center()
    }

    fn plate(side: &str, cx: &mut VisualTestContext) -> Option<(f32, f32)> {
        let selector: &'static str =
            if side == "original" { "preview-plate-original" } else { "preview-plate-enhanced" };
        cx.debug_bounds(selector)
            .map(|plate| (f32::from(plate.size.width), f32::from(plate.size.height)))
    }

    /// Asserts a laid-out plate is `expected`, to the half pixel GPUI snaps layout to on a 2x display.
    #[track_caller]
    fn assert_plate(actual: Option<(f32, f32)>, expected: (f32, f32), what: &str) {
        let (width, height) = actual.unwrap_or_else(|| panic!("{what}: no plate is drawn"));
        assert!(
            (width - expected.0).abs() <= 0.5 && (height - expected.1).abs() <= 0.5,
            "{what}: the plate is {width} x {height}, expected {} x {}",
            expected.0,
            expected.1
        );
    }

    // ── Opening ─────────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn browse_images_opens_the_chosen_files_and_makes_the_first_current(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        scripted.know([test_record("/photos/b.jpg", 40, 30), test_record("/photos/a.jpg", 40, 30)]);
        scripted.pick_next(["/photos/b.jpg", "/photos/a.jpg"]);

        click("browse-images", cx);

        assert_eq!(scripted.state().opened.borrow().len(), 1, "the picker was not opened once");
        assert_eq!(
            open(cx),
            (
                vec![PathBuf::from("/photos/a.jpg"), PathBuf::from("/photos/b.jpg")],
                Some(PathBuf::from("/photos/a.jpg"))
            )
        );
    }

    #[gpui::test]
    fn add_images_opens_the_picker_into_a_window_that_has_images(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 40, 30)], cx);
        scripted.know([test_record("/photos/b.jpg", 40, 30)]);
        scripted.pick_next(["/photos/b.jpg"]);

        click("drawer-add-images", cx);

        assert_eq!(open(cx).1, Some(PathBuf::from("/photos/b.jpg")));
        assert_eq!(open(cx).0.len(), 2);
    }

    #[gpui::test]
    fn a_dismissed_picker_changes_nothing(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);

        click("browse-images", cx);

        assert_eq!(scripted.state().opened.borrow().len(), 1);
        assert!(scripted.state().described.borrow().is_empty(), "a dismissal described something");
        assert_eq!(open(cx), (vec![], None));
        assert!(cx.debug_bounds("unsupported-files-notice").is_none(), "a dismissal said something");
    }

    // ── Dropping ────────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn a_mixed_drop_opens_what_it_can_and_names_the_rest_clear_of_the_drawer(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        scripted.know([test_record("/photos/a.JPG", 40, 30)]);

        drop_at(canvas_centre(cx), &["/photos/a.JPG", "/photos/notes.txt", "/photos/clip.mov"], cx);

        assert_eq!(open(cx).0, [PathBuf::from("/photos/a.JPG")]);
        assert_eq!(
            *scripted.state().described.borrow(),
            [vec![PathBuf::from("/photos/a.JPG")]],
            "a refused file was read"
        );
        // Past the notice's slide in from below.
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        let notice = cx.debug_bounds("unsupported-files-notice").expect("the refused files are named");
        let window = cx.update(|window, _| window.viewport_size());
        assert!(
            notice.bottom() <= window.height - crate::drawer::DRAWER_BLEEDING,
            "the notice is over the drawer"
        );
    }

    #[gpui::test]
    fn an_all_refused_drop_changes_nothing_and_says_so(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);

        drop_at(canvas_centre(cx), &["/photos/notes.txt", "/photos/clip.mov"], cx);

        assert_eq!(open(cx), (vec![], None));
        assert!(scripted.state().described.borrow().is_empty());
        assert!(cx.debug_bounds("unsupported-files-notice").is_some());
    }

    #[gpui::test]
    fn an_all_accepted_drop_says_nothing(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        scripted.know([test_record("/photos/a.jpg", 40, 30), test_record("/photos/b.dng", 40, 30)]);

        drop_at(canvas_centre(cx), &["/photos/a.jpg", "/photos/b.dng"], cx);

        assert_eq!(open(cx).0.len(), 2);
        assert!(cx.debug_bounds("unsupported-files-notice").is_none());
    }

    #[gpui::test]
    fn a_drop_on_the_drawer_header_or_the_sidebar_is_not_taken(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        scripted.know([test_record("/photos/a.jpg", 40, 30)]);
        let canvas = cx.debug_bounds("preview").unwrap();
        let header = Point::new(canvas.center().x, canvas.bottom() + px(24.0));
        let sidebar = Point::new(canvas.right() + px(100.0), canvas.center().y);

        for at in [header, sidebar] {
            drop_at(at, &["/photos/a.jpg", "/photos/notes.txt"], cx);
            assert_eq!(open(cx), (vec![], None), "a drop at {at:?} was taken");
            assert!(cx.debug_bounds("unsupported-files-notice").is_none(), "a drop at {at:?} was judged");
        }
    }

    // ── The drop mark ───────────────────────────────────────────────────────────────────────────────────────────────

    fn mark(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds("preview-drop-mark")
    }

    #[gpui::test]
    fn the_mark_traces_the_drop_region_while_a_drag_is_over_it_and_only_then(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        scripted.know([test_record("/photos/a.jpg", 40, 30)]);
        let region = cx.debug_bounds("preview-drop-region").expect("the drop region is drawn");
        assert_eq!(Some(region), cx.debug_bounds("preview"), "the region is not the canvas above the drawer");
        let sidebar = Point::new(region.right() + px(100.0), region.center().y);
        assert_eq!(mark(cx), None, "the mark is up with nothing dragged");

        let paths = ExternalPaths(vec![PathBuf::from("/photos/a.jpg")].into());
        cx.simulate_event(FileDropEvent::Entered { position: region.center(), paths });
        cx.run_until_parked();
        assert_eq!(mark(cx), Some(region), "the mark is not the region's rectangle");

        // Carried over the sidebar, which takes no drop, and back.
        cx.simulate_event(FileDropEvent::Pending { position: sidebar });
        cx.run_until_parked();
        assert_eq!(mark(cx), None, "the mark stayed up over the sidebar");
        cx.simulate_event(FileDropEvent::Pending { position: region.center() });
        cx.run_until_parked();
        assert_eq!(mark(cx), Some(region));

        // Carried out of the window.
        cx.simulate_event(FileDropEvent::Exited);
        cx.run_until_parked();
        assert_eq!(mark(cx), None, "the mark outlived a drag that left");

        // Dropped, with an image then open: the mark is drawn over the photograph as over the invitation, and goes.
        drop_at(region.center(), &["/photos/a.jpg"], cx);
        assert_eq!(mark(cx), None, "the mark outlived the drop");
        let paths = ExternalPaths(vec![PathBuf::from("/photos/b.jpg")].into());
        cx.simulate_event(FileDropEvent::Entered { position: region.center(), paths });
        cx.run_until_parked();
        assert_eq!(mark(cx), Some(region), "no mark over an open image");
        cx.simulate_event(FileDropEvent::Exited);
        cx.run_until_parked();
    }

    // ── Drawing the current image ───────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn side_by_side_fits_a_wide_and_a_tall_photograph_into_each_pane(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        // The canvas is 1024 x 624: each pane is (1024 - 2 - 2 - 2) / 2 = 509 wide and 624 - 4 = 620 tall.
        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        let tall = test_record("/photos/tall.jpg", 1000, 3000);

        test_admit(vec![wide.clone()], cx);
        scripted.land(wide.identity.as_deref().unwrap(), Some((1024, 341)));
        cx.run_until_parked();
        for side in ["original", "enhanced"] {
            assert_plate(plate(side, cx), (509.0, 169.67), side);
        }

        test_admit(vec![tall.clone()], cx);
        scripted.land(tall.identity.as_deref().unwrap(), Some((341, 1024)));
        cx.run_until_parked();
        for side in ["original", "enhanced"] {
            assert_plate(plate(side, cx), (206.67, 620.0), side);
        }
    }

    #[gpui::test]
    fn the_labels_sit_ten_pixels_above_each_pane_with_the_drawer_folded(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 40, 30)], cx);

        for (pane, label) in [
            ("preview-pane-original", "preview-label-original"),
            ("preview-pane-enhanced", "preview-label-enhanced"),
        ] {
            let pane = cx.debug_bounds(pane).expect("the pane is drawn");
            let label = cx.debug_bounds(label).expect("the label is drawn");
            assert_eq!(pane.bottom() - label.bottom(), px(10.0));
        }
        let (original, enhanced) = (
            cx.debug_bounds("preview-label-original").unwrap(),
            cx.debug_bounds("preview-label-enhanced").unwrap(),
        );
        assert!(original.right() < enhanced.left(), "the labels are not in their own corners");
        // Unfolded, they ride above the drawer's 128px body: 138px.
        assert_eq!(label_bottom(true), px(138.0));
    }

    /// Unfolds or folds the drawer, and draws the frame.
    fn set_drawer(open: bool, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            crate::drawer::state::drawer_state(cx).update(cx, |state, cx| state.set_open(open, cx));
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn unfolding_the_drawer_lifts_the_labels_the_drop_region_and_a_notice_already_up(cx: &mut TestAppContext) {
        use crate::drawer::{DRAWER_BLEEDING, DRAWER_HEIGHT};

        let (scripted, cx) = test_frame(cx);
        scripted.know([test_record("/photos/a.jpg", 40, 30)]);
        let window = cx.update(|window, _| window.viewport_size());
        // Raised while folded: one file refused, one opened, so the drawer stays folded.
        drop_at(canvas_centre(cx), &["/photos/a.jpg", "/photos/notes.txt"], cx);
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        let folded = cx.debug_bounds("unsupported-files-notice").expect("the notice is up");
        assert!(folded.bottom() <= window.height - DRAWER_BLEEDING);
        assert!(folded.bottom() > window.height - DRAWER_BLEEDING - DRAWER_HEIGHT, "the notice is already high");

        set_drawer(true, cx);
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();

        for (pane, label) in [
            ("preview-pane-original", "preview-label-original"),
            ("preview-pane-enhanced", "preview-label-enhanced"),
        ] {
            let pane = cx.debug_bounds(pane).expect("the pane is drawn");
            let label = cx.debug_bounds(label).expect("the label is drawn");
            assert_eq!(pane.bottom() - label.bottom(), px(138.0));
        }
        let region = cx.debug_bounds("preview-drop-region").expect("the drop region is drawn");
        assert_eq!(
            region.bottom(),
            window.height - DRAWER_BLEEDING - DRAWER_HEIGHT,
            "the region runs under the body"
        );
        let unfolded = cx.debug_bounds("unsupported-files-notice").expect("the notice is still up");
        assert!(
            unfolded.bottom() <= window.height - DRAWER_BLEEDING - DRAWER_HEIGHT,
            "the notice stayed over the unfolded body"
        );

        set_drawer(false, cx);
        let region = cx.debug_bounds("preview-drop-region").unwrap();
        assert_eq!(region.bottom(), window.height - DRAWER_BLEEDING);
    }

    #[gpui::test]
    fn the_previous_photograph_stays_until_the_next_one_can_be_painted(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        let tall = test_record("/photos/tall.jpg", 1000, 3000);
        test_admit(vec![wide.clone()], cx);
        scripted.land(wide.identity.as_deref().unwrap(), Some((64, 21)));
        cx.run_until_parked();
        let shown = plate("original", cx);

        test_admit(vec![tall.clone()], cx);

        assert!(
            scripted.waiting().contains(&tall.identity.clone().unwrap()),
            "the new photograph was not asked for"
        );
        assert_eq!(plate("original", cx), shown, "the old photograph was drawn to the new one's shape, or dropped");
    }

    #[gpui::test]
    fn choosing_again_while_waiting_draws_the_last_choice(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        let [first, second, third] = [
            test_record("/photos/a.jpg", 3000, 1000),
            test_record("/photos/b.jpg", 1000, 3000),
            test_record("/photos/c.jpg", 1000, 1000),
        ];
        test_admit(vec![first.clone()], cx);
        scripted.land(first.identity.as_deref().unwrap(), Some((64, 21)));
        cx.run_until_parked();
        let shown = plate("original", cx);

        test_admit(vec![second.clone()], cx);
        test_admit(vec![third.clone()], cx);
        scripted.land(second.identity.as_deref().unwrap(), Some((21, 64)));
        cx.run_until_parked();
        assert_eq!(plate("original", cx), shown, "a photograph no longer chosen was drawn");

        scripted.land(third.identity.as_deref().unwrap(), Some((64, 64)));
        cx.run_until_parked();
        assert_plate(plate("original", cx), (509.0, 509.0), "the last choice");
    }

    #[gpui::test]
    fn an_unreadable_image_clears_the_canvas_at_once(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        let sound = test_record("/photos/a.jpg", 3000, 1000);
        let unreadable = crate::images::ImageRecord { identity: None, ..test_record("/photos/b.jpg", 30, 10) };
        test_admit(vec![sound.clone()], cx);
        scripted.land(sound.identity.as_deref().unwrap(), Some((64, 21)));
        cx.run_until_parked();
        assert!(plate("original", cx).is_some());

        test_admit(vec![unreadable], cx);

        assert_eq!(plate("original", cx), None, "a stale photograph was left under the new one's name");
        assert!(scripted.waiting().is_empty(), "a file with no identity was asked for");
        assert!(cx.debug_bounds("preview-label-original").is_some(), "the panes went with the photograph");
    }

    // ── The three comparisons ───────────────────────────────────────────────────────────────────────────────────────

    const MODES: [PreviewMode; 3] = [PreviewMode::Full, PreviewMode::Side, PreviewMode::Split];

    /// Stores `mode`, as the comparison control does, and draws the frame.
    fn set_mode(mode: PreviewMode, cx: &mut VisualTestContext) {
        cx.update(|_, cx| settings::update(cx, |settings| settings.preview_mode = mode));
        cx.run_until_parked();
    }

    /// The box the panes are laid out in: the comparison less its 2px padding.
    fn inset_box(cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let comparison = cx.debug_bounds("preview-comparison").expect("the comparison is drawn");
        Bounds::new(
            comparison.origin + Point::new(px(2.0), px(2.0)),
            gpui_kit::size(comparison.size.width - px(4.0), comparison.size.height - px(4.0)),
        )
    }

    #[test]
    fn side_by_side_halves_the_inset_box_and_full_and_split_fill_it() {
        let canvas = gpui_kit::size(px(1024.0), px(624.0));

        assert_eq!(pane_size(canvas, PreviewMode::Side), gpui_kit::size(px(509.0), px(620.0)));
        assert_eq!(pane_size(canvas, PreviewMode::Full), gpui_kit::size(px(1020.0), px(620.0)));
        assert_eq!(pane_size(canvas, PreviewMode::Split), gpui_kit::size(px(1020.0), px(620.0)));
        for mode in MODES {
            assert_eq!(pane_size(gpui_kit::size(px(2.0), px(1.0)), mode), gpui_kit::size(px(0.0), px(0.0)));
        }
    }

    #[gpui::test]
    fn full_draws_the_enhanced_pane_alone_across_the_inset_box_labelled_at_the_right(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        set_mode(PreviewMode::Full, cx);
        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        test_admit(vec![wide.clone()], cx);
        scripted.land(wide.identity.as_deref().unwrap(), Some((1024, 341)));
        cx.run_until_parked();

        assert_eq!(plate("original", cx), None, "Full drew the original's pane");
        assert!(cx.debug_bounds("preview-label-original").is_none());
        assert_plate(plate("enhanced", cx), (1020.0, 340.0), "the enhanced plate");
        let pane = cx.debug_bounds("preview-pane-enhanced").expect("the enhanced pane is drawn");
        assert_eq!(pane, inset_box(cx), "the pane does not fill the inset box");
        let label = cx.debug_bounds("preview-label-enhanced").expect("the enhanced pane is labelled");
        assert_eq!(pane.right() - label.right(), px(10.0), "the label is not at the right");
    }

    #[gpui::test]
    fn split_draws_both_plates_over_the_same_inset_box(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        set_mode(PreviewMode::Split, cx);
        let tall = test_record("/photos/tall.jpg", 1000, 3000);
        test_admit(vec![tall.clone()], cx);
        scripted.land(tall.identity.as_deref().unwrap(), Some((341, 1024)));
        cx.run_until_parked();

        let inset = inset_box(cx);
        for side in ["preview-pane-original", "preview-pane-enhanced"] {
            assert_eq!(cx.debug_bounds(side), Some(inset), "{side} does not cover the inset box");
        }
        let original = cx.debug_bounds("preview-plate-original").expect("the original is drawn");
        let enhanced = cx.debug_bounds("preview-plate-enhanced").expect("the enhanced image is drawn");
        assert_eq!(original, enhanced, "the two photographs do not lie over one another");
        assert_plate(plate("original", cx), (206.67, 620.0), "the plates");
        let (left, right) = (
            cx.debug_bounds("preview-label-original").unwrap(),
            cx.debug_bounds("preview-label-enhanced").unwrap(),
        );
        assert_eq!(left.left() - inset.left(), px(10.0));
        assert_eq!(inset.right() - right.right(), px(10.0));
    }

    #[gpui::test]
    fn each_comparisons_labels_clear_the_drawer_folded_and_unfolded(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 40, 30)], cx);

        for open in [false, true] {
            set_drawer(open, cx);
            cx.executor().advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            for mode in MODES {
                set_mode(mode, cx);
                let sides: &[&str] = if mode == PreviewMode::Full { &["enhanced"] } else { &["original", "enhanced"] };
                for side in sides {
                    let pane = cx.debug_bounds(format!("preview-pane-{side}").leak()).expect("the pane is drawn");
                    let label = cx.debug_bounds(format!("preview-label-{side}").leak()).expect("the label is drawn");
                    assert_eq!(
                        pane.bottom() - label.bottom(),
                        label_bottom(open),
                        "{mode:?}'s {side} label, drawer open: {open}"
                    );
                }
            }
        }
    }

    // ── Pixels across a change of comparison ────────────────────────────────────────────────────────────────────────

    /// The bounds the canvas asked `identity`'s pixels at, in order. The miniature asks too, at its own bound, which is
    /// never a power of two the canvas asks for at these sizes.
    fn canvas_asks(identity: &str, scripted: &crate::images::backend::scripted::Scripted, at: &[u32]) -> Vec<u32> {
        scripted
            .state()
            .asked
            .borrow()
            .iter()
            .filter(|(rendition, _)| rendition.identity == identity && at.contains(&rendition.bound))
            .map(|(rendition, _)| rendition.bound)
            .collect()
    }

    /// The bound the canvas asks for in `mode`, at the canvas's size and the window's scale.
    fn bound_in(mode: PreviewMode, cx: &mut VisualTestContext) -> u32 {
        let canvas = cx.debug_bounds("preview").expect("the canvas is drawn").size;
        let scale = cx.update(|window, _| window.scale_factor());
        let pane = pane_size(canvas, mode);
        pixels::canvas_bound(f32::from(pane.width.max(pane.height)) * scale)
    }

    #[gpui::test]
    fn widening_the_pane_asks_again_only_when_the_bound_grows_and_narrowing_it_never_does(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        // A canvas wider than tall, so the pane's longest edge is its width in Full and its height side by side.
        cx.simulate_resize(gpui_kit::size(px(900.0), px(500.0)));
        cx.run_until_parked();
        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        let identity = wide.identity.clone().unwrap();
        let (side, full) = (bound_in(PreviewMode::Side, cx), bound_in(PreviewMode::Full, cx));
        assert!(full > side, "the sizes chosen do not grow the bound: {side} -> {full}");
        test_admit(vec![wide.clone()], cx);
        scripted.land(&identity, Some((side, side / 3)));
        cx.run_until_parked();
        assert_eq!(canvas_asks(&identity, &scripted, &[side, full]), [side]);
        let half = plate("original", cx);

        set_mode(PreviewMode::Full, cx);
        assert_eq!(canvas_asks(&identity, &scripted, &[side, full]), [side, full], "Full did not ask for more");
        // Still waiting: the photograph already shown is drawn at Full's size, from the record's dimensions.
        assert!(scripted.waiting().contains(&identity));
        let canvas = cx.debug_bounds("preview").unwrap().size;
        let pane = pane_size(canvas, PreviewMode::Full);
        assert_plate(plate("enhanced", cx), (f32::from(pane.width), f32::from(pane.width) / 3.0), "the waiting plate");
        assert_ne!(plate("enhanced", cx), half, "the plate kept the half pane's size");

        scripted.land(&identity, Some((full, full / 3)));
        cx.run_until_parked();
        set_mode(PreviewMode::Side, cx);
        assert_eq!(canvas_asks(&identity, &scripted, &[side, full]), [side, full], "returning to Side asked again");
        assert!(!scripted.waiting().contains(&identity));
        assert_eq!(plate("original", cx), half);
    }

    #[gpui::test]
    fn widening_the_pane_within_the_same_bound_asks_for_nothing(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        let identity = wide.identity.clone().unwrap();
        let (side, full) = (bound_in(PreviewMode::Side, cx), bound_in(PreviewMode::Full, cx));
        assert_eq!(side, full, "at the default size both comparisons share a bound");
        test_admit(vec![wide.clone()], cx);
        scripted.land(&identity, Some((side, side / 3)));
        cx.run_until_parked();

        set_mode(PreviewMode::Full, cx);
        set_mode(PreviewMode::Split, cx);

        assert_eq!(canvas_asks(&identity, &scripted, &[side]), [side]);
        assert!(!scripted.waiting().contains(&identity));
    }

    // ── The split clip and the divider ──────────────────────────────────────────────────────────────────────────────

    #[test]
    fn the_clip_starts_at_the_divider_and_the_pane_moves_back_by_as_much() {
        let inset = Bounds::new(Point::new(px(2.0), px(2.0)), gpui_kit::size(px(1020.0), px(620.0)));

        for (divider, left, width) in [(0.0, 2.0, 1020.0), (0.5, 512.0, 510.0), (1.0, 1022.0, 0.0)] {
            let (clip, offset) = split_clip(inset, divider);
            assert_eq!(clip.left(), px(left), "at {divider}");
            assert_eq!(clip.size.width, px(width), "at {divider}");
            assert_eq!((clip.top(), clip.size.height), (inset.top(), inset.size.height), "at {divider}");
            assert_eq!(clip.left() + offset, inset.left(), "at {divider} the pane is not where the original is");
        }
    }

    #[test]
    fn the_divider_goes_back_to_the_middle_only_when_the_window_empties() {
        assert_eq!(divider_after(0.8, true), 0.8);
        assert_eq!(divider_after(0.8, false), DIVIDER_START);
        assert_eq!(DIVIDER_START, 0.5);
    }

    #[test]
    fn the_divider_is_announced_as_a_whole_percentage() {
        assert_eq!(divider_value(0.0), 0.0);
        assert_eq!(divider_value(0.5), 50.0);
        assert_eq!(divider_value(0.524), 52.0);
        assert_eq!(divider_value(1.0), 100.0);
    }

    /// A window in Split with a wide photograph landed, and its canvas.
    fn split(cx: &mut TestAppContext) -> (crate::images::backend::scripted::Scripted, &mut VisualTestContext) {
        let (scripted, cx) = test_frame(cx);
        set_mode(PreviewMode::Split, cx);
        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        test_admit(vec![wide.clone()], cx);
        scripted.land(wide.identity.as_deref().unwrap(), Some((1024, 341)));
        cx.run_until_parked();
        (scripted, cx)
    }

    fn divider(cx: &mut VisualTestContext) -> f32 {
        let preview = test_preview(cx);
        cx.update(|_, cx| preview.read(cx).divider)
    }

    fn set_divider(fraction: f32, cx: &mut VisualTestContext) {
        let preview = test_preview(cx);
        cx.update(|_, cx| preview.update(cx, |preview, cx| preview.set_divider(fraction, cx)));
        cx.run_until_parked();
    }

    #[track_caller]
    fn assert_divider(expected: f32, cx: &mut VisualTestContext) {
        let actual = divider(cx);
        assert!((actual - expected).abs() < 1e-4, "the divider is at {actual}, expected {expected}");
    }

    /// The bounds of both plates, which nothing the divider does may move.
    fn plates(cx: &mut VisualTestContext) -> (Bounds<Pixels>, Bounds<Pixels>) {
        let original = cx.debug_bounds("preview-plate-original").expect("the original is drawn");
        let enhanced = cx.debug_bounds("preview-plate-enhanced").expect("the enhanced image is drawn");
        (original, enhanced)
    }

    /// Asserts the enhanced image shows through from `divider` of the inset box to its right edge.
    #[track_caller]
    fn assert_clip_at(divider: f32, cx: &mut VisualTestContext) {
        let inset = inset_box(cx);
        let clip = cx.debug_bounds("preview-split-clip").expect("the clip is drawn");
        let left = inset.left() + inset.size.width * divider;
        assert!((clip.left() - left).abs() <= px(0.5), "the clip starts at {:?}, expected {left:?}", clip.left());
        assert!((clip.right() - inset.right()).abs() <= px(0.5), "the clip does not reach the right edge");
    }

    #[gpui::test]
    fn split_shows_the_enhanced_image_from_the_divider_over_the_original(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);

        assert_clip_at(0.5, cx);
        let (original, enhanced) = plates(cx);
        assert_eq!(original, enhanced, "the overlay's photograph is not over the original's");
    }

    #[gpui::test]
    fn emptying_the_window_puts_the_divider_back_in_the_middle(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        set_divider(0.8, cx);

        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                *files = crate::images::Files::default();
                cx.notify();
            })
        });
        cx.run_until_parked();

        assert_divider(0.5, cx);
    }

    /// Two images open in Split with the divider moved off the middle and the drawer unfolded, then each of `steps`
    /// run on the window's [`Files`](crate::images::Files) as its own change: the window must end empty, folded and
    /// with the divider reset.
    fn closing_down_to_zero(steps: &[&dyn Fn(&mut crate::images::Files)], cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        test_admit(vec![test_record("/photos/other.jpg", 1000, 1000)], cx);
        let drawer_open =
            |cx: &mut VisualTestContext| cx.update(|_, cx| crate::drawer::state::drawer_state(cx).read(cx).is_open());
        assert!(drawer_open(cx), "a second image did not unfold the drawer");
        set_divider(0.8, cx);

        for step in steps {
            cx.update(|_, cx| {
                files::files(cx).update(cx, |files, cx| {
                    step(files);
                    cx.notify();
                })
            });
            cx.run_until_parked();
        }

        assert_eq!(open(cx), (vec![], None));
        assert!(!drawer_open(cx), "reaching zero images left the drawer unfolded");
        assert_divider(0.5, cx);
    }

    #[gpui::test]
    fn closing_all_folds_the_drawer_and_puts_the_divider_back(cx: &mut TestAppContext) {
        closing_down_to_zero(&[&|files| files.close_all()], cx);
    }

    #[gpui::test]
    fn closing_the_last_image_folds_the_drawer_and_puts_the_divider_back(cx: &mut TestAppContext) {
        closing_down_to_zero(
            &[&|files| files.close(std::path::Path::new("/photos/wide.jpg")), &|files| {
                files.close(std::path::Path::new("/photos/other.jpg"))
            }],
            cx,
        );
    }

    #[gpui::test]
    fn the_divider_is_a_line_down_the_middle_with_its_handle_centred_on_it(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        let comparison = cx.debug_bounds("preview-comparison").unwrap();

        let line = cx.debug_bounds("preview-divider").expect("the divider is drawn");
        assert_eq!(line.left(), comparison.left() + comparison.size.width * 0.5);
        assert_eq!(line.size.width, px(2.0));
        assert_eq!(
            (line.top(), line.bottom()),
            (comparison.top(), comparison.bottom()),
            "the line is not full height"
        );

        let handle = cx.debug_bounds("preview-divider-handle").expect("the handle is drawn");
        assert_eq!(handle.size, gpui_kit::size(px(32.0), px(32.0)));
        let off = handle.center() - line.center();
        assert!(off.x.abs() <= px(0.5) && off.y.abs() <= px(0.5), "the handle is {off:?} off the line's centre");

        for mode in [PreviewMode::Full, PreviewMode::Side] {
            set_mode(mode, cx);
            assert!(cx.debug_bounds("preview-divider").is_none(), "{mode:?} draws a divider");
        }
    }

    /// Presses at `from`, carries the pointer to `to` and lets go, as a drag of the divider does. Asserts nothing of
    /// the drop mark while the drag is in the air.
    fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        let nudge = Point::new(from.x + (to.x - from.x) / 2.0, from.y);
        cx.simulate_mouse_move(nudge, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(mark(cx).is_none(), "a divider drag drew the drop mark");
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn dragging_the_handle_moves_the_clip_and_neither_photograph(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        let before = plates(cx);
        let comparison = cx.debug_bounds("preview-comparison").unwrap();
        let handle = cx.debug_bounds("preview-divider-handle").unwrap().center();

        let quarter = Point::new(comparison.left() + comparison.size.width * 0.25, handle.y);
        drag(handle, quarter, cx);

        assert_divider(0.25, cx);
        let line = cx.debug_bounds("preview-divider").unwrap();
        assert!((line.left() - quarter.x).abs() <= px(0.5), "the line did not follow the pointer");
        assert_eq!(plates(cx), before, "moving the divider moved a photograph");
    }

    #[gpui::test]
    fn dragging_the_line_past_either_edge_stops_at_that_edge(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        let comparison = cx.debug_bounds("preview-comparison").unwrap();
        let line = cx.debug_bounds("preview-divider").unwrap();
        // The line's own 2px, well above the handle.
        let on_line = Point::new(line.center().x, line.top() + px(40.0));

        drag(on_line, Point::new(comparison.left() - px(200.0), on_line.y), cx);
        assert_divider(0.0, cx);
        assert_clip_at(0.0, cx);

        let line = cx.debug_bounds("preview-divider").unwrap();
        let on_line = Point::new(line.center().x, line.top() + px(40.0));
        drag(on_line, Point::new(comparison.right() + px(400.0), on_line.y), cx);
        assert_divider(1.0, cx);
    }

    #[gpui::test]
    fn a_press_on_a_pane_away_from_the_divider_does_not_move_it(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        let comparison = cx.debug_bounds("preview-comparison").unwrap();

        for fraction in [0.2, 0.8] {
            let at = Point::new(comparison.left() + comparison.size.width * fraction, comparison.center().y);
            cx.simulate_click(at, Modifiers::default());
            drag(at, Point::new(at.x + px(60.0), at.y), cx);
        }

        assert_divider(0.5, cx);
    }

    #[gpui::test]
    fn the_divider_stays_where_it_was_put_across_a_change_of_image_and_of_comparison(cx: &mut TestAppContext) {
        let (scripted, cx) = split(cx);
        set_divider(0.3, cx);

        let other = test_record("/photos/other.jpg", 1000, 1000);
        test_admit(vec![other.clone()], cx);
        scripted.land(other.identity.as_deref().unwrap(), Some((1024, 1024)));
        cx.run_until_parked();
        assert_divider(0.3, cx);

        set_mode(PreviewMode::Side, cx);
        set_mode(PreviewMode::Split, cx);
        assert_divider(0.3, cx);
        assert_clip_at(0.3, cx);
    }

    // ── The divider from the keyboard ───────────────────────────────────────────────────────────────────────────────

    fn divider_focused(cx: &mut VisualTestContext) -> bool {
        let preview = test_preview(cx);
        cx.update(|window, cx| preview.read(cx).divider_focus.is_focused(window))
    }

    /// Presses Tab until the divider has focus, and fails if a full round of the window never reaches it.
    fn tab_to_divider(cx: &mut VisualTestContext) {
        for _ in 0..64 {
            crate::ui::test_tab(cx);
            if divider_focused(cx) {
                return;
            }
        }
        panic!("Tab never reached the divider");
    }

    #[gpui::test]
    fn tab_reaches_the_divider_and_the_arrows_move_it_by_two_percent(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        tab_to_divider(cx);

        crate::ui::test_press("right", cx);
        cx.run_until_parked();
        assert_divider(0.52, cx);
        assert_eq!(divider_value(divider(cx)), 52.0, "the announced value did not follow");

        crate::ui::test_press("left", cx);
        crate::ui::test_press("left", cx);
        cx.run_until_parked();
        assert_divider(0.48, cx);
        assert_eq!(divider_value(divider(cx)), 48.0);
    }

    #[gpui::test]
    fn the_arrows_stop_at_either_end(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        tab_to_divider(cx);

        set_divider(0.01, cx);
        crate::ui::test_press("left", cx);
        crate::ui::test_press("left", cx);
        cx.run_until_parked();
        assert_divider(0.0, cx);
        assert_eq!(divider_value(divider(cx)), 0.0);

        set_divider(0.99, cx);
        crate::ui::test_press("right", cx);
        crate::ui::test_press("right", cx);
        cx.run_until_parked();
        assert_divider(1.0, cx);
        assert_eq!(divider_value(divider(cx)), 100.0);
    }

    #[gpui::test]
    fn the_divider_is_no_tab_stop_outside_split(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        set_mode(PreviewMode::Side, cx);

        for _ in 0..64 {
            crate::ui::test_tab(cx);
            assert!(!divider_focused(cx), "Tab reached a divider that is not drawn");
        }
    }

    // ── Zoom and pan ────────────────────────────────────────────────────────────────────────────────────────────────

    use crate::images::views::{self, View, ZOOM_WHEEL_STEP};

    /// Writes `view` for the image at `path`, as the drawer or a wheel would, and draws the frame.
    fn set_view(path: &str, view: View, cx: &mut VisualTestContext) {
        cx.update(|_, cx| views::update(cx, |views| views.set(std::path::Path::new(path), view)));
        cx.run_until_parked();
    }

    fn view_of(path: &str, cx: &mut VisualTestContext) -> View {
        cx.update(|_, cx| views::views(cx).read(cx).get(std::path::Path::new(path)))
    }

    fn zoomed(scale: f32, x: f32, y: f32) -> View {
        View { scale, centre: gpui_kit::point(x, y) }
    }

    /// A window in `mode` with `path`, `width` x `height`, open and landed.
    fn opened<'a>(
        mode: PreviewMode,
        path: &str,
        width: u32,
        height: u32,
        cx: &'a mut TestAppContext,
    ) -> (crate::images::backend::scripted::Scripted, &'a mut VisualTestContext) {
        let (scripted, cx) = test_frame(cx);
        set_mode(mode, cx);
        let record = test_record(path, width, height);
        test_admit(vec![record.clone()], cx);
        scripted.land(record.identity.as_deref().unwrap(), Some((1024, 1024 * height / width)));
        cx.run_until_parked();
        (scripted, cx)
    }

    fn bounds_of(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"))
    }

    #[track_caller]
    fn assert_near(actual: Point<Pixels>, expected: Point<Pixels>, what: &str) {
        let off = actual - expected;
        assert!(off.x.abs() <= px(0.5) && off.y.abs() <= px(0.5), "{what}: {actual:?}, expected {expected:?}");
    }

    /// Where `at` falls on the enhanced plate, as fractions of it.
    fn on_plate(at: Point<Pixels>, cx: &mut VisualTestContext) -> (f32, f32) {
        let plate = bounds_of("preview-plate-enhanced", cx);
        ((at.x - plate.left()) / plate.size.width, (at.y - plate.top()) / plate.size.height)
    }

    #[gpui::test]
    fn at_1x_the_plate_is_fitted_and_centred_in_its_pane(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Side, "/photos/wide.jpg", 3000, 1000, cx);

        for side in ["original", "enhanced"] {
            assert_plate(plate(side, cx), (509.0, 169.67), side);
        }
        let pane = bounds_of("preview-pane-enhanced", cx);
        assert_near(bounds_of("preview-plate-enhanced", cx).center(), pane.center(), "the plate is not centred");
    }

    #[gpui::test]
    fn a_write_of_2x_draws_the_plate_twice_the_fitted_size_and_centred(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Side, "/photos/wide.jpg", 3000, 1000, cx);

        set_view("/photos/wide.jpg", zoomed(2.0, 0.5, 0.5), cx);

        for side in ["original", "enhanced"] {
            assert_plate(plate(side, cx), (1018.0, 339.33), side);
        }
        let pane = bounds_of("preview-pane-original", cx);
        assert_near(bounds_of("preview-plate-original", cx).center(), pane.center(), "the plate is not centred");
    }

    #[gpui::test]
    fn both_panes_draw_the_same_view_side_by_side_and_split(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Side, "/photos/square.jpg", 2000, 2000, cx);
        set_view("/photos/square.jpg", zoomed(3.0, 0.3, 0.6), cx);

        for mode in [PreviewMode::Side, PreviewMode::Split] {
            set_mode(mode, cx);
            let relative = |side: &str, cx: &mut VisualTestContext| {
                let pane = cx.debug_bounds(format!("preview-pane-{side}").leak()).expect("the pane is drawn");
                let plate = cx.debug_bounds(format!("preview-plate-{side}").leak()).expect("the plate is drawn");
                plate.origin - pane.origin
            };
            let (original, enhanced) = (relative("original", cx), relative("enhanced", cx));
            assert_near(enhanced, original, &format!("{mode:?}'s panes disagree"));
            assert_ne!(original, Point::default(), "{mode:?} drew the photograph fitted");
        }
        // The view carried across the change of comparison.
        assert_eq!(view_of("/photos/square.jpg", cx).scale, 3.0);
    }

    /// A wheel event at `at`, up (zooming in) for a positive `y`.
    fn wheel(at: Point<Pixels>, y: f32, cx: &mut VisualTestContext) {
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: at,
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(y))),
            ..Default::default()
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_wheel_up_zooms_one_step_and_keeps_the_point_under_the_pointer(cx: &mut TestAppContext) {
        // Full's pane is 1020 x 620: this photograph fills it, so both axes overflow from the first step.
        let (_, cx) = opened(PreviewMode::Full, "/photos/fills.jpg", 2040, 1240, cx);
        let pane = bounds_of("preview-pane-enhanced", cx);
        let at = pane.origin + gpui_kit::point(px(700.0), px(200.0));
        let before = on_plate(at, cx);

        wheel(at, 12.0, cx);

        assert_eq!(view_of("/photos/fills.jpg", cx).scale, 1.0 + ZOOM_WHEEL_STEP);
        let after = on_plate(at, cx);
        assert!(
            (after.0 - before.0).abs() < 1e-3 && (after.1 - before.1).abs() < 1e-3,
            "the photograph moved under the pointer: {before:?} -> {after:?}"
        );

        // Whatever its size, one event is one step.
        wheel(at, 400.0, cx);
        assert_eq!(view_of("/photos/fills.jpg", cx).scale, 1.1);
    }

    #[gpui::test]
    fn a_wheel_down_at_1x_stays_at_1x_and_a_pinch_zooms_by_one_step(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Side, "/photos/wide.jpg", 3000, 1000, cx);
        let at = bounds_of("preview-pane-original", cx).center();

        wheel(at, -10.0, cx);
        assert_eq!(view_of("/photos/wide.jpg", cx), View::FITTED);

        for (delta, expected) in [(0.3, 1.05), (0.01, 1.1), (-0.2, 1.05)] {
            cx.simulate_event(gpui_kit::PinchEvent { position: at, delta, ..Default::default() });
            cx.run_until_parked();
            assert_eq!(view_of("/photos/wide.jpg", cx).scale, expected, "after a pinch of {delta}");
        }
    }

    #[gpui::test]
    fn a_wheel_over_the_drawer_or_the_sidebar_changes_nothing(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Side, "/photos/wide.jpg", 3000, 1000, cx);
        // A second image unfolds the drawer over the canvas; the first is made current again.
        test_admit(vec![test_record("/photos/other.jpg", 3000, 1000)], cx);
        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.set_current(0);
                cx.notify();
            })
        });
        crate::drawer::tests::settle(cx);
        let canvas = bounds_of("preview", cx);
        let drawer = bounds_of("drawer", cx);
        assert!(drawer.top() < canvas.bottom(), "the drawer is not over the canvas");

        let over_drawer = gpui_kit::point(canvas.center().x, canvas.bottom() - px(40.0));
        let over_sidebar = gpui_kit::point(canvas.right() + px(100.0), px(300.0));
        for at in [over_drawer, over_sidebar] {
            // Hovering is what GPUI hit-tests a wheel and a pinch against, so the pointer is moved there first.
            cx.simulate_mouse_move(at, None, Modifiers::default());
            wheel(at, 10.0, cx);
            cx.simulate_event(gpui_kit::PinchEvent { position: at, delta: 0.2, ..Default::default() });
            cx.run_until_parked();
        }

        assert_eq!(view_of("/photos/wide.jpg", cx), View::FITTED);
        assert_eq!(view_of("/photos/other.jpg", cx), View::FITTED);
    }

    #[gpui::test]
    fn dragging_a_magnified_image_moves_the_plate_by_the_drag(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Full, "/photos/fills.jpg", 2040, 1240, cx);
        set_view("/photos/fills.jpg", zoomed(2.0, 0.5, 0.5), cx);
        let before = bounds_of("preview-plate-enhanced", cx).origin;
        let from = bounds_of("preview-pane-enhanced", cx).center();
        let to = from + gpui_kit::point(px(-60.0), px(40.0));

        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        // The first move past GPUI's threshold starts the drag; the next is the first it reports.
        cx.simulate_mouse_move(from + gpui_kit::point(px(-10.0), px(0.0)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let preview = test_preview(cx);
        assert!(cx.update(|_, cx| preview.read(cx).panning.is_some()), "a press did not start a pan");
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();

        assert!(cx.update(|_, cx| preview.read(cx).panning.is_none()), "the release did not end the pan");
        assert_near(bounds_of("preview-plate-enhanced", cx).origin, before + (to - from), "the plate");
    }

    #[gpui::test]
    fn dragging_past_an_edge_stops_at_it(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Full, "/photos/fills.jpg", 2040, 1240, cx);
        set_view("/photos/fills.jpg", zoomed(2.0, 0.5, 0.5), cx);
        let pane = bounds_of("preview-pane-enhanced", cx);

        drag(pane.center(), pane.center() + gpui_kit::point(px(900.0), px(-900.0)), cx);

        let plate = bounds_of("preview-plate-enhanced", cx);
        assert_near(
            gpui_kit::point(plate.left(), plate.bottom()),
            gpui_kit::point(pane.left(), pane.bottom()),
            "edges",
        );
    }

    #[gpui::test]
    fn dragging_a_fitted_image_leaves_it_centred(cx: &mut TestAppContext) {
        let (_, cx) = opened(PreviewMode::Side, "/photos/wide.jpg", 3000, 1000, cx);
        let before = bounds_of("preview-plate-original", cx);
        let at = bounds_of("preview-pane-original", cx).center();

        drag(at, at + gpui_kit::point(px(120.0), px(80.0)), cx);

        assert_eq!(bounds_of("preview-plate-original", cx), before);
        assert_eq!(view_of("/photos/wide.jpg", cx), View::FITTED);
    }

    #[gpui::test]
    fn dragging_the_divider_of_a_magnified_image_moves_no_plate(cx: &mut TestAppContext) {
        let (_, cx) = split(cx);
        set_view("/photos/wide.jpg", zoomed(3.0, 0.4, 0.5), cx);
        let before = plates(cx);
        let handle = cx.debug_bounds("preview-divider-handle").unwrap().center();

        drag(handle, handle + gpui_kit::point(px(-150.0), px(30.0)), cx);

        assert!(divider(cx) < 0.5, "the divider did not move");
        assert_eq!(plates(cx), before, "a drag of the divider panned the photograph");
        assert_eq!(view_of("/photos/wide.jpg", cx), zoomed(3.0, 0.4, 0.5));
    }

    #[gpui::test]
    fn a_centre_a_smaller_pane_clamped_comes_back_when_the_pane_grows(cx: &mut TestAppContext) {
        // Full's 1020 x 620 pane at 2x: 0.3 down is inside the 0.25..0.75 the pane allows.
        let (_, cx) = opened(PreviewMode::Full, "/photos/fills.jpg", 2040, 1240, cx);
        set_view("/photos/fills.jpg", zoomed(2.0, 0.5, 0.3), cx);
        let relative = |cx: &mut VisualTestContext| {
            bounds_of("preview-plate-enhanced", cx).origin - bounds_of("preview-pane-enhanced", cx).origin
        };
        let before = relative(cx);

        // Side by side the photograph is drawn under 620 tall at 2x, so its height fits and it is centred.
        set_mode(PreviewMode::Side, cx);
        let pane = bounds_of("preview-pane-enhanced", cx);
        assert_near(
            gpui_kit::point(pane.center().x, bounds_of("preview-plate-enhanced", cx).center().y),
            pane.center(),
            "side by side did not centre the photograph down",
        );
        assert_eq!(view_of("/photos/fills.jpg", cx), zoomed(2.0, 0.5, 0.3), "the clamp was written back");

        set_mode(PreviewMode::Full, cx);
        assert_near(relative(cx), before, "the centre the smaller pane clamped did not come back");
    }

    // ── Renditions on the zoom ladder ───────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn zooming_asks_once_per_new_level_and_never_when_zooming_out(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        set_mode(PreviewMode::Full, cx);
        let large = test_record("/photos/large.jpg", 12_000, 8_000);
        let identity = large.identity.clone().unwrap();
        let base = bound_in(PreviewMode::Full, cx);
        let levels = [base, base * 2, base * 3];
        test_admit(vec![large.clone()], cx);
        scripted.land(&identity, Some((base, base * 2 / 3)));
        cx.run_until_parked();
        assert_eq!(canvas_asks(&identity, &scripted, &levels), [base]);

        let path = "/photos/large.jpg";
        let fitted = plate("enhanced", cx).expect("the fitted plate is drawn");
        set_view(path, zoomed(1.05, 0.5, 0.5), cx);
        assert_eq!(canvas_asks(&identity, &scripted, &levels), [base, base * 2], "level 2 was not asked for");
        // Waiting: the level 1 rendition is still the one drawn, at the new size.
        assert!(scripted.waiting().contains(&identity));
        let preview = test_preview(cx);
        let shown = cx.update(|_, cx| preview.read(cx).showing.shown().map(|shown| shown.rendition.bound));
        assert_eq!(shown, Some(base), "the level 1 rendition was dropped while level 2 is pending");
        assert_plate(plate("enhanced", cx), (fitted.0 * 1.05, fitted.1 * 1.05), "the waiting plate");
        scripted.land(&identity, Some((base * 2, base * 4 / 3)));
        cx.run_until_parked();

        for scale in [1.5, 2.0] {
            set_view(path, zoomed(scale, 0.5, 0.5), cx);
        }
        assert_eq!(canvas_asks(&identity, &scripted, &levels).len(), 2, "a level already made was asked for again");

        set_view(path, zoomed(2.05, 0.5, 0.5), cx);
        scripted.land(&identity, Some((base * 3, base * 2)));
        cx.run_until_parked();
        for scale in [1.4, 1.0] {
            set_view(path, zoomed(scale, 0.5, 0.5), cx);
        }

        assert_eq!(canvas_asks(&identity, &scripted, &levels), levels, "zooming out asked for something");
        assert!(!scripted.waiting().contains(&identity));
    }
    // ── The enhanced result ─────────────────────────────────────────────────────────────────────────────────────────

    mod run {
        use std::path::Path;

        use gpui_kit as gpui;
        use gpui_kit::{TestAppContext, VisualTestContext, px};
        use opai::{Family, Stage};

        use super::{PreviewMode, opened};
        use crate::app::test_preview;
        use crate::enhancements::new_enhancement;
        use crate::enhancements::progress::tests::{installing, report};
        use crate::images::backend::RunOutcome;
        use crate::images::backend::scripted::{Scripted, enhanced};
        use crate::images::{test_admit, test_record};
        use crate::settings::Settings;

        const A: &str = "/photos/a.jpg";

        fn add(path: &str, family: Family, cx: &mut VisualTestContext) {
            cx.update(|_, cx| {
                let enhancement =
                    new_enhancement(family, &test_record(path, 1600, 1200), &Settings::default()).unwrap();
                crate::enhancements::update(cx, |list| list.add(Path::new(path), enhancement).unwrap());
            });
            cx.run_until_parked();
        }

        fn remove(path: &str, family: Family, cx: &mut VisualTestContext) {
            cx.update(|_, cx| crate::enhancements::update(cx, |list| list.remove(Path::new(path), family)));
            cx.run_until_parked();
        }

        /// The identities each pane draws, original then enhanced, and the enhanced pane's label.
        fn drawn(cx: &mut VisualTestContext) -> (Option<String>, Option<String>, String) {
            let preview = test_preview(cx);
            cx.update(|_, cx| {
                let preview = preview.read(cx);
                let identity =
                    |shown: Option<&crate::images::showing::Shown>| shown.map(|shown| shown.rendition.identity.clone());
                (identity(preview.showing.shown()), identity(preview.enhanced_shown()), preview.enhanced_label())
            })
        }

        /// Answers the run in flight with a result `identity`, and lands its rendition.
        fn land_result(scripted: &Scripted, identity: &str, cx: &mut VisualTestContext) {
            scripted.answer_last(enhanced(identity, (3200, 2400)));
            cx.run_until_parked();
            assert!(scripted.waiting().contains(&identity.to_string()), "the result's rendition was not asked for");
            scripted.land(identity, Some((1024, 768)));
            cx.run_until_parked();
        }

        fn the_enhanced_pane_draws_the_result_until_the_list_empties(mode: PreviewMode, cx: &mut TestAppContext) {
            let (scripted, cx) = opened(mode, A, 1600, 1200, cx);
            let source = test_record(A, 1600, 1200).identity;
            assert_eq!(drawn(cx), (source.clone(), source.clone(), "Original".into()), "before any result");

            add(A, Family::Upscale, cx);
            land_result(&scripted, "r1", cx);
            let result = (source.clone(), Some("r1".to_string()), "Enhanced".to_string());
            assert_eq!(drawn(cx), result, "the landed result");
            assert!(cx.debug_bounds("preview-plate-enhanced").is_some(), "the result has no plate");

            add(A, Family::Denoise, cx);
            assert_eq!(drawn(cx), result, "the result went while the next run was in flight");
            scripted.answer_last(RunOutcome::Stopped);
            cx.run_until_parked();
            assert_eq!(drawn(cx), result, "a stopped run changed the pane");
            add(A, Family::Sharpen, cx);
            scripted.answer_last(RunOutcome::Failed("boom".into()));
            cx.run_until_parked();
            assert_eq!(drawn(cx), result, "a failed run changed the pane");

            for family in [Family::Upscale, Family::Denoise, Family::Sharpen] {
                remove(A, family, cx);
            }
            assert_eq!(drawn(cx), (source.clone(), source, "Original".into()), "the emptied list kept the result");
        }

        #[gpui::test]
        fn side_by_side_draws_the_result_on_the_right_labelled_enhanced(cx: &mut TestAppContext) {
            the_enhanced_pane_draws_the_result_until_the_list_empties(PreviewMode::Side, cx);
        }

        #[gpui::test]
        fn full_draws_the_result_labelled_enhanced(cx: &mut TestAppContext) {
            the_enhanced_pane_draws_the_result_until_the_list_empties(PreviewMode::Full, cx);
        }

        #[gpui::test]
        fn split_draws_the_result_right_of_the_divider_labelled_enhanced(cx: &mut TestAppContext) {
            the_enhanced_pane_draws_the_result_until_the_list_empties(PreviewMode::Split, cx);
        }

        #[gpui::test]
        fn moving_to_another_image_draws_its_source_at_once(cx: &mut TestAppContext) {
            let (scripted, cx) = opened(PreviewMode::Side, A, 1600, 1200, cx);
            add(A, Family::Upscale, cx);
            land_result(&scripted, "r1", cx);

            let b = test_record("/photos/b.jpg", 1600, 1200);
            test_admit(vec![b.clone()], cx);
            scripted.land(b.identity.as_deref().unwrap(), Some((1024, 768)));
            cx.run_until_parked();

            assert_eq!(drawn(cx), (b.identity.clone(), b.identity, "Original".into()));
        }

        // ── The progress chip ───────────────────────────────────────────────────────────────────────────────────────

        fn chip(cx: &mut VisualTestContext) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
            cx.debug_bounds("preview-progress")
        }

        /// The chip's label as drawn, and its fill's width.
        fn chip_state(cx: &mut VisualTestContext) -> (String, f32) {
            let label = cx.update(|_, cx| {
                crate::enhancements::run::run(cx).read(cx).indicator().expect("a run is in flight").text()
            });
            let fill = cx.debug_bounds("preview-progress-bar-indicator").expect("the fill is drawn");
            (label, f32::from(fill.size.width))
        }

        #[gpui::test]
        fn the_chip_is_up_from_the_ask_until_the_run_settles_labelled_by_what_it_is_doing(cx: &mut TestAppContext) {
            let (scripted, cx) = opened(PreviewMode::Side, A, 1600, 1200, cx);
            assert!(chip(cx).is_none(), "a chip with nothing running");

            add(A, Family::Upscale, cx);
            let canvas = cx.debug_bounds("preview").expect("the canvas is drawn");
            let bounds = chip(cx).expect("the chip is up as soon as the run is asked for");
            assert_eq!(bounds.size, gpui_kit::size(px(148.0), px(32.0)));
            assert_eq!(bounds.top() - canvas.top(), px(16.0));
            assert_eq!(canvas.right() - bounds.right(), px(16.0));
            assert_eq!(chip_state(cx), ("Enhancing".into(), 0.0));

            scripted.report_last(&report(Family::Upscale, Stage::Running, 0.5));
            cx.run_until_parked();
            assert_eq!(chip_state(cx), ("Upscale".into(), 74.0));

            cx.executor().advance_clock(std::time::Duration::from_millis(16));
            scripted.report_last(&report(Family::Upscale, installing(0.37), 0.5));
            cx.run_until_parked();
            assert_eq!(chip_state(cx).0, "Downloading 37%");

            // It goes when the run settles, whichever way: each outcome on a run of its own.
            let outcomes = [enhanced("r1", (3200, 2400)), RunOutcome::Failed("boom".into()), RunOutcome::Stopped];
            for (outcome, next) in outcomes.into_iter().zip([Some(Family::Denoise), Some(Family::Sharpen), None]) {
                scripted.answer_last(outcome);
                cx.run_until_parked();
                assert!(chip(cx).is_none(), "the chip outlived its run");
                if let Some(family) = next {
                    add(A, family, cx);
                    assert!(chip(cx).is_some(), "the next run has no chip");
                }
            }
        }

        // ── Notices ─────────────────────────────────────────────────────────────────────────────────────────────────

        /// Lets a notice slide in, and answers which run notices are drawn.
        fn notices(cx: &mut VisualTestContext) -> (bool, bool) {
            cx.executor().advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            (
                cx.debug_bounds("enhance-failed-notice").is_some(),
                cx.debug_bounds("face-detect-failed-notice").is_some(),
            )
        }

        #[gpui::test]
        fn a_failed_run_raises_its_notice_and_keeps_the_pane(cx: &mut TestAppContext) {
            let (scripted, cx) = opened(PreviewMode::Side, A, 1600, 1200, cx);
            add(A, Family::Upscale, cx);
            land_result(&scripted, "r1", cx);
            add(A, Family::Denoise, cx);

            scripted.answer_last(RunOutcome::Failed("boom".into()));
            cx.run_until_parked();

            assert_eq!(notices(cx), (true, false));
            assert_eq!(drawn(cx).1.as_deref(), Some("r1"), "a failure changed the pane");
        }

        #[gpui::test]
        fn a_stopped_or_displaced_run_raises_nothing(cx: &mut TestAppContext) {
            let (scripted, cx) = opened(PreviewMode::Side, A, 1600, 1200, cx);
            add(A, Family::Upscale, cx);
            add(A, Family::Denoise, cx);
            scripted.state().runs.borrow()[0].answer(RunOutcome::Failed("displaced".into()));
            cx.run_until_parked();
            scripted.answer_last(RunOutcome::Stopped);
            cx.run_until_parked();

            assert_eq!(notices(cx), (false, false));
        }

        #[gpui::test]
        fn a_failed_face_detection_raises_its_notice_and_still_draws_the_result(cx: &mut TestAppContext) {
            let (scripted, cx) = opened(PreviewMode::Side, A, 1600, 1200, cx);
            add(A, Family::FaceRecovery, cx);
            let RunOutcome::Enhanced { picture, .. } = enhanced("r1", (1600, 1200)) else { unreachable!() };

            scripted.answer_last(RunOutcome::Enhanced { picture, faces_failed: true, found: None });
            cx.run_until_parked();
            scripted.land("r1", Some((1024, 768)));
            cx.run_until_parked();

            assert_eq!(notices(cx), (false, true));
            assert_eq!(drawn(cx).1.as_deref(), Some("r1"));
        }
    }
}
