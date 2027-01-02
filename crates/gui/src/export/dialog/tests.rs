use std::path::{Path, PathBuf};

use gpui_kit as gpui;
use gpui_kit::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use opai::export::{ExportFormat, FormatChoice, MetadataChoice};

use super::{ExportDialog, THUMBNAIL_BOUND};
use crate::export::batch::{Failure, Phase, Stage};
use crate::images::backend::scripted::Scripted;
use crate::images::backend::{ExportOutcome, ExportProgress, Keep};
use crate::images::crop::tests::crop;
use crate::images::{files, framings, test_admit, test_record};
use crate::settings;

/// The window, set up, with `paths` open (each 1000 x 800) and all of them picked.
fn frame<'a>(paths: &[&str], cx: &'a mut TestAppContext) -> (Scripted, &'a mut VisualTestContext) {
    let (scripted, cx) = crate::app::test_frame(cx);
    cx.update(|window, _| window.activate_window());
    test_admit(paths.iter().map(|path| test_record(path, 1000, 800)).collect(), cx);
    pick_all(cx);
    (scripted, cx)
}

fn pick_all(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        files::files(cx).update(cx, |files, cx| {
            files.pick_all();
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn press(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

/// Presses the sidebar's Export button.
fn open(cx: &mut VisualTestContext) {
    press("sidebar-export", cx);
}

fn dialog(cx: &mut VisualTestContext) -> Entity<ExportDialog> {
    crate::app::test_export_dialog(cx).expect("the export dialog is open")
}

fn up(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("export-overlay").is_some()
}

fn rows_drawn(cx: &mut VisualTestContext) -> usize {
    (0..10)
        .take_while(|index| cx.debug_bounds(Box::leak(format!("export-row-{index}").into_boxed_str())).is_some())
        .count()
}

fn names(cx: &mut VisualTestContext) -> Vec<String> {
    let dialog = dialog(cx);
    cx.update(|_, cx| dialog.read(cx).rows(cx).into_iter().map(|(_, _, facts)| facts.name).collect())
}

fn summary(cx: &mut VisualTestContext) -> String {
    let dialog = dialog(cx);
    cx.update(|_, cx| dialog.read(cx).summary())
}

fn choices(cx: &mut VisualTestContext) -> super::ExportChoices {
    cx.update(|_, cx| settings::export_choices(cx))
}

// 3.1

#[gpui::test]
fn the_export_button_opens_the_dialog_with_a_row_per_picked_image(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg"], cx);
    // Leave d out.
    cx.update(|_, cx| {
        files::files(cx).update(cx, |files, cx| {
            files.toggle_picked(Path::new("/p/d.jpg"));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(!up(cx));

    open(cx);
    assert!(up(cx), "the button did not open the dialog");
    assert_eq!(rows_drawn(cx), 3);
    let dialog = dialog(cx);
    let queue = cx.update(|_, cx| dialog.read(cx).queue().to_vec());
    assert_eq!(queue, ["/p/a.jpg", "/p/b.jpg", "/p/c.jpg"].map(PathBuf::from));

    // Picking behind it changes nothing: the queue is a snapshot.
    pick_all(cx);
    assert_eq!(rows_drawn(cx), 3, "picking behind the dialog changed the queue");
}

#[gpui::test]
fn escape_closes_the_dialog_and_a_backdrop_press_leaves_it_up(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg"], cx);
    open(cx);

    // Left of the 1120px card in the 1280px window.
    cx.simulate_click(point(px(20.0), px(360.0)), Modifiers::default());
    cx.run_until_parked();
    assert!(up(cx), "a backdrop press closed the dialog");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!up(cx), "Escape left the dialog up");
    assert!(crate::app::test_export_dialog(cx).is_none(), "the dialog was kept after closing");
}

#[gpui::test]
fn the_close_box_and_cancel_close_the_dialog(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg"], cx);
    for control in ["export-close", "export-cancel"] {
        open(cx);
        press(control, cx);
        assert!(!up(cx), "{control} left the dialog up");
    }
}

// ── The batch ───────────────────────────────────────────────────────────────────────────────────────────────────

/// [`frame`] with Autopilot off, so a file is exported with the list it has.
fn manual<'a>(paths: &[&str], cx: &'a mut TestAppContext) -> (Scripted, &'a mut VisualTestContext) {
    let (scripted, cx) = frame(paths, cx);
    cx.update(|_, cx| settings::update(cx, |settings| settings.autopilot = false));
    cx.run_until_parked();
    (scripted, cx)
}

fn stages(cx: &mut VisualTestContext) -> Vec<Stage> {
    let dialog = dialog(cx);
    cx.update(|_, cx| {
        let batch = dialog.read(cx).batch();
        batch.queue().iter().map(|path| batch.stage(path).clone()).collect()
    })
}

fn phase(cx: &mut VisualTestContext) -> Phase {
    let dialog = dialog(cx);
    cx.update(|_, cx| dialog.read(cx).batch().phase())
}

fn exported(name: &str) -> ExportOutcome {
    ExportOutcome::Exported { path: PathBuf::from(format!("/out/{name}")), bytes: 2048, tiles: Vec::new() }
}

fn done(name: &str) -> Stage {
    Stage::Done { path: PathBuf::from(format!("/out/{name}")), bytes: 2048 }
}

/// Answers the export asked for last with `outcome`, and lets the loop move on.
fn answer(scripted: &Scripted, outcome: ExportOutcome, cx: &mut VisualTestContext) {
    scripted.answer_export(outcome);
    cx.run_until_parked();
}

/// Reports `report` from the export asked for last and draws it, a frame later.
fn report(scripted: &Scripted, report: ExportProgress, cx: &mut VisualTestContext) {
    scripted.report_export(report);
    cx.executor().advance_clock(crate::enhancements::progress::FRAME);
    cx.run_until_parked();
}

fn asked_paths(scripted: &Scripted) -> Vec<PathBuf> {
    scripted.state().exports.borrow().iter().map(|asked| asked.request.path.clone()).collect()
}

fn add(path: &str, family: opai::Family, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let entry = crate::enhancements::new_enhancement(
            family,
            &crate::images::test_record(path, 1000, 800),
            &settings::Settings::default(),
        )
        .unwrap();
        crate::enhancements::update(cx, |list| list.add(Path::new(path), entry).unwrap());
    });
    cx.run_until_parked();
}

const FOUR: [&str; 4] = ["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg"];

// 3.1

#[gpui::test]
fn save_at_a_webp_draft_of_seventy_commits_it_and_writes_at_seventy(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into()));
    open(cx);
    let dialog = dialog(cx);
    cx.update(|_, cx| dialog.update(cx, |dialog, _| dialog.draft.set(ExportFormat::Webp, Some(70))));

    press("export-save", cx);

    assert_eq!(cx.update(|_, cx| settings::get(cx).quality.get(ExportFormat::Webp)), Some(70));
    scripted.last_export(|asked| {
        assert_eq!(asked.request.quality, Some(70.0));
        assert_eq!(asked.request.format, ExportFormat::Webp);
        assert_eq!(asked.request.destination, Path::new("/p/a.webp"));
    });
}

#[gpui::test]
fn the_metadata_select_and_the_location_checkbox_are_remembered_and_the_export_written_with_them(
    cx: &mut TestAppContext,
) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    open(cx);
    assert_eq!((choices(cx).metadata, choices(cx).remove_location), (MetadataChoice::Keep, false));
    assert!(cx.debug_bounds("export-metadata-card").is_some(), "the metadata card is not drawn");
    assert!(cx.debug_bounds("export-remove-location").is_some(), "the location checkbox is not drawn");

    press("export-remove-location", cx);
    assert_eq!((choices(cx).metadata, choices(cx).remove_location), (MetadataChoice::Keep, true));

    press("export-save", cx);
    scripted.last_export(|asked| {
        assert_eq!(asked.request.metadata, MetadataChoice::Keep);
        assert!(asked.request.remove_location, "the export was not asked to leave out the location");
    });
}

#[gpui::test]
fn removing_all_metadata_makes_the_location_checkbox_unavailable_but_remembered(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    cx.update(|_, cx| settings::update_export(cx, |choices| choices.remove_location = true));
    open(cx);

    press("export-metadata-trigger", cx);
    press("export-metadata-item-1", cx);
    assert_eq!(choices(cx).metadata, MetadataChoice::None);

    press("export-remove-location", cx);
    assert!(choices(cx).remove_location, "the unavailable checkbox changed the choice");

    press("export-metadata-trigger", cx);
    press("export-metadata-item-0", cx);
    assert_eq!((choices(cx).metadata, choices(cx).remove_location), (MetadataChoice::Keep, true));

    press("export-metadata-trigger", cx);
    press("export-metadata-item-1", cx);
    press("export-save", cx);
    scripted.last_export(|asked| assert_eq!(asked.request.metadata, MetadataChoice::None));
}

#[gpui::test]
fn four_files_are_exported_one_at_a_time_in_queue_order(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR, cx);
    open(cx);
    press("export-save", cx);

    assert_eq!(phase(cx), Phase::Running);
    assert_eq!(asked_paths(&scripted), [PathBuf::from(FOUR[0])], "more than one file was asked for at once");
    assert_eq!(stages(cx), [Stage::Enhancing(0.0), Stage::Queued, Stage::Queued, Stage::Queued]);

    for (index, name) in ["a.png", "b.png", "c.png", "d.png"].into_iter().enumerate() {
        assert_eq!(scripted.export_count(), index + 1);
        answer(&scripted, exported(name), cx);
    }

    assert_eq!(asked_paths(&scripted), FOUR.map(PathBuf::from));
    assert_eq!(stages(cx), [done("a.png"), done("b.png"), done("c.png"), done("d.png")]);
    assert_eq!(phase(cx), Phase::Ended);
    let dialog = dialog(cx);
    assert_eq!(cx.update(|_, cx| dialog.read(cx).batch().overall_fraction()), 1.0);
}

