use std::path::{Path, PathBuf};

use gpui_kit as gpui;
use gpui_kit::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};

use super::{Modal, test_modal, test_shell};
use crate::drawer::tests::is_open;
use crate::enhancements::options::testing::{add, click};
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

fn current(cx: &mut VisualTestContext) -> Option<PathBuf> {
    cx.update(|_, cx| files::current_path(cx))
}

fn scale(cx: &mut VisualTestContext) -> f32 {
    cx.update(|_, cx| views::views(cx).read(cx).get(Path::new(A)).scale)
}

fn press(key: &str, cx: &mut VisualTestContext) {
    test_press(key, cx);
    cx.run_until_parked();
}

/// Whether the shell's own focus has the keyboard, so the keys with no modifier are the canvas's.
fn shell_focused(cx: &mut VisualTestContext) -> bool {
    let shell = test_shell(cx);
    cx.update(|window, cx| shell.read(cx).focus.is_focused(window))
}

fn original_held(cx: &mut VisualTestContext) -> bool {
    let preview = super::test_preview(cx);
    cx.update(|_, cx| preview.read(cx).test_original_held())
}

fn key_down(keystroke: &Keystroke, cx: &mut VisualTestContext) {
    cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
    cx.run_until_parked();
}

fn key_up(keystroke: Keystroke, cx: &mut VisualTestContext) {
    cx.simulate_event(KeyUpEvent { keystroke });
    cx.run_until_parked();
}

fn backslash(cx: &mut VisualTestContext) -> Keystroke {
    cx.update(|_, cx| Keystroke::parse_with_os("\\", cx.platform_info().os).expect("a valid key"))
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

/// Tab reaches the preview comparison as one stop, and the arrows then move along it rather than through the images.
#[gpui::test]
fn the_arrows_move_along_the_preview_modes_once_tab_reaches_them(cx: &mut TestAppContext) {
    let cx = frame(cx);
    crate::drawer::tests::settle(cx);
    cx.update(|_, cx| settings::update(cx, |settings| settings.preview_mode = PreviewMode::Full));
    cx.run_until_parked();
    let on_modes = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.context_stack().iter().any(|context| context.contains("SegmentedControl")))
    };
    let mut stops = 0;
    while !on_modes(cx) {
        stops += 1;
        assert!(stops < 60, "Tab did not reach the preview modes");
        // A key first, as a real Tab is: the control tells the keyboard's focus from a click's by the last input.
        press("tab", cx);
    }

    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)), "Right changed the image from the preview modes");
    press("space", cx);
    assert_eq!(
        cx.update(|_, cx| settings::get(cx).preview_mode),
        PreviewMode::Side,
        "Right did not reach the next mode"
    );
}

#[gpui::test]
fn after_a_click_on_a_preview_mode_the_arrows_still_step_through_the_images(cx: &mut TestAppContext) {
    let cx = frame(cx);
    crate::drawer::tests::settle(cx);
    click("drawer-preview-mode-2", cx);
    assert_eq!(cx.update(|_, cx| settings::get(cx).preview_mode), PreviewMode::Split, "the click chose no mode");

    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)), "Right did nothing after the click");
}

#[gpui::test]
fn question_mark_lists_the_shortcuts_and_escape_gives_the_keys_back(cx: &mut TestAppContext) {
    let cx = frame(cx);

    press("?", cx);
    assert_eq!(test_modal(cx), Some(Modal::Shortcuts));
    assert!(cx.debug_bounds("shortcuts-card").is_some(), "the dialog is not drawn");

    // Behind the dialog, the canvas's keys do nothing.
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)), "Right reached the canvas behind the dialog");

    press("escape", cx);
    assert_eq!(test_modal(cx), None);
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)), "the keys did not come back once the dialog closed");

    press("secondary-/", cx);
    assert_eq!(test_modal(cx), Some(Modal::Shortcuts));
}

/// The dialog is wider than it was, so labels wrap rather than being cut off, and still fits the smallest window.
#[gpui::test]
fn the_shortcuts_dialog_fits_the_smallest_window(cx: &mut TestAppContext) {
    let cx = frame(cx);
    press("?", cx);
    let card = cx.debug_bounds("shortcuts-card").expect("the dialog is drawn");
    let window = cx.update(|window, _| window.viewport_size());
    assert_eq!(card.size.width, crate::shortcuts::WIDTH);
    assert!(
        card.size.width < window.width && card.size.height < window.height,
        "{card:?} overflows {window:?}"
    );
    assert!(
        card.origin.x >= gpui_kit::px(0.0) && card.origin.y >= gpui_kit::px(0.0),
        "{card:?} is off the window"
    );
}

#[gpui::test]
fn backslash_shows_the_original_while_it_is_held(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let keystroke = backslash(cx);

    key_down(&keystroke, cx);
    assert!(original_held(cx), "holding Backslash did not show the original");
    key_up(keystroke, cx);
    assert!(!original_held(cx), "letting Backslash go left the original up");
}

