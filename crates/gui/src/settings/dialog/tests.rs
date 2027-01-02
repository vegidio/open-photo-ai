use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit as gpui;
use gpui_kit::{App, AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px};
use opai::{ExecutionProvider, Family, SupportedProviders};

use super::{Closed, SettingsDialog};
use crate::i18n::Language;
use opai::export::{ExportFormat, MetadataChoice};

use std::time::{Duration, SystemTime};

use opai::ModelRef;

use crate::settings::enhancements::{ENHANCEMENTS, default_model, model_options, resolved};
use crate::settings::export::{lossy, quality_for};
use crate::settings::pages::{PAGES, PageId};
use crate::settings::performance::test_report;
use crate::settings::storage::{self, Measure, ModelEntry};
use crate::settings::{self, Background, Settings};

/// An RTX machine's report: TensorRT, CUDA and the CPU.
fn rtx() -> Option<SupportedProviders> {
    Some(test_report(false, true, true, false))
}

/// A machine with no accelerator.
fn cpu_only() -> Option<SupportedProviders> {
    Some(test_report(false, false, false, false))
}

/// A dialog offering `providers`, drawn in a window, with whether it has said it closed. The settings are kept for
/// the session only, after `before` has run on them.
fn dialog(
    providers: Option<SupportedProviders>,
    cx: &mut TestAppContext,
) -> (Entity<SettingsDialog>, Rc<Cell<bool>>, &mut VisualTestContext) {
    dialog_with(providers, None, |_| {}, cx)
}

/// [`dialog`], with the settings stored in `dir` and `before` run on them before the dialog opens.
fn dialog_with(
    providers: Option<SupportedProviders>,
    dir: Option<PathBuf>,
    before: impl FnOnce(&mut App),
    cx: &mut TestAppContext,
) -> (Entity<SettingsDialog>, Rc<Cell<bool>>, &mut VisualTestContext) {
    host(providers, dir, before, false, cx)
}

/// [`dialog_with`], the dialog drawn alone, or inside its overlay (`overlay`) as the shell draws it, where Escape
/// reaches it.
fn host(
    providers: Option<SupportedProviders>,
    dir: Option<PathBuf>,
    before: impl FnOnce(&mut App),
    overlay: bool,
    cx: &mut TestAppContext,
) -> (Entity<SettingsDialog>, Rc<Cell<bool>>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::ui::test_init(cx);
        settings::init_in(cx, dir);
        before(cx);
    });
    cx.run_until_parked();
    let closed = Rc::new(Cell::new(false));
    // Inside its overlay, the host sits in Kit's `Root`, as `gpui_kit::open_window` puts the shell: the root is
    // what turns Tab into a focus move and keeps it inside a focus trap.
    let built = Rc::new(std::cell::RefCell::new(None));
    let (_, cx) = cx.add_window_view({
        let built = built.clone();
        move |window, cx| {
            let host = cx.new(|cx| {
                let dialog = cx.new(|cx| SettingsDialog::new(providers, window, cx));
                let focus = overlay.then(|| {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    focus
                });
                Host { dialog, focus }
            });
            *built.borrow_mut() = Some(host.clone());
            gpui_kit::base::Root::new(host, window, cx)
        }
    });
    let host: Entity<Host> = built.take().expect("the host is built");
    let dialog = cx.update(|_, cx| host.read(cx).dialog.clone());
    cx.update({
        let closed = closed.clone();
        |_, cx| cx.subscribe(&dialog, move |_, _: &Closed, _| closed.set(true)).detach()
    });
    cx.simulate_resize(gpui_kit::size(px(768.0), px(640.0)));
    // Focus and blur, which the Export page's boxes commit on, are reported only in an active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (dialog, closed, cx)
}

struct Host {
    dialog: Entity<SettingsDialog>,
    /// The overlay's focus, when the dialog is drawn inside it.
    focus: Option<gpui_kit::FocusHandle>,
}

impl gpui_kit::Render for Host {
    fn render(&mut self, _: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        use gpui_kit::{ParentElement, Styled};
        let content = match &self.focus {
            Some(focus) => super::overlay(&self.dialog, focus, cx),
            None => gpui_kit::IntoElement::into_any_element(self.dialog.clone()),
        };
        gpui_kit::div().size_full().flex().child(content)
    }
}

/// Every preference General holds, away from its default.
fn edit_all(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.edit(
                |draft| {
                    draft.language = Language::from_tag("de");
                    draft.remember_window = false;
                    draft.background = Background::Dotted;
                    draft.analytics = false;
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
}

/// Where the element `selector` names is drawn: a debug selector has to be `'static`, so a composed one is leaked,
/// which is harmless in a test.
fn bounds(selector: &str, cx: &mut VisualTestContext) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    cx.debug_bounds(selector.to_string().leak())
}

fn click(selector: &str, cx: &mut VisualTestContext) {
    let at = bounds(selector, cx).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

fn draft(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> Settings {
    cx.update(|_, cx| dialog.read(cx).draft())
}

fn page(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> PageId {
    cx.update(|_, cx| dialog.read(cx).page)
}

/// The nav's index of the page `id`, read from the table the nav draws, so a reorder does not break the tests.
fn nav_index(id: PageId) -> usize {
    PAGES.iter().position(|page| page.id == id).expect("the page is not in the nav")
}

/// Shows the page `id`, through its row in the nav.
fn show(id: PageId, cx: &mut VisualTestContext) {
    click(&format!("settings-nav-{}", nav_index(id)), cx);
}

/// How many processor cards are drawn, and which one is chosen.
fn cards(cx: &mut VisualTestContext) -> (usize, Option<usize>) {
    let count = (0..).take_while(|index| bounds(&format!("settings-processor-card-{index}"), cx).is_some());
    let count = count.count();
    let chosen = (0..count).find(|index| bounds(&format!("settings-processor-dot-{index}"), cx).is_some());
    (count, chosen)
}

#[gpui::test]
fn it_opens_on_the_first_page_with_its_title_and_description(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);

    assert_eq!(page(&dialog, cx), PageId::General);
    assert!(cx.debug_bounds("settings-page-title").is_some());
    assert!(cx.debug_bounds("settings-page-description").is_some());
}

#[gpui::test]
fn the_nav_lists_five_pages_and_choosing_each_shows_it(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    assert!(cx.debug_bounds("settings-nav-4").is_some(), "Export is not listed");
    assert!(cx.debug_bounds("settings-nav-5").is_none(), "a sixth page is listed");

    assert_eq!(
        PAGES.iter().map(|page| page.id).collect::<Vec<_>>(),
        [PageId::General, PageId::Performance, PageId::Enhancements, PageId::Storage, PageId::Export],
        "the nav does not read General, Performance, Enhancements, Storage, Export"
    );
    for expected in PAGES {
        show(expected.id, cx);
        assert_eq!(page(&dialog, cx), expected.id);
        assert!(cx.debug_bounds("settings-page-title").is_some(), "{:?} has no title", expected.id);
        assert!(cx.debug_bounds("settings-page-description").is_some(), "{:?} has no description", expected.id);
    }
    assert_eq!(page(&dialog, cx), PageId::Export);
    assert!(cx.debug_bounds("settings-quality-0").is_some(), "the Export body is not drawn");
    show(PageId::Storage, cx);
    assert!(cx.debug_bounds("storage-cache").is_some(), "the Storage body is not drawn");
    show(PageId::Enhancements, cx);
    assert!(cx.debug_bounds("settings-enhancement-0").is_some(), "the Enhancements body is not drawn");
    show(PageId::Performance, cx);
    assert!(cx.debug_bounds("settings-processor-card-0").is_some(), "the Performance body is not drawn");
}

#[gpui::test]
fn a_page_change_keeps_the_draft(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    edit_all(&dialog, cx);
    let edited = draft(&dialog, cx);

    show(PageId::Performance, cx);
    assert_eq!(page(&dialog, cx), PageId::Performance);
    show(PageId::General, cx);

    assert_eq!(page(&dialog, cx), PageId::General);
    assert_eq!(draft(&dialog, cx), edited);
}

#[gpui::test]
fn reset_changes_only_the_current_pages_fields(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    edit_all(&dialog, cx);
    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.edit(
                |draft| {
                    draft.autopilot = false;
                    draft.processor = ExecutionProvider::Cuda;
                },
                cx,
            )
        })
    });

    // Performance holds only the processor.
    show(PageId::Performance, cx);
    click("settings-reset", cx);
    assert_eq!(draft(&dialog, cx).processor, ExecutionProvider::Auto);
    assert_eq!(draft(&dialog, cx).background, Background::Dotted);

    show(PageId::General, cx);
    click("settings-reset", cx);
    assert_eq!(draft(&dialog, cx), Settings { autopilot: false, ..Settings::default() });
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default(), "Reset reached the store");
}

