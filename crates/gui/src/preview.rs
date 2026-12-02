//! The canvas: `gui_tauri`'s `features/preview/Preview.tsx`, `PreviewEmpty.tsx` and `PreviewImage.tsx`.
//!
//! Positioned over the canvas region with a 48px bottom inset, and the drawer is drawn over that inset rather than
//! beside it, so the canvas keeps its size whatever the drawer does. With no image open it invites one; with one open
//! it draws it side by side, the persisted default comparison. Full and Split arrive with the comparison control.
//!
//! The region above the drawer takes dropped files, and while a drag is over it draws the mark that says so: one
//! element for both, so what is offered and what is taken are the same rectangle.

use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::drawer::state::{DrawerState, drawer_state};
use crate::drawer::{DRAWER_BLEEDING, DRAWER_HEIGHT};
use crate::images::showing::{Showing, fit_inside};
use crate::images::{Files, files, opening, pixels};
use crate::surface;
use crate::theme::{ActiveAppTheme, RADIUS_XL};
use crate::ui::{Button, ShineBorder};

/// The canvas's padding and the gap between its two panes: `p-0.5` and `gap-0.5`.
const INSET: Pixels = px(2.0);

/// How thick the drop mark's shine is: `SHINE_WIDTH`.
const SHINE_WIDTH: Pixels = px(2.0);

/// How long one sweep of the drop mark's shine takes, there and back: `SHINE_DURATION`.
const SHINE_DURATION: Duration = Duration::from_secs(5);

/// How far a pane's label rides above the pane's bottom edge, or above the drawer's body when it is unfolded.
const LABEL_GAP: Pixels = px(10.0);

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

/// The canvas, which holds the photograph it draws until the next one can be painted.
pub struct Preview {
    files: Entity<Files>,
    showing: Showing,
    /// The canvas's own size, as last laid out, and the window's scale factor then: what the rendition's bound is
    /// derived from. Zero until the first layout.
    measured: Size<Pixels>,
    scale: f32,
    /// Whether the drawer's body is unfolded over the canvas, which the labels and the drop region stand clear of.
    drawer: Entity<DrawerState>,
    /// When a drag of files came over the region that takes a drop, while it is over it: what draws the mark, and
    /// where its shine's cycle starts.
    dragged_over: Option<Instant>,
    _files: Subscription,
    _drawer: Subscription,
}

impl Preview {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let subscription = cx.observe(&files, |this, _, cx| {
            this.follow(cx);
            cx.notify();
        });
        let drawer = drawer_state(cx);
        let drawer_changed = cx.observe(&drawer, |_, _, cx| cx.notify());

        Self {
            files,
            showing: Showing::default(),
            measured: Size::default(),
            scale: 1.0,
            drawer,
            dragged_over: None,
            _files: subscription,
            _drawer: drawer_changed,
        }
    }

    /// Asks for the current image at the size the canvas draws it, once the canvas has a size.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let record = self.files.read(cx).current().cloned();
        let pane = pane_size(self.measured);
        if record.is_some() && pane.width <= px(0.0) {
            return;
        }

        let bound = pixels::canvas_bound(f32::from(pane.width.max(pane.height)) * self.scale);
        self.showing.follow(record.as_ref(), bound, |this: &mut Self| &mut this.showing, cx);
    }

    /// Records the canvas's laid-out size, and follows the current image again if it changed.
    fn measure(&mut self, measured: Size<Pixels>, scale: f32, cx: &mut Context<Self>) {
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
}

/// Each pane's size in a canvas of `canvas`: half of what is inside the padding, less the gap between the two.
fn pane_size(canvas: Size<Pixels>) -> Size<Pixels> {
    size(((canvas.width - INSET * 3.0) / 2.0).max(px(0.0)), (canvas.height - INSET * 2.0).max(px(0.0)))
}

/// How far the pane labels sit above a pane's bottom edge: above the drawer's body when it is unfolded over the canvas,
/// which is the one thing on the canvas that has to know the drawer moved.
pub fn label_bottom(drawer_open: bool) -> Pixels {
    (if drawer_open { DRAWER_HEIGHT } else { px(0.0) }) + LABEL_GAP
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The drag is over once nothing is in the air: dropped, or carried out of the window (GPUI clears it and redraws).
        if !cx.has_active_drag() {
            self.dragged_over = None;
        }
        let has_image = self.files.read(cx).has_images();
        let drawer_open = self.drawer.read(cx).is_open();
        // How much of the canvas the drawer's body stands on: the region that takes a drop stops at the drawer's top.
        let covered = if drawer_open { DRAWER_HEIGHT } else { px(0.0) };
        let entity = cx.entity().downgrade();
        let shine = [cx.app_theme().success_bright, cx.app_theme().activity];

        // Always dotted for now: `gui_tauri`'s default is the particle field, which arrives with the background setting.
        div()
            .debug_selector(|| "preview".into())
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom(DRAWER_BLEEDING)
            .child(surface::dotted(cx))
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
                                cx.defer(move |cx| {
                                    let _ = entity.update(cx, |this, cx| this.measure(bounds.size, scale, cx));
                                });
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .map(|this| {
                        if has_image { this.child(self.side_by_side(drawer_open, cx)) } else { this.child(empty(cx)) }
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
    /// The current image in two panes, the source on the left and the result on the right. With nothing enhanced, both
    /// draw the source and both are labelled Original, as `gui_tauri` labels them: a pane is named for what it draws.
    fn side_by_side(&self, drawer_open: bool, cx: &Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_row()
            .gap(INSET)
            .p(INSET)
            .child(self.pane(Side::Original, t!("preview.pane.original").to_string(), drawer_open, cx))
            // `preview.pane.enhanced` labels this pane once it draws an enhancement's result, as `gui_tauri`'s
            // `PreviewImage.tsx` does; until enhancing exists it draws the source, so it is named Original.
            .child(self.pane(Side::Enhanced, t!("preview.pane.original").to_string(), drawer_open, cx))
    }

    /// One pane: the plate, the photograph fitted whole at its own ratio, and the pane's label.
    fn pane(&self, side: Side, label: String, drawer_open: bool, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let pane = pane_size(self.measured);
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
            .flex_1()
            .min_w_0()
            .h_full()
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
        Bounds, ExternalPaths, FileDropEvent, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, px,
    };

    use super::label_bottom;
    use crate::app::test_frame;
    use crate::images::{files, test_admit, test_record};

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
}