/// A 1000×800 mask, the export tests' record size, with its first `rows` rows covered.
fn mask(rows: u32) -> opai::Mask {
    let mut mask = opai::Mask::new(1000, 800);
    for y in 0..rows {
        for x in 0..1000 {
            mask.coverage_mut().put_pixel(x, y, image::Luma([255]));
        }
    }
    mask
}

fn apply_mask(path: &str, rows: u32, cx: &mut VisualTestContext) {
    cx.update(|_, cx| crate::removal::store::set(Path::new(path), mask(rows), cx));
    cx.run_until_parked();
}

fn stored_removal(path: &str, cx: &mut VisualTestContext) -> Option<opai::Operation> {
    cx.update(|_, cx| crate::removal::store::removal(Path::new(path), cx))
}

#[gpui::test]
fn a_masked_images_request_carries_its_removal_and_an_unmasked_ones_none(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    apply_mask(FOUR[0], 100, cx);
    let removal = stored_removal(FOUR[0], cx).expect("the mask was recorded");
    open(cx);
    press("export-save", cx);

    scripted.last_export(|asked| assert_eq!(asked.request.removal.as_ref(), Some(&removal)));
    answer(&scripted, exported("a.png"), cx);
    scripted.last_export(|asked| {
        assert_eq!(asked.request.path, Path::new(FOUR[1]));
        assert_eq!(asked.request.removal, None, "an unmasked image was exported with a removal");
    });
}

#[gpui::test]
fn a_mask_applied_while_the_batch_waits_on_earlier_files_is_the_one_used(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    apply_mask(FOUR[1], 100, cx);
    open(cx);
    press("export-save", cx);
    assert_eq!(asked_paths(&scripted), [PathBuf::from(FOUR[0])]);

    // While the first file runs, the second's mask is edited.
    apply_mask(FOUR[1], 300, cx);
    let edited = stored_removal(FOUR[1], cx).expect("the mask was recorded");
    answer(&scripted, exported("a.png"), cx);

    scripted.last_export(|asked| {
        assert_eq!(asked.request.path, Path::new(FOUR[1]));
        assert_eq!(asked.request.removal.as_ref(), Some(&edited), "the mask from before Save was used");
    });
}