/// On a German Mac, Backslash is Option, Shift and 7, which macOS reports as `/` with Option, typing Backslash. Its
/// release is `/` with Option while the modifiers are still down, and a bare `7` once they are up: either lets the
/// original go.
#[gpui::test]
fn backslash_typed_with_option_shows_the_original_until_its_key_is_let_go(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let option = Modifiers { alt: true, ..Modifiers::default() };
    let down = Keystroke { key: "/".into(), key_char: Some("\\".into()), modifiers: option };

    key_down(&down, cx);
    assert!(original_held(cx), "Option, Shift and 7 did not show the original");
    key_up(Keystroke { key: "/".into(), key_char: Some("\\".into()), modifiers: option }, cx);
    assert!(!original_held(cx), "letting the keys go together left the original up");

    key_down(&down, cx);
    assert!(original_held(cx), "Option, Shift and 7 did not show the original again");
    key_up(Keystroke { key: "7".into(), key_char: Some("7".into()), modifiers: Modifiers::default() }, cx);
    assert!(!original_held(cx), "letting the 7 go after the modifiers left the original up");
}

/// Backslash let go in another application is never heard: the original goes when the window stops being active.
#[gpui::test]
fn the_original_goes_when_the_window_is_left_with_backslash_held(cx: &mut TestAppContext) {
    let cx = frame(cx);
    key_down(&backslash(cx), cx);
    assert!(original_held(cx));

    cx.deactivate_window();
    cx.run_until_parked();
    assert!(!original_held(cx), "the original stayed up after the window was left");
}

#[gpui::test]
fn the_original_goes_when_the_shell_loses_focus_with_backslash_held(cx: &mut TestAppContext) {
    let cx = frame(cx);
    key_down(&backslash(cx), cx);
    assert!(original_held(cx));

    let shell = test_shell(cx);
    cx.update(|window, cx| shell.read(cx).dialog_focus.clone().focus(window, cx));
    cx.run_until_parked();
    assert!(!original_held(cx), "the original stayed up after the shell's focus went");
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
    let before = is_open(cx);

    press("secondary-\\", cx);
    assert_ne!(is_open(cx), before, "the drawer did not change");
    press("secondary-\\", cx);
    assert_eq!(is_open(cx), before, "the drawer did not change back");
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
    assert_eq!(test_modal(cx), Some(Modal::Crop));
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
    assert!(!shell_focused(cx), "the row did not get the keyboard back");
    press("backspace", cx);
    assert_eq!(families(cx), [opai::Family::Denoise]);

    // The row that had the keyboard is gone, and the shell takes it back on its own: the keys work again.
    assert!(shell_focused(cx), "the shell did not take the keyboard back from the removed row");
    // With the shell's focus rather than a row's, Delete removes nothing.
    press("delete", cx);
    assert_eq!(families(cx), [opai::Family::Denoise]);
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)), "the keys did not work after the row was removed");
}

/// The digits reach the eighth row: Object Removal and the seven other enhancements.
#[gpui::test]
fn eight_opens_the_eighth_rows_options(cx: &mut TestAppContext) {
    let cx = frame(cx);
    for family in crate::settings::enhancements::ENHANCEMENTS.map(|entry| entry.family) {
        add(family, cx);
    }
    crate::enhancements::options::testing::apply_mask(A, cx);
    assert_eq!(families(cx).len(), 7);

    press("8", cx);
    assert!(cx.debug_bounds("row-options").is_some(), "8 did not open the eighth row's options");
}

/// Closing the image whose row has the keyboard gives it back to the shell, whose keys then work.
#[gpui::test]
fn closing_the_image_whose_row_has_the_keyboard_gives_it_back_to_the_shell(cx: &mut TestAppContext) {
    let cx = frame(cx);
    add(opai::Family::Denoise, cx);
    press("1", cx);
    press("escape", cx);
    assert!(!shell_focused(cx), "the row did not get the keyboard back");

    press("secondary-w", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)));
    assert!(shell_focused(cx), "the shell did not take the keyboard back from the closed image's row");
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(C)), "the keys did not work after the image closed");
}

/// A thumbnail clicked chooses its image and leaves the arrows the canvas's.
#[gpui::test]
fn after_a_click_on_a_thumbnail_the_arrows_still_step_through_the_images(cx: &mut TestAppContext) {
    let cx = frame(cx);
    // The drawer slides open as the images arrive.
    crate::drawer::tests::settle(cx);
    click("drawer-item-1", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)), "the click did not choose the image");
    assert!(shell_focused(cx), "the thumbnail kept the keyboard");

    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(C)), "Right did nothing after the click");
}

