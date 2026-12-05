use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use gpui_kit as gpui;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, point, px};

use super::{Modal, Shell};
use crate::images::crop::Crop;
use crate::images::crop::tests::crop;
use crate::images::framings::{self, Reframed};
use crate::images::{files, test_admit, test_record};

const A: &str = "/photos/a.jpg";

/// The window, set up, with `/photos/a.jpg` (4000 × 3000) open.
fn frame(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_, cx) = super::test_frame(cx);
    cx.update(|window, _| window.activate_window());
    test_admit(vec![test_record(A, 4000, 3000)], cx);
    cx
}

fn shell(cx: &mut VisualTestContext) -> gpui_kit::Entity<Shell> {
    cx.update(|window, cx| {
        let root = gpui_kit::base::Root::read(window, cx).view().clone();
        root.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"))
    })
}

fn modal(cx: &mut VisualTestContext) -> Option<Modal> {
    let shell = shell(cx);
    cx.update(|_, cx| shell.read(cx).modal(cx))
}

fn open(cx: &mut VisualTestContext) {
    cx.update(|_, cx| crate::crop::open(Path::new(A), cx));
    cx.run_until_parked();
}

fn up(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("crop-overlay").is_some()
}

fn press(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

fn framing(cx: &mut VisualTestContext) -> Option<Crop> {
    cx.update(|_, cx| framings::get(Path::new(A), cx))
}

fn set_framing(framing: Option<Crop>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| framings::set(Path::new(A), framing, cx));
    cx.run_until_parked();
}

/// Counts every `Reframed` from now on.
fn count_reframed(cx: &mut VisualTestContext) -> Rc<Cell<usize>> {
    let count = Rc::new(Cell::new(0));
    let counting = count.clone();
    cx.update(|_, cx| {
        cx.subscribe(&framings::framings(cx), move |_, _: &Reframed, _| counting.set(counting.get() + 1))
            .detach();
    });
    count
}

fn cropper(cx: &mut VisualTestContext) -> gpui_kit::Entity<crate::crop::cropper::Cropper> {
    let dialog = super::test_crop_dialog(cx).expect("the dialog is open");
    cx.update(|_, cx| dialog.read(cx).cropper().clone())
}

// 4.1

#[gpui::test]
fn opening_over_a_framed_image_seeds_the_cropper_with_its_framing(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let recorded = crop(120, 80, 2000, 1500, -12_000, false, true);
    set_framing(Some(recorded), cx);

    open(cx);

    assert_eq!(modal(cx), Some(Modal::Crop));
    let cropper = cropper(cx);
    assert_eq!(cx.update(|_, cx| cropper.read(cx).crop()), Some(recorded));
    assert_eq!(cx.update(|_, cx| cropper.read(cx).fine_rotation()), -12.0);
    let dialog = super::test_crop_dialog(cx).unwrap();
    assert_eq!(cx.update(|_, cx| dialog.read(cx).shown_rotation(cx)), -12.0, "the slider is not seeded");
}

#[gpui::test]
fn the_dialog_does_not_open_over_settings_and_settings_does_not_open_over_it(cx: &mut TestAppContext) {
    let cx = frame(cx);
    press("navbar-settings", cx);
    open(cx);
    assert!(!up(cx), "the dialog opened over Settings");
    assert_eq!(modal(cx), Some(Modal::Settings));
    press("settings-cancel", cx);

    open(cx);
    let shell = shell(cx);
    let navbar = cx.update(|_, cx| shell.read(cx).navbar.clone());
    cx.update(|_, cx| navbar.update(cx, |_, cx| cx.emit(crate::navbar::OpenSettings)));
    cx.run_until_parked();
    assert!(up(cx), "Settings took the dialog down");
    assert_eq!(modal(cx), Some(Modal::Crop));
    assert!(cx.debug_bounds("settings-overlay").is_none(), "Settings opened over the dialog");
}

#[gpui::test]
fn the_dialog_does_not_open_for_an_image_it_cannot_frame(cx: &mut TestAppContext) {
    let (_, cx) = super::test_frame(cx);
    let mut unmeasured = test_record(A, 4000, 3000);
    unmeasured.dimensions = None;
    test_admit(vec![unmeasured], cx);
    open(cx);
    assert!(!up(cx));
    cx.update(|_, cx| crate::crop::open(Path::new("/photos/not-open.jpg"), cx));
    cx.run_until_parked();
    assert!(!up(cx));
}

#[gpui::test]
fn closing_the_image_closes_the_dialog_with_nothing_recorded(cx: &mut TestAppContext) {
    let cx = frame(cx);
    open(cx);
    press("crop-rotate", cx);

    cx.update(|_, cx| {
        files::files(cx).update(cx, |files, cx| {
            files.close(Path::new(A));
            cx.notify();
        })
    });
    cx.run_until_parked();

    assert!(!up(cx), "the dialog stayed up over a closed image");
    assert_eq!(modal(cx), None);
    assert_eq!(framing(cx), None);
}

// 4.2