#[gpui::test]
fn cancel_closes_and_writes_nothing(cx: &mut TestAppContext) {
    let (dialog, closed, cx) = dialog(rtx(), cx);
    edit_all(&dialog, cx);

    click("settings-cancel", cx);

    assert!(closed.get(), "Cancel did not close");
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default());
}

#[gpui::test]
fn toggling_the_analytics_switch_changes_only_the_draft(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);

    click("settings-analytics", cx);

    assert!(!draft(&dialog, cx).analytics, "the switch did not reach the draft");
    assert!(cx.update(|_, cx| settings::get(cx).analytics), "the switch reached the store");
}

#[gpui::test]
fn the_window_row_sits_between_language_and_analytics_and_its_switch_changes_only_the_draft_until_save(
    cx: &mut TestAppContext,
) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);
    let (language, window, analytics) = (
        bounds("settings-language-trigger", cx).expect("no language row"),
        bounds("settings-remember-window", cx).expect("no window row"),
        bounds("settings-analytics", cx).expect("no analytics row"),
    );
    assert!(
        language.bottom() <= window.top() && window.bottom() <= analytics.top(),
        "the window row is out of place"
    );
    assert!(draft(&dialog, cx).remember_window, "the switch does not start on");

    click("settings-remember-window", cx);

    assert!(!draft(&dialog, cx).remember_window, "the switch did not reach the draft");
    assert!(cx.update(|_, cx| settings::get(cx).remember_window), "the switch reached the store");
    assert_eq!(written(&dir), None, "the switch wrote the file");

    click("settings-save", cx);

    assert!(closed.get());
    assert!(!cx.update(|_, cx| settings::get(cx).remember_window), "Save did not apply the switch");
    assert_eq!(written(&dir).expect("Save wrote nothing")["remember_window"], false);
}

#[gpui::test]
fn switching_the_window_row_off_and_cancelling_leaves_it_on(cx: &mut TestAppContext) {
    let (dialog, closed, cx) = dialog(rtx(), cx);

    click("settings-remember-window", cx);
    assert!(!draft(&dialog, cx).remember_window, "the switch did not reach the draft");

    click("settings-cancel", cx);

    assert!(closed.get(), "Cancel did not close");
    assert!(cx.update(|_, cx| settings::get(cx).remember_window), "Cancel applied the switch");
}

#[gpui::test]
fn choosing_the_other_background_changes_only_the_draft(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    assert!(cx.debug_bounds("settings-background-particles").is_some(), "the particle sample is not drawn");
    assert!(cx.debug_bounds("settings-background-dotted").is_some(), "the dotted sample is not drawn");

    click("settings-background-dotted", cx);

    assert_eq!(draft(&dialog, cx).background, Background::Dotted);
    assert_eq!(cx.update(|_, cx| settings::get(cx).background), Background::Particles);
}

#[gpui::test]
fn an_rtx_report_draws_four_cards_with_auto_chosen(cx: &mut TestAppContext) {
    let (_, _, cx) = dialog(rtx(), cx);
    show(PageId::Performance, cx);

    assert_eq!(cards(cx), (4, Some(0)));
}

#[gpui::test]
fn a_cpu_only_report_draws_two_cards(cx: &mut TestAppContext) {
    let (_, _, cx) = dialog(cpu_only(), cx);
    show(PageId::Performance, cx);

    assert_eq!(cards(cx), (2, Some(0)));
}

#[gpui::test]
fn a_stored_processor_the_machine_does_not_offer_is_shown_as_auto(cx: &mut TestAppContext) {
    let (dialog, _, cx) =
        dialog_with(cpu_only(), None, |cx| settings::update(cx, |s| s.processor = ExecutionProvider::Cuda), cx);
    show(PageId::Performance, cx);

    assert_eq!(cards(cx), (2, Some(0)), "Auto is not shown chosen");
    assert_eq!(draft(&dialog, cx).processor, ExecutionProvider::Cuda, "the stored choice was repaired");
}

#[gpui::test]
fn after_answering_no_to_tensorrt_cuda_is_shown_chosen(cx: &mut TestAppContext) {
    let (_, _, cx) = dialog_with(rtx(), None, |cx| settings::answer_tensorrt(cx, false), cx);
    show(PageId::Performance, cx);

    // Auto, TensorRT, CUDA, CPU.
    assert_eq!(cards(cx), (4, Some(2)));
}

#[gpui::test]
fn choosing_a_card_changes_only_the_draft(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Performance, cx);

    click("settings-processor-card-1", cx);

    assert_eq!(draft(&dialog, cx).processor, ExecutionProvider::TensorRt);
    assert_eq!(cards(cx), (4, Some(1)));
    assert_eq!(cx.update(|_, cx| settings::get(cx).processor), ExecutionProvider::Auto);
}

/// The page's rows in the order it draws them: Object Removal, then the seven.
fn page_rows() -> Vec<&'static crate::settings::enhancements::Enhancement> {
    crate::settings::enhancements::PRESENTED.iter().collect()
}