#[gpui::test]
fn after_a_click_on_the_autopilot_switch_the_keys_are_the_canvass(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let autopilot = |cx: &mut VisualTestContext| cx.update(|_, cx| settings::get(cx).autopilot);
    let before = autopilot(cx);
    click("autopilot-switch", cx);
    assert_eq!(autopilot(cx), !before, "the click did not flip the switch");

    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)), "Right did nothing after the click");
}

/// Clicks `target` on the zoom slider, then presses Right: the slider reads the arrows, so the press on it leaves it
/// the keyboard.
fn right_zooms_after_a_click_on(target: &'static str, cx: &mut TestAppContext) {
    let cx = frame(cx);
    crate::drawer::tests::settle(cx);
    click(target, cx);
    let before = scale(cx);

    press("right", cx);
    assert!(scale(cx) > before, "Right did not zoom in from the slider");
    assert_eq!(current(cx).as_deref(), Some(Path::new(A)), "Right changed the image from the slider");
}

#[gpui::test]
fn after_a_click_on_the_zoom_sliders_track_the_arrows_zoom_and_keep_the_image(cx: &mut TestAppContext) {
    right_zooms_after_a_click_on("drawer-zoom", cx);
}

/// The thumb stops its press from going further, so the slider takes the keyboard on the way down.
#[gpui::test]
fn after_a_click_on_the_zoom_sliders_thumb_the_arrows_zoom_and_keep_the_image(cx: &mut TestAppContext) {
    right_zooms_after_a_click_on("slider-thumb", cx);
}

/// A digit held down repeats without opening anything, as the 7 of a German Backslash does once Option and Shift are
/// let go.
#[gpui::test]
fn a_repeated_digit_opens_no_options(cx: &mut TestAppContext) {
    let cx = frame(cx);
    add(opai::Family::Denoise, cx);
    let keystroke = Keystroke { key: "1".into(), key_char: Some("1".into()), modifiers: Modifiers::default() };

    cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: true, prefer_character_input: false });
    cx.run_until_parked();
    assert!(cx.debug_bounds("row-options").is_none(), "a repeated 1 opened the row's options");

    key_down(&keystroke, cx);
    assert!(cx.debug_bounds("row-options").is_some(), "a pressed 1 did not open the row's options");
}

/// A row clicked keeps the keyboard once its panel closes, as one reached with Tab does: Delete then removes it. A row
/// hears keys of its own, so a press on it is not one the shell takes the keyboard back from.
#[gpui::test]
fn after_a_click_on_a_row_delete_removes_it(cx: &mut TestAppContext) {
    let cx = frame(cx);
    add(opai::Family::Denoise, cx);
    add(opai::Family::Upscale, cx);

    // Rows are named by their family's index in the Add enhancement menu, which is 6 for the upscale.
    click("enhancement-row-6", cx);
    assert!(cx.debug_bounds("row-options").is_some(), "the click did not open the row's options");
    click("enhancement-row-6", cx);
    assert!(cx.debug_bounds("row-options").is_none(), "a second click did not close the row's options");
    assert!(!shell_focused(cx), "the shell took the keyboard from the clicked row");

    press("delete", cx);
    assert_eq!(families(cx), [opai::Family::Denoise], "Delete did not remove the clicked row");
    assert!(shell_focused(cx), "the shell did not take the keyboard back from the removed row");
}

/// While the next image decodes, the canvas still shows the one before: the keyboard's zoom and pan leave it alone.
#[gpui::test]
fn zoom_and_pan_never_move_the_image_still_shown_while_the_next_decodes(cx: &mut TestAppContext) {
    let cx = frame(cx);
    let view_of = |path: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| views::views(cx).read(cx).get(Path::new(path)))
    };

    // B is current, but nothing for it has landed, so A is still on screen.
    press("right", cx);
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)));
    for key in ["secondary-=", "secondary-1", "z", "secondary-right", "secondary--"] {
        press(key, cx);
        assert_eq!(view_of(A, cx), views::View::FITTED, "{key} changed the image left behind");
    }
    press("secondary-0", cx);
    assert_eq!(view_of(A, cx), views::View::FITTED);
}

/// ⌘W with a menu open closes the menu too, rather than leaving it hanging from an image that has gone.
#[gpui::test]
fn closing_an_image_dismisses_an_open_menu(cx: &mut TestAppContext) {
    let cx = frame(cx);
    press("e", cx);
    assert!(cx.debug_bounds("add-enhancement-menu").is_some());
    press("secondary-w", cx);
    assert!(cx.debug_bounds("add-enhancement-menu").is_none(), "the Add enhancement menu stayed open");
    assert_eq!(current(cx).as_deref(), Some(Path::new(B)));

    click("navbar-file-options", cx);
    assert!(cx.debug_bounds("file-menu").is_some(), "the file menu did not open");
    press("secondary-w", cx);
    assert!(cx.debug_bounds("file-menu").is_none(), "the file menu stayed open");
    assert_eq!(current(cx).as_deref(), Some(Path::new(C)));
}
