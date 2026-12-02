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
use crate::images::showing::{Showing, fit_inside};
use crate::images::{Files, files, opening, pixels};
use crate::settings::Background;
use crate::theme::{ActiveAppTheme, RADIUS_XL};
use crate::ui::{Button, Particles, ShineBorder};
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

/// The divider's round handle: `size-8`, with a `border-2`.
const HANDLE: Pixels = px(32.0);

/// The handle's chevrons: `size-4`.
const HANDLE_ICON: Pixels = px(16.0);

/// What a drag of the split's divider carries: nothing, since the canvas holds where the divider is. Its type is what
/// the comparison listens for, so no other drag moves the divider.
struct DividerDrag;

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
    showing: Showing,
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
    _files: Subscription,
    _drawer: Subscription,
    _settings: Subscription,
}

impl Preview {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let subscription = cx.observe(&files, |this, files, cx| {
            this.divider = divider_after(this.divider, files.read(cx).has_images());
            this.follow(cx);
            cx.notify();
        });
        let drawer = drawer_state(cx);
        let drawer_changed = cx.observe(&drawer, |_, _, cx| cx.notify());
        // A change of comparison changes the pane's size, and so the bound its pixels are asked for at, as a resize does.
        let settings_changed = settings::observe_with(cx, |this, cx| {
            this.follow(cx);
            cx.notify();
        });

        Self {
            files,
            showing: Showing::default(),
            measured: Size::default(),
            scale: 1.0,
            origin: Point::default(),
            laid_out: Rc::default(),
            divider: DIVIDER_START,
            divider_focus: cx.focus_handle().tab_stop(true),
            drawer,
            dragged_over: None,
            _files: subscription,
            _drawer: drawer_changed,
            _settings: settings_changed,
        }
    }

    /// Asks for the current image at the size the canvas draws it, once the canvas has a size. A bound no larger than
    /// the photograph already shown asks for nothing, so returning to a smaller pane never decodes.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let record = self.files.read(cx).current().cloned();
        let pane = pane_size(self.measured, settings::get(cx).preview_mode);
        if record.is_some() && pane.width <= px(0.0) {
            return;
        }

        let bound = pixels::canvas_bound(f32::from(pane.width.max(pane.height)) * self.scale);
        self.showing.follow(record.as_ref(), bound, |this: &mut Self| &mut this.showing, cx);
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
                    }),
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
    fn comparison(&self, mode: PreviewMode, drawer_open: bool, cx: &Context<Self>) -> impl IntoElement {
        let original = || t!("preview.pane.original").to_string();

        div()
            .debug_selector(|| "preview-comparison".into())
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .gap(INSET)
            .p(INSET)
            .when(mode != PreviewMode::Full, |this| {
                this.child(self.pane(Side::Original, original(), mode, drawer_open, cx).flex_1().h_full())
            })
            .map(|this| {
                let enhanced = self.pane(Side::Enhanced, original(), mode, drawer_open, cx);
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
    }

    /// The enhanced pane in Split, over the box the panes are laid out in (`absolute inset-0.5`, the container's own
    /// padding, so it covers exactly the original rather than being a second half-width copy), and shown only from the
    /// divider rightwards. Laid out at the box's full width inside a clip box whose left edge is the divider.
    fn split_overlay(&self, enhanced: Div) -> impl IntoElement {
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

    /// One pane: the plate, the photograph fitted whole at its own ratio, and the pane's label. The caller places it.
    fn pane(&self, side: Side, label: String, mode: PreviewMode, drawer_open: bool, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let pane = pane_size(self.measured, mode);
        let plate = self.showing.shown().map(|shown| {
            let (width, height) = fit_inside((f32::from(pane.width), f32::from(pane.height)), shown.dimensions, true);
            img(ImageSource::Render(shown.image.clone()))
                .debug_selector(move || format!("preview-plate-{}", side.name()))
                .w(px(width))
                .h(px(height))
        });

        div()
            .debug_selector(move || format!("preview-pane-{}", side.name()))
            .relative()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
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
}