#[gpui::test]
fn the_enhancements_page_has_eight_rows_in_apply_order_with_object_removal_first(cx: &mut TestAppContext) {
    let (_, _, cx) = dialog(rtx(), cx);
    show(PageId::Enhancements, cx);

    let rows: Vec<_> = (0..page_rows().len())
        .map(|index| bounds(&format!("settings-enhancement-{index}"), cx).expect("a row is missing"))
        .collect();
    assert_eq!(rows.len(), 8);
    assert!(cx.debug_bounds("settings-enhancement-8").is_none(), "a ninth row is drawn");
    assert_eq!(
        page_rows().iter().map(|row| row.family).collect::<Vec<_>>(),
        Family::APPLY_ORDER,
        "the rows are not in apply order"
    );
    assert!(
        rows.windows(2).all(|pair| pair[0].bottom() <= pair[1].top()),
        "the rows are not stacked in order"
    );
    assert!(rows.iter().all(|row| row.size.height == px(50.0)), "a row is not 50px high");
    assert_eq!(
        ENHANCEMENTS.map(|enhancement| enhancement.family),
        crate::settings::enhancements::ENHANCEMENT_ORDER
    );
}

#[gpui::test]
fn each_select_shows_its_resolved_model_and_lists_every_option_with_rules_between_models(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Enhancements, cx);
    let choices = draft(&dialog, cx).models;

    for (index, enhancement) in page_rows().into_iter().enumerate() {
        let options = model_options(enhancement.family);
        let shown = resolved(&choices, enhancement.family);
        let at = options.iter().position(|option| Some(option.choice) == shown).expect("the default is offered");

        let select = format!("settings-model-{index}");
        let trigger = bounds(&format!("{select}-trigger"), cx).unwrap();
        assert_eq!(trigger.size, gpui_kit::size(px(180.0), px(32.0)), "{select} is not 180×32");
        click(&format!("{select}-trigger"), cx);

        let items: Vec<_> = (0..options.len())
            .map(|item| bounds(&format!("{select}-item-{item}"), cx).unwrap_or_else(|| panic!("{select}")))
            .collect();
        assert!(bounds(&format!("{select}-item-{}", options.len()), cx).is_none(), "{select} lists extras");
        // Item-aligned: the one shown is the one laid over the trigger.
        assert!((items[at].center().y - trigger.center().y).abs() <= px(0.5), "{select} shows another model");
        for (item, option) in options.iter().enumerate().skip(1) {
            let gap = items[item].top() - items[item - 1].bottom();
            assert_eq!(gap, if option.first { px(9.0) } else { px(0.0) }, "{select}, item {item}");
        }

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}

#[gpui::test]
fn choosing_a_model_and_toggling_a_switch_change_only_the_draft(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Enhancements, cx);
    let second = model_options(Family::Denoise)[1].choice;

    click("settings-model-1-trigger", cx);
    click("settings-model-1-item-1", cx);
    click("settings-autopilot-3", cx);

    let draft = draft(&dialog, cx);
    assert_eq!(draft.models.get(Family::Denoise), Some(second));
    assert!(draft.autopilot_excluded.contains(Family::Colorization));
    assert_eq!(draft.autopilot_excluded.iter().count(), 1);
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default(), "an edit reached the store");
}

#[gpui::test]
fn object_removal_offers_dubai_then_abu_dhabi_at_hd_and_sd_and_has_no_autopilot_switch(cx: &mut TestAppContext) {
    let (_, _, cx) = dialog(rtx(), cx);
    show(PageId::Enhancements, cx);

    let options = model_options(Family::ObjectRemoval);
    assert_eq!(
        options.iter().map(|option| option.label_in("en")).collect::<Vec<_>>(),
        ["Dubai HD", "Dubai SD", "Abu Dhabi HD", "Abu Dhabi SD"]
    );
    click("settings-model-0-trigger", cx);
    assert!(bounds("settings-model-0-item-3", cx).is_some(), "Abu Dhabi SD is not offered");
    assert!(
        bounds("settings-model-0-item-4", cx).is_none(),
        "more than the two models at HD and SD is offered"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert!(cx.debug_bounds("settings-autopilot-0").is_none(), "Object Removal has an Autopilot switch");
    assert!(cx.debug_bounds("settings-autopilot-1").is_some(), "Denoise lost its Autopilot switch");
}

#[gpui::test]
fn choosing_dubai_sd_then_cancel_restores_the_choice(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Enhancements, cx);
    let sd = model_options(Family::ObjectRemoval)[1].choice;

    click("settings-model-0-trigger", cx);
    click("settings-model-0-item-1", cx);
    assert_eq!(draft(&dialog, cx).models.get(Family::ObjectRemoval), Some(sd));

    click("settings-cancel", cx);
    assert_eq!(
        cx.update(|_, cx| settings::get(cx)).models.get(Family::ObjectRemoval),
        None,
        "Cancel kept the choice"
    );
}

#[gpui::test]
fn saving_dubai_sd_writes_its_stored_spelling(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (_, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);
    show(PageId::Enhancements, cx);

    click("settings-model-0-trigger", cx);
    click("settings-model-0-item-1", cx);
    click("settings-save", cx);

    assert!(closed.get());
    let json = written(&dir).expect("Save wrote nothing");
    assert_eq!(json["models"], serde_json::json!({"object_removal": "dubai_fp16"}));
}

#[gpui::test]
fn saving_abu_dhabi_sd_writes_its_stored_spelling(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (_, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);
    show(PageId::Enhancements, cx);

    click("settings-model-0-trigger", cx);
    click("settings-model-0-item-3", cx);
    click("settings-save", cx);

    assert!(closed.get());
    let json = written(&dir).expect("Save wrote nothing");
    assert_eq!(json["models"], serde_json::json!({"object_removal": "abudhabi_fp16"}));
}

/// The Export page's row for JPEG: AVIF, HEIC, JPEG, WEBP.
const JPEG_ROW: usize = 2;

/// The value row `index`'s slider holds and the text its box holds.
fn shown(dialog: &Entity<SettingsDialog>, index: usize, cx: &mut VisualTestContext) -> (f32, String) {
    cx.update(|_, cx| dialog.read(cx).export_controls().shown(index, cx))
}

fn jpeg(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> Option<u8> {
    quality_for(&draft(dialog, cx).quality, ExportFormat::Jpeg)
}

/// Focuses row `index`'s box, as a click does, and replaces its text with `text`, typed.
fn type_into(dialog: &Entity<SettingsDialog>, index: usize, text: &str, cx: &mut VisualTestContext) {
    let input = cx.update(|_, cx| dialog.read(cx).export_controls().input(index));
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        window.draw(cx).clear(cx);
    });
    if text.is_empty() {
        cx.simulate_keystrokes("backspace");
    } else {
        cx.simulate_input(text);
    }
    cx.run_until_parked();
}

