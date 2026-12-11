use std::path::{Path, PathBuf};

use gpui_kit as gpui;
use gpui_kit::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};

use super::{Modal, Shell};
use crate::images::{files, test_admit, test_record, views};
use crate::preview::PreviewMode;
use crate::settings;
use crate::ui::test_press;

const A: &str = "/photos/a.jpg";
const B: &str = "/photos/b.jpg";
const C: &str = "/photos/c.jpg";

/// The window, set up, with three wide photographs open and the first one shown.
fn frame(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (scripted, cx) = super::test_frame(cx);
    cx.update(|window, _| window.activate_window());
    let records = [A, B, C].map(|path| test_record(path, 3000, 1000));
    let first = records[0].identity.clone().expect("the record has an identity");
    test_admit(records.to_vec(), cx);
    scripted.land(&first, Some((1024, 341)));
    cx.run_until_parked();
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

fn current(cx: &mut VisualTestContext) -> Option<PathBuf> {
    cx.update(|_, cx| files::files(cx).read(cx).current().map(|record| record.path.clone()))
}

fn scale(cx: &mut VisualTestContext) -> f32 {
    cx.update(|_, cx| views::views(cx).read(cx).get(Path::new(A)).scale)
}

fn press(key: &str, cx: &mut VisualTestContext) {
    test_press(key, cx);
    cx.run_until_parked();
}

#[gpui::test]
fn the_platform_key_zooms_the_canvas_in_out_to_fit_and_to_actual_pixels(cx: &mut TestAppContext) {
    let cx = frame(cx);
    assert_eq!(scale(cx), 1.0);

    press("secondary-=", cx);
    assert_eq!(scale(cx), 1.5, "zoom in steps as the drawer's + does");
    press("secondary--", cx);
    assert_eq!(scale(cx), 1.0, "zoom out steps as the drawer's - does");

    // Side by Side: each pane is 509 wide, which a 3000-pixel-wide photograph is fitted to.
    press("secondary-1", cx);
    let device = cx.update(|window, _| window.scale_factor());
    let expected = views::clamp_scale(3000.0 / (509.0 * device));
    assert!((scale(cx) - expected).abs() < 0.01, "actual pixels is {}, expected {expected}", scale(cx));

    press("secondary-0", cx);
    assert_eq!(scale(cx), 1.0, "fit to window");
}

#[gpui::test]
fn z_switches_between_fitted_and_actual_pixels(cx: &mut TestAppContext) {
    let cx = frame(cx);

    press("z", cx);
    assert!(scale(cx) > 1.0, "Z did not zoom a fitted photograph to actual pixels");
    press("z", cx);
    assert_eq!(scale(cx), 1.0, "Z did not fit a magnified photograph");
}

#[gpui::test]
fn left_and_right_step_through_the_open_images_and_stop_at_either_end(cx: &mut TestAppContext) {
    let cx = frame(cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)));

    press("left", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)), "Left wrapped round");
    press("right", cx);
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(C)));
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(C)), "Right wrapped round");
    press("left", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)));
}

/// An arrow is the divider's while it has focus: it moves the divider, and the image stays.
#[gpui::test]
fn an_arrow_on_a_focused_control_is_the_controls(cx: &mut TestAppContext) {
    let cx = frame(cx);
    cx.update(|_, cx| settings::update(cx, |settings| settings.preview_mode = PreviewMode::Split));
    cx.run_until_parked();
    let handle = cx.debug_bounds("preview-divider-handle").expect("the divider is drawn");
    cx.simulate_click(handle.center(), Modifiers::default());
    cx.run_until_parked();
    let preview = super::test_preview(cx);
    let before = cx.update(|_, cx| preview.read(cx).test_divider());

    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)), "Right changed the image from the divider");
    assert!(cx.update(|_, cx| preview.read(cx).test_divider()) > before, "Right did not move the divider");
}

#[gpui::test]
fn question_mark_lists_the_shortcuts_and_escape_gives_the_keys_back(cx: &mut TestAppContext) {
    let cx = frame(cx);

    press("?", cx);
    assert_eq!(modal(cx), Some(Modal::Shortcuts));
    assert!(cx.debug_bounds("shortcuts-card").is_some(), "the dialog is not drawn");

    // Behind the dialog, the canvas's keys do nothing.
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)), "Right reached the canvas behind the dialog");

    press("escape", cx);
    assert_eq!(modal(cx), None);
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)), "the keys did not come back once the dialog closed");

    press("secondary-/", cx);
    assert_eq!(modal(cx), Some(Modal::Shortcuts));
}

#[gpui::test]
fn backslash_shows_the_original_while_it_is_held(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let preview = super::test_preview(cx);
    let keystroke = cx.update(|_, cx| Keystroke::parse_with_os("\\", cx.platform_info().os).expect("a valid key"));

    cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| preview.read(cx).test_original_held()),
        "holding Backslash did not show the original"
    );

    cx.simulate_event(KeyUpEvent { keystroke });
    cx.run_until_parked();
    assert!(
        !cx.update(|_, cx| preview.read(cx).test_original_held()),
        "letting Backslash go left the original up"
    );
}

#[gpui::test]
fn the_platform_key_with_w_closes_the_current_image_and_with_shift_every_image(cx: &mut TestAppContext) {
    let cx = frame(cx);

    press("secondary-w", cx);
    let open = cx.update(|_, cx| files::files(cx).read(cx).records().len());
    assert_eq!(open, 2);

    press("secondary-shift-w", cx);
    assert!(!cx.update(|_, cx| files::files(cx).read(cx).has_images()));
}