#[gpui::test]
fn a_failed_second_file_reads_failed_and_the_third_still_runs(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..3], cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);

    let failure = Failure::Write { destination: "/p/b.png".into(), message: "denied".into() };
    answer(&scripted, ExportOutcome::Failed(failure.clone()), cx);

    assert_eq!(stages(cx)[1], Stage::Failed(failure));
    assert_eq!(scripted.export_count(), 3, "the third file did not run after a failure");
    assert_eq!(stages(cx)[2], Stage::Enhancing(0.0));
}

#[gpui::test]
fn reports_move_the_current_row_and_a_trailing_one_moves_nothing(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    open(cx);
    press("export-save", cx);

    report(&scripted, ExportProgress::Enhancing(0.4), cx);
    assert_eq!(stages(cx)[0], Stage::Enhancing(0.4));
    report(&scripted, ExportProgress::Writing, cx);
    assert_eq!(stages(cx)[0], Stage::Writing);

    let first = scripted.state().exports.borrow()[0].reports.clone();
    answer(&scripted, exported("a.png"), cx);
    first.post(&ExportProgress::Enhancing(0.9));
    cx.executor().advance_clock(crate::enhancements::progress::FRAME);
    cx.run_until_parked();

    assert_eq!(stages(cx), [done("a.png"), Stage::Enhancing(0.0)], "a trailing report moved a row");
}

#[gpui::test]
fn an_unknown_face_recovery_reads_analysing_until_its_faces_are_found_and_recorded(cx: &mut TestAppContext) {
    use crate::faces::choice::tests::face;

    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    add("/p/a.jpg", opai::Family::FaceRecovery, cx);
    open(cx);
    press("export-save", cx);

    assert_eq!(stages(cx), [Stage::Analysing]);
    assert_eq!(scripted.export_count(), 0, "the export started before its faces were found");
    assert_eq!(scripted.detection_count(), 1);

    let found = vec![face(10.0, 10.0, 50.0)];
    scripted.answer_detection(Ok(found.clone()));
    cx.run_until_parked();

    assert_eq!(stages(cx), [Stage::Enhancing(0.0)]);
    assert_eq!(scripted.export_count(), 1);
    let recorded = cx.update(|_, cx| {
        crate::faces::faces(cx)
            .read(cx)
            .get(Path::new("/p/a.jpg"))
            .and_then(|image| image.found.clone())
    });
    assert_eq!(recorded, Some(found), "the faces found were not recorded for the picker");
}

#[gpui::test]
fn autopilot_on_with_no_list_reads_analysing_then_exports_the_list_it_wrote(cx: &mut TestAppContext) {
    let (scripted, cx) = frame(&["/p/a.jpg", "/p/b.jpg"], cx);
    // The trigger's own analysis of the current photograph answered nothing; B was never analysed.
    scripted.hold_suggestions();
    open(cx);
    let before = scripted.suggest_count();
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);

    assert_eq!(stages(cx)[1], Stage::Analysing);
    assert_eq!(scripted.suggest_count(), before + 1, "B's analysis was not asked for");
    assert_eq!(scripted.export_count(), 1, "B was exported before it was analysed");

    scripted.answer_suggest(crate::images::backend::scripted::suggests([opai::Suggestion::Denoise]));
    cx.run_until_parked();

    assert_eq!(stages(cx)[1], Stage::Enhancing(0.0));
    scripted.last_export(|asked| {
        assert_eq!(asked.request.path, Path::new("/p/b.jpg"));
        assert_eq!(asked.request.operations.len(), 1, "the list the analysis wrote was not exported");
    });
}

#[gpui::test]
fn an_export_never_stops_the_canvas_run(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    add("/p/a.jpg", opai::Family::Upscale, cx);
    assert_eq!(scripted.run_count(), 1);
    open(cx);

    press("export-save", cx);
    report(&scripted, ExportProgress::Enhancing(0.5), cx);
    answer(&scripted, exported("a.png"), cx);

    assert_eq!(scripted.run_count(), 1, "the export asked for a canvas run");
    assert!(!scripted.state().runs.borrow()[0].cancel.is_cancelled(), "the export stopped the canvas run");
    let chip = cx.update(|_, cx| crate::enhancements::run::run(cx).read(cx).indicator());
    assert_eq!(chip, Some(crate::enhancements::progress::Indicator::WAITING), "the export moved the chip");
}

// 3.2

#[gpui::test]
fn the_title_counts_written_and_remaining_mid_batch_and_failures_once_ended(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR, cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);

    assert_eq!(summary(cx), "1 of 4 written · 2 remaining");

    answer(&scripted, ExportOutcome::Failed(Failure::Enhance("boom".into())), cx);
    answer(&scripted, exported("c.png"), cx);
    answer(&scripted, exported("d.png"), cx);

    assert_eq!(summary(cx), "3 of 4 written, 1 failed");
}

// ── A file written with a skipped enhancement (screen 16f) ──────────────────────────────────────────────────────

const ALL_KEPT: Option<opai::TileCount> = Some(opai::TileCount { run: 6, kept: 6 });

fn exported_with(name: &str, tiles: Vec<Option<opai::TileCount>>) -> ExportOutcome {
    ExportOutcome::Exported { path: PathBuf::from(format!("/out/{name}")), bytes: 2048, tiles }
}

fn list(path: &str, cx: &mut VisualTestContext) -> Vec<crate::enhancements::Enhancement> {
    cx.update(|_, cx| crate::enhancements::enhancements(cx).read(cx).get(Path::new(path)).to_vec())
}

#[gpui::test]
fn a_file_whose_step_was_skipped_ends_on_warning_and_counts_as_written(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR, cx);
    // Every file runs the same chain, so the queue keeps the drawer's order.
    for path in FOUR {
        add(path, opai::Family::Denoise, cx);
    }
    open(cx);
    press("export-save", cx);

    answer(&scripted, exported("a.png"), cx);
    answer(&scripted, exported_with("b.png", vec![ALL_KEPT]), cx);
    answer(&scripted, exported("c.png"), cx);
    answer(&scripted, exported("d.png"), cx);

    let stages = stages(cx);
    assert!(
        matches!(&stages[1], Stage::Warning { path, bytes: 2048, .. } if path == Path::new("/out/b.png")),
        "{stages:?}"
    );
    assert_eq!([&stages[0], &stages[2], &stages[3]], [&done("a.png"), &done("c.png"), &done("d.png")]);
    assert_eq!(summary(cx), "4 of 4 written, 1 with a warning");
    let dialog = dialog(cx);
    assert_eq!(cx.update(|_, cx| dialog.read(cx).batch().overall_fraction()), 1.0);
}

