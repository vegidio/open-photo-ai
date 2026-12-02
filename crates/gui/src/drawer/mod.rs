//! The strip of open images along the bottom of the canvas: `gui_tauri`'s `features/drawer/Drawer.tsx` and
//! `DrawerHeader.tsx`.
//!
//! The 48px header over the canvas's bottom inset, and the 128px body under it, which unfolding slides up over the
//! canvas without resizing it. Folded, the body sits below the window's edge, clipped by the canvas region. It unfolds
//! and folds itself on [`state`]'s rules, and folds when the user presses anywhere outside it.

pub mod state;
mod strip;

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::base::CheckboxState;
use gpui_kit::base::motion::{Easing, ReducedMotion, Transition, transition};
use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use self::state::{DrawerState, drawer_state};
use self::strip::Strip;
use crate::assets::icon;
use crate::images::views::{self, ZOOM_BUTTON_STEP, ZOOM_MAX, ZOOM_MIN};
use crate::images::{Files, files};
use crate::preview::PreviewMode;
use crate::settings;
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::{
    Button, ButtonSize, ButtonVariant, Checkbox, DISABLED_OPACITY, Segment, SegmentedControl, Slider,
    vertical_separator,
};

/// The header's height, which the canvas is inset by permanently: `DRAWER_BLEEDING` in `lib/constants.ts`.
pub const DRAWER_BLEEDING: Pixels = px(48.0);

/// The body's height, which unfolding slides over the canvas: `DRAWER_HEIGHT` in `lib/constants.ts`.
pub const DRAWER_HEIGHT: Pixels = px(128.0);

/// The zoom slider's `step={0.1}`.
const ZOOM_STEP: f32 = 0.1;

/// How long the body takes to slide: `duration-300`.
const SLIDE: Duration = Duration::from_millis(300);

/// The slide: 300ms of Tailwind's `ease-out`, and one step under the system's reduce-motion preference.
fn slide() -> Transition {
    let ease_out = Easing::cubic_bezier(0.0, 0.0, 0.2, 1.0).expect("the control points are inside the unit square");
    Transition::new(SLIDE).easing(ease_out).reduced_motion(ReducedMotion::Finish)
}

/// The drawer: its header, and the strip of open images it unfolds onto.
pub struct Drawer {
    files: Entity<Files>,
    state: Entity<DrawerState>,
    strip: Strip,
    /// The zoom slider's value, which follows the current image's view and writes it when the user moves it.
    zoom: Entity<SliderState>,
    /// The zoom slider's place in the tab order.
    zoom_focus: FocusHandle,
    /// The current image's magnification when last drawn: a change of view redraws the drawer only when it moves this.
    scale: f32,
    /// How many times it was drawn, for the test that the particle field redraws nothing around it.
    #[cfg(test)]
    pub(crate) renders: usize,
    _files: Subscription,
    _state: Subscription,
    _settings: Subscription,
    _views: Subscription,
    _zoom: Subscription,
}

impl Drawer {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let state = drawer_state(cx);
        let files_changed = cx.observe(&files, |this: &mut Self, files, cx| {
            this.strip.prune(files.read(cx));
            cx.notify();
        });
        let state_changed = cx.observe(&state, |_, _, cx| cx.notify());
        // The comparison control shows the stored comparison, whoever changed it.
        let settings_changed = settings::observe(cx);
        // A pan writes the view at frame rate and moves no slider, so only a change of magnification redraws.
        let views_changed = cx.observe(&views::views(cx), |this: &mut Self, _, cx| {
            if this.current_scale(cx) != this.scale {
                cx.notify();
            }
        });
        let zoom = cx.new(|_| SliderState::new().min(ZOOM_MIN).max(ZOOM_MAX).step(ZOOM_STEP).default_value(ZOOM_MIN));
        // Only the user's moves are heard: the value the drawer sets from the view emits nothing.
        let zoom_changed = cx.subscribe(&zoom, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                this.zoom_to(value.end(), cx);
            }
        });

        Self {
            files,
            state,
            strip: Strip::default(),
            zoom,
            zoom_focus: cx.focus_handle().tab_stop(true),
            scale: ZOOM_MIN,
            #[cfg(test)]
            renders: 0,
            _files: files_changed,
            _state: state_changed,
            _settings: settings_changed,
            _views: views_changed,
            _zoom: zoom_changed,
        }
    }

    /// The current image's path and magnification: fitted while nothing is open.
    fn current_view(&self, cx: &App) -> (Option<PathBuf>, f32) {
        let path = self.files.read(cx).current().map(|record| record.path.clone());
        let scale = path.as_deref().map_or(ZOOM_MIN, |path| views::views(cx).read(cx).get(path).scale);
        (path, scale)
    }

    fn current_scale(&self, cx: &App) -> f32 {
        self.current_view(cx).1
    }

    /// Magnifies the current image to `scale` about the middle of the pane, as the slider does.
    fn zoom_to(&mut self, scale: f32, cx: &mut Context<Self>) {
        if let (Some(path), _) = self.current_view(cx) {
            views::update(cx, |views| views.zoom_to(&path, scale));
        }
    }

    #[cfg(test)]
    pub(crate) fn test_strip(&self) -> &Strip {
        &self.strip
    }
}

