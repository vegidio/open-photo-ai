//! What the location screen says and draws, in the shell's window.

use gpui_kit as gpui;
use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use opai::LocationError;

use super::{description, drive, format_free, free_line, title};
use crate::app::test_location_window;
use crate::setup::Setup;
use crate::setup::choosing::{Choosing, Why};
use crate::setup::location::Standing;
use crate::setup::location::scripted::{DEFAULT, Scripted, default_folder};

/// The window of a new user, with the location screen up.
fn window(
    cx: &mut TestAppContext,
) -> (Scripted, crate::images::backend::scripted::Scripted, Entity<Setup>, &mut VisualTestContext) {
    test_location_window(Standing::NotChosen, cx)
}

fn press(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

fn drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn screen(setup: &Entity<Setup>, cx: &mut VisualTestContext) -> Choosing {
    cx.update(|_, cx| setup.read(cx).choosing().expect("the location screen is up").clone())
}

#[gpui::test]
fn the_default_mark_and_the_way_back_to_it_are_never_both_shown(cx: &mut TestAppContext) {
    let (_, picker, _, cx) = window(cx);
    let shown =
        |cx: &mut VisualTestContext| (drawn("setup-location-default", cx), drawn("setup-location-use-default", cx));
    assert_eq!(shown(cx), (true, false));

    picker.pick_folder_next(Some("/Volumes/Big"));
    press("setup-location-browse", cx);
    assert_eq!(shown(cx), (false, true));

    press("setup-location-use-default", cx);
    assert_eq!(shown(cx), (true, false));
}

#[gpui::test]
fn escape_and_a_press_outside_leave_the_screen_up(cx: &mut TestAppContext) {
    let (_, _, setup, cx) = window(cx);
    let before = screen(&setup, cx);

    cx.simulate_keystrokes("escape");
    cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
    cx.run_until_parked();

    assert!(drawn("setup-overlay", cx));
    assert_eq!(screen(&setup, cx), before);
}

#[gpui::test]
fn the_controls_are_unavailable_while_busy(cx: &mut TestAppContext) {
    let (locations, picker, setup, cx) = window(cx);
    picker.pick_folder_next(Some("/Volumes/Big"));
    press("setup-location-browse", cx);
    // Continue leaves the screen waiting for a restart that a test never performs.
    locations.state().library_path.set(opai::LibraryPath::RestartNeeded);
    press("setup-location-continue", cx);
    assert!(screen(&setup, cx).busy);
    let before = screen(&setup, cx);

    picker.pick_folder_next(Some("/Volumes/Other"));
    for control in ["setup-location-browse", "setup-location-use-default", "setup-location-continue"] {
        press(control, cx);
    }

    assert_eq!(screen(&setup, cx), before);
    assert_eq!(picker.state().folders_opened.borrow().len(), 1, "Browse… opened the picker again");
    assert_eq!(locations.state().chosen.borrow().len(), 1, "Continue recorded again");
}

#[gpui::test]
fn a_long_path_stays_inside_its_field(cx: &mut TestAppContext) {
    let (_, picker, _, cx) = window(cx);
    let field = cx.debug_bounds("setup-location-field").unwrap();

    picker.pick_folder_next(Some(format!("/Volumes/{}", "a very long folder name/".repeat(20))));
    press("setup-location-browse", cx);

    let after = cx.debug_bounds("setup-location-field").unwrap();
    assert_eq!(after, field, "the field grew with the path");
    let path = cx.debug_bounds("setup-location-path").unwrap();
    assert!(
        path.right() <= after.right() && path.size.height < after.size.height,
        "the path is not one line in it"
    );
}

#[gpui::test]
fn a_message_takes_the_place_of_the_free_space(cx: &mut TestAppContext) {
    let (locations, picker, _, cx) = window(cx);
    locations.land_space(DEFAULT, Some(312_000_000_000));
    cx.run_until_parked();
    assert!(drawn("setup-location-free", cx));
    let card = cx.debug_bounds("setup-card").unwrap();

    *locations.state().refusal.borrow_mut() = Some(LocationError::NotAFolder { path: "/gone".into() });
    picker.pick_folder_next(Some("/gone"));
    press("setup-location-browse", cx);

    assert!(drawn("setup-location-message", cx) && !drawn("setup-location-free", cx));
    assert_eq!(cx.debug_bounds("setup-card").unwrap(), card, "the card changed size");
}

#[test]
fn the_figure_is_in_the_text_only_once_it_is_known() {
    for why in [Why::New, Why::Missing(Some("/Volumes/Photos".into())), Why::Missing(None)] {
        let choosing = Choosing::new(why.clone(), default_folder());

        let unknown = description(&choosing, None);
        let known = description(&choosing, Some(8_650_082));

        assert!(known.contains("about 9 MB"), "{why:?}: {known}");
        assert!(!unknown.contains("about") && !unknown.contains("MB"), "{why:?}: {unknown}");
    }
}

#[test]
fn a_missing_location_names_its_folder_where_it_is_known() {
    let text = |path: Option<&str>| {
        let choosing = Choosing::new(Why::Missing(path.map(Into::into)), default_folder());
        (title(&choosing), description(&choosing, None))
    };

    let (title, named) = text(Some("/Volumes/Photos"));
    assert_eq!(title, "Open Photo AI can't find its files");
    assert_eq!(
        named,
        "They are kept in /Volumes/Photos, which isn't available. Reconnect the drive and open the app again, or choose \
         where to download them again."
    );
    assert!(text(None).1.starts_with("The folder they are kept in isn't available. Reconnect the drive"));
}

#[test]
fn free_space_is_whole_gb_from_ten_and_one_decimal_below_and_for_tb() {
    for (bytes, text) in [
        (0, "0.0 GB"),
        (9_940_000_000, "9.9 GB"),
        (9_960_000_000, "10 GB"),
        (10_000_000_000, "10 GB"),
        (312_400_000_000, "312 GB"),
        (999_400_000_000, "999 GB"),
        (999_600_000_000, "1.0 TB"),
        (1_600_000_000_000, "1.6 TB"),
        (12_340_000_000_000, "12.3 TB"),
    ] {
        assert_eq!(format_free(bytes), text, "{bytes}");
    }
}

#[test]
fn the_drive_comes_first_where_there_is_one() {
    assert_eq!(free_line(Some('C'), 312_000_000_000), "C: · 312 GB free");
    assert_eq!(free_line(None, 312_000_000_000), "312 GB free");
    assert_eq!(drive("/Volumes/Photos".as_ref()), None);
    if cfg!(windows) {
        assert_eq!(drive(r"D:\Photos".as_ref()), Some('D'));
        assert_eq!(drive(r"\\server\share".as_ref()), None);
    }
}