#[gpui::test]
fn the_title_counts_a_failure_and_a_warning_together(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR, cx);
    // Every file runs the same chain, so the queue keeps the drawer's order.
    for path in FOUR {
        add(path, opai::Family::Denoise, cx);
    }
    open(cx);
    press("export-save", cx);

    answer(&scripted, exported("a.png"), cx);
    answer(&scripted, ExportOutcome::Failed(Failure::Enhance("boom".into())), cx);
    answer(&scripted, exported_with("c.png", vec![ALL_KEPT]), cx);
    answer(&scripted, exported("d.png"), cx);

    assert_eq!(summary(cx), "3 of 4 written, 1 failed, 1 with a warning");
}

#[gpui::test]
fn a_step_that_kept_only_some_tiles_ends_on_done(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    add("/p/a.jpg", opai::Family::Denoise, cx);
    open(cx);
    press("export-save", cx);

    answer(&scripted, exported_with("a.png", vec![Some(opai::TileCount { run: 6, kept: 5 })]), cx);

    assert_eq!(stages(cx), [done("a.png")]);
    assert_eq!(summary(cx), "1 of 1 written");
}

#[gpui::test]
fn hovering_a_warning_shows_the_lists_message_to_the_left_and_a_click_copies_nothing(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    add("/p/a.jpg", opai::Family::Denoise, cx);
    add("/p/a.jpg", opai::Family::Upscale, cx);
    let stack = list("/p/a.jpg", cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported_with("a.png", vec![ALL_KEPT, None]), cx);

    // The sidebar's message for the same enhancement.
    let message = crate::enhancements::skipped::message(&stack[0]);
    assert!(!bubble(&message, cx), "the message shows before a hover");
    hover("export-stage-0", cx);
    assert!(bubble(&message, cx), "the hover did not show the list's message");
    let (tooltip, pill) = (cx.debug_bounds("tooltip").unwrap(), cx.debug_bounds("export-stage-0").unwrap());
    assert!((tooltip.right() - (pill.left() - px(8.0))).abs() <= px(0.5), "{tooltip:?} beside {pill:?}");

    let before = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    press("export-stage-0", cx);
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
        before,
        "a click copied"
    );
}

#[test]
fn the_warning_tooltip_is_the_failed_ones_size_in_the_warning_tone_and_uncontrolled() {
    assert_eq!(super::WARNING_TOOLTIP.tone, crate::ui::tooltip::Tone::Warning);
    assert_eq!(super::WARNING_TOOLTIP.width, Some(px(300.0)));
    assert_eq!(super::WARNING_TOOLTIP.placement, super::FAILED_TOOLTIP.placement);
    const { assert!(!super::WARNING_TOOLTIP.keep_on_press, "a press of the Warning pill keeps its bubble up") };
}

#[gpui::test]
fn with_two_steps_skipped_the_tooltip_shows_the_first_ones_message_only(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    add("/p/a.jpg", opai::Family::Denoise, cx);
    add("/p/a.jpg", opai::Family::Sharpen, cx);
    let stack = list("/p/a.jpg", cx);
    assert_eq!(
        stack.iter().map(|e| e.family).collect::<Vec<_>>(),
        [opai::Family::Denoise, opai::Family::Sharpen]
    );
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported_with("a.png", vec![ALL_KEPT, ALL_KEPT]), cx);

    hover("export-stage-0", cx);

    let (first, second) = (
        crate::enhancements::skipped::message(&stack[0]),
        crate::enhancements::skipped::message(&stack[1]),
    );
    assert!(bubble(&first, cx), "the first skipped step's message is not shown");
    assert!(!bubble(&second, cx), "the second skipped step's message is shown");
}

#[gpui::test]
fn the_title_reads_written_alone_when_nothing_failed(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);

    assert_eq!(summary(cx), "1 of 1 written");
}

#[gpui::test]
fn only_the_current_row_draws_a_bar(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR, cx);
    open(cx);
    assert!(cx.debug_bounds("export-row-bar-0").is_none(), "an idle row draws a bar");
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    report(&scripted, ExportProgress::Enhancing(0.5), cx);

    let bars: Vec<bool> = (0..4)
        .map(|index| cx.debug_bounds(Box::leak(format!("export-row-bar-{index}").into_boxed_str())).is_some())
        .collect();
    assert_eq!(bars, [false, true, false, false]);
    assert_eq!(cx.debug_bounds("export-row-bar-1").unwrap().size.height, px(2.0));
    let indicator = cx.debug_bounds("export-row-bar-1-indicator").expect("the bar's fill is drawn");
    let track = cx.debug_bounds("export-row-bar-1").unwrap();
    assert!(
        (indicator.size.width / track.size.width - 0.5).abs() < 0.01,
        "the bar is not at the chain's half"
    );
    let overall = cx.debug_bounds("export-overall-indicator").expect("the overall fill is drawn");
    let whole = cx.debug_bounds("export-overall").unwrap();
    assert!((overall.size.width / whole.size.width - 0.375).abs() < 0.01, "the overall bar is not at 3/8");
}

fn row_bounds(index: usize, cx: &mut VisualTestContext) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    cx.debug_bounds(Box::leak(format!("export-row-{index}").into_boxed_str()))
        .expect("the row is drawn")
}