impl Render for Drawer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let open = self.state.read(cx).is_open();
        // The slider follows the current image's view: a wheel zoom, and each image's own zoom when another is chosen.
        let (path, scale) = self.current_view(cx);
        self.scale = scale;
        if (self.zoom.read(cx).value().end() - scale).abs() > f32::EPSILON {
            self.zoom.update(cx, |zoom, cx| zoom.set_value(scale, window, cx));
        }
        let zoom = Zoom { state: self.zoom.clone(), focus: self.zoom_focus.clone(), path, scale };
        let files = self.files.read(cx);
        let (has_image, selection) = (files.has_images(), Selection::of(files));
        // `translateY(128px)` while folded, as an offset: GPUI has no layout-free transform for a subtree. Kit's
        // transition carries on from wherever the body is, so folding during an unfold turns back rather than jumping.
        let folded = px(0.0) - DRAWER_HEIGHT;
        let bottom = transition("drawer-slide", if open { px(0.0) } else { folded }, slide(), window, cx);
        let header =
            DrawerHeader { has_image, open, selection, state: self.state.clone(), files: self.files.clone(), zoom };

        // The place [`place`] gives is the whole region, so the drawer can slide inside it. It draws nothing and takes no
        // input of its own, so the canvas under it is still pressed and dropped on.
        div().size_full().child(
            div()
                .id("drawer")
                .debug_selector(|| "drawer".into())
                .absolute()
                .left_0()
                .right_0()
                .bottom(bottom)
                .h(DRAWER_BLEEDING + DRAWER_HEIGHT)
                .flex()
                .flex_col()
                .bg(cx.app_theme().card)
                // The canvas under the unfolded body is not pressed, panned or zoomed through it.
                .occlude()
                // A press, not a click, outside it folds it: a drag that starts on a thumbnail and drifts off must not.
                // Attached only while unfolded, so a folded drawer costs nothing. A press inside a thumbnail's menu,
                // which rises above the drawer, is a press inside the drawer.
                .when(open, |this| {
                    this.on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        if crate::file_menu::drawer_menu_contains(event.position, cx) {
                            return;
                        }
                        this.state.update(cx, |state, cx| state.set_open(false, cx));
                    }))
                })
                .child(header)
                .child(self.strip(cx)),
        )
    }
}

/// How much of the strip is picked, which Select all reports: Radix's unchecked, indeterminate and checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    /// Nothing picked, or nothing open.
    None,
    Some,
    All,
}

impl Selection {
    fn of(files: &Files) -> Self {
        match files.picked_count() {
            0 => Self::None,
            picked if picked == files.records().len() => Self::All,
            _ => Self::Some,
        }
    }

    fn checkbox(self) -> CheckboxState {
        match self {
            Self::None => CheckboxState::Unchecked,
            Self::Some => CheckboxState::Indeterminate,
            Self::All => CheckboxState::Checked,
        }
    }
}

/// Which of the header's controls have their behaviour yet, each switched on by the change that brings it. A control
/// that is not live stays disabled with an image open; one that is live is available as soon as an image is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Live {
    /// The fold toggle: the drawer's body, in slice 2.
    fold: bool,
    /// Select all: the selection's checkboxes, in slice 2.
    select_all: bool,
    /// The comparison control: Full and Split, in `gui-images` slice 3.
    preview_mode: bool,
    /// The zoom buttons and slider: zoom and pan, in `gui-zoom`.
    zoom: bool,
}

/// The drawer's place: the whole region it shares with the canvas, which it slides up into from below. The shell draws
/// [`Drawer`] as a cached view in this place.
pub fn place() -> StyleRefinement {
    StyleRefinement::default().absolute().inset_0()
}

/// What is live so far: the fold toggle, Select all, the comparison control and the zoom, beside Add images, which is
/// always available.
const LIVE: Live = Live { fold: true, select_all: true, preview_mode: true, zoom: true };

/// Which of the header's controls are disabled: the one place the rule "shown, and unavailable until an image is open
/// and until the control's behaviour exists" is written down.
///
/// Add images is not here: it is never disabled, since adding images is how the empty state stops being empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Availability {
    fold: bool,
    select_all: bool,
    preview_mode: bool,
    /// Zoom out, the zoom slider and zoom in, which are available together.
    zoom: bool,
}

impl Availability {
    fn new(has_image: bool, live: Live) -> Self {
        let disabled = |live: bool| !(has_image && live);
        Self {
            fold: disabled(live.fold),
            select_all: disabled(live.select_all),
            preview_mode: disabled(live.preview_mode),
            zoom: disabled(live.zoom),
        }
    }
}

/// The fold toggle's icon and the key of its accessible name: what pressing it will do, with the state as the icon.
fn fold_face(open: bool) -> (&'static str, &'static str) {
    if open {
        (icon::CHEVRONS_DOWN, "drawer.hideImages")
    } else {
        (icon::CHEVRONS_UP, "drawer.showImages")
    }
}

/// What the zoom row draws and writes: the slider's state, its focus, and the current image's path and magnification.
struct Zoom {
    state: Entity<SliderState>,
    focus: FocusHandle,
    path: Option<PathBuf>,
    scale: f32,
}

