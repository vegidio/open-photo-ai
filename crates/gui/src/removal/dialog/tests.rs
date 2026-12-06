//! The Object Removal dialog's GPUI tests: the canvas's strokes, zoom and pan (2.1), the dialog's controls and what
//! Apply and Cancel write (2.2), undo and redo (2.3), and the shell's wiring (2.4).

use std::path::Path;

use gpui_kit as gpui;
use gpui_kit::{
    Bounds, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, Pixels, Point, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, point, px,
};
use opai::Mask;

use super::{RemovalDialog, bindings, undo_hint};
use crate::images::backend::scripted::Scripted;
use crate::images::crop::Crop;
use crate::images::crop::tests::crop;
use crate::images::{files, framings, test_admit, test_record};
use crate::removal::canvas::RemovalCanvas;
use crate::removal::prefs::{Colour, RemovalPrefs};
use crate::removal::{Mode, Tool, store};

const A: &str = "/photos/a.jpg";

/// The window with a 1200×800 photograph open, framed by `framing`, and the dialog up over it.
fn open(framing: Option<Crop>, cx: &mut TestAppContext) -> (Entity<RemovalDialog>, &mut VisualTestContext) {
    let (_, dialog, cx) = open_scripted(framing, cx);
    (dialog, cx)
}

/// [`open`], with the scripted backend that answers its preparation and selections.
fn open_scripted(
    framing: Option<Crop>,
    cx: &mut TestAppContext,
) -> (Scripted, Entity<RemovalDialog>, &mut VisualTestContext) {
    let (scripted, cx) = crate::app::test_frame(cx);
    // Focus and blur are reported only in an active window.
    cx.update(|window, cx| {
        window.activate_window();
        super::init(cx);
    });
    test_admit(vec![test_record(A, 1200, 800)], cx);
    if framing.is_some() {
        cx.update(|_, cx| framings::set(Path::new(A), framing, cx));
    }
    let dialog = reopen(cx).expect("the dialog opened");
    (scripted, dialog, cx)
}

/// Asks for the dialog over A again, and answers it if it opened.
fn reopen(cx: &mut VisualTestContext) -> Option<Entity<RemovalDialog>> {
    cx.update(|_, cx| crate::removal::open(Path::new(A), cx));
    cx.run_until_parked();
    // A frame, so the canvas has measured its pane.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    crate::app::test_removal_dialog(cx)
}

fn canvas(dialog: &Entity<RemovalDialog>, cx: &mut VisualTestContext) -> Entity<RemovalCanvas> {
    cx.update(|_, cx| dialog.read(cx).canvas().clone())
}

fn mask(dialog: &Entity<RemovalDialog>, cx: &mut VisualTestContext) -> Mask {
    let canvas = canvas(dialog, cx);
    cx.update(|_, cx| canvas.read(cx).mask().clone())
}

fn plate(dialog: &Entity<RemovalDialog>, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    let canvas = canvas(dialog, cx);
    cx.update(|_, cx| canvas.read(cx).layout().expect("the canvas was laid out").plate())
}

/// A left-button drag from `from` to `to`, in steps of 10px.
fn drag(from: Point<Pixels>, to: Point<Pixels>, button: MouseButton, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(from, None, Modifiers::default());
    cx.simulate_mouse_down(from, button, Modifiers::default());
    let steps = (f32::from((to.x - from.x).abs().max((to.y - from.y).abs())) / 10.0).ceil().max(1.0) as usize;
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let at = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        cx.simulate_mouse_move(at, Some(button), Modifiers::default());
    }
    cx.simulate_mouse_up(to, button, Modifiers::default());
    cx.run_until_parked();
}

/// A horizontal stroke across the middle of the photograph as drawn, `offset` pixels below its centre.
fn stroke(dialog: &Entity<RemovalDialog>, offset: f32, cx: &mut VisualTestContext) {
    let plate = plate(dialog, cx);
    let centre = plate.center();
    let y = centre.y + px(offset);
    drag(point(centre.x - px(120.0), y), point(centre.x + px(120.0), y), MouseButton::Left, cx);
}