#[gpui::test]
fn the_queue_follows_the_current_row_until_it_is_scrolled_by_hand(cx: &mut TestAppContext) {
    let paths: Vec<String> = (0..14).map(|index| format!("/p/f{index:02}.jpg")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let (scripted, cx) = manual(&paths, cx);
    open(cx);
    let list = cx.debug_bounds("export-queue").expect("the queue is drawn");
    assert!(row_bounds(12, cx).bottom() > list.bottom(), "the queue is not long enough to scroll");

    press("export-save", cx);
    for index in 0..12 {
        answer(&scripted, exported(&format!("f{index:02}.png")), cx);
    }
    // Drawn once more, so the scroll asked for lands.
    cx.run_until_parked();
    let current = row_bounds(12, cx);
    assert!(
        current.bottom() <= list.bottom() + px(1.0) && current.top() >= list.top() - px(1.0),
        "the current row below the fold was not brought into view: {current:?} in {list:?}"
    );

    // A wheel over the list stops the following.
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: list.center(),
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(400.0))),
        ..Default::default()
    });
    cx.run_until_parked();
    let dialog = dialog(cx);
    assert!(!cx.update(|_, cx| dialog.read(cx).following), "a wheel did not stop the following");
    let after_wheel = row_bounds(0, cx).top();
    answer(&scripted, exported("f12.png"), cx);
    cx.run_until_parked();
    assert_eq!(row_bounds(0, cx).top(), after_wheel, "the queue followed after a wheel");
}

// 3.3

#[gpui::test]
fn escape_and_the_close_box_are_refused_while_running(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    open(cx);
    press("export-save", cx);
    assert!(cx.debug_bounds("export-close").is_none(), "the close box is drawn while running");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(up(cx), "Escape closed a running batch");
    let dialog = dialog(cx);
    cx.update(|_, cx| dialog.update(cx, |dialog, cx| dialog.dismiss(cx)));
    cx.run_until_parked();
    assert!(up(cx), "dismiss closed a running batch");
    assert_eq!(phase(cx), Phase::Running);

    answer(&scripted, exported("a.png"), cx);
    assert_eq!(scripted.export_count(), 2, "the batch stopped going");
}

#[gpui::test]
fn the_settings_are_unavailable_while_running(cx: &mut TestAppContext) {
    let (_, cx) = manual(&FOUR[..1], cx);
    cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into()));
    open(cx);
    press("export-save", cx);
    let before = choices(cx);
    let dialog = dialog(cx);
    let quality = cx.update(|_, cx| settings::export::quality_for(&dialog.read(cx).draft, ExportFormat::Webp));

    press("export-overwrite", cx);
    press("export-overwrite-row", cx);
    press("export-suffix", cx);
    cx.simulate_input("-x");
    press("export-format-trigger", cx);
    assert!(cx.debug_bounds("export-format-item-0").is_none(), "the format select opened");
    press("export-location-trigger", cx);
    assert!(cx.debug_bounds("export-location-item-0").is_none(), "the location select opened");
    press("export-metadata-trigger", cx);
    assert!(cx.debug_bounds("export-metadata-item-0").is_none(), "the metadata select opened");
    press("export-remove-location", cx);
    let slider = cx.debug_bounds("export-quality").expect("the slider is drawn");
    cx.simulate_click(point(slider.right() - px(24.0 + 10.0 + 100.0), slider.center().y), Modifiers::default());
    cx.run_until_parked();

    assert_eq!(choices(cx), before, "a setting changed while running");
    assert_eq!(
        cx.update(|_, cx| settings::export::quality_for(&dialog.read(cx).draft, ExportFormat::Webp)),
        quality,
        "the slider moved"
    );
}

#[gpui::test]
fn the_footer_reads_abort_and_a_disabled_save_while_running_and_close_and_export_again_once_ended(
    cx: &mut TestAppContext,
) {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    open(cx);
    press("export-save", cx);
    assert!(cx.debug_bounds("export-abort").is_some() && cx.debug_bounds("export-cancel").is_none());

    // The disabled Save does nothing: no second batch.
    press("export-save", cx);
    assert_eq!(scripted.export_count(), 1);

    answer(&scripted, exported("a.png"), cx);
    assert!(cx.debug_bounds("export-close-button").is_some() && cx.debug_bounds("export-again").is_some());
    assert!(cx.debug_bounds("export-save").is_none() && cx.debug_bounds("export-abort").is_none());
    assert!(cx.debug_bounds("export-close").is_some(), "the close box is not back once ended");

    press("export-close-button", cx);
    assert!(!up(cx), "Close left the dialog up");
}

#[gpui::test]
fn abort_while_the_third_of_five_is_enhancing_leaves_two_done_and_three_queued(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg", "/p/e.jpg"], cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    answer(&scripted, exported("b.png"), cx);
    report(&scripted, ExportProgress::Enhancing(0.3), cx);

    press("export-abort", cx);
    assert!(scripted.last_export(|asked| asked.cancel.is_cancelled()), "Abort did not stop the third");
    // The native export answers a stop once its token is cancelled.
    answer(&scripted, ExportOutcome::Stopped, cx);

    assert_eq!(stages(cx), [done("a.png"), done("b.png"), Stage::Queued, Stage::Queued, Stage::Queued]);
    assert_eq!(scripted.export_count(), 3, "a file after the aborted one was asked for");
    assert_eq!(phase(cx), Phase::Ended);
    assert_eq!(summary(cx), "2 of 5 written");
}

#[gpui::test]
fn an_aborted_export_sends_five_files_two_exported_and_not_run_to_the_end(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg", "/p/e.jpg"], cx);
    open(cx);
    let recording = crate::test_log::Recording::start();
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    answer(&scripted, exported("b.png"), cx);
    press("export-abort", cx);
    answer(&scripted, ExportOutcome::Stopped, cx);

    let seen = recording.recorded();
    assert_eq!(seen.sent_names(), ["export_started", "export_finished"]);
    let started = &seen.sent("export_started")[0];
    assert_eq!((started.field("file_count"), started.field("processor")), (Some("5"), Some("auto")));
    let expected = cx.update(|_, cx| settings::export_choices(cx).format);
    assert_eq!(started.field("format"), Some(expected.to_string().as_str()));
    let finished = &seen.sent("export_finished")[0];
    assert_eq!(
        (finished.field("file_count"), finished.field("exported"), finished.field("completed")),
        (Some("5"), Some("2"), Some("false"))
    );
    assert!(finished.field("duration_ms").is_some());
}