/// Moves focus out of the box, as a click elsewhere does, and draws the frame that reports it.
fn leave(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.blur(cx);
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_export_page_draws_avif_heic_jpeg_and_webp_each_at_its_default(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);
    assert_eq!(page(&dialog, cx), PageId::Export);

    let rows: Vec<_> = (0..4)
        .map(|index| bounds(&format!("settings-quality-{index}"), cx).expect("a row is missing"))
        .collect();
    assert!(cx.debug_bounds("settings-quality-4").is_none(), "a fifth row is drawn");
    assert!(
        rows.windows(2).all(|pair| pair[0].bottom() <= pair[1].top()),
        "the rows are not stacked in order"
    );
    assert!(rows.iter().all(|row| row.size.height == px(56.0)), "a row is not 56px high");
    assert_eq!(lossy().map(|(format, _)| format).collect::<Vec<_>>(), {
        use ExportFormat::*;
        [Avif, Heic, Jpeg, Webp]
    });

    for (index, default) in [60_u8, 60, 90, 75].into_iter().enumerate() {
        assert_eq!(shown(&dialog, index, cx), (f32::from(default), default.to_string()), "row {index}");
    }
    let jpeg_box = bounds("settings-quality-2-input", cx).unwrap();
    assert_eq!(jpeg_box.size, gpui_kit::size(px(56.0), px(32.0)), "the box is not 56×32");
}

#[gpui::test]
fn an_edit_to_the_draft_reaches_the_slider_and_the_box_on_the_next_render(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| dialog.edit(|draft| draft.quality.set(ExportFormat::Jpeg, Some(33)), cx))
    });
    cx.run_until_parked();

    assert_eq!(shown(&dialog, JPEG_ROW, cx), (33.0, "33".into()));
}

#[gpui::test]
fn a_drag_on_jpegs_slider_changes_only_jpegs_draft_and_box(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    let track = bounds("settings-quality-2-slider", cx).unwrap();
    let (from, to) = (track.center(), gpui_kit::point(track.left() + track.size.width / 4.0, track.center().y));
    // The first move starts the drag and the second is the first it follows, as a pointer's many moves would be.
    cx.simulate_mouse_down(from, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(gpui_kit::point(to.x + px(20.0), to.y), gpui_kit::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.run_until_parked();

    let quality = jpeg(&dialog, cx).unwrap();
    assert!(quality < 40, "the drag left JPEG at {quality}");
    assert_eq!(shown(&dialog, JPEG_ROW, cx), (f32::from(quality), quality.to_string()));
    let others = draft(&dialog, cx).quality;
    assert_eq!(
        [ExportFormat::Avif, ExportFormat::Heic, ExportFormat::Webp].map(|format| quality_for(&others, format)),
        [Some(60), Some(60), Some(75)]
    );
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default(), "the drag reached the store");
}

#[gpui::test]
fn typing_42_then_enter_makes_the_draft_and_the_slider_42(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    type_into(&dialog, JPEG_ROW, "42", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(jpeg(&dialog, cx), Some(42));
    assert_eq!(shown(&dialog, JPEG_ROW, cx), (42.0, "42".into()));
}

#[gpui::test]
fn typing_250_then_leaving_the_box_gives_100(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    type_into(&dialog, JPEG_ROW, "250", cx);
    leave(cx);

    assert_eq!(jpeg(&dialog, cx), Some(100));
    assert_eq!(shown(&dialog, JPEG_ROW, cx), (100.0, "100".into()));
}

#[gpui::test]
fn clearing_the_box_or_typing_text_then_leaving_keeps_the_previous_value(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    for text in ["", "abc"] {
        type_into(&dialog, JPEG_ROW, text, cx);
        leave(cx);

        assert_eq!(jpeg(&dialog, cx), Some(90), "{text:?}");
        assert_eq!(shown(&dialog, JPEG_ROW, cx), (90.0, "90".into()), "{text:?}");
    }
}

#[gpui::test]
fn typing_4_without_committing_leaves_the_draft_and_the_slider(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    type_into(&dialog, JPEG_ROW, "4", cx);

    assert_eq!(jpeg(&dialog, cx), Some(90));
    assert_eq!(shown(&dialog, JPEG_ROW, cx), (90.0, "4".into()));
}

/// A press and release at `at`, drawing the frame that reports any focus change.
fn press_at(at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(at, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(at, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

#[gpui::test]
fn pressing_a_rows_name_while_typing_commits_the_box(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    type_into(&dialog, JPEG_ROW, "42", cx);
    let row = bounds("settings-quality-2", cx).unwrap();
    press_at(gpui_kit::point(row.left() + px(30.0), row.center().y), cx);

    assert_eq!(jpeg(&dialog, cx), Some(42));
    assert_eq!(shown(&dialog, JPEG_ROW, cx), (42.0, "42".into()));
}

#[gpui::test]
fn pressing_inside_the_box_being_typed_in_does_not_commit_it(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    type_into(&dialog, JPEG_ROW, "4", cx);
    press_at(bounds("settings-quality-2-input", cx).unwrap().center(), cx);

    assert_eq!(jpeg(&dialog, cx), Some(90));
    assert_eq!(shown(&dialog, JPEG_ROW, cx).1, "4");
}

#[gpui::test]
fn focusing_a_box_and_leaving_it_untouched_records_no_choice(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);

    let input = cx.update(|_, cx| dialog.read(cx).export_controls().input(JPEG_ROW));
    cx.update(|window, cx| {
        input.update(cx, |input, cx| input.focus(window, cx));
        window.draw(cx).clear(cx);
    });
    cx.simulate_keystrokes("enter");
    leave(cx);

    assert!(draft(&dialog, cx).quality.is_empty(), "an untouched box recorded a choice");
    assert_eq!(shown(&dialog, JPEG_ROW, cx), (90.0, "90".into()));
}

#[gpui::test]
fn reset_on_export_restores_jpeg_and_keeps_the_language(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    edit_all(&dialog, cx);
    show(PageId::Export, cx);
    type_into(&dialog, JPEG_ROW, "42", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(jpeg(&dialog, cx), Some(42));

    click("settings-reset", cx);

    assert_eq!(jpeg(&dialog, cx), Some(90));
    // And with the box still being edited: the typed value does not come back once focus leaves it.
    type_into(&dialog, JPEG_ROW, "55", cx);
    click("settings-reset", cx);
    leave(cx);
    assert_eq!(jpeg(&dialog, cx), Some(90));
    assert!(draft(&dialog, cx).quality.is_empty());
    assert_eq!(shown(&dialog, JPEG_ROW, cx), (90.0, "90".into()));
    assert_eq!(draft(&dialog, cx).language, Language::from_tag("de"), "Reset on Export reached the language");
}

/// Sets JPEG to 42 through its box and moves focus out of it.
fn change_jpeg(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) {
    show(PageId::Export, cx);
    type_into(dialog, JPEG_ROW, "42", cx);
    leave(cx);
    assert_eq!(jpeg(dialog, cx), Some(42));
}

/// The draft's two metadata preferences.
fn metadata(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> (MetadataChoice, bool) {
    let draft = draft(dialog, cx);
    (draft.metadata, draft.remove_location)
}

#[gpui::test]
fn the_metadata_card_is_below_the_qualities_and_changes_only_the_draft_until_save(cx: &mut TestAppContext) {
    let (dialog, closed, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);
    assert_eq!(metadata(&dialog, cx), (MetadataChoice::Keep, true));
    let (quality, control) = (
        bounds("settings-quality-3", cx).unwrap(),
        bounds("settings-metadata-0", cx).expect("no metadata control"),
    );
    assert!(control.top() > quality.bottom(), "the metadata card is not below the qualities");

    click("settings-remove-location", cx);
    assert_eq!(metadata(&dialog, cx), (MetadataChoice::Keep, false));
    click("settings-metadata-1", cx);
    assert_eq!(metadata(&dialog, cx), (MetadataChoice::None, false));
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default(), "an edit reached the store");

    click("settings-save", cx);
    assert!(closed.get());
    let saved = cx.update(|_, cx| settings::get(cx));
    assert_eq!((saved.metadata, saved.remove_location), (MetadataChoice::None, false));
}

#[gpui::test]
fn cancel_after_changing_the_metadata_preferences_leaves_them(cx: &mut TestAppContext) {
    let (_, closed, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);
    click("settings-remove-location", cx);
    click("settings-metadata-1", cx);

    click("settings-cancel", cx);

    assert!(closed.get());
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default());
}

#[gpui::test]
fn removing_all_metadata_locks_the_location_switch_and_keeping_it_brings_the_choice_back(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);
    click("settings-remove-location", cx);
    click("settings-metadata-1", cx);

    click("settings-remove-location", cx);
    assert_eq!(metadata(&dialog, cx), (MetadataChoice::None, false), "the locked switch changed the choice");

    click("settings-metadata-0", cx);
    assert_eq!(metadata(&dialog, cx), (MetadataChoice::Keep, false));
    click("settings-remove-location", cx);
    assert_eq!(metadata(&dialog, cx), (MetadataChoice::Keep, true), "the switch is still locked");
}

#[gpui::test]
fn reset_on_export_restores_the_metadata_preferences(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Export, cx);
    click("settings-remove-location", cx);
    click("settings-metadata-1", cx);

    click("settings-reset", cx);

    assert_eq!(metadata(&dialog, cx), (MetadataChoice::Keep, true));
}

#[gpui::test]
fn save_after_changing_jpeg_writes_its_quality_and_nothing_for_the_others(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);

    change_jpeg(&dialog, cx);
    click("settings-save", cx);

    assert!(closed.get());
    assert_eq!(written(&dir).expect("Save wrote nothing")["quality"], serde_json::json!({"jpeg": 42}));
    assert_eq!(quality_for(&cx.update(|_, cx| settings::get(cx)).quality, ExportFormat::Jpeg), Some(42));
}

#[gpui::test]
fn save_with_jpegs_box_still_being_edited_saves_the_typed_value(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);

    show(PageId::Export, cx);
    type_into(&dialog, JPEG_ROW, "42", cx);
    click("settings-save", cx);

    assert!(closed.get());
    assert_eq!(written(&dir).expect("Save wrote nothing")["quality"], serde_json::json!({"jpeg": 42}));
}