impl Zoom {
    /// What the − or + button does: steps the current image by `step`, held at either end. A step that changes nothing
    /// writes nothing.
    fn step(&self, step: f32) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let (path, scale) = (self.path.clone(), self.scale);
        move |_, _, cx| {
            if let Some(path) = &path {
                views::update(cx, |views| views.zoom_to(path, scale + step));
            }
        }
    }
}

/// How the zoom reads in the slider's bubble: `drawer.zoomScale` at one decimal, a whole magnification without one, as
/// the reference trims it ("4x", "2.4x").
fn zoom_label(scale: f32) -> SharedString {
    let rounded = (scale * 10.0).round() / 10.0;
    let scale = if rounded.fract() == 0.0 { format!("{rounded:.0}") } else { format!("{rounded:.1}") };
    t!("drawer.zoomScale", scale = scale).to_string().into()
}

/// The 48px strip that stays visible when the drawer is folded. Every `disabled` comes from [`Availability`].
#[derive(IntoElement)]
struct DrawerHeader {
    has_image: bool,
    open: bool,
    selection: Selection,
    state: Entity<DrawerState>,
    files: Entity<Files>,
    zoom: Zoom,
}

impl RenderOnce for DrawerHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let disabled = Availability::new(self.has_image, LIVE);
        let zoom = self.zoom;
        let theme = gpui_kit::component::ActiveTheme::theme(cx);
        let select_all_label =
            t!(if self.selection == Selection::All { "drawer.unselectAll" } else { "drawer.selectAll" }).to_string();
        // The tooltip is the item's own name, as the reference's `TooltipContent` is its accessible name.
        let segment = |value, icon, key: &str| {
            let label: SharedString = t!(key).to_string().into();
            Segment { value, icon, label: label.clone(), tooltip: Some(label) }
        };

        div()
            .flex()
            .items_center()
            .gap_2()
            .h_12()
            .border_t_1()
            .border_color(theme.border)
            .pr_3()
            .pl(px(6.0))
            // The name is what the control will do; the icon is the state.
            .child({
                let state = self.state.clone();
                let (glyph, name) = fold_face(self.open);
                div().debug_selector(|| "drawer-fold".into()).child(
                    Button::new("drawer-fold")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconSm)
                        .icon(Icon::default().path(glyph).size(px(20.0)))
                        .accessibility_label(t!(name).to_string())
                        .disabled(disabled.fold)
                        .on_click(move |_, _, cx| state.update(cx, |state, cx| state.toggle(cx))),
                )
            })
            .child(vertical_separator(px(20.0), cx))
            .child(
                div().debug_selector(|| "drawer-add-images".into()).child(
                    Button::new("drawer-add-images")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .font_weight(FontWeight::NORMAL)
                        .icon(Icon::default().path(icon::PLUS).size(px(18.0)))
                        .label(t!("drawer.addImages").to_string())
                        .on_click(|_, _, cx| crate::images::opening::browse(cx)),
                ),
            )
            .child(vertical_separator(px(20.0), cx))
            // The label fades with its checkbox (`has-[:disabled]:opacity-50`), on top of the checkbox's own fade. It reads
            // Unselect all once every file is picked, which is what using it will then do: from none and from some it
            // picks every file. The rule reads the selection, not the value the checkbox reports, since Radix and Kit
            // both report "check" from either of the first two states.
            .child(
                div()
                    .debug_selector(|| "drawer-select-all".into())
                    .flex()
                    .items_center()
                    .gap_2()
                    .h_8()
                    .px_2()
                    .text_size(TEXT_13)
                    .when(disabled.select_all, |this| this.opacity(DISABLED_OPACITY))
                    .child({
                        let files = self.files.clone();
                        Checkbox::new("drawer-select-all")
                            .state(self.selection.checkbox())
                            .label(select_all_label.clone())
                            .disabled(disabled.select_all)
                            .on_change(move |_, _, cx| {
                                files.update(cx, |files, cx| {
                                    if Selection::of(files) == Selection::All {
                                        files.unpick_all();
                                    } else {
                                        files.pick_all();
                                    }
                                    cx.notify();
                                });
                            })
                    })
                    .child(select_all_label),
            )
            .child(div().flex_1())
            // Nothing chosen while nothing is open, so the tray claims no comparison for an image that does not exist. With
            // one open it shows the stored comparison, which is the one the canvas draws. A press stores the item's own
            // value: Kit reports pressing the chosen item as an unpress, and storing its value again keeps it chosen, as
            // the reference ignores Radix's empty value.
            .child(
                SegmentedControl::new(
                    "drawer-preview-mode",
                    vec![
                        segment(PreviewMode::Full, icon::PREVIEW_FULL, "drawer.preview.full"),
                        segment(PreviewMode::Side, icon::PREVIEW_SIDE, "drawer.preview.sideBySide"),
                        segment(PreviewMode::Split, icon::PREVIEW_SPLIT, "drawer.preview.split"),
                    ],
                )
                .selected(self.has_image.then_some(settings::get(cx).preview_mode))
                .disabled(disabled.preview_mode)
                .on_change(|mode, _, cx| {
                    // `gui_tauri` tracks `preview_mode_changed { mode }` here. Deferred to the `gui-analytics` port.
                    let mode = *mode;
                    settings::update(cx, |settings| settings.preview_mode = mode);
                }),
            )
            .child(vertical_separator(px(20.0), cx).mx(px(6.0)))
            // `min-w-26 flex-[0_1_11.5rem] gap-2.5`.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .min_w(px(104.0))
                    .flex_grow(0.0)
                    .flex_shrink(1.0)
                    .flex_basis(px(184.0))
                    .child(
                        Button::new("drawer-zoom-out")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconSm)
                            .icon(Icon::default().path(icon::MINUS).size(px(18.0)))
                            .accessibility_label(t!("drawer.zoomOut").to_string())
                            .disabled(disabled.zoom)
                            .on_click(zoom.step(-ZOOM_BUTTON_STEP)),
                    )
                    .child(
                        div().debug_selector(|| "drawer-zoom".into()).flex_1().min_w_0().child(
                            Slider::new(&zoom.state)
                                .label(t!("drawer.zoom").to_string())
                                .focus(&zoom.focus)
                                .value_label(zoom_label)
                                .disabled(disabled.zoom),
                        ),
                    )
                    .child(
                        Button::new("drawer-zoom-in")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconSm)
                            .icon(Icon::default().path(icon::PLUS).size(px(18.0)))
                            .accessibility_label(t!("drawer.zoomIn").to_string())
                            .disabled(disabled.zoom)
                            .on_click(zoom.step(ZOOM_BUTTON_STEP)),
                    ),
            )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui_kit as gpui;
    use gpui_kit::{
        AppContext, Context, Entity, IntoElement, Modifiers, ParentElement, Point, Render, Styled, TestAppContext,
        VisualTestContext, Window, div, px, size,
    };

    use super::state::drawer_state;
    use super::{Availability, DRAWER_BLEEDING, DRAWER_HEIGHT, Drawer, LIVE, Live, Selection, fold_face};
    use crate::app::test_frame;
    use crate::assets::icon;
    use crate::images::backend::scripted::Scripted;
    use crate::images::{ImageRecord, files, test_admit, test_record};
    use crate::preview::PreviewMode;
    use crate::settings;

    struct Harness {
        drawer: Entity<Drawer>,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().relative().size_full().overflow_hidden().child(self.drawer.clone())
        }
    }

    /// A 1024 x 600 window drawing only the drawer, inside Kit's `Root` so Tab moves focus, over a scripted backend.
    pub(crate) fn drawer_frame(cx: &mut TestAppContext) -> (Scripted, Entity<Drawer>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            crate::settings::init_in(cx, None);
        });
        let scripted = cx.update(crate::images::test_init);
        let drawer = Rc::new(RefCell::new(None));
        let (_, cx) = cx.add_window_view({
            let drawer = drawer.clone();
            move |window, cx| {
                let view = cx.new(Drawer::new);
                *drawer.borrow_mut() = Some(view.clone());
                let harness = cx.new(|_| Harness { drawer: view });
                gpui_kit::base::Root::new(harness, window, cx)
            }
        });
        cx.simulate_resize(size(px(1024.0), px(600.0)));
        cx.run_until_parked();
        let drawer = drawer.take().expect("the drawer is built");
        (scripted, drawer, cx)
    }

    /// `count` records, `/photos/000.jpg` onwards, each with its own identity.
    pub(crate) fn records(count: usize) -> Vec<ImageRecord> {
        (0..count)
            .map(|index| test_record(&format!("/photos/{index:03}.jpg"), 40 + index as u32, 30))
            .collect()
    }

    /// Lets the slide finish and draws the frame it ends on.
    pub(crate) fn settle(cx: &mut VisualTestContext) {
        cx.executor().advance_clock(Duration::from_millis(400));
        cx.run_until_parked();
        next_frame(cx);
        cx.run_until_parked();
    }

    /// Draws the next frame as the platform's frame loop would: what asked for it (the slide, as it runs) is told first,
    /// so a cached view that is animating redraws.
    pub(crate) fn next_frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
    }

    pub(crate) fn is_open(cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| drawer_state(cx).read(cx).is_open())
    }

    pub(crate) fn set_open(open: bool, cx: &mut VisualTestContext) {
        cx.update(|_, cx| drawer_state(cx).update(cx, |state, cx| state.set_open(open, cx)));
        settle(cx);
    }

    pub(crate) fn press(at: Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn picked(cx: &mut VisualTestContext) -> Vec<PathBuf> {
        cx.update(|_, cx| {
            let files = files::files(cx);
            let files = files.read(cx);
            files
                .records()
                .iter()
                .filter(|record| files.is_picked(&record.path))
                .map(|r| r.path.clone())
                .collect()
        })
    }

    // ── Availability ────────────────────────────────────────────────────────────────────────────────────────────────

    /// Every control but Add images, disabled.
    const ONLY_ADD_IMAGES: Availability = Availability { fold: true, select_all: true, preview_mode: true, zoom: true };

    #[test]
    fn with_no_image_every_control_but_add_images_is_disabled() {
        let every = Live { fold: true, select_all: true, preview_mode: true, zoom: true };

        assert_eq!(Availability::new(false, LIVE), ONLY_ADD_IMAGES);
        assert_eq!(
            Availability::new(false, every),
            ONLY_ADD_IMAGES,
            "a live control was available with nothing open"
        );
    }

    #[test]
    fn opening_an_image_enables_every_control() {
        assert_eq!(
            Availability::new(true, LIVE),
            Availability { fold: false, select_all: false, preview_mode: false, zoom: false }
        );
    }

    #[test]
    fn a_live_control_is_available_once_an_image_is_open() {
        let available = Availability::new(true, Live { fold: true, select_all: true, preview_mode: true, zoom: true });

        assert!(
            [available.fold, available.select_all, available.preview_mode, available.zoom]
                .iter()
                .all(|disabled| !disabled)
        );
        let none_live = Live { fold: false, select_all: false, preview_mode: false, zoom: false };
        let comparison_only = Availability::new(true, Live { preview_mode: true, ..none_live });
        assert_eq!(comparison_only, Availability { preview_mode: false, ..ONLY_ADD_IMAGES });
    }

    // ── The slide and the click-away ────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn the_folded_drawer_shows_its_header_and_hides_its_body_below_the_window(cx: &mut TestAppContext) {
        let (_, _, cx) = drawer_frame(cx);
        let window = cx.update(|window, _| window.viewport_size());

        let drawer = cx.debug_bounds("drawer").expect("the drawer is drawn");
        assert_eq!(drawer.top(), window.height - DRAWER_BLEEDING);
        let strip = cx.debug_bounds("drawer-strip").expect("the strip is laid out");
        assert!(strip.top() >= window.height, "the folded body shows");
        let thumb = cx.debug_bounds("slider-thumb").expect("the zoom slider is drawn");
        assert!(thumb.origin.x + thumb.size.width <= px(1024.0));
    }

    #[gpui::test]
    fn unfolding_slides_the_body_over_the_canvas_without_resizing_it(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        let window = cx.update(|window, _| window.viewport_size());
        let canvas = cx.debug_bounds("preview").expect("the canvas is drawn");

        set_open(true, cx);
        assert_eq!(cx.debug_bounds("preview"), Some(canvas), "unfolding resized the canvas");
        let strip = cx.debug_bounds("drawer-strip").unwrap();
        let drawer = cx.debug_bounds("drawer").unwrap();
        assert_eq!(strip.bottom(), window.height, "the body is not at the window's edge");
        assert_eq!(strip.top(), window.height - DRAWER_HEIGHT);
        assert_eq!(drawer.top(), window.height - DRAWER_HEIGHT - DRAWER_BLEEDING, "the header is not over the body");

        set_open(false, cx);
        assert_eq!(cx.debug_bounds("preview"), Some(canvas), "folding resized the canvas");
        assert!(cx.debug_bounds("drawer-strip").unwrap().top() >= window.height, "the folded body shows");
    }

    #[gpui::test]
    fn the_body_is_still_on_its_way_part_way_through_the_slide(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        let window = cx.update(|window, _| window.viewport_size());

        cx.update(|_, cx| drawer_state(cx).update(cx, |state, cx| state.set_open(true, cx)));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(100));
        next_frame(cx);
        let top = cx.debug_bounds("drawer-strip").unwrap().top();

        assert!(top < window.height && top > window.height - DRAWER_HEIGHT, "the body did not slide: {top:?}");
    }

    #[gpui::test]
    fn under_reduced_motion_the_body_moves_in_one_step(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        let window = cx.update(|window, _| window.viewport_size());
        cx.update(|_, cx| cx.set_reduce_motion(true));

        cx.update(|_, cx| drawer_state(cx).update(cx, |state, cx| state.set_open(true, cx)));
        cx.run_until_parked();

        assert_eq!(cx.debug_bounds("drawer-strip").unwrap().top(), window.height - DRAWER_HEIGHT);
    }

    #[gpui::test]
    fn a_press_on_the_canvas_or_the_sidebar_folds_the_drawer(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        let canvas = cx.debug_bounds("preview").unwrap();
        let sidebar = Point::new(canvas.right() + px(100.0), canvas.center().y);

        for at in [canvas.center(), sidebar] {
            set_open(true, cx);
            press(at, cx);
            assert!(!is_open(cx), "a press at {at:?} left the drawer open");
        }
    }

    #[gpui::test]
    fn a_press_on_the_header_or_the_strip_does_not_fold_it(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        set_open(true, cx);
        let drawer = cx.debug_bounds("drawer").unwrap();
        let strip = cx.debug_bounds("drawer-strip").unwrap();

        // The header's empty middle, and the strip's empty end.
        for at in [
            Point::new(drawer.center().x, drawer.top() + px(24.0)),
            Point::new(strip.right() - px(4.0), strip.center().y),
        ] {
            press(at, cx);
            assert!(is_open(cx), "a press at {at:?} folded the drawer");
        }
    }

    // ── The header ──────────────────────────────────────────────────────────────────────────────────────────────────

    #[test]
    fn the_fold_toggle_is_named_for_what_it_will_do() {
        assert_eq!(fold_face(false), (icon::CHEVRONS_UP, "drawer.showImages"));
        assert_eq!(fold_face(true), (icon::CHEVRONS_DOWN, "drawer.hideImages"));
    }

    #[gpui::test]
    fn the_fold_toggle_unfolds_and_folds_once_an_image_is_open(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        let toggle = cx.debug_bounds("drawer-fold").expect("the toggle is drawn").center();
        press(toggle, cx);
        assert!(!is_open(cx), "the toggle worked with nothing open");

        test_admit(records(1), cx);
        press(toggle, cx);
        assert!(is_open(cx));
        settle(cx);
        // The toggle rides up with the header.
        let toggle = cx.debug_bounds("drawer-fold").unwrap().center();
        press(toggle, cx);
        assert!(!is_open(cx));
    }

    #[test]
    fn select_all_reports_none_some_and_all() {
        let mut files = crate::images::Files::default();
        assert_eq!(Selection::of(&files), Selection::None, "nothing open");

        files.admit(records(3));
        assert_eq!(Selection::of(&files), Selection::Some);
        files.pick_all();
        assert_eq!(Selection::of(&files), Selection::All);
        files.unpick_all();
        assert_eq!(Selection::of(&files), Selection::None);
    }

    #[gpui::test]
    fn select_all_picks_every_file_from_some_and_none_and_unpicks_them_from_all(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(records(3), cx);
        settle(cx);
        let every: Vec<PathBuf> = records(3).into_iter().map(|record| record.path).collect();
        assert_eq!(picked(cx).len(), 1, "opening into an empty window picks the first");

        let checkbox = cx.debug_bounds("drawer-select-all").expect("Select all is drawn");
        let at = Point::new(checkbox.left() + px(16.0), checkbox.center().y);
        press(at, cx);
        assert_eq!(picked(cx), every, "from some");
        press(at, cx);
        assert!(picked(cx).is_empty(), "from all");
        press(at, cx);
        assert_eq!(picked(cx), every, "from none");
    }

    // ── The comparison control ──────────────────────────────────────────────────────────────────────────────────────

    /// One of the comparison control's items as it was last drawn: whether it is chosen, whether it is disabled, and
    /// where it is.
    #[derive(Debug)]
    pub(crate) struct Item {
        pub chosen: bool,
        pub disabled: bool,
        pub bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    }

    /// The comparison control's item for `mode`, found by its accessible name.
    pub(crate) fn item(mode: PreviewMode, cx: &mut VisualTestContext) -> Item {
        let key = match mode {
            PreviewMode::Full => "drawer.preview.full",
            PreviewMode::Side => "drawer.preview.sideBySide",
            PreviewMode::Split => "drawer.preview.split",
        };
        let label = rust_i18n::t!(key).to_string();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let found = gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|node| node.label() == Some(label.as_str()) && node.role() == Some(gpui_kit::Role::Button))
                .unwrap_or_else(|| panic!("the {mode:?} item is drawn"));
            Item {
                chosen: found.checked() == Some(true),
                disabled: found.disabled() == Some(true),
                bounds: found.bounds(),
            }
        })
    }

    fn stored_mode(cx: &mut VisualTestContext) -> PreviewMode {
        cx.update(|_, cx| settings::get(cx).preview_mode)
    }

    const MODES: [PreviewMode; 3] = [PreviewMode::Full, PreviewMode::Side, PreviewMode::Split];

    #[gpui::test]
    fn with_no_image_the_comparison_control_is_disabled_and_chooses_nothing(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);

        for mode in MODES {
            let item = item(mode, cx);
            assert!(item.disabled, "{mode:?} is enabled with nothing open");
            assert!(!item.chosen, "{mode:?} is chosen with nothing open");
            press(item.bounds.center(), cx);
        }
        assert_eq!(stored_mode(cx), PreviewMode::Side, "a disabled item stored its comparison");
    }

    #[gpui::test]
    fn with_an_image_the_control_shows_the_stored_comparison_and_a_press_stores_another(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        cx.update(|_, cx| settings::update(cx, |settings| settings.preview_mode = PreviewMode::Split));
        test_admit(records(1), cx);

        let chosen = |cx: &mut VisualTestContext| MODES.map(|mode| item(mode, cx).chosen);
        assert_eq!(chosen(cx), [false, false, true], "the stored comparison is not the chosen one");
        assert!(MODES.iter().all(|&mode| !item(mode, cx).disabled));

        for (index, mode) in MODES.into_iter().enumerate() {
            press(item(mode, cx).bounds.center(), cx);
            assert_eq!(stored_mode(cx), mode, "pressing {mode:?} did not store it");
            let mut expected = [false; 3];
            expected[index] = true;
            assert_eq!(chosen(cx), expected, "pressing {mode:?} did not choose it");
        }
    }

    #[gpui::test]
    fn pressing_the_chosen_comparison_keeps_it_chosen(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(records(1), cx);
        assert!(item(PreviewMode::Side, cx).chosen);

        press(item(PreviewMode::Side, cx).bounds.center(), cx);

        assert_eq!(stored_mode(cx), PreviewMode::Side);
        assert!(item(PreviewMode::Side, cx).chosen, "a second press unchose it");
    }

    /// Rests the pointer on `mode`'s item and draws the frame: the tooltip shows with no delay.
    fn hover(mode: PreviewMode, cx: &mut VisualTestContext) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        let bounds = item(mode, cx).bounds;
        cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        bounds
    }

    #[gpui::test]
    fn hovering_an_enabled_item_shows_its_name_above_it_at_once(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(records(1), cx);

        for mode in MODES {
            let item = hover(mode, cx);
            let label = match mode {
                PreviewMode::Full => rust_i18n::t!("drawer.preview.full"),
                PreviewMode::Side => rust_i18n::t!("drawer.preview.sideBySide"),
                PreviewMode::Split => rust_i18n::t!("drawer.preview.split"),
            };
            let selector: &'static str = format!("tooltip:{label}").leak();
            assert!(cx.debug_bounds(selector).is_some(), "{mode:?}'s tooltip does not read {label}");

            let tooltip = cx.debug_bounds("tooltip").expect("a tooltip is drawn");
            // To the half pixel GPUI snaps layout to on a 2x display.
            assert!(
                (tooltip.bottom() - item.top()).abs() <= px(0.5),
                "{mode:?}'s tooltip is not on the item's top side: {tooltip:?} over {item:?}"
            );
            assert!(
                (tooltip.center().x - item.center().x).abs() <= px(0.5),
                "{mode:?}'s tooltip is not centred over the item"
            );
        }
    }

    #[gpui::test]
    fn hovering_a_disabled_item_shows_nothing(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);

        for mode in MODES {
            hover(mode, cx);
            assert!(cx.debug_bounds("tooltip").is_none(), "a disabled {mode:?} item showed a tooltip");
        }
    }

    // ── The zoom ────────────────────────────────────────────────────────────────────────────────────────────────────

    use crate::images::views::{self, View};

    fn scale_of(path: &str, cx: &mut VisualTestContext) -> f32 {
        cx.update(|_, cx| views::views(cx).read(cx).get(std::path::Path::new(path)).scale)
    }

    fn set_scale(path: &str, scale: f32, cx: &mut VisualTestContext) {
        cx.update(|_, cx| views::update(cx, |views| views.zoom_to(std::path::Path::new(path), scale)));
        cx.run_until_parked();
    }

    fn slider_value(drawer: &Entity<Drawer>, cx: &mut VisualTestContext) -> f32 {
        cx.update(|_, cx| drawer.read(cx).zoom.read(cx).value().end())
    }

    /// Clicks a zoom button: they are Kit buttons, found by their accessible name's place in the row.
    fn click_zoom(button: &str, cx: &mut VisualTestContext) {
        let row = cx.debug_bounds("drawer-zoom").expect("the zoom slider is drawn");
        let at = match button {
            "out" => gpui_kit::point(row.left() - px(10.0) - px(16.0), row.center().y),
            _ => gpui_kit::point(row.right() + px(10.0) + px(16.0), row.center().y),
        };
        press(at, cx);
    }

    #[gpui::test]
    fn the_zoom_row_is_enabled_with_an_image_open_and_disabled_with_none(cx: &mut TestAppContext) {
        let (_, drawer, cx) = drawer_frame(cx);
        let path = "/photos/000.jpg";
        let thumb = cx.debug_bounds("slider-thumb").expect("the thumb is drawn");
        // Nothing open: a drag of the slider and a press of + move nothing.
        cx.simulate_mouse_down(thumb.center(), gpui_kit::MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(
            thumb.center() + gpui_kit::point(px(60.0), px(0.0)),
            gpui_kit::MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_up(thumb.center(), gpui_kit::MouseButton::Left, Modifiers::default());
        click_zoom("in", cx);
        assert_eq!(slider_value(&drawer, cx), 1.0);

        test_admit(records(1), cx);
        click_zoom("in", cx);
        assert_eq!(scale_of(path, cx), 1.5, "+ did not step by 0.5");
        assert_eq!(slider_value(&drawer, cx), 1.5, "the slider did not follow");
        click_zoom("out", cx);
        assert_eq!(scale_of(path, cx), 1.0);
    }

    #[gpui::test]
    fn the_slider_follows_a_wheel_zoom_and_each_images_own_zoom(cx: &mut TestAppContext) {
        let (_, drawer, cx) = drawer_frame(cx);
        test_admit(records(2), cx);
        let (first, second) = ("/photos/000.jpg", "/photos/001.jpg");

        // The first is current: a write to its view, as a wheel makes, moves the slider.
        set_scale(first, 3.4, cx);
        assert_eq!(slider_value(&drawer, cx), 3.4);
        set_scale(second, 6.0, cx);
        assert_eq!(slider_value(&drawer, cx), 3.4, "another image's zoom moved the slider");

        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.set_current(1);
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert_eq!(slider_value(&drawer, cx), 6.0, "the slider did not show the chosen image's zoom");
    }

    #[gpui::test]
    fn the_buttons_hold_at_either_end_and_write_nothing_there(cx: &mut TestAppContext) {
        let (_, _, cx) = drawer_frame(cx);
        test_admit(records(1), cx);
        let path = "/photos/000.jpg";
        let writes = Rc::new(RefCell::new(0));
        let _counting = cx.update(|_, cx| {
            let writes = writes.clone();
            cx.observe(&views::views(cx), move |_, _| *writes.borrow_mut() += 1)
        });

        click_zoom("out", cx);
        assert_eq!(scale_of(path, cx), 1.0);
        assert_eq!(*writes.borrow(), 0, "− at 1x wrote a view");

        set_scale(path, 7.8, cx);
        click_zoom("in", cx);
        assert_eq!(scale_of(path, cx), 8.0, "+ did not hold at the end");
        *writes.borrow_mut() = 0;
        click_zoom("in", cx);
        assert_eq!(*writes.borrow(), 0, "+ at 8x wrote a view");
    }

    #[gpui::test]
    fn zooming_from_the_drawer_keeps_the_panes_middle_point_fixed(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        cx.update(|_, cx| settings::update(cx, |settings| settings.preview_mode = PreviewMode::Full));
        let record = test_record("/photos/fills.jpg", 2040, 1240);
        test_admit(vec![record.clone()], cx);
        scripted.land(record.identity.as_deref().unwrap(), Some((1024, 622)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            views::update(cx, |views| {
                views.set(
                    std::path::Path::new("/photos/fills.jpg"),
                    View { scale: 2.0, centre: gpui_kit::point(0.3, 0.6) },
                )
            })
        });
        cx.run_until_parked();
        let middle = cx.debug_bounds("preview-pane-enhanced").expect("the pane is drawn").center();
        let on_plate = |cx: &mut VisualTestContext| {
            let plate = cx.debug_bounds("preview-plate-enhanced").expect("the plate is drawn");
            ((middle.x - plate.left()) / plate.size.width, (middle.y - plate.top()) / plate.size.height)
        };
        let before = on_plate(cx);

        click_zoom("in", cx);

        assert_eq!(scale_of("/photos/fills.jpg", cx), 2.5);
        let after = on_plate(cx);
        assert!(
            (after.0 - before.0).abs() < 1e-3 && (after.1 - before.1).abs() < 1e-3,
            "the middle of the pane moved on the photograph: {before:?} -> {after:?}"
        );
    }

    fn hover_thumb(cx: &mut VisualTestContext) {
        let thumb = cx.debug_bounds("slider-thumb").expect("the thumb is drawn");
        cx.simulate_mouse_move(thumb.center(), None, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn hovering_the_thumb_shows_the_zoom_in_words_and_nothing_otherwise(cx: &mut TestAppContext) {
        let (_, _, cx) = drawer_frame(cx);
        hover_thumb(cx);
        assert!(cx.debug_bounds("slider-bubble").is_none(), "a disabled zoom showed its value");
        cx.simulate_mouse_move(gpui_kit::point(px(10.0), px(10.0)), None, Modifiers::default());

        test_admit(records(1), cx);
        assert!(cx.debug_bounds("slider-bubble").is_none(), "the bubble is up without a hover");
        hover_thumb(cx);
        assert!(cx.debug_bounds("slider-bubble:1x").is_some(), "the fitted zoom does not read 1x");
        let (thumb, bubble) = (cx.debug_bounds("slider-thumb").unwrap(), cx.debug_bounds("slider-bubble").unwrap());
        // The bubble, then its 10px arrow box, ends 6px above the thumb.
        assert_eq!(thumb.top() - bubble.bottom(), px(16.0), "the bubble is not 6px over its arrow above the thumb");
        assert!(
            (bubble.center().x - thumb.center().x).abs() <= px(0.5),
            "the bubble is not centred on the thumb"
        );

        set_scale("/photos/000.jpg", 2.4, cx);
        hover_thumb(cx);
        assert!(cx.debug_bounds("slider-bubble:2.4x").is_some(), "2.4 does not read 2.4x");

        cx.simulate_mouse_move(gpui_kit::point(px(10.0), px(10.0)), None, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("slider-bubble").is_none(), "the bubble outlived the hover");
    }

    #[test]
    fn the_zoom_reads_at_one_decimal_and_whole_without_one() {
        assert_eq!(super::zoom_label(1.0), "1x");
        assert_eq!(super::zoom_label(2.4), "2.4x");
        assert_eq!(super::zoom_label(1.05), "1.1x");
        assert_eq!(super::zoom_label(3.9999), "4x");
    }

    #[gpui::test]
    fn tab_reaches_the_zoom_slider_with_an_image_open(cx: &mut TestAppContext) {
        let (_, drawer, cx) = drawer_frame(cx);
        let focus = cx.update(|_, cx| drawer.read(cx).zoom_focus.clone());
        let focused = |cx: &mut VisualTestContext| cx.update(|window, _| focus.is_focused(window));
        for _ in 0..32 {
            crate::ui::test_tab(cx);
            assert!(!focused(cx), "Tab reached a disabled zoom");
        }

        test_admit(records(1), cx);
        let reached = (0..32).any(|_| {
            crate::ui::test_tab(cx);
            focused(cx)
        });
        assert!(reached, "Tab never reached the zoom slider");
        crate::ui::test_press("right", cx);
        assert_eq!(scale_of("/photos/000.jpg", cx), 1.1, "the arrow key did not zoom");
    }
}