/// Presses Space, or lets it go, as the keyboard sends it.
fn space(down: bool, cx: &mut VisualTestContext) {
    let keystroke = Keystroke::parse("space").expect("space is a keystroke");
    if down {
        cx.simulate_event(KeyDownEvent { keystroke, is_held: false, prefer_character_input: false });
    } else {
        cx.simulate_event(KeyUpEvent { keystroke });
    }
    cx.run_until_parked();
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

fn up(cx: &mut VisualTestContext) -> bool {
    crate::app::test_removal_dialog(cx).is_some()
}

fn stored(cx: &mut VisualTestContext) -> Option<Mask> {
    cx.update(|_, cx| store::get(Path::new(A), cx).map(|kept| (*kept.mask).clone()))
}

fn covered_at(mask: &Mask, (x, y): (f64, f64)) -> bool {
    let (x, y) = (x.floor(), y.floor());
    x >= 0.0
        && y >= 0.0
        && (x as u32) < mask.width()
        && (y as u32) < mask.height()
        && mask.coverage().get_pixel(x as u32, y as u32).0[0] >= 128
}

// ── 2.1: the canvas ─────────────────────────────────────────────────────────────────────────────────────────────────

#[gpui::test]
fn a_stroke_covers_the_photograph_pixels_under_it_on_a_turned_and_mirrored_framing(cx: &mut TestAppContext) {
    let framed = crop(150, 100, 1000, 700, 30_000, true, false);
    let (dialog, cx) = open(Some(framed), cx);
    let canvas = canvas(&dialog, cx);
    let (layout, framing) = cx.update(|_, cx| {
        let canvas = canvas.read(cx);
        (canvas.layout().unwrap(), canvas.framing())
    });

    stroke(&dialog, 0.0, cx);

    let mask = mask(&dialog, cx);
    assert_eq!((mask.width(), mask.height()), (1200, 800), "the mask is not in the photograph's own pixels");
    let centre = layout.plate().center();
    for dx in [-100.0, -50.0, 0.0, 50.0, 100.0] {
        let on = point(centre.x + px(dx), centre.y);
        let photo = framing.to_photo(layout.to_framed(on));
        assert!(covered_at(&mask, photo), "the photograph under the stroke at {dx} is not covered ({photo:?})");
        // 40px brush: 60px off the line is well clear of it.
        let off = point(centre.x + px(dx), centre.y + px(60.0));
        let photo = framing.to_photo(layout.to_framed(off));
        assert!(!covered_at(&mask, photo), "the photograph 60px off the stroke is covered ({photo:?})");
    }
}

#[gpui::test]
fn zooming_and_panning_leave_the_mask_unchanged(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    stroke(&dialog, 0.0, cx);
    let before = mask(&dialog, cx);
    let canvas = canvas(&dialog, cx);
    let centre = plate(&dialog, cx).center();

    for _ in 0..10 {
        cx.simulate_event(ScrollEvent {
            position: centre,
            delta: ScrollDelta::Pixels(point(px(0.0), px(3.0))),
            ..Default::default()
        });
    }
    cx.run_until_parked();
    let zoomed = cx.update(|_, cx| canvas.read(cx).view());
    assert!(zoomed.scale > 1.4, "the wheel did not zoom: {zoomed:?}");

    // The Space key itself, as the keyboard sends it, with the dialog's body holding the focus it takes on opening.
    space(true, cx);
    drag(centre, point(centre.x + px(80.0), centre.y + px(40.0)), MouseButton::Left, cx);
    space(false, cx);
    let panned = cx.update(|_, cx| canvas.read(cx).view());
    assert_ne!(panned.centre, zoomed.centre, "a drag with Space held did not pan");

    assert_eq!(mask(&dialog, cx), before, "zooming or panning changed the mask");
}

#[gpui::test]
fn a_middle_drag_pans_and_paints_nothing(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let canvas = canvas(&dialog, cx);
    let centre = plate(&dialog, cx).center();
    cx.update(|_, cx| {
        canvas.update(cx, |canvas, cx| {
            for _ in 0..10 {
                canvas.zoom_by(1.0, centre, cx);
            }
        })
    });
    let before = cx.update(|_, cx| canvas.read(cx).view());

    drag(centre, point(centre.x + px(100.0), centre.y), MouseButton::Middle, cx);

    assert!(mask(&dialog, cx).is_empty(), "a middle drag painted");
    assert_ne!(cx.update(|_, cx| canvas.read(cx).view()).centre, before.centre, "a middle drag did not pan");
}

#[gpui::test]
fn the_brush_is_the_same_size_on_screen_when_zoomed(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let canvas = canvas(&dialog, cx);
    let fitted = cx.update(|_, cx| canvas.read(cx).layout().unwrap().screen_per_photo());
    let centre = plate(&dialog, cx).center();
    cx.update(|_, cx| {
        canvas.update(cx, |canvas, cx| {
            for _ in 0..20 {
                canvas.zoom_by(1.0, centre, cx);
            }
        })
    });
    let zoomed = cx.update(|_, cx| canvas.read(cx).layout().unwrap().screen_per_photo());
    assert!((zoomed / fitted - 2.0).abs() < 1e-3, "twenty steps did not double the magnification");

    stroke(&dialog, 0.0, cx);

    // The stroke's width across, in photograph pixels: 40 screen pixels at twice the fitted magnification.
    let mask = mask(&dialog, cx);
    let column = mask.width() / 2;
    let across = (0..mask.height()).filter(|y| mask.coverage().get_pixel(column, *y).0[0] >= 128).count() as f64;
    let expected = 40.0 / zoomed;
    assert!((across - expected).abs() <= 1.5, "{across} photograph pixels across, expected {expected}");
}

// ── 2.2: the dialog ─────────────────────────────────────────────────────────────────────────────────────────────────

#[gpui::test]
fn apply_records_the_mask(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    stroke(&dialog, 0.0, cx);
    let painted = mask(&dialog, cx);

    click("removal-apply:enabled", cx);

    assert!(!up(cx), "Apply did not close the dialog");
    assert_eq!(stored(cx), Some(painted), "Apply did not record the painted mask");
    assert!(cx.update(|_, cx| crate::enhancements::enhancements(cx).read(cx).get(Path::new(A)).is_empty()));
}

#[gpui::test]
fn cancel_after_clear_and_paint_leaves_the_stored_mask_as_it_was(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    stroke(&dialog, 0.0, cx);
    click("removal-apply:enabled", cx);
    let recorded = stored(cx).expect("a mask was applied");

    let dialog = reopen(cx).expect("the dialog reopened");
    assert_eq!(mask(&dialog, cx), recorded, "the dialog did not open on the image's mask");
    click("removal-clear:enabled", cx);
    assert!(mask(&dialog, cx).is_empty());
    stroke(&dialog, 100.0, cx);
    click("removal-cancel", cx);

    assert!(!up(cx));
    assert_eq!(stored(cx).as_ref(), Some(&recorded), "Cancel changed the stored mask");

    // Escape too.
    let dialog = reopen(cx).expect("the dialog reopened");
    click("removal-clear:enabled", cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!up(cx), "Escape did not close the dialog");
    drop(dialog);
    assert_eq!(stored(cx), Some(recorded), "Escape changed the stored mask");
}

#[gpui::test]
fn apply_then_an_edit_then_removing_the_row_sends_one_added_and_one_removed(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let recording = crate::test_log::Recording::start();
    stroke(&dialog, 0.0, cx);
    click("removal-apply:enabled", cx);

    // An edit applied again is not an addition.
    let dialog = reopen(cx).expect("the dialog reopened");
    stroke(&dialog, 100.0, cx);
    click("removal-apply:enabled", cx);
    assert!(stored(cx).is_some());

    let row = cx.debug_bounds("removal-row").expect("the row is drawn").center();
    cx.simulate_mouse_move(row, None, Modifiers::default());
    cx.run_until_parked();
    click("removal-remove", cx);
    assert!(stored(cx).is_none(), "the row's ✕ did not discard the mask");

    let recorded = recording.recorded();
    let added = recorded.sent("enhancement_added");
    let [added] = added.as_slice() else { panic!("not one enhancement_added: {added:#?}") };
    assert_eq!(added.field("family"), Some("object_removal"));
    assert_eq!(added.field("source"), Some("manual"));
    let removed = recorded.sent("enhancement_removed");
    let [removed] = removed.as_slice() else { panic!("not one enhancement_removed: {removed:#?}") };
    assert_eq!(removed.field("family"), Some("object_removal"));
}

#[gpui::test]
fn cancel_sends_nothing(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let recording = crate::test_log::Recording::start();
    stroke(&dialog, 0.0, cx);

    click("removal-cancel", cx);

    assert!(!up(cx));
    let names = recording.recorded().sent_names();
    assert!(
        !names.iter().any(|name| name.starts_with("enhancement_")),
        "Cancel sent an enhancement event: {names:?}"
    );
}

#[gpui::test]
fn an_empty_mask_makes_apply_and_clear_unavailable(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    assert!(cx.debug_bounds("removal-apply:disabled").is_some());
    assert!(cx.debug_bounds("removal-clear:disabled").is_some());
    click("removal-apply:disabled", cx);
    assert!(up(cx), "Apply on an empty mask closed the dialog");
    assert_eq!(stored(cx), None);

    stroke(&dialog, 0.0, cx);
    assert!(cx.debug_bounds("removal-apply:enabled").is_some(), "a painted mask left Apply unavailable");
    assert!(cx.debug_bounds("removal-clear:enabled").is_some());
}

#[gpui::test]
fn a_typed_opacity_of_150_becomes_100(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let input = cx.update(|_, cx| dialog.read(cx).opacity.clone());
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        window.draw(cx).clear(cx);
    });
    cx.simulate_input("150");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(cx.update(|_, cx| dialog.read(cx).current_prefs().opacity), 100);
    assert_eq!(cx.update(|_, cx| input.read(cx).value().to_string()), "100");
}