#[gpui::test]
fn cancel_after_changing_jpeg_leaves_the_settings_and_the_file(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);

    change_jpeg(&dialog, cx);
    click("settings-cancel", cx);

    assert!(closed.get());
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default());
    assert_eq!(written(&dir), None, "Cancel wrote the file");
}

#[gpui::test]
fn escape_with_focus_in_jpegs_box_closes_the_dialog_and_writes_nothing(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, closed, cx) = host(rtx(), Some(dir.path().into()), |_| {}, true, cx);

    show(PageId::Export, cx);
    type_into(&dialog, JPEG_ROW, "42", cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert!(closed.get(), "Escape in the box did not close the dialog");
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default());
    assert_eq!(written(&dir), None, "Escape wrote the file");
}

/// What was written to `dir`'s settings file.
fn written(dir: &rust_sak::fs::TempDir) -> Option<serde_json::Value> {
    let bytes = std::fs::read(dir.path().join(settings::FILE)).ok()?;
    Some(serde_json::from_slice(&bytes).unwrap())
}

/// Changes the processor to CUDA, Denoise's model to its second option and Colorization's Autopilot to off, through
/// the pages.
fn change_the_three(cx: &mut VisualTestContext) {
    show(PageId::Performance, cx);
    click("settings-processor-card-2", cx);
    show(PageId::Enhancements, cx);
    click("settings-model-1-trigger", cx);
    click("settings-model-1-item-1", cx);
    click("settings-autopilot-3", cx);
}

#[gpui::test]
fn cancel_after_changing_the_processor_a_model_and_a_switch_writes_nothing(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (_, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);

    change_the_three(cx);
    click("settings-cancel", cx);

    assert!(closed.get());
    assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default());
    assert_eq!(written(&dir), None, "Cancel wrote the file");
}

#[gpui::test]
fn save_writes_the_processor_the_model_and_the_exclusion_in_the_stored_spellings(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (_, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);
    let second = model_options(Family::Denoise)[1].choice;

    change_the_three(cx);
    click("settings-save", cx);

    assert!(closed.get());
    let json = written(&dir).expect("Save wrote nothing");
    assert_eq!(json["processor"], "CUDA");
    assert_eq!(
        json["models"],
        serde_json::json!({"denoise": format!("{}_{}", second.codename, second.precision.as_str())})
    );
    assert_eq!(json["autopilot_excluded"], serde_json::json!(["colorization"]));
}

#[gpui::test]
fn reset_on_enhancements_then_save_writes_neither_models_nor_exclusions(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (_, _, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);

    change_the_three(cx);
    // Object Removal's choice too: the reset clears it with the others.
    click("settings-model-0-trigger", cx);
    click("settings-model-0-item-1", cx);
    click("settings-reset", cx);
    click("settings-save", cx);

    let json = written(&dir).expect("Save wrote nothing");
    assert_eq!(json["processor"], "CUDA", "Reset on Enhancements reached the processor");
    assert!(json.get("models").is_none(), "models written: {json}");
    assert!(json.get("autopilot_excluded").is_none(), "exclusions written: {json}");
}

#[gpui::test]
fn reset_on_performance_after_a_tensorrt_no_saves_auto_and_keeps_the_answer(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (_, _, cx) = dialog_with(rtx(), Some(dir.path().into()), |cx| settings::answer_tensorrt(cx, false), cx);
    assert_eq!(written(&dir).expect("the answer was not written")["processor"], "CUDA");

    show(PageId::Performance, cx);
    click("settings-reset", cx);
    click("settings-save", cx);

    let json = written(&dir).unwrap();
    assert_eq!(json["processor"], "Auto");
    assert_eq!(json["tensorrt_asked"], true, "the reset cleared the answer");
    assert!(cx.update(|_, cx| settings::tensorrt_asked(cx)));
}
// The Storage page. A test has no `Opai`, so the page is fed what a measure would return through its seam.