#[gpui::test]
fn a_batch_whose_dialog_goes_away_still_says_how_it_ended(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..3], cx);
    open(cx);
    let recording = crate::test_log::Recording::start();
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);

    // What the dialog's window closing does to the batch: its task is dropped where it waits on the second file.
    let dialog = dialog(cx);
    cx.update(|_, cx| dialog.update(cx, |dialog, _| dialog.running = None));
    cx.run_until_parked();

    let sent = recording.recorded().sent("export_finished");
    let [finished] = sent.as_slice() else { panic!("{sent:#?}") };
    assert_eq!(
        (finished.field("file_count"), finished.field("exported"), finished.field("completed")),
        (Some("3"), Some("1"), Some("false"))
    );
}

#[gpui::test]
fn an_export_run_to_the_end_says_so(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    open(cx);
    let recording = crate::test_log::Recording::start();
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    answer(&scripted, exported("b.png"), cx);

    let sent = recording.recorded().sent("export_finished");
    let [finished] = sent.as_slice() else { panic!("{sent:#?}") };
    assert_eq!(
        (finished.field("file_count"), finished.field("exported"), finished.field("completed")),
        (Some("2"), Some("2"), Some("true"))
    );
}

#[gpui::test]
fn abort_while_the_second_of_three_is_writing_lets_it_finish_and_starts_no_third(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..3], cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    report(&scripted, ExportProgress::Writing, cx);

    press("export-abort", cx);
    answer(&scripted, exported("b.png"), cx);

    assert_eq!(stages(cx), [done("a.png"), done("b.png"), Stage::Queued]);
    assert_eq!(scripted.export_count(), 2);
    assert_eq!(phase(cx), Phase::Ended);
}

#[gpui::test]
fn abort_while_autopilot_analyses_stops_the_analysis_and_requeues_the_row(cx: &mut TestAppContext) {
    let (scripted, cx) = frame(&["/p/a.jpg", "/p/b.jpg"], cx);
    scripted.hold_suggestions();
    open(cx);
    let before = scripted.suggest_count();
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    assert_eq!(stages(cx)[1], Stage::Analysing);

    press("export-abort", cx);

    assert!(scripted.last_suggest(|asked| asked.cancel.is_cancelled()), "the analysis was not stopped");
    assert_eq!(scripted.suggest_count(), before + 1);
    assert_eq!(stages(cx), [done("a.png"), Stage::Queued]);
    assert_eq!(phase(cx), Phase::Ended);
}

#[gpui::test]
fn export_again_puts_every_row_back_and_starts_nothing(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    answer(&scripted, ExportOutcome::Failed(Failure::Unreadable), cx);

    press("export-again", cx);

    assert_eq!(stages(cx), [Stage::Queued, Stage::Queued]);
    assert_eq!(phase(cx), Phase::Idle);
    assert_eq!(summary(cx), "2 files ready · nothing written yet");
    assert!(cx.debug_bounds("export-cancel").is_some() && cx.debug_bounds("export-save").is_some());
    assert_eq!(scripted.export_count(), 2, "Export again started something");
}

#[gpui::test]
fn dropping_the_dialog_while_running_stops_the_file_in_progress(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    let dialog = cx.update(|window, cx| cx.new(|cx| ExportDialog::new(window, cx)));
    cx.update(|_, cx| dialog.update(cx, |dialog, cx| dialog.save(cx)));
    cx.run_until_parked();
    assert_eq!(scripted.export_count(), 1);

    let weak = dialog.downgrade();
    drop(dialog);
    cx.run_until_parked();
    assert!(weak.upgrade().is_none(), "the dialog is still held");
    // A released entity's value is dropped at the next flush of effects.
    cx.update(|_, _| {});
    cx.run_until_parked();

    assert!(scripted.last_export(|asked| asked.cancel.is_cancelled()), "the file in progress was left going");
    assert_eq!(scripted.export_count(), 1);
}

// gui-export-3 1.2

fn recorded(path: &str, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        cx.try_global::<crate::export::written::Written>()
            .is_some_and(|written| written.holds(Path::new(path)))
    })
}

#[gpui::test]
fn a_file_written_under_a_numbered_name_is_recorded_under_that_name(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&["/p/beach.jpg"], cx);
    open(cx);
    press("export-save", cx);

    answer(
        &scripted,
        ExportOutcome::Exported { path: "/out/beach_1.png".into(), bytes: 2048, tiles: Vec::new() },
        cx,
    );

    assert!(recorded("/out/beach_1.png", cx), "the path written was not recorded");
    assert!(!recorded("/out/beach.png", cx), "the name asked for was recorded");
}

#[gpui::test]
fn a_stopped_or_failed_file_records_nothing(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&FOUR[..2], cx);
    open(cx);
    press("export-save", cx);
    let failure = Failure::Write { destination: "/out/a.png".into(), message: "denied".into() };
    answer(&scripted, ExportOutcome::Failed(failure), cx);
    press("export-abort", cx);
    answer(&scripted, ExportOutcome::Stopped, cx);

    assert!(
        !recorded("/out/a.png", cx) && !recorded("/out/b.png", cx),
        "a file that wrote nothing was recorded"
    );
}

// gui-export-3 3.1

const DENIED: &str = "Permission denied";

/// A batch of one whose write to `/exports` is refused, ended, with the pointer away from the queue.
fn failed_write(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (scripted, cx) = manual(&["/p/a.jpg"], cx);
    open(cx);
    press("export-save", cx);
    let failure = Failure::Write { destination: "/exports/photo-opai.webp".into(), message: DENIED.into() };
    answer(&scripted, ExportOutcome::Failed(failure), cx);
    cx
}

const REASON: &str = "Couldn't write photo-opai.webp to /exports. Permission denied";

fn bubble(text: &str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(Box::leak(format!("tooltip:{text}").into_boxed_str())).is_some()
}

fn hover(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
}

fn away(cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(point(px(4.0), px(4.0)), None, Modifiers::default());
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
}

#[gpui::test]
fn hovering_a_failed_write_shows_its_composed_reason_to_the_left(cx: &mut TestAppContext) {
    let cx = failed_write(cx);
    assert!(!bubble(REASON, cx), "the reason shows before a hover");

    hover("export-stage-0", cx);

    assert!(bubble(REASON, cx), "the hover did not show the reason");
    let (tooltip, pill) = (cx.debug_bounds("tooltip").unwrap(), cx.debug_bounds("export-stage-0").unwrap());
    assert!((tooltip.right() - (pill.left() - px(8.0))).abs() <= px(0.5), "{tooltip:?} beside {pill:?}");
}