#[gpui::test]
fn the_tool_settings_are_remembered_by_any_route(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    assert_eq!(cx.update(|_, cx| dialog.read(cx).current_prefs()), RemovalPrefs::default());
    click("removal-mode-1", cx);
    let green = Colour([0x22, 0xC5, 0x5E]);
    cx.update(|window, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.set_brush(90, cx);
            dialog.set_colour(green, cx);
            dialog.set_opacity(70, window, cx);
        })
    });
    cx.run_until_parked();
    click("removal-cancel", cx);

    let expected = RemovalPrefs { mode: Mode::Erase, brush: 90, colour: green, opacity: 70, ..RemovalPrefs::default() };
    assert_eq!(
        cx.update(|_, cx| crate::settings::get(cx).object_removal),
        expected,
        "Cancel forgot the settings"
    );

    let dialog = reopen(cx).expect("the dialog reopened");
    assert_eq!(cx.update(|_, cx| dialog.read(cx).current_prefs()), expected);
    assert!(cx.debug_bounds("removal-brush-size:90 px").is_some(), "the brush size shown is not 90 px");
    assert!(cx.debug_bounds("removal-hex:#22C55E").is_some(), "the hex shown is not the green");
}

// ── 2.3: keys ───────────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn undo_and_redo_are_bound_as_each_platform_spells_them() {
    assert_eq!(bindings("macos"), [("cmd-z", false), ("cmd-shift-z", true)]);
    for os in ["windows", "linux"] {
        assert_eq!(bindings(os), [("ctrl-z", false), ("ctrl-y", true), ("ctrl-shift-z", true)], "{os}");
    }
}

/// The platform's undo and redo keystrokes.
fn keys() -> (&'static str, &'static str) {
    if cfg!(target_os = "macos") { ("cmd-z", "cmd-shift-z") } else { ("ctrl-z", "ctrl-y") }
}

