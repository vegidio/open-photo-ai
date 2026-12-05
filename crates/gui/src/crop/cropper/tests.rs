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
    CROPPER_BOUND, Cropper, CropperChanged, HANDLE_RING, Layout, MOTION, Picture, Zoom, handle_centre, handle_squares,
    picture_bounds,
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

fn open_record(record: ImageRecord, cx: &mut TestAppContext) -> (Entity<Cropper>, Scripted, &mut VisualTestContext) {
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