#[gpui::test]
fn a_click_copies_exactly_the_reason_and_the_bubble_confirms_it(cx: &mut TestAppContext) {
    let cx = failed_write(cx);
    hover("export-stage-0", cx);

    press("export-stage-0", cx);

    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
        Some(REASON.to_owned())
    );
    assert!(bubble("Copied to the clipboard", cx), "the bubble does not confirm the copy");
    assert!(!bubble(REASON, cx), "the reason is still shown beside the confirmation");
}

#[gpui::test]
fn leaving_the_pill_and_hovering_again_shows_the_reason(cx: &mut TestAppContext) {
    let cx = failed_write(cx);
    hover("export-stage-0", cx);
    press("export-stage-0", cx);

    away(cx);
    assert!(cx.debug_bounds("tooltip").is_none(), "leaving left the bubble up");

    hover("export-stage-0", cx);
    assert!(bubble(REASON, cx), "a second hover does not read the reason");
}

// gui-export-3 3.2

#[gpui::test]
fn a_done_row_draws_its_written_size_and_the_reveal_control(cx: &mut TestAppContext) {
    let (scripted, cx) = manual(&[], cx);
    let mut record = test_record("/p/a.jpg", 1000, 800);
    record.size = Some(1024 * 1024 * 3 / 2);
    test_admit(vec![record, test_record("/p/b.jpg", 1000, 800), test_record("/p/c.jpg", 1000, 800)], cx);
    pick_all(cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, exported("a.png"), cx);
    answer(&scripted, ExportOutcome::Failed(Failure::Unreadable), cx);

    let line = cx.debug_bounds("export-row-size-0").expect("the size line is drawn");
    let written = cx.debug_bounds("export-row-written-0").expect("the written size is not drawn");
    assert!(written.left() > line.left(), "the written size is not after the source's");
    let dialog = dialog(cx);
    let texts: Vec<String> = cx.update(|_, cx| {
        let dialog = dialog.read(cx);
        let path = PathBuf::from("/p/a.jpg");
        let bytes = super::written_bytes(dialog.batch().stage(&path));
        let facts = dialog.rows(cx).into_iter().find(|(_, row, _)| *row == path).unwrap().2;
        vec![facts.size, bytes.map(crate::export::queue::format_size).unwrap_or_default()]
    });
    assert_eq!(texts, ["1.50 MB", "2.00 KB"]);
    assert!(cx.debug_bounds("export-reveal-0").is_some(), "the Done row has no reveal control");
    assert_eq!(cx.debug_bounds("export-reveal-0").unwrap().size, gpui_kit::size(px(28.0), px(28.0)));

    // Failed, and one not yet written, draw neither.
    for index in [1, 2] {
        assert!(cx.debug_bounds(Box::leak(format!("export-row-written-{index}").into_boxed_str())).is_none());
        assert!(cx.debug_bounds(Box::leak(format!("export-reveal-{index}").into_boxed_str())).is_none());
    }
}

fn revealed(cx: &mut VisualTestContext) -> Vec<PathBuf> {
    cx.update(|_, cx| cx.try_global::<crate::export::written::TestRevealed>().map(|r| r.0.clone()).unwrap_or_default())
}

/// A batch of one written as `beach_1.png` in a real folder, ended: the folder's handle and the path written.
fn written_on_disk(cx: &mut TestAppContext) -> (rust_sak::fs::TempDir, PathBuf, &mut VisualTestContext) {
    let dir = rust_sak::fs::mk_temp_dir("gui-export-reveal").unwrap();
    let path = dir.path().join("beach_1.png");
    std::fs::write(&path, b"written").unwrap();
    let (scripted, cx) = manual(&["/p/beach.jpg"], cx);
    open(cx);
    press("export-save", cx);
    answer(&scripted, ExportOutcome::Exported { path: path.clone(), bytes: 7, tiles: Vec::new() }, cx);
    (dir, path, cx)
}

#[gpui::test]
fn the_reveal_control_shows_the_numbered_file_written(cx: &mut TestAppContext) {
    let (_dir, path, cx) = written_on_disk(cx);

    press("export-reveal-0", cx);

    assert_eq!(revealed(cx), [path]);
    assert!(cx.debug_bounds("reveal-export-failed-notice").is_none());
}

#[gpui::test]
fn a_written_file_deleted_since_raises_the_notice_and_reveals_nothing(cx: &mut TestAppContext) {
    let (_dir, path, cx) = written_on_disk(cx);
    std::fs::remove_file(&path).unwrap();

    press("export-reveal-0", cx);

    assert!(revealed(cx).is_empty(), "a deleted file was revealed");
    assert!(cx.debug_bounds("reveal-export-failed-notice").is_some(), "no notice was raised");
}

// gui-export-3 2.3

#[gpui::test]
fn the_format_menu_flips_above_past_the_card_and_shows_the_checked_format(cx: &mut TestAppContext) {
    // In the 720px window the nine formats do not fit below the trigger, so the menu flips them above it, where
    // they all fit, and the chosen WebP, the last, is in view with its check.
    let (_, cx) = frame(&["/p/a.jpg"], cx);
    cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into()));
    open(cx);
    press("export-format-trigger", cx);

    let menu = cx.debug_bounds("export-format-menu").expect("the format menu did not open");
    let trigger = cx.debug_bounds("export-format-trigger").unwrap();
    let card = cx.debug_bounds("export-format-card").expect("the format card is drawn");
    assert!(
        menu.bottom() <= trigger.top(),
        "the menu did not flip above the trigger: {menu:?} over {trigger:?}"
    );
    assert!(menu.top() < card.top(), "the menu stops at the card: {menu:?} in {card:?}");
    let check = cx.debug_bounds("export-format-check").expect("the chosen format is not checked");
    let webp = 1 + ExportFormat::ALL.iter().position(|format| *format == ExportFormat::Webp).unwrap();
    let item = cx.debug_bounds(Box::leak(format!("export-format-item-{webp}").into_boxed_str())).unwrap();
    assert!(item.contains(&check.center()), "the check is not on WebP: {check:?} on {item:?}");
    assert!(
        item.top() >= menu.top() && item.bottom() <= menu.bottom(),
        "the checked WebP is cut off: {item:?} in {menu:?}"
    );
}