#[gpui::test]
fn escape_the_close_control_and_cancel_leave_the_framing_as_it_was(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let recorded = crop(10, 10, 3000, 2000, 0, false, false);
    set_framing(Some(recorded), cx);
    let reframed = count_reframed(cx);

    for way_out in ["escape", "crop-close", "crop-cancel"] {
        open(cx);
        press("crop-rotate", cx);
        press("crop-ratio-16:9:unmarked", cx);
        match way_out {
            "escape" => {
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }
            selector => press(selector, cx),
        }
        assert!(!up(cx), "{way_out} left the dialog up");
        assert_eq!(framing(cx), Some(recorded), "{way_out} wrote the framing");
    }
    assert_eq!(reframed.get(), 0);
}

#[gpui::test]
fn a_backdrop_press_leaves_the_dialog_up(cx: &mut TestAppContext) {
    let cx = frame(cx);
    open(cx);
    cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
    cx.run_until_parked();
    assert!(up(cx), "a press on the backdrop closed the dialog");
}

#[gpui::test]
fn applying_a_new_rectangle_reframes_once_and_the_navbar_reports_it(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let reframed = count_reframed(cx);
    open(cx);
    let cropper = cropper(cx);
    cx.update(|_, cx| {
        cropper.update(cx, |cropper, cx| {
            cropper.set_width(1200, cx);
            cropper.set_height(800, cx);
        })
    });
    cx.run_until_parked();

    press("crop-apply", cx);

    assert!(!up(cx), "Apply left the dialog up");
    assert_eq!(reframed.get(), 1);
    assert_eq!(framing(cx), Some(crop(0, 0, 1200, 800, 0, false, false)));
    // The navbar compares three sizes, the framed one among them, once an image is framed.
    let trigger = cx.debug_bounds("navbar-dimensions").expect("the navbar reports dimensions");
    cx.simulate_mouse_move(trigger.center(), None, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("navbar-dimensions-cropped").is_some(), "the navbar does not report the framing");
}

#[gpui::test]
fn applying_without_a_change_reframes_nothing(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let reframed = count_reframed(cx);
    open(cx);
    press("crop-apply", cx);
    assert_eq!((reframed.get(), framing(cx)), (0, None), "an untouched unframed image was framed");

    // Framed with a turn and a mirror, so the seed has to split the turn back and keep the rectangle exactly.
    let recorded = crop(37, 41, 2111, 1333, -45_000, true, false);
    set_framing(Some(recorded), cx);
    let reframed = count_reframed(cx);
    open(cx);
    press("crop-apply", cx);
    assert_eq!((reframed.get(), framing(cx)), (0, Some(recorded)), "an untouched framed image was reframed");
}

#[gpui::test]
fn applying_an_unchanged_framing_sends_nothing(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let recording = crate::test_log::Recording::start();
    open(cx);
    press("crop-apply", cx);

    set_framing(Some(crop(37, 41, 2111, 1333, -45_000, true, false)), cx);
    open(cx);
    press("crop-apply", cx);

    assert!(recording.recorded().sent("crop_applied").is_empty(), "{:#?}", recording.recorded().events);
}

#[gpui::test]
fn applying_a_mirror_sends_what_the_framing_does_and_not_where(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let recording = crate::test_log::Recording::start();
    open(cx);
    press("crop-flip-horizontal", cx);
    press("crop-apply", cx);

    let sent = recording.recorded().sent("crop_applied");
    let [applied] = sent.as_slice() else { panic!("{sent:#?}") };
    let mut fields: Vec<_> = applied.fields.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    fields.sort();
    assert_eq!(
        fields,
        [("flipped", "true"), ("has_ratio", "false"), ("message", "crop_applied"), ("rotated", "false")]
    );
}

#[gpui::test]
fn reset_then_apply_records_no_framing(cx: &mut TestAppContext) {
    let cx = frame(cx);
    set_framing(Some(crop(100, 100, 1000, 1000, 30_000, true, true)), cx);
    open(cx);
    press("crop-reset", cx);
    press("crop-apply", cx);
    assert_eq!(framing(cx), None);
}

// 4.3

#[gpui::test]
fn the_miniatures_button_is_drawn_only_with_an_image_and_opens_the_dialog_on_it(cx: &mut TestAppContext) {
    let (scripted, cx) = super::test_frame(cx);
    assert!(cx.debug_bounds("sidebar-crop").is_none(), "the button is drawn with nothing open");

    test_admit(vec![test_record(A, 4000, 3000)], cx);
    // The miniature is drawn once its rendition lands.
    scripted.land(&test_record(A, 4000, 3000).identity.unwrap(), Some((4000, 3000)));
    cx.run_until_parked();
    let button = cx.debug_bounds("sidebar-crop").expect("the button is not drawn with an image");
    let area = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
    assert!(button.right() <= px(1280.0) - px(12.0) + px(0.5), "the button is not inset 12px from the right");
    assert!(button.size.width == px(32.0) && button.size.height == px(32.0), "{button:?} is not icon-sm");
    assert!(area.size.width > px(0.0));

    press("sidebar-crop", cx);
    assert_eq!(modal(cx), Some(Modal::Crop));
    let dialog = super::test_crop_dialog(cx).expect("the dialog is open");
    assert_eq!(cx.update(|_, cx| dialog.read(cx).path().to_path_buf()), Path::new(A));
}