fn upscale(codename: &'static str) -> ModelRef {
    ModelRef { family: Family::Upscale, codename }
}

/// An installed model last used `days` ago, or never.
fn entry(model: ModelRef, label: &'static str, mib: u64, days: Option<u64>) -> ModelEntry {
    let last_used = days.map(|days| SystemTime::now() - Duration::from_secs(days * 86_400 + 60));
    ModelEntry { model, label, bytes: mib * 1024 * 1024, last_used }
}

/// Stockholm (Denoise's default, never used), Tokyo (Upscale's default, today) and Osaka (Upscale, 45 days ago), in
/// catalogue order. The page lists them Tokyo, Osaka, Stockholm: most recently used first, the never-used last.
fn three() -> Vec<ModelEntry> {
    assert_eq!(default_model(Family::Upscale).unwrap().codename, "tokyo");
    vec![
        entry(ModelRef { family: Family::Denoise, codename: "stockholm" }, "Stockholm", 120, None),
        entry(upscale("tokyo"), "Tokyo", 684, Some(0)),
        entry(upscale("osaka"), "Osaka", 1843, Some(45)),
    ]
}

/// Shows Storage and feeds it `models` and a 1.8 GB cache.
fn storage_with(dialog: &Entity<SettingsDialog>, models: Vec<ModelEntry>, cx: &mut VisualTestContext) {
    show(PageId::Storage, cx);
    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.storage_mut().set_measured(Some(1843 * 1024 * 1024), models);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn measured(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> Measure {
    cx.update(|_, cx| dialog.read(cx).storage().measured().clone())
}

/// The drawn rows' models, top to bottom: each `storage-row-N` drawn, in order of its position on screen.
fn labels(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    let Measure::Ready { models, .. } = measured(dialog, cx) else {
        panic!("the page is not measured")
    };
    let mut drawn: Vec<_> = (0..models.len())
        .map(|index| {
            (
                bounds(&format!("storage-row-{index}"), cx).expect("a row is missing").top(),
                models[index].label,
            )
        })
        .collect();
    drawn.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    drawn.into_iter().map(|(_, label)| label).collect()
}

/// Scrolls row `index` into view and presses its trash button. In a longer language the headers above the list
/// wrap, so fewer rows fit and the last may be scrolled out of view.
fn trash(dialog: &Entity<SettingsDialog>, index: usize, cx: &mut VisualTestContext) {
    let scroll = cx.update(|_, cx| dialog.read(cx).storage().list_scroll());
    scroll.scroll_to_item(index);
    cx.update(|window, cx| {
        // A scroll handle moved from outside tells no view, so the window is redrawn whole, as a wheel would have it.
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    click(&format!("storage-trash-{index}"), cx);
}

fn asking(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> Option<&'static str> {
    cx.update(|_, cx| dialog.read(cx).storage().asking().map(|entry| entry.label))
}

#[gpui::test]
fn showing_general_measures_nothing_and_showing_storage_does(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    show(PageId::Performance, cx);
    assert_eq!(measured(&dialog, cx), Measure::NotYet);

    // No `Ready` application in a test, so the measure has nothing to ask and the page reads as unavailable.
    show(PageId::Storage, cx);
    assert_eq!(measured(&dialog, cx), Measure::Unavailable);
    assert!(cx.debug_bounds("storage-row-0").is_none());
}

#[gpui::test]
fn three_models_draw_three_rows_in_order_with_the_default_badge_on_the_resolved_model_only(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    storage_with(&dialog, three(), cx);
    assert_eq!(labels(&dialog, cx), ["Tokyo", "Osaka", "Stockholm"]);

    let rows: Vec<_> = (0..3)
        .map(|index| bounds(&format!("storage-row-{index}"), cx).expect("a row is missing"))
        .collect();
    assert!(cx.debug_bounds("storage-row-3").is_none(), "a fourth row is drawn");
    assert!(rows.windows(2).all(|pair| pair[0].bottom() <= pair[1].top()), "the rows are out of order");
    assert!(rows.iter().all(|row| row.size.height == px(40.0)), "a row is not 40px high");

    // Tokyo and Stockholm are their enhancements' first models; Osaka is not.
    assert!(cx.debug_bounds("storage-default-0").is_some());
    assert!(cx.debug_bounds("storage-default-1").is_none());
    assert!(cx.debug_bounds("storage-default-2").is_some());
}

#[test]
fn the_total_and_count_are_the_models_sum_and_number() {
    let total = crate::i18n::t_plural_with_in(
        "en",
        "settings.storage.modelsTotal",
        3,
        &[("size", &crate::settings::storage::format_bytes((120 + 684 + 1843) * 1024 * 1024))],
    );
    assert_eq!(total, "2.6 GB · 3 downloaded");
}

#[gpui::test]
fn a_45_day_old_use_is_amber_with_auto_delete_on_at_30_and_not_with_it_off(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    storage_with(&dialog, three(), cx);
    assert!(cx.debug_bounds("storage-used-1-stale").is_some(), "Osaka is not marked");
    assert!(cx.debug_bounds("storage-used-0").is_some(), "Tokyo is marked");
    assert!(cx.debug_bounds("storage-used-2").is_some(), "a model never used is marked");

    click("storage-auto-delete", cx);

    assert!(!draft(&dialog, cx).auto_delete);
    assert!(cx.debug_bounds("storage-used-1").is_some(), "Osaka is still marked with auto-delete off");
}

#[gpui::test]
fn the_switch_changes_only_the_draft_and_disables_the_days_box(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    storage_with(&dialog, three(), cx);

    click("storage-auto-delete", cx);
    assert!(!draft(&dialog, cx).auto_delete);
    assert!(cx.update(|_, cx| settings::get(cx).auto_delete), "the switch reached the store");

    let input = cx.update(|_, cx| dialog.read(cx).storage().days_input());
    press_at(bounds("storage-days", cx).unwrap().center(), cx);
    assert!(
        !cx.update(|window, cx| gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window)),
        "a disabled box took focus"
    );
    cx.simulate_input("9");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| input.read(cx).value().to_string()), "30", "a disabled box took input");
}

/// Replaces the days box's text with `text`, typed.
fn type_days(dialog: &Entity<SettingsDialog>, text: &str, cx: &mut VisualTestContext) {
    let input = cx.update(|_, cx| dialog.read(cx).storage().days_input());
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        window.draw(cx).clear(cx);
    });
    cx.simulate_input(text);
    cx.run_until_parked();
}

