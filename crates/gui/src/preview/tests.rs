use std::path::PathBuf;

use gpui_kit as gpui;
use gpui_kit::{
    Bounds, ExternalPaths, FileDropEvent, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, px,
};

use super::{
    DIVIDER_START, PreviewMode, actual_scale, divider_after, divider_value, label_bottom, pane_size, split_clip,
};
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
    let selector: &'static str = if side == "original" { "preview-plate-original" } else { "preview-plate-enhanced" };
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
fn a_mixed_drop_sends_what_it_refused_and_what_it_admitted_by_type_alone(cx: &mut TestAppContext) {
    let (scripted, cx) = test_frame(cx);
    scripted.know([test_record("/photos/Holiday.JPG", 40, 30), test_record("/photos/IMG_2.jpg", 40, 30)]);
    let recording = crate::test_log::Recording::start();

    drop_at(
        canvas_centre(cx),
        &[
            "/photos/Holiday.JPG",
            "/photos/notes.txt",
            "/photos/IMG_2.jpg",
            "/photos/clip.mov",
            "/photos/b.TXT",
        ],
        cx,
    );

    let seen = recording.recorded();
    let files: Vec<_> = seen.sent_names().into_iter().filter(|name| name.starts_with("files_")).collect();
    assert_eq!(files, ["files_refused", "files_added"]);
    let refused = &seen.sent("files_refused")[0];
    assert_eq!((refused.field("count"), refused.field("formats")), (Some("3"), Some("mov,txt")));
    let added = &seen.sent("files_added")[0];
    assert_eq!(
        (added.field("count"), added.field("source"), added.field("formats")),
        (Some("2"), Some("drop"), Some("jpg"))
    );
    for event in [refused, added] {
        assert!(
            event
                .fields
                .iter()
                .all(|(_, value)| !value.contains("photos") && !value.contains("Holiday") && !value.contains("notes")),
            "an event names a file: {event:#?}"
        );
    }
}

#[gpui::test]
fn each_picker_sends_how_its_files_came_in(cx: &mut TestAppContext) {
    let (scripted, cx) = test_frame(cx);
    let recording = crate::test_log::Recording::start();

    scripted.know([test_record("/photos/a.jpg", 40, 30), test_record("/photos/b.png", 40, 30)]);
    scripted.pick_next(["/photos/a.jpg"]);
    click("browse-images", cx);
    scripted.pick_next(["/photos/b.png"]);
    click("drawer-add-images", cx);
    // Dismissed: nothing is sent.
    click("drawer-add-images", cx);

    let sources: Vec<_> = recording
        .recorded()
        .sent("files_added")
        .iter()
        .map(|event| (event.field("source").map(str::to_owned), event.field("formats").map(str::to_owned)))
        .collect();
    assert_eq!(
        sources,
        [(Some("empty".into()), Some("jpg".into())), (Some("browse".into()), Some("png".into()))]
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

/// Unfolds or folds the drawer, and draws the frame its slide ends on: the labels travel with it.
fn set_drawer(open: bool, cx: &mut VisualTestContext) {
    start_drawer(open, cx);
    crate::drawer::tests::settle(cx);
}

/// Unfolds or folds the drawer, without letting its slide run.
fn start_drawer(open: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        crate::drawer::state::drawer_state(cx).update(cx, |state, cx| state.set_open(open, cx));
    });
    cx.run_until_parked();
}

/// How far the original pane's label sits above the pane's bottom edge, `ms` further into the drawer's slide.
fn label_after(ms: u64, cx: &mut VisualTestContext) -> Pixels {
    cx.executor().advance_clock(std::time::Duration::from_millis(ms));
    cx.run_until_parked();
    crate::drawer::tests::next_frame(cx);
    let pane = cx.debug_bounds("preview-pane-original").expect("the pane is drawn");
    let label = cx.debug_bounds("preview-label-original").expect("the label is drawn");
    pane.bottom() - label.bottom()
}

#[gpui::test]
fn the_labels_travel_with_the_drawer_as_it_slides(cx: &mut TestAppContext) {
    let (_, cx) = test_frame(cx);
    test_admit(vec![test_record("/photos/a.jpg", 40, 30)], cx);
    set_drawer(false, cx);
    assert_eq!(label_after(0, cx), px(10.0));

    start_drawer(true, cx);
    // The slide starts on the frame the change is drawn in.
    label_after(0, cx);
    let halfway = label_after(150, cx);
    assert!(
        halfway > px(10.0) && halfway < px(138.0),
        "halfway through the unfold the label is at {halfway:?}"
    );

    assert_eq!(label_after(200, cx), px(138.0), "the label is not above the drawer once the slide ends");
}