// 3.2

#[gpui::test]
fn the_summary_counts_the_files_ready_in_the_singular_and_the_plural(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg"], cx);
    open(cx);
    assert_eq!(summary(cx), "1 file ready · nothing written yet");
    assert!(cx.debug_bounds("export-overall").is_some(), "the overall bar is not drawn");
    assert_eq!(cx.debug_bounds("export-overall").unwrap().size.height, px(3.0));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    test_admit(["/p/b.jpg", "/p/c.jpg", "/p/d.jpg"].map(|path| test_record(path, 10, 10)).to_vec(), cx);
    pick_all(cx);
    open(cx);
    assert_eq!(summary(cx), "4 files ready · nothing written yet");
}

// 3.3

#[gpui::test]
fn a_rows_name_follows_the_suffix_as_it_is_typed(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/beach.jpg"], cx);
    open(cx);
    assert_eq!(names(cx), ["beach.png"]);

    press("export-suffix", cx);
    cx.simulate_input("-opai");
    cx.run_until_parked();

    assert_eq!(choices(cx).suffix, "-opai", "the suffix was not remembered as it was typed");
    assert_eq!(names(cx), ["beach-opai.png"]);
}

#[gpui::test]
fn the_thumbnail_is_asked_for_framed_at_its_bound_as_a_passing_read(cx: &mut TestAppContext) {
    let (scripted, cx) = frame(&["/p/a.jpg"], cx);
    let framing = crop(10, 20, 300, 200, 0, false, false);
    cx.update(|_, cx| framings::set(Path::new("/p/a.jpg"), Some(framing), cx));
    cx.run_until_parked();
    open(cx);

    let asked = scripted.state().asked.borrow().clone();
    assert!(
        asked.iter().any(|(rendition, keep)| rendition.bound == THUMBNAIL_BOUND
            && rendition.crop == Some(framing)
            && *keep == Keep::Passing),
        "no framed thumbnail at {THUMBNAIL_BOUND} was asked for: {asked:?}"
    );

    let identity = test_record("/p/a.jpg", 1000, 800).identity.unwrap();
    scripted.land(&identity, Some((96, 64)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("export-thumbnail-0").is_some(), "the landed thumbnail is not drawn");
}

// 3.4

#[gpui::test]
fn browse_shows_and_remembers_the_folder_and_a_dismissal_keeps_it(cx: &mut TestAppContext) {
    let (scripted, cx) = frame(&["/p/a.jpg"], cx);
    open(cx);

    scripted.pick_folder_next(Some("/exports"));
    press("export-location-trigger", cx);
    press("export-location-item-1", cx);
    assert_eq!(choices(cx).folder, Some(PathBuf::from("/exports")));
    assert_eq!(scripted.state().folders_opened.borrow().as_slice(), ["Select Directory"]);

    scripted.pick_folder_next(None::<PathBuf>);
    press("export-location-trigger", cx);
    press("export-location-item-1", cx);
    assert_eq!(choices(cx).folder, Some(PathBuf::from("/exports")), "a dismissal dropped the folder");

    press("export-location-trigger", cx);
    press("export-location-item-0", cx);
    assert_eq!(choices(cx).folder, None, "Original directory did not clear the folder");
}

#[gpui::test]
fn switching_overwriting_on_swaps_the_footnote_for_the_warning(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg"], cx);
    open(cx);
    assert!(cx.debug_bounds("export-note-rename").is_some());
    assert!(cx.debug_bounds("export-note-overwrite").is_none());

    press("export-overwrite", cx);
    assert!(choices(cx).overwrite);
    assert!(cx.debug_bounds("export-note-overwrite").is_some(), "the warning is not drawn");
    assert!(cx.debug_bounds("export-note-rename").is_none());
}

// 3.5

#[gpui::test]
fn webp_shows_the_slider_at_the_webp_quality_from_settings(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg", "/p/b.png"], cx);
    cx.update(|_, cx| {
        settings::update(cx, |settings| settings.quality.set(ExportFormat::Webp, Some(42)));
        settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into());
    });
    open(cx);

    assert!(cx.debug_bounds("export-quality").is_some(), "no slider for an all-WebP queue");
    let dialog = dialog(cx);
    assert_eq!(
        cx.update(|_, cx| settings::export::quality_for(&dialog.read(cx).draft, ExportFormat::Webp)),
        Some(42)
    );
    let slider = cx.update(|_, cx| dialog.read(cx).sliders[&ExportFormat::Webp].state.read(cx).value().end());
    assert_eq!(slider, 42.0);
}

#[gpui::test]
fn preserve_over_mixed_formats_hides_the_slider(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg", "/p/b.png"], cx);
    cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = FormatChoice::Preserve));
    open(cx);
    assert!(cx.debug_bounds("export-quality").is_none(), "a slider stands for two formats");

    // And PNG, lossless, has none either.
    cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Png.into()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("export-quality").is_none());
}

#[gpui::test]
fn moving_the_slider_then_cancelling_leaves_the_settings_quality(cx: &mut TestAppContext) {
    let (_, cx) = frame(&["/p/a.jpg"], cx);
    cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Jpeg.into()));
    open(cx);
    let before = cx.update(|_, cx| settings::get(cx).quality);

    // A press near the track's start drags the thumb there.
    let quality = cx.debug_bounds("export-quality").expect("the slider is drawn");
    let at = point(quality.right() - px(24.0 + 10.0 + 100.0), quality.center().y);
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    let dialog = dialog(cx);
    let moved = cx.update(|_, cx| settings::export::quality_for(&dialog.read(cx).draft, ExportFormat::Jpeg));
    assert_ne!(
        moved,
        settings::export::quality_for(&before, ExportFormat::Jpeg),
        "the press did not move the draft"
    );

    press("export-cancel", cx);
    assert!(!up(cx));
    assert_eq!(cx.update(|_, cx| settings::get(cx).quality), before, "cancelling committed the draft");
}