#[gpui::test]
fn typing_500_into_the_days_box_then_enter_gives_365(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    storage_with(&dialog, three(), cx);

    type_days(&dialog, "500", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(draft(&dialog, cx).auto_delete_days, 365);
    let input = cx.update(|_, cx| dialog.read(cx).storage().days_input());
    assert_eq!(cx.update(|_, cx| input.read(cx).value().to_string()), "365");
}

#[gpui::test]
fn save_with_the_days_box_still_being_edited_saves_the_typed_days_and_the_switch(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);
    storage_with(&dialog, three(), cx);

    type_days(&dialog, "90", cx);
    click("settings-save", cx);

    assert!(closed.get());
    let json = written(&dir).expect("Save wrote nothing");
    assert_eq!((json["auto_delete"].clone(), json["auto_delete_days"].clone()), (true.into(), 90.into()));
}

#[gpui::test]
fn cancel_after_toggling_auto_delete_writes_nothing(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, closed, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);
    storage_with(&dialog, three(), cx);
    click("storage-auto-delete", cx);
    click("settings-cancel", cx);
    assert!(closed.get());
    assert_eq!(written(&dir), None, "Cancel wrote the file");
    assert!(cx.update(|_, cx| settings::get(cx).auto_delete));
}

#[gpui::test]
fn save_after_toggling_auto_delete_writes_it_off_and_the_days(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-dialog-test").unwrap();
    let (dialog, _, cx) = dialog_with(rtx(), Some(dir.path().into()), |_| {}, cx);
    storage_with(&dialog, three(), cx);
    click("storage-auto-delete", cx);
    click("settings-save", cx);
    let json = written(&dir).expect("Save wrote nothing");
    assert_eq!((json["auto_delete"].clone(), json["auto_delete_days"].clone()), (false.into(), 30.into()));
}

#[gpui::test]
fn reset_on_storage_restores_on_and_30_and_keeps_the_rest(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    edit_all(&dialog, cx);
    storage_with(&dialog, three(), cx);
    click("storage-auto-delete", cx);
    type_days(&dialog, "90", cx);

    click("settings-reset", cx);

    let draft = draft(&dialog, cx);
    assert_eq!((draft.auto_delete, draft.auto_delete_days), (true, 30));
    assert_eq!(draft.language, Language::from_tag("de"), "Reset on Storage reached the language");
    assert!(
        matches!(measured(&dialog, cx), Measure::Ready { models, .. } if models.len() == 3),
        "Reset on Storage reached the measured models"
    );
}

#[gpui::test]
fn the_list_scrolls_while_the_cache_card_and_the_models_header_stay(cx: &mut TestAppContext) {
    let (dialog, _, cx) = dialog(rtx(), cx);
    let many: Vec<_> = (0..20).map(|_| entry(upscale("osaka"), "Osaka", 100, Some(1))).collect();
    storage_with(&dialog, many, cx);

    let list = bounds("storage-list", cx).unwrap();
    assert!(list.size.height < px(20.0 * 40.0), "the list is not bounded by the pane");
    assert!(bounds("storage-models", cx).unwrap().bottom() <= bounds("settings-pane", cx).unwrap().bottom());
    let (cache, header, first) = (
        bounds("storage-cache", cx).unwrap(),
        bounds("storage-models-header", cx).unwrap(),
        bounds("storage-row-0", cx).unwrap(),
    );

    let scroll = cx.update(|_, cx| dialog.read(cx).storage().list_scroll());
    scroll.set_offset(gpui_kit::point(px(0.0), -px(200.0)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();

    assert_eq!(bounds("storage-row-0", cx).unwrap().top(), first.top() - px(200.0), "the list did not scroll");
    assert_eq!(bounds("storage-cache", cx).unwrap(), cache, "the cache card moved");
    assert_eq!(bounds("storage-models-header", cx).unwrap(), header, "the models header moved");
}

#[gpui::test]
fn the_trash_button_asks_about_its_model_and_only_a_default_gets_the_warning(cx: &mut TestAppContext) {
    let (dialog, closed, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);

    trash(&dialog, 1, cx);
    assert_eq!(asking(&dialog, cx), Some("Osaka"));
    assert!(cx.debug_bounds("delete-model-title").is_some(), "the confirmation is not drawn");
    assert!(cx.debug_bounds("delete-model-warning").is_none(), "Osaka is not a default");

    click("delete-model-cancel", cx);
    assert_eq!(asking(&dialog, cx), None);
    assert!(cx.debug_bounds("delete-model-title").is_none());
    assert!(!closed.get(), "Cancel closed the settings dialog");

    trash(&dialog, 0, cx);
    assert_eq!(asking(&dialog, cx), Some("Tokyo"));
    assert!(cx.debug_bounds("delete-model-warning").is_some(), "Tokyo, the default, has no warning");
    assert_eq!(draft(&dialog, cx), Settings::default(), "asking changed the draft");
}

#[gpui::test]
fn escape_in_the_confirmation_closes_only_it_and_keeps_the_draft(cx: &mut TestAppContext) {
    let (dialog, closed, cx) = host(rtx(), None, |_| {}, true, cx);
    edit_all(&dialog, cx);
    let edited = draft(&dialog, cx);
    storage_with(&dialog, three(), cx);
    trash(&dialog, 2, cx);
    let confirm = cx.update(|_, cx| dialog.read(cx).storage().confirm_focus());
    assert!(
        cx.update(|window, cx| confirm.contains_focused(window, cx)),
        "the confirmation does not hold focus"
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert_eq!(asking(&dialog, cx), None, "Escape did not close the confirmation");
    assert!(!closed.get(), "Escape reached the settings dialog");
    assert_eq!(draft(&dialog, cx), edited);
    assert_eq!(page(&dialog, cx), PageId::Storage);

    // And the next Escape, with the confirmation gone, reaches the settings dialog again.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(closed.get(), "focus did not go back to the settings dialog");
}

#[gpui::test]
fn the_confirmation_traps_tab_and_its_backdrop_occludes_the_settings_dialog(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);
    let nav = bounds("settings-nav-0", cx).unwrap().center();
    trash(&dialog, 1, cx);
    let confirm = cx.update(|_, cx| dialog.read(cx).storage().confirm_focus());

    for press in 0..6 {
        crate::ui::test_press("tab", cx);
        assert!(
            cx.update(|window, cx| confirm.contains_focused(window, cx)),
            "Tab {press} left the confirmation"
        );
    }

    cx.simulate_click(nav, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(page(&dialog, cx), PageId::Storage, "a press on the backdrop reached the settings nav");
    assert_eq!(asking(&dialog, cx), Some("Osaka"), "a press on the backdrop closed the confirmation");
}

#[gpui::test]
fn confirming_closes_the_confirmation_and_a_delete_in_flight_disables_every_trash_button(cx: &mut TestAppContext) {
    let (dialog, closed, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);

    trash(&dialog, 2, cx);
    click("delete-model-confirm", cx);
    assert_eq!(asking(&dialog, cx), None, "Delete model did not close the confirmation");
    assert!(!closed.get());

    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.storage_mut().set_deleting(Some(upscale("osaka")));
            cx.notify();
        })
    });
    cx.run_until_parked();
    for index in 0..3 {
        trash(&dialog, index, cx);
        assert_eq!(asking(&dialog, cx), None, "trash button {index} is enabled during a delete");
    }
}