fn mode(cx: &mut VisualTestContext) -> PreviewMode {
    cx.update(|_, cx| settings::get(cx).preview_mode)
}

#[gpui::test]
fn v_steps_through_the_comparisons_and_back_to_the_first(cx: &mut TestAppContext) {
    let cx = frame(cx);
    cx.update(|_, cx| settings::update(cx, |settings| settings.preview_mode = PreviewMode::Full));
    cx.run_until_parked();

    press("v", cx);
    assert_eq!(mode(cx), PreviewMode::Side);
    press("v", cx);
    assert_eq!(mode(cx), PreviewMode::Split);
    press("v", cx);
    assert_eq!(mode(cx), PreviewMode::Full);
}

#[gpui::test]
fn v_with_no_image_open_changes_nothing(cx: &mut TestAppContext) {
    let (_, cx) = super::test_frame(cx);
    let before = mode(cx);
    press("v", cx);
    assert_eq!(mode(cx), before);
}

#[gpui::test]
fn e_opens_the_add_enhancement_menu_with_the_keyboard_in_it(cx: &mut TestAppContext) {
    let cx = frame(cx);
    assert!(cx.debug_bounds("add-enhancement-menu").is_none());

    press("e", cx);
    assert!(cx.debug_bounds("add-enhancement-menu").is_some(), "E did not open the menu");

    // The keyboard is in the menu: Down highlights Object Removal, the next Down Denoise, and Enter adds it.
    press("down", cx);
    press("down", cx);
    press("enter", cx);
    assert!(cx.debug_bounds("add-enhancement-menu").is_none(), "Enter did not choose");
    let added = cx.update(|_, cx| crate::enhancements::enhancements(cx).read(cx).get(Path::new(A)).len());
    assert_eq!(added, 1, "Enter in the menu added nothing");
}

#[gpui::test]
fn e_with_no_image_open_opens_nothing(cx: &mut TestAppContext) {
    let (_, cx) = super::test_frame(cx);
    press("e", cx);
    assert!(cx.debug_bounds("add-enhancement-menu").is_none());
}

fn add(family: opai::Family, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let record = test_record(A, 3000, 1000);
        let enhancement =
            crate::enhancements::new_enhancement(family, &record, &settings::Settings::default()).expect("buildable");
        crate::enhancements::update(cx, |list| list.add(Path::new(A), enhancement).expect("added"));
    });
    cx.run_until_parked();
}

fn families(cx: &mut VisualTestContext) -> Vec<opai::Family> {
    cx.update(|_, cx| {
        crate::enhancements::enhancements(cx)
            .read(cx)
            .get(Path::new(A))
            .iter()
            .map(|entry| entry.family)
            .collect()
    })
}

#[gpui::test]
fn the_platform_key_with_backslash_folds_and_unfolds_the_drawer(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let open =
        |cx: &mut VisualTestContext| cx.update(|_, cx| crate::drawer::state::drawer_state(cx).read(cx).is_open());
    let before = open(cx);

    press("secondary-\\", cx);
    assert_ne!(open(cx), before, "the drawer did not change");
    press("secondary-\\", cx);
    assert_eq!(open(cx), before, "the drawer did not change back");
}

#[gpui::test]
fn the_platform_key_with_an_arrow_pans_a_magnified_photograph_that_way(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let view = |cx: &mut VisualTestContext| cx.update(|_, cx| views::views(cx).read(cx).get(Path::new(A)));

    press("secondary-right", cx);
    assert_eq!(view(cx), views::View::FITTED, "a fitted photograph moved");

    press("secondary-1", cx);
    let centre = view(cx).centre;
    press("secondary-right", cx);
    assert!(
        view(cx).centre.x > centre.x,
        "the view did not move right: {:?} from {centre:?}",
        view(cx).centre
    );
    press("secondary-left", cx);
    press("secondary-left", cx);
    assert!(view(cx).centre.x < centre.x, "the view did not move left");
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)), "an arrow with the platform key changed the image");
}

#[gpui::test]
fn a_turns_autopilot_on_and_off(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let autopilot = |cx: &mut VisualTestContext| cx.update(|_, cx| settings::get(cx).autopilot);
    let before = autopilot(cx);

    press("a", cx);
    assert_eq!(autopilot(cx), !before);
    press("a", cx);
    assert_eq!(autopilot(cx), before);
}

#[gpui::test]
fn c_opens_crop_and_rotate_on_the_current_image(cx: &mut TestAppContext) {
    let cx = frame(cx);
    press("c", cx);
    assert_eq!(modal(cx), Some(Modal::Crop));
}

#[gpui::test]
fn a_digit_opens_that_rows_options_and_delete_on_the_row_removes_it(cx: &mut TestAppContext) {
    let cx = frame(cx);
    add(opai::Family::Denoise, cx);
    add(opai::Family::Upscale, cx);

    press("3", cx);
    assert!(cx.debug_bounds("row-options").is_none(), "a digit past the end of the list opened something");

    press("2", cx);
    assert!(cx.debug_bounds("row-options").is_some(), "2 did not open the second row's options");

    // Escape gives the keyboard back to the row, where Backspace removes it.
    press("escape", cx);
    assert!(cx.debug_bounds("row-options").is_none());
    press("backspace", cx);
    assert_eq!(families(cx), [opai::Family::Denoise]);

    // With the shell's focus rather than a row's, Delete removes nothing.
    let shell = shell(cx);
    cx.update(|window, cx| shell.read(cx).focus.clone().focus(window, cx));
    press("delete", cx);
    assert_eq!(families(cx), [opai::Family::Denoise]);
}