#[gpui::test]
fn the_labels_turn_back_with_a_drawer_folded_mid_unfold(cx: &mut TestAppContext) {
    let (_, cx) = test_frame(cx);
    test_admit(vec![test_record("/photos/a.jpg", 40, 30)], cx);
    set_drawer(false, cx);

    start_drawer(true, cx);
    label_after(0, cx);
    let turned_at = label_after(100, cx);
    assert!(turned_at > px(10.0) && turned_at < px(138.0), "the unfold had not started: {turned_at:?}");

    start_drawer(false, cx);
    let after = label_after(16, cx);
    assert!(after <= turned_at, "the label kept rising after the drawer turned back");
    assert!(turned_at - after < px(30.0), "the label jumped from {turned_at:?} to {after:?}");

    assert_eq!(label_after(400, cx), px(10.0), "the label is not back down once the fold ends");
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
            let enhancement = new_enhancement(family, &test_record(path, 1600, 1200), &Settings::default()).unwrap();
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
        let label = cx
            .update(|_, cx| crate::enhancements::run::run(cx).read(cx).indicator().expect("a run is in flight").text());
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

        scripted.answer_last(RunOutcome::Enhanced { picture, faces_failed: true, found: None, tiles: Vec::new() });
        cx.run_until_parked();
        scripted.land("r1", Some((1024, 768)));
        cx.run_until_parked();

        assert_eq!(notices(cx), (false, true));
        assert_eq!(drawn(cx).1.as_deref(), Some("r1"));
    }
}

// ── Framing ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The framings the renders asked for `identity` carried, split into those that keep their decode (the canvas and the
/// miniature) and the passing ones (the drawer's strip).
fn framings_asked(
    identity: &str,
    scripted: &crate::images::backend::scripted::Scripted,
) -> (Vec<Option<crate::images::crop::Crop>>, Vec<Option<crate::images::crop::Crop>>) {
    use crate::images::backend::Keep;

    let asked = scripted.state().asked.borrow();
    let of = |keep: Keep| {
        asked
            .iter()
            .filter(|(rendition, kept)| rendition.identity == identity && *kept == keep)
            .map(|(rendition, _)| rendition.crop)
            .collect()
    };
    (of(Keep::Decoded), of(Keep::Passing))
}

fn miniature(cx: &mut VisualTestContext) -> (f32, f32) {
    let bounds = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
    (f32::from(bounds.size.width), f32::from(bounds.size.height))
}

#[gpui::test]
fn a_framing_is_drawn_at_its_shape_by_the_canvas_and_the_miniature_and_not_by_the_strip(cx: &mut TestAppContext) {
    use crate::images::crop::tests::crop;
    use crate::images::framings;

    let (scripted, cx) = test_frame(cx);
    let wide = test_record("/photos/wide.jpg", 3000, 1000);
    let identity = wide.identity.clone().unwrap();
    test_admit(vec![wide.clone()], cx);
    scripted.land(&identity, Some((1024, 341)));
    cx.run_until_parked();
    let (unframed, _) = framings_asked(&identity, &scripted);
    assert!(unframed.iter().all(Option::is_none), "an unframed image was asked for with a framing");
    let (miniature_width, _) = miniature(cx);

    // A square out of the middle of the wide photograph.
    let square = crop(1000, 0, 1000, 1000, 0, false, false);
    cx.update(|_, cx| framings::set(&wide.path, Some(square), cx));
    cx.run_until_parked();

    let (kept, passing) = framings_asked(&identity, &scripted);
    let framed = kept.iter().filter(|crop| **crop == Some(square)).count();
    assert!(framed >= 2, "the canvas and the miniature did not both ask for the framing: {kept:?}");
    assert!(!passing.is_empty(), "the strip asked for no thumbnail");
    assert!(passing.iter().all(Option::is_none), "the strip asked for a framed thumbnail: {passing:?}");

    scripted.land(&identity, Some((1000, 1000)));
    cx.run_until_parked();
    for side in ["original", "enhanced"] {
        assert_plate(plate(side, cx), (509.0, 509.0), side);
    }
    let (width, height) = miniature(cx);
    assert!((width - height).abs() <= 0.5, "the miniature is {width} x {height}, not the framing's square");
    assert!(width < miniature_width, "the square miniature is as wide as the wide photograph's");

    // Cleared, the photograph is asked for and drawn whole again.
    let before = framings_asked(&identity, &scripted).0.len();
    cx.update(|_, cx| framings::set(&wide.path, None, cx));
    cx.run_until_parked();
    let (kept, _) = framings_asked(&identity, &scripted);
    assert!(
        kept[before..].iter().any(Option::is_none),
        "clearing the framing did not ask for the photograph again"
    );
    scripted.land(&identity, Some((1024, 341)));
    cx.run_until_parked();
    for side in ["original", "enhanced"] {
        assert_plate(plate(side, cx), (509.0, 169.67), side);
    }
}

#[test]
fn actual_pixels_is_one_photograph_pixel_to_one_device_pixel() {
    // 3000 pixels drawn 500 pane pixels wide at 1x: six times closer on a 1x display, three on a 2x one.
    assert_eq!(actual_scale(3000, 500.0, 1.0), 6.0);
    assert_eq!(actual_scale(3000, 500.0, 2.0), 3.0);
    // A photograph smaller than the pane asks for less than fitted, which the views hold at fitted.
    assert_eq!(actual_scale(250, 500.0, 1.0), 0.5);
    // A canvas not yet laid out asks for nothing closer.
    assert_eq!(actual_scale(3000, 0.0, 2.0), 1.0);
}

#[test]
fn the_next_comparison_follows_the_controls_order_and_wraps_round() {
    assert_eq!(PreviewMode::Full.next(), PreviewMode::Side);
    assert_eq!(PreviewMode::Side.next(), PreviewMode::Split);
    assert_eq!(PreviewMode::Split.next(), PreviewMode::Full);
}