/// Ends a Free cache with `outcome`, as its task finishing would: a test has no `Opai` to clear with.
fn free_ends(
    dialog: &Entity<SettingsDialog>,
    outcome: Result<Option<u64>, opai::StorageError>,
    cx: &mut VisualTestContext,
) {
    cx.update(|window, cx| dialog.update(cx, |dialog, cx| storage::freed(dialog, Ok(outcome), window, cx)));
    cx.run_until_parked();
}

fn cache_bytes(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> Option<u64> {
    match measured(dialog, cx) {
        Measure::Ready { cache, .. } => cache,
        other => panic!("the page is not measured: {other:?}"),
    }
}

#[gpui::test]
fn a_freed_cache_shows_the_new_size_and_cache_is_empty_disabled(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);
    assert!(cx.debug_bounds("storage-free-cache").is_some());

    free_ends(&dialog, Ok(Some(0)), cx);

    assert_eq!(cache_bytes(&dialog, cx), Some(0));
    assert!(cx.debug_bounds("storage-cache-empty").is_some(), "the button does not read Cache is empty");
    assert!(cx.debug_bounds("storage-free-cache").is_none());
    assert!(cx.debug_bounds("storage-free-failed-notice").is_none());
    assert_eq!(draft(&dialog, cx), Settings::default(), "freeing touched the draft");

    // Disabled: a press neither starts another free nor brings the button back.
    click("storage-cache-empty", cx);
    assert!(cx.debug_bounds("storage-cache-empty").is_some());
}

#[gpui::test]
fn a_cache_kept_in_memory_has_no_size_and_can_still_be_freed(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);
    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.storage_mut().set_measured(None, three());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("storage-free-cache").is_some(), "Free cache is not offered for a memory cache");

    free_ends(&dialog, Ok(None), cx);

    assert_eq!(cache_bytes(&dialog, cx), None);
    assert!(cx.debug_bounds("storage-cache-empty").is_some());
}

#[gpui::test]
fn a_failed_free_is_reported_and_keeps_the_size(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);

    free_ends(&dialog, Err(opai::StorageError::Cache("locked".into())), cx);

    assert!(cx.debug_bounds("storage-free-failed-notice").is_some(), "the failure is not reported");
    assert_eq!(cache_bytes(&dialog, cx), Some(1843 * 1024 * 1024), "the size changed");
    assert!(cx.debug_bounds("storage-free-cache").is_some(), "Free cache is not offered again");
}

/// Ends a delete of row `index` of [`three`] with `outcome`, as its task finishing would, with the trash buttons
/// disabled meanwhile as a confirmed delete leaves them.
fn delete_ends(dialog: &Entity<SettingsDialog>, index: usize, outcome: opai::StorageError, cx: &mut VisualTestContext) {
    let entry = three().swap_remove(index);
    cx.update(|window, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.storage_mut().set_deleting(Some(entry.model));
            storage::deleted(dialog, &entry, Ok(Err(outcome)), window, cx);
        })
    });
    cx.run_until_parked();
}

fn trash_enabled(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) -> bool {
    trash(dialog, 2, cx);
    let asked = asking(dialog, cx).is_some();
    click("delete-model-cancel", cx);
    asked
}

#[gpui::test]
fn the_list_is_most_recently_used_first_before_and_after_a_delete(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    let kyoto = entry(upscale("kyoto"), "Kyoto", 300, Some(0));
    let stockholm = entry(ModelRef { family: Family::Denoise, codename: "stockholm" }, "Stockholm", 120, Some(1));
    let osaka = entry(upscale("osaka"), "Osaka", 1843, Some(10));
    // Catalogue order, which is not the order of use.
    storage_with(&dialog, vec![stockholm.clone(), osaka.clone(), kyoto.clone()], cx);
    assert_eq!(labels(&dialog, cx), ["Kyoto", "Stockholm", "Osaka"]);

    // Stockholm is deleted (a test has no `Opai`, so it ends as already gone, which re-measures as a delete does), and
    // the re-measure lists the other two in catalogue order, as `opai` would.
    cx.update(|window, cx| {
        dialog.update(cx, |dialog, cx| {
            storage::deleted(dialog, &stockholm, Ok(Err(opai::StorageError::NotInstalled)), window, cx);
            dialog.storage_mut().set_measured(Some(0), vec![osaka.clone(), kyoto.clone()]);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(labels(&dialog, cx), ["Kyoto", "Osaka"]);
}

#[gpui::test]
fn a_model_in_use_is_reported_and_stays_listed_without_a_re_measure(cx: &mut TestAppContext) {
    let (dialog, closed, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);

    delete_ends(&dialog, 1, opai::StorageError::InUse, cx);

    assert!(cx.debug_bounds("storage-in-use-notice").is_some(), "in use is not reported");
    assert!(
        matches!(measured(&dialog, cx), Measure::Ready { models, .. } if models.len() == 3),
        "the list was measured again or emptied"
    );
    assert!(trash_enabled(&dialog, cx), "the trash buttons stayed disabled");
    assert!(!closed.get());
}

#[gpui::test]
fn a_model_already_gone_re_measures_silently(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);

    delete_ends(&dialog, 2, opai::StorageError::NotInstalled, cx);

    // A test has no `Opai`, so the re-measure it starts finds nothing to ask.
    assert_eq!(measured(&dialog, cx), Measure::Unavailable, "the list was not measured again");
    assert!(cx.debug_bounds("storage-delete-failed-notice").is_none());
    assert!(cx.debug_bounds("storage-in-use-notice").is_none());
}

#[gpui::test]
fn a_failed_delete_is_reported_and_re_measures(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);
    let io = opai::StorageError::Io { path: "models/osaka".into(), source: std::io::Error::other("busy") };

    delete_ends(&dialog, 2, io, cx);

    assert!(cx.debug_bounds("storage-delete-failed-notice").is_some(), "the failure is not reported");
    assert_eq!(measured(&dialog, cx), Measure::Unavailable, "the list was not measured again");
}

#[gpui::test]
fn confirming_with_nothing_to_delete_with_leaves_no_delete_in_flight(cx: &mut TestAppContext) {
    let (dialog, _, cx) = host(rtx(), None, |_| {}, true, cx);
    storage_with(&dialog, three(), cx);

    trash(&dialog, 2, cx);
    click("delete-model-confirm", cx);

    assert_eq!(asking(&dialog, cx), None);
    assert!(trash_enabled(&dialog, cx), "a delete that never started left the trash buttons disabled");
}