#[gpui::test]
fn undo_and_redo_step_through_two_strokes_and_a_clear(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let (undo, redo) = keys();
    stroke(&dialog, -100.0, cx);
    let one = mask(&dialog, cx);
    stroke(&dialog, 100.0, cx);
    let two = mask(&dialog, cx);
    click("removal-clear:enabled", cx);
    assert!(mask(&dialog, cx).is_empty());

    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    assert_eq!(mask(&dialog, cx), two, "undo did not bring back what Clear took");
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    assert_eq!(mask(&dialog, cx), one, "undo did not take the second stroke away");
    cx.simulate_keystrokes(redo);
    cx.run_until_parked();
    assert_eq!(mask(&dialog, cx), two, "redo did not bring the second stroke back");

    // A new stroke after an undo: the undone step can no longer be redone.
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    stroke(&dialog, 200.0, cx);
    let three = mask(&dialog, cx);
    cx.simulate_keystrokes(redo);
    cx.run_until_parked();
    assert_eq!(mask(&dialog, cx), three, "a step undone before a new stroke was redone");
}

#[gpui::test]
fn undo_waits_for_the_stroke_to_end(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let (undo, _) = keys();
    stroke(&dialog, -100.0, cx);
    let one = mask(&dialog, cx);
    let centre = plate(&dialog, cx).center();

    cx.simulate_mouse_move(centre, None, Modifiers::default());
    cx.simulate_mouse_down(centre, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(centre.x + px(60.0), centre.y), Some(MouseButton::Left), Modifiers::default());
    let mid = mask(&dialog, cx);
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    assert_eq!(mask(&dialog, cx), mid, "undo ran in the middle of a stroke");

    cx.simulate_mouse_up(point(centre.x + px(60.0), centre.y), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    assert_eq!(mask(&dialog, cx), one, "the stroke was not undone after its release");
}

// ── The image's mask, across openings and framings ──────────────────────────────────────────────────────────────────

/// A 1200×800 mask with the photograph's left `columns` columns covered.
fn left_columns(columns: u32) -> Mask {
    let mut mask = Mask::new(1200, 800);
    for y in 0..800 {
        for x in 0..columns {
            mask.coverage_mut().put_pixel(x, y, image::Luma([255]));
        }
    }
    mask
}

#[gpui::test]
fn another_image_opens_on_an_empty_mask_and_the_first_keeps_its_own(cx: &mut TestAppContext) {
    const B: &str = "/photos/b.jpg";
    let (_, cx) = crate::app::test_frame(cx);
    cx.update(|window, cx| {
        window.activate_window();
        super::init(cx);
    });
    test_admit(vec![test_record(A, 1200, 800), test_record(B, 1200, 800)], cx);
    let kept = left_columns(100);
    cx.update(|_, cx| store::set(Path::new(A), kept.clone(), cx));

    cx.update(|_, cx| crate::removal::open(Path::new(B), cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    let dialog = crate::app::test_removal_dialog(cx).expect("the dialog opened over B");

    assert_eq!(cx.update(|_, cx| dialog.read(cx).path().to_path_buf()), Path::new(B));
    assert!(mask(&dialog, cx).is_empty(), "B's dialog did not open on an empty mask");
    stroke(&dialog, 0.0, cx);
    click("removal-apply:enabled", cx);

    assert_eq!(stored(cx), Some(kept), "applying B's mask changed A's");
    assert!(cx.update(|_, cx| store::contains(Path::new(B), cx)), "B's mask was not recorded");
}

#[gpui::test]
fn a_mask_hidden_by_the_crop_is_kept_and_comes_back_when_the_crop_widens(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    click("removal-cancel", cx);
    drop(dialog);
    let kept = left_columns(100);
    cx.update(|_, cx| store::set(Path::new(A), kept.clone(), cx));

    // Cropped so that the masked columns fall outside the rectangle.
    cx.update(|_, cx| framings::set(Path::new(A), Some(crop(300, 0, 900, 800, 0, false, false)), cx));
    let dialog = reopen(cx).expect("the dialog reopened");
    assert_eq!(mask(&dialog, cx), kept, "the part outside the rectangle was not kept");
    click("removal-cancel", cx);

    // Widened again: the whole photograph, and the same mask.
    cx.update(|_, cx| framings::set(Path::new(A), None, cx));
    let dialog = reopen(cx).expect("the dialog reopened");
    assert_eq!(mask(&dialog, cx), kept, "widening the crop changed the mask");
    assert_eq!(stored(cx), Some(kept));
}

// ── 2.4: the shell ──────────────────────────────────────────────────────────────────────────────────────────────────

#[gpui::test]
fn closing_the_image_closes_the_dialog_with_nothing_recorded(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    stroke(&dialog, 0.0, cx);

    cx.update(|_, cx| {
        files::files(cx).update(cx, |files, cx| {
            files.close(Path::new(A));
            cx.notify();
        })
    });
    cx.run_until_parked();

    assert!(!up(cx), "the dialog stayed up over a closed image");
    assert_eq!(stored(cx), None, "a mask was recorded for the closed image");
}

#[gpui::test]
fn the_dialog_opens_only_over_an_open_image_and_over_no_other_dialog(cx: &mut TestAppContext) {
    let (_, cx) = open(None, cx);
    // Already up: a second request opens nothing new.
    let first = crate::app::test_removal_dialog(cx);
    cx.update(|_, cx| crate::removal::open(Path::new(A), cx));
    cx.run_until_parked();
    assert_eq!(crate::app::test_removal_dialog(cx).map(|d| d.entity_id()), first.map(|d| d.entity_id()));

    click("removal-cancel", cx);
    cx.update(|_, cx| crate::removal::open(Path::new("/photos/not-open.jpg"), cx));
    cx.run_until_parked();
    assert!(!up(cx));
}

#[gpui::test]
fn the_pane_is_dotted_and_the_column_is_on_the_right(cx: &mut TestAppContext) {
    let (_, cx) = open(None, cx);
    let card = cx.debug_bounds("removal-card").expect("the card is drawn");
    assert_eq!(card.origin, point(super::INSET, super::INSET));
    let column = cx.debug_bounds("removal-column").expect("the column is drawn");
    assert_eq!(column.size.width, super::COLUMN);
    let dotted = cx.debug_bounds("removal-dotted").expect("the dotted surface is not drawn");
    let pane = cx.debug_bounds("removal-pane").expect("the pane is drawn");
    assert!(dotted.contains(&pane.origin), "the pane is not on the dotted surface");
}

#[gpui::test]
fn space_typed_into_the_opacity_field_does_not_pan(cx: &mut TestAppContext) {
    let (dialog, cx) = open(None, cx);
    let canvas = canvas(&dialog, cx);
    let input = cx.update(|_, cx| dialog.read(cx).opacity.clone());
    cx.update(|window, cx| {
        input.update(cx, |input, cx| input.focus(window, cx));
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();

    space(true, cx);
    let centre = plate(&dialog, cx).center();
    drag(centre, point(centre.x + px(80.0), centre.y), MouseButton::Left, cx);
    space(false, cx);

    assert!(
        !mask(&dialog, cx).is_empty(),
        "with the field focused, Space was taken for panning and the drag did not paint"
    );
    let _ = canvas;
}

#[test]
fn the_undo_hint_names_this_platforms_modifier() {
    assert_eq!(undo_hint(true), "Use Cmd+Z to undo and Shift+Cmd+Z to redo.");
    assert_eq!(undo_hint(false), "Use Ctrl+Z to undo and Shift+Ctrl+Z to redo.");
}

#[gpui::test]
fn the_hints_name_the_undo_keys_and_the_space_pan(cx: &mut TestAppContext) {
    let (_, cx) = open(None, cx);
    let hints = cx.debug_bounds("removal-hints").expect("the hints are drawn");
    let zoom = cx.debug_bounds("removal-zoom-hint").expect("the zoom hint is drawn");
    assert!(zoom.top() > hints.top(), "the zoom hint is not under the undo hint");
    assert!(
        cx.update(|_, _| rust_i18n::t!("removal.zoomHint").contains("Hold Space and drag")),
        "the zoom hint does not mention the Space pan"
    );
}

// ── Slice 4: automatic selection ────────────────────────────────────────────────────────────────────────────────────

use std::time::Duration;

use image::GrayImage;
use opai::{Family, Silhouette, Stage};

use crate::enhancements::progress::FRAME;
use crate::enhancements::progress::tests::{installing, report};
use crate::images::backend::SelectPurpose;
use crate::removal::auto::REST;
use crate::removal::canvas::AutoState;
use crate::removal::outline::{test_coverage, test_silhouette};

/// A silhouette over the 1200×800 photograph: a disc of `radius` photograph pixels about `centre`, on a 120×80 grid.
fn disc(centre: (f64, f64), radius: f64) -> Silhouette {
    let low = test_coverage(120, 80, |x, y| (x * 10.0 - centre.0).hypot(y * 10.0 - centre.1) <= radius);
    test_silhouette((1200, 800), &low)
}

fn empty_silhouette() -> Silhouette {
    test_silhouette((1200, 800), &GrayImage::new(120, 80))
}

/// Chooses Auto, as a click on its segment does.
fn choose_auto(dialog: &Entity<RemovalDialog>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| dialog.update(cx, |dialog, cx| dialog.set_tool(Tool::Auto, cx)));
    cx.run_until_parked();
}

/// Answers the preparation: automatic selection is ready.
fn ready(scripted: &Scripted, cx: &mut VisualTestContext) {
    scripted.answer_preparation(Ok(()));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// The pointer moved to `at` and rested there.
fn rest_at(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.executor().advance_clock(REST);
    cx.run_until_parked();
}

/// A left click at `at`, with no rest before it.
fn press_at(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

/// The photograph point under the screen point `at`.
fn photo_under(dialog: &Entity<RemovalDialog>, at: Point<Pixels>, cx: &mut VisualTestContext) -> (f64, f64) {
    let canvas = canvas(dialog, cx);
    cx.update(|_, cx| {
        let canvas = canvas.read(cx);
        canvas.framing().to_photo(canvas.layout().unwrap().to_framed(at))
    })
}

fn outlined(dialog: &Entity<RemovalDialog>, cx: &mut VisualTestContext) -> bool {
    let canvas = canvas(dialog, cx);
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        canvas.read(cx).outline().is_some()
    })
}

/// The screen point drawing the photograph point `photo`.
fn screen_of(dialog: &Entity<RemovalDialog>, photo: (f64, f64), cx: &mut VisualTestContext) -> Point<Pixels> {
    let canvas = canvas(dialog, cx);
    cx.update(|_, cx| {
        let canvas = canvas.read(cx);
        canvas.layout().unwrap().to_screen(canvas.framing().to_framed(photo))
    })
}

fn with_silhouette(base: &Mask, silhouette: &Silhouette, mode: Mode) -> Mask {
    let mut mask = base.clone();
    match mode {
        Mode::Paint => silhouette.add_to(&mut mask),
        Mode::Erase => silhouette.subtract_from(&mut mask),
    }
    mask
}

// 2.2: hover

#[gpui::test]
fn a_rest_over_the_plate_asks_for_one_hover_at_the_photograph_point(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(Some(crop(150, 100, 1000, 700, 30_000, true, false)), cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    let at = plate(&dialog, cx).center() + point(px(37.0), px(-21.0));

    // A sweep: only the point it rests on is asked for.
    for step in 0..10 {
        cx.simulate_mouse_move(at - point(px(10.0 * (10 - step) as f32), px(0.0)), None, Modifiers::default());
        cx.executor().advance_clock(Duration::from_millis(10));
    }
    rest_at(at, cx);

    assert_eq!(scripted.selection_count(), 1, "the sweep asked for more than its resting point");
    let expected = photo_under(&dialog, at, cx);
    scripted.selection(0, |asked| {
        assert_eq!(asked.purpose, SelectPurpose::Hover);
        assert!(
            (asked.point.0 - expected.0).abs() < 1e-3 && (asked.point.1 - expected.1).abs() < 1e-3,
            "asked for {:?}, not the photograph point {expected:?} under the pointer",
            asked.point
        );
    });
    assert_eq!(mask(&dialog, cx), Mask::new(1200, 800), "hovering changed the mask");
}

#[gpui::test]
fn nothing_is_asked_or_clicked_before_auto_is_ready(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    let centre = plate(&dialog, cx).center();
    rest_at(centre, cx);
    press_at(centre, cx);

    assert_eq!(scripted.selection_count(), 0, "a selection was asked for before Auto was ready");
    assert_eq!(mask(&dialog, cx), Mask::new(1200, 800));
    let canvas = canvas(&dialog, cx);
    let preparing = cx.update(|_, cx| matches!(canvas.read(cx).auto(), AutoState::Preparing(_)));
    assert!(preparing);
}

#[gpui::test]
fn a_stroke_painted_while_it_prepares_is_added_to_the_mask(cx: &mut TestAppContext) {
    let (_scripted, dialog, cx) = open_scripted(None, cx);
    let canvas = canvas(&dialog, cx);
    let preparing = cx.update(|_, cx| matches!(canvas.read(cx).auto(), AutoState::Preparing(_)));
    assert!(preparing, "the preparation was not still running");

    stroke(&dialog, 0.0, cx);

    assert_ne!(mask(&dialog, cx), Mask::new(1200, 800), "the stroke painted while preparing was not added");
    assert!(cx.debug_bounds("removal-chip:Preparing").is_some(), "painting took the chip away");
}

#[gpui::test]
fn the_outline_is_drawn_and_goes_when_the_pointer_leaves(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    let centre = plate(&dialog, cx).center();
    rest_at(centre, cx);
    scripted.answer_selection(0, Ok(disc((600.0, 400.0), 150.0)));
    cx.run_until_parked();
    assert!(outlined(&dialog, cx), "the object under the pointer was not outlined");
    assert!(cx.debug_bounds("removal-label:Click to add").is_some(), "the label is not drawn");

    // Onto the column, off the photograph.
    let column = cx.debug_bounds("removal-column").expect("the column is drawn").center();
    cx.simulate_mouse_move(column, None, Modifiers::default());
    cx.run_until_parked();
    assert!(!outlined(&dialog, cx), "the outline stayed after the pointer left the photograph");
    assert!(cx.debug_bounds("removal-label:Click to add").is_none());
}

#[gpui::test]
fn a_superseded_answer_is_not_drawn(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    let centre = plate(&dialog, cx).center();
    rest_at(centre, cx);
    rest_at(centre + point(px(80.0), px(40.0)), cx);

    assert_eq!(scripted.selection_count(), 1, "a second hover ran beside the first");
    assert!(
        scripted.selection(0, |asked| asked.cancel.is_cancelled()),
        "the superseded hover was not cancelled"
    );
    scripted.answer_selection(0, Ok(disc((600.0, 400.0), 150.0)));
    cx.run_until_parked();
    assert!(!outlined(&dialog, cx), "the answer for a point the pointer left was drawn");

    assert_eq!(scripted.selection_count(), 2, "the pending point did not start when the first ended");
    scripted.answer_selection(1, Ok(disc((700.0, 450.0), 100.0)));
    cx.run_until_parked();
    assert!(outlined(&dialog, cx), "the latest answer was not drawn");
}

// 2.3: clicks

#[gpui::test]
fn paint_adds_the_silhouette_and_erase_takes_it_out(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(Some(crop(150, 100, 1000, 700, 30_000, true, false)), cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    let object = disc((600.0, 400.0), 150.0);
    let at = screen_of(&dialog, (600.0, 400.0), cx);

    press_at(at, cx);
    assert_eq!(scripted.selection(0, |asked| asked.purpose), SelectPurpose::Click);
    scripted.answer_selection(0, Ok(object.clone()));
    cx.run_until_parked();
    let painted = mask(&dialog, cx);
    assert_eq!(painted, with_silhouette(&Mask::new(1200, 800), &object, Mode::Paint), "Paint is not add_to");
    assert!(!painted.is_empty());

    click("removal-mode-1", cx);
    let smaller = disc((600.0, 400.0), 80.0);
    press_at(at, cx);
    scripted.answer_selection(1, Ok(smaller.clone()));
    cx.run_until_parked();
    assert_eq!(
        mask(&dialog, cx),
        with_silhouette(&painted, &smaller, Mode::Erase),
        "Erase is not subtract_from"
    );
}

#[gpui::test]
fn one_undo_takes_a_click_away_and_leaves_an_earlier_stroke(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    stroke(&dialog, 200.0, cx);
    let stroked = mask(&dialog, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    press_at(screen_of(&dialog, (600.0, 300.0), cx), cx);
    scripted.answer_selection(0, Ok(disc((600.0, 300.0), 120.0)));
    cx.run_until_parked();
    assert_ne!(mask(&dialog, cx), stroked, "the click changed nothing");

    let (undo, _) = keys();
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    assert_eq!(mask(&dialog, cx), stroked, "one undo did not take exactly the click away");
}

#[gpui::test]
fn a_click_answered_empty_records_no_step(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    stroke(&dialog, 0.0, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    press_at(plate(&dialog, cx).center(), cx);
    scripted.answer_selection(0, Ok(empty_silhouette()));
    cx.run_until_parked();

    let (undo, _) = keys();
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    assert!(mask(&dialog, cx).is_empty(), "the step undone was not the stroke before the empty click");
}

#[gpui::test]
fn a_click_with_space_held_pans_and_selects_nothing(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    let canvas = canvas(&dialog, cx);
    cx.update(|window, cx| canvas.update(cx, |canvas, cx| canvas.zoom_by(1.0, window.viewport_size().center(), cx)));
    let centre = plate(&dialog, cx).center();
    space(true, cx);
    drag(centre, centre + point(px(60.0), px(0.0)), MouseButton::Left, cx);
    space(false, cx);

    assert_eq!(scripted.selection_count(), 0, "a click with Space held selected");
    assert_eq!(mask(&dialog, cx), Mask::new(1200, 800));
}

#[gpui::test]
fn two_clicks_answered_out_of_order_apply_in_order(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    let object = disc((600.0, 400.0), 150.0);
    let at = screen_of(&dialog, (600.0, 400.0), cx);
    // Paint the object, then erase it again.
    press_at(at, cx);
    click("removal-mode-1", cx);
    press_at(at, cx);
    assert_eq!(scripted.selection_count(), 2);

    // Undo waits for the clicks.
    let (undo, _) = keys();
    scripted.answer_selection(1, Ok(object.clone()));
    cx.run_until_parked();
    cx.simulate_keystrokes(undo);
    cx.run_until_parked();
    assert!(mask(&dialog, cx).is_empty(), "the erase landed before the paint it followed");

    scripted.answer_selection(0, Ok(object.clone()));
    cx.run_until_parked();
    let expected = with_silhouette(&with_silhouette(&Mask::new(1200, 800), &object, Mode::Paint), &object, Mode::Erase);
    assert_eq!(mask(&dialog, cx), expected, "the clicks did not land in the order they were made");
}

/// The cost of a click on a 24 MP photograph (6000×4000): the full-size render and the cut to its bounds, off the
/// main thread, then the combine within the bounds with its history capture, on it. Run with
/// `cargo test --release -p gui click_speed -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn click_speed() {
    use std::time::Instant;

    use crate::removal::history::History;

    let photo = (6000u32, 4000u32);
    // A person-sized object: a third of the frame across.
    let low = test_coverage(256, 171, |x, y| (x - 128.0).hypot((y - 85.0) * 1.2) <= 45.0);
    let silhouette = test_silhouette(photo, &low);
    let mut mask = Mask::new(photo.0, photo.1);
    let mut history = History::default();
    let mut renders = Vec::new();
    let mut combines = Vec::new();
    for _ in 0..5 {
        let started = Instant::now();
        let bounds = silhouette.bounds().unwrap();
        let rendered = silhouette.render(photo.0, photo.1);
        let patch = image::imageops::crop_imm(&rendered, bounds.x, bounds.y, bounds.width, bounds.height).to_image();
        renders.push(started.elapsed());

        let started = Instant::now();
        let region = crate::removal::Region {
            left: bounds.x,
            top: bounds.y,
            right: bounds.x + bounds.width,
            bottom: bounds.y + bounds.height,
        };
        history.begin();
        history.touch(mask.coverage(), region);
        for (row, y) in (region.top..region.bottom).enumerate() {
            for (column, x) in (region.left..region.right).enumerate() {
                let value = patch.get_pixel(column as u32, row as u32).0[0];
                let existing = mask.coverage_mut().get_pixel_mut(x, y);
                existing.0[0] = existing.0[0].max(value);
            }
        }
        history.end(mask.coverage());
        combines.push(started.elapsed());
    }
    let outline = crate::removal::outline::outline(&silhouette, crate::images::crop::Framing::of(photo, None));
    println!(
        "render + cut {:?}, combine {:?} (each of 5); outline vertices {}",
        renders,
        combines,
        outline.vertices()
    );
}

// 3.1: preparation

#[gpui::test]
fn the_chip_reads_downloading_then_preparing_and_goes_once_ready(cx: &mut TestAppContext) {
    let (scripted, _dialog, cx) = open_scripted(None, cx);
    assert_eq!(scripted.preparation_count(), 1, "opening the dialog did not prepare automatic selection");
    scripted.last_preparation(|asked| assert_eq!(asked.path, Path::new(A)));
    assert!(cx.debug_bounds("removal-chip:Preparing").is_some(), "no chip while nothing was reported");

    scripted.last_preparation(|asked| asked.report(&report(Family::Detection, installing(0.4), 0.05)));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let chip = cx.debug_bounds("removal-chip:Downloading 40%").expect("the install's percentage is not shown");
    let pane = cx.debug_bounds("removal-pane").expect("the pane is drawn");
    assert_eq!(chip.size, crate::ui::CHIP_SIZE, "the chip is not the preview's size");
    assert_eq!(chip.origin.x - pane.origin.x, px(16.0), "the chip is not 16px from the pane's left");
    assert_eq!(pane.bottom() - chip.bottom(), px(16.0), "the chip is not 16px from the pane's bottom");

    cx.executor().advance_clock(FRAME);
    scripted.last_preparation(|asked| asked.report(&report(Family::Detection, Stage::Running, 0.6)));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        cx.debug_bounds("removal-chip:Preparing").is_some(),
        "opening the sessions does not read Preparing"
    );

    ready(&scripted, cx);
    assert!(cx.debug_bounds("removal-chip:Preparing").is_none(), "the chip stayed once ready");
}

#[gpui::test]
fn closing_the_dialog_stops_the_preparation(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    // The shell holds the dialog, and nothing else should once it closes.
    drop(dialog);
    assert!(!scripted.last_preparation(|asked| asked.cancel.is_cancelled()));
    click("removal-cancel", cx);
    assert!(!up(cx));
    assert!(
        scripted.last_preparation(|asked| asked.cancel.is_cancelled()),
        "closing did not stop the preparation"
    );
}

#[gpui::test]
fn a_failure_makes_auto_unavailable_and_brush_the_tool_but_auto_is_still_remembered(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    click("removal-cancel", cx);
    let dialog = reopen(cx).expect("the dialog reopened");
    assert_eq!(
        cx.update(|_, cx| dialog.read(cx).tool(cx)),
        Tool::Auto,
        "a remembered Auto did not open as Auto"
    );

    scripted.answer_preparation(Err("the model could not be downloaded".into()));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(cx.update(|_, cx| dialog.read(cx).tool(cx)), Tool::Brush, "Brush did not become the tool");
    assert!(cx.debug_bounds("removal-chip:Preparing").is_none(), "the chip stayed after the failure");
    assert!(cx.debug_bounds("removal-brush").is_some(), "the brush size is not shown for Brush");

    click("removal-tool-1", cx);
    assert_eq!(cx.update(|_, cx| dialog.read(cx).tool(cx)), Tool::Brush, "Auto could be chosen after it failed");

    click("removal-cancel", cx);
    assert_eq!(
        cx.update(|_, cx| crate::settings::get(cx).object_removal.tool),
        Tool::Auto,
        "Auto was forgotten"
    );
    assert_eq!(scripted.preparation_count(), 2);
    let _ = reopen(cx).expect("the dialog reopened");
    assert_eq!(scripted.preparation_count(), 3, "the next opening did not try again");
}

// 3.2: the Auto tool in the dialog

#[gpui::test]
fn choosing_auto_hides_the_brush_size_and_changes_the_hint(cx: &mut TestAppContext) {
    let (_scripted, _dialog, cx) = open_scripted(None, cx);
    assert!(cx.debug_bounds("removal-brush").is_some());
    let brush_hint = format!("removal-hint:{}", rust_i18n::t!("removal.hintPaintBrush"));
    assert!(cx.debug_bounds(Box::leak(brush_hint.into_boxed_str())).is_some());

    click("removal-tool-1", cx);
    assert!(cx.debug_bounds("removal-brush").is_none(), "the brush size is shown with Auto");
    let auto_hint = format!("removal-hint:{}", rust_i18n::t!("removal.hintPaintAuto"));
    assert!(cx.debug_bounds(Box::leak(auto_hint.into_boxed_str())).is_some(), "the hint is not Auto's");
    click("removal-mode-1", cx);
    let erase_hint = format!("removal-hint:{}", rust_i18n::t!("removal.hintEraseAuto"));
    assert!(
        cx.debug_bounds(Box::leak(erase_hint.into_boxed_str())).is_some(),
        "the hint is not Auto's for Erase"
    );
}

#[gpui::test]
fn the_label_follows_the_mode_and_stays_inside_the_pane_at_the_top_edge(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    // An object against the photograph's top edge.
    let at = screen_of(&dialog, (600.0, 20.0), cx);
    rest_at(at, cx);
    scripted.answer_selection(0, Ok(disc((600.0, 0.0), 120.0)));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let pane = cx.debug_bounds("removal-pane").expect("the pane is drawn");
    let label = cx.debug_bounds("removal-label:Click to add").expect("the label is not drawn");
    assert!(
        label.top() >= pane.top() && label.bottom() <= pane.bottom(),
        "the label {label:?} is outside the pane {pane:?}"
    );
    assert!(label.left() >= pane.left() && label.right() <= pane.right());
    assert!((label.center().x - at.x).abs() < px(2.0), "the label is not centred over the object");

    click("removal-mode-1", cx);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("removal-label:Click to erase").is_some(), "the label does not follow the mode");
}

#[gpui::test]
fn a_click_on_the_hovered_pixel_reuses_the_hover(cx: &mut TestAppContext) {
    let (scripted, dialog, cx) = open_scripted(None, cx);
    choose_auto(&dialog, cx);
    ready(&scripted, cx);
    let at = plate(&dialog, cx).center();
    rest_at(at, cx);
    let object = disc((600.0, 400.0), 150.0);
    scripted.answer_selection(0, Ok(object.clone()));
    cx.run_until_parked();
    press_at(at, cx);

    assert_eq!(scripted.selection_count(), 1, "the click asked again for the pixel the hover answered");
    assert_eq!(mask(&dialog, cx), with_silhouette(&Mask::new(1200, 800), &object, Mode::Paint));
    assert!(!outlined(&dialog, cx), "the outline stayed over the mask that changed under it");
}
