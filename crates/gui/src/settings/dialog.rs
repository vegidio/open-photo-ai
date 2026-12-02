//! Screen 17: the Settings dialog. `gui_tauri`'s `features/settings/SettingsDialog.tsx`, `draft.tsx` and
//! `SettingsNav.tsx`.
//!
//! **Every preference on it is a draft until Save.** The draft is this view's own copy of the settings, taken when the
//! view is created (the Settings button creates one, closing drops it), and every control writes to it and nowhere
//! else. Nothing outside the dialog can read it, so nothing outside can act on a preference the user has not kept, and a
//! draft is never written to `gui-settings.json`: [`settings::update`] is the only way to the store and the file, and
//! only Save calls it. Cancel, the close control and Escape drop the view, and the draft with it.
//!
//! A new dialog is a new view, so it always opens on the first page with a fresh draft. Moving between pages keeps the
//! draft. Reset to defaults puts the current page's preferences back to their defaults, in the draft.

use std::rc::Rc;

use gpui_kit::base::{Button as BaseButton, Scrollbar};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use opai::SupportedProviders;

use super::pages::{self, Page, PageId};
use super::{Settings, enhancements, general, performance};
use crate::i18n;
use crate::settings;
use crate::theme::RADIUS_MD;
use crate::ui::{Button, ButtonVariant, modal};

/// The card's `w-3xl`.
pub const WIDTH: Pixels = px(768.0);
/// The card's `h-160`.
pub const HEIGHT: Pixels = px(640.0);
/// The nav's `w-46`.
pub const NAV_WIDTH: Pixels = px(184.0);
/// A nav item's `h-8.5`.
const NAV_ITEM_HEIGHT: Pixels = px(34.0);
/// The nav's `bg-[#141417]`: the design's own and without a token, a step below `card`, so the nav reads as a column
/// beside the page rather than as part of it.
const NAV_BACKGROUND: u32 = 0x141417;

/// What the dialog tells its owner: the user left it, by Save or otherwise.
pub struct Closed;

/// The dialog's content: the nav, the page being viewed, and the footer, over the draft.
pub struct SettingsDialog {
    /// The settings as the dialog has them: what every control reads and writes.
    draft: Settings,
    /// The page showing.
    page: PageId,
    /// What setup reported this machine offers, which the Performance page builds its cards from. A copy taken when
    /// the dialog opens: the report does not change during a session.
    providers: Option<SupportedProviders>,
    scroll: ScrollHandle,
}

impl EventEmitter<Closed> for SettingsDialog {}

impl SettingsDialog {
    /// A dialog on the first page, its draft a copy of the settings in force, offering the processors `providers`
    /// names.
    pub fn new(providers: Option<SupportedProviders>, cx: &mut Context<Self>) -> Self {
        Self { draft: settings::get(cx), page: pages::PAGES[0].id, providers, scroll: ScrollHandle::new() }
    }

    /// The draft as it stands.
    #[cfg(test)]
    pub fn draft(&self) -> Settings {
        self.draft
    }

    /// Changes the draft. Nothing outside the dialog sees it.
    pub fn edit(&mut self, edit: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        edit(&mut self.draft);
        cx.notify();
    }

    /// Shows `page`, keeping the draft.
    fn show(&mut self, page: PageId, cx: &mut Context<Self>) {
        self.page = page;
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    /// Puts the current page's preferences back to their defaults, in the draft.
    fn reset(&mut self, cx: &mut Context<Self>) {
        for field in pages::page(self.page).fields {
            field.reset(&mut self.draft);
        }
        cx.notify();
    }

    /// Save: the surface's preferences from the draft into the store, which writes them, then the new language if it
    /// changed, and closed.
    ///
    /// Only the fields the surface holds are copied ([`pages::merge`]), so a preference outside it that changed while
    /// the dialog was open keeps its newer value.
    ///
    /// Not yet sent: `gui_tauri` tracks one event here, `settings_saved { changed }`, only when Save changed something.
    /// `changed` lists, sorted, the keys of the preferences that changed among `language`, `background`, `processor`,
    /// `models` and `autopilotExcluded`; `analytics` is never listed. This crate has no analytics; the
    /// `gui-analytics` port adds it.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let before = settings::get(cx).language;
        let draft = self.draft;
        settings::update(cx, |settings| *settings = pages::merge(*settings, &draft));

        let after = settings::get(cx).language;
        if after != before {
            i18n::apply(general::shown_language(after));
            cx.refresh_windows();
        }
        cx.emit(Closed);
    }

    /// Cancel, the close control and Escape: closed, with nothing written.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }
}

/// The dialog over its backdrop, for the shell to draw last while it is up. Escape and the close control cancel; a
/// press on the backdrop does nothing.
pub fn overlay(dialog: &Entity<SettingsDialog>, focus: &FocusHandle, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("settings.title").to_string());
    let cancel: modal::OnDismiss = Rc::new({
        let dialog = dialog.downgrade();
        move |_, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.cancel(cx));
        }
    });

    let card = modal::surface("settings", WIDTH, cx)
        .h(HEIGHT)
        .child(modal::closable_title_bar("settings", title.clone(), cancel.clone(), cx))
        .child(div().flex().flex_1().min_h_0().child(dialog.clone()));

    modal::overlay("settings", focus, Some(title), card, modal::Dismiss::Escape(cancel), cx)
}

impl Render for SettingsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = *pages::page(self.page);
        let this = cx.entity().downgrade();
        let theme = cx.theme();
        let (border, muted, foreground) = (theme.border, theme.muted_foreground, theme.foreground);

        let body = match page.id {
            PageId::General => general::body(&self.draft, &this, cx).into_any_element(),
            PageId::Performance => {
                performance::body(&self.draft, self.providers.as_ref(), &this, cx).into_any_element()
            }
            PageId::Enhancements => enhancements::body(&self.draft, &this, cx).into_any_element(),
        };

        // Scrolls rather than clips when a page outgrows the pane, with Kit's thin scrollbar over it.
        let pane = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("settings-pane")
                    .debug_selector(|| "settings-pane".into())
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_5()
                    .p_6()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            // `text-lg font-semibold tracking-[-0.01em]`; GPUI has no letter spacing, so the -0.01em is
                            // not drawn.
                            .child(
                                div()
                                    .debug_selector(|| "settings-page-title".into())
                                    .text_lg()
                                    .line_height(px(28.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t!(page.title).to_string()),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "settings-page-description".into())
                                    .text_size(px(13.0))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(t!(page.description).to_string()),
                            ),
                    )
                    .child(body),
            )
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)));

        // Reset is a quiet text action rather than a third filled button competing with Save. Always enabled: a reset
        // of a page at its defaults is harmless.
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_3()
            .border_t_1()
            .border_color(border)
            .py_3()
            .pr_3()
            .pl_6()
            .child(
                BaseButton::new("settings-reset")
                    .debug_selector(|| "settings-reset".into())
                    .text_size(px(13.0))
                    .line_height(px(20.0))
                    .text_color(muted)
                    .hover(move |style| style.text_color(foreground))
                    .on_click(cx.listener(|this, _, _, cx| this.reset(cx)))
                    .child(t!("settings.reset").to_string()),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div().debug_selector(|| "settings-cancel".into()).child(
                            Button::new("settings-cancel")
                                .variant(ButtonVariant::Secondary)
                                .px_5()
                                .label(t!("common.cancel").to_string())
                                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                        ),
                    )
                    .child(
                        div().debug_selector(|| "settings-save".into()).child(
                            Button::new("settings-save")
                                .px_5()
                                .label(t!("common.save").to_string())
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        ),
                    ),
            );

        div()
            .size_full()
            .flex()
            .min_h_0()
            .child(nav(pages::PAGES, self.page, cx))
            .child(div().flex().flex_col().flex_1().min_w_0().child(pane).child(footer))
    }
}

/// The column on the left: one item per page, the current one marked. Choosing one shows it in the pane.
fn nav(pages: &'static [Page], current: PageId, cx: &mut Context<SettingsDialog>) -> impl IntoElement {
    let theme = cx.theme();
    let (border, accent, muted, foreground) = (theme.border, theme.accent, theme.muted_foreground, theme.foreground);
    let hover = accent.opacity(0.5);

    div()
        .id("settings-nav")
        .role(Role::Navigation)
        .aria_label(t!("settings.title").to_string())
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(2.0))
        .w(NAV_WIDTH)
        .border_r_1()
        .border_color(border)
        .bg(rgb(NAV_BACKGROUND))
        .px_2()
        .py_3()
        .children(pages.iter().enumerate().map(|(index, page)| {
            let selected = page.id == current;
            let id = page.id;
            let title = t!(page.title).to_string();

            BaseButton::new(("settings-nav", index))
                .debug_selector(move || format!("settings-nav-{index}"))
                // `aria-current`: which page is showing is information, not only a colour.
                .selected(selected)
                .accessibility_label(title.clone())
                .flex()
                .flex_none()
                .h(NAV_ITEM_HEIGHT)
                .items_center()
                .justify_start()
                .gap(px(10.0))
                .rounded(RADIUS_MD)
                .px(px(10.0))
                .text_size(px(13.0))
                .text_color(if selected { foreground } else { muted })
                .when(selected, |this| this.bg(accent))
                .hover(move |style| style.bg(if selected { accent } else { hover }))
                .on_click(cx.listener(move |this, _, _, cx| this.show(id, cx)))
                .child(Icon::default().path(page.icon).size(px(16.0)).flex_none())
                .child(div().min_w_0().truncate().child(title))
        }))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{App, AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px};
    use opai::{ExecutionProvider, Family, SupportedProviders};

    use super::{Closed, SettingsDialog};
    use crate::i18n::Language;
    use crate::settings::enhancements::{ENHANCEMENTS, model_options, resolved};
    use crate::settings::pages::{PAGES, PageId};
    use crate::settings::performance::test_report;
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
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, dir);
            before(cx);
        });
        cx.run_until_parked();
        let closed = Rc::new(Cell::new(false));
        let dialog = cx.new(|cx| SettingsDialog::new(providers, cx));
        cx.update({
            let closed = closed.clone();
            |cx| cx.subscribe(&dialog, move |_, _: &Closed, _| closed.set(true)).detach()
        });
        let (_, cx) = cx.add_window_view({
            let dialog = dialog.clone();
            move |_, _| Host(dialog)
        });
        cx.simulate_resize(gpui_kit::size(px(768.0), px(640.0)));
        cx.run_until_parked();
        (dialog, closed, cx)
    }

    struct Host(Entity<SettingsDialog>);

    impl gpui_kit::Render for Host {
        fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
            use gpui_kit::{ParentElement, Styled};
            gpui_kit::div().size_full().flex().child(self.0.clone())
        }
    }

    /// Every preference General holds, away from its default.
    fn edit_all(dialog: &Entity<SettingsDialog>, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.edit(
                    |draft| {
                        draft.language = Language::from_tag("de");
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

    /// Shows the page at `index` in the nav.
    fn show(index: usize, cx: &mut VisualTestContext) {
        click(&format!("settings-nav-{index}"), cx);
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
    fn the_nav_lists_three_pages_and_choosing_each_shows_it(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(rtx(), cx);
        assert!(cx.debug_bounds("settings-nav-3").is_none(), "a fourth page is listed");

        for (index, expected) in PAGES.iter().enumerate() {
            show(index, cx);
            assert_eq!(page(&dialog, cx), expected.id);
            assert!(cx.debug_bounds("settings-page-title").is_some(), "{:?} has no title", expected.id);
            assert!(cx.debug_bounds("settings-page-description").is_some(), "{:?} has no description", expected.id);
        }
        assert!(cx.debug_bounds("settings-enhancement-0").is_some(), "the Enhancements body is not drawn");
        show(1, cx);
        assert!(cx.debug_bounds("settings-processor-card-0").is_some(), "the Performance body is not drawn");
    }

    #[gpui::test]
    fn a_page_change_keeps_the_draft(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(rtx(), cx);
        edit_all(&dialog, cx);
        let edited = draft(&dialog, cx);

        show(1, cx);
        assert_eq!(page(&dialog, cx), PageId::Performance);
        show(0, cx);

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
        show(1, cx);
        click("settings-reset", cx);
        assert_eq!(draft(&dialog, cx).processor, ExecutionProvider::Auto);
        assert_eq!(draft(&dialog, cx).background, Background::Dotted);

        show(0, cx);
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
        show(1, cx);

        assert_eq!(cards(cx), (4, Some(0)));
    }

    #[gpui::test]
    fn a_cpu_only_report_draws_two_cards(cx: &mut TestAppContext) {
        let (_, _, cx) = dialog(cpu_only(), cx);
        show(1, cx);

        assert_eq!(cards(cx), (2, Some(0)));
    }

    #[gpui::test]
    fn a_stored_processor_the_machine_does_not_offer_is_shown_as_auto(cx: &mut TestAppContext) {
        let (dialog, _, cx) =
            dialog_with(cpu_only(), None, |cx| settings::update(cx, |s| s.processor = ExecutionProvider::Cuda), cx);
        show(1, cx);

        assert_eq!(cards(cx), (2, Some(0)), "Auto is not shown chosen");
        assert_eq!(draft(&dialog, cx).processor, ExecutionProvider::Cuda, "the stored choice was repaired");
    }

    #[gpui::test]
    fn after_answering_no_to_tensorrt_cuda_is_shown_chosen(cx: &mut TestAppContext) {
        let (_, _, cx) = dialog_with(rtx(), None, |cx| settings::answer_tensorrt(cx, false), cx);
        show(1, cx);

        // Auto, TensorRT, CUDA, CPU.
        assert_eq!(cards(cx), (4, Some(2)));
    }

    #[gpui::test]
    fn choosing_a_card_changes_only_the_draft(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(rtx(), cx);
        show(1, cx);

        click("settings-processor-card-1", cx);

        assert_eq!(draft(&dialog, cx).processor, ExecutionProvider::TensorRt);
        assert_eq!(cards(cx), (4, Some(1)));
        assert_eq!(cx.update(|_, cx| settings::get(cx).processor), ExecutionProvider::Auto);
    }

    #[gpui::test]
    fn the_enhancements_page_has_seven_rows_in_apply_order(cx: &mut TestAppContext) {
        let (_, _, cx) = dialog(rtx(), cx);
        show(2, cx);

        let rows: Vec<_> = (0..ENHANCEMENTS.len())
            .map(|index| bounds(&format!("settings-enhancement-{index}"), cx).expect("a row is missing"))
            .collect();
        assert!(cx.debug_bounds("settings-enhancement-7").is_none(), "an eighth row is drawn");
        assert!(
            rows.windows(2).all(|pair| pair[0].bottom() <= pair[1].top()),
            "the rows are not stacked in order"
        );
        assert!(rows.iter().all(|row| row.size.height == px(50.0)), "a row is not 50px high");
        assert_eq!(ENHANCEMENTS.map(|enhancement| enhancement.family), Family::APPLY_ORDER);
    }

    #[gpui::test]
    fn each_select_shows_its_resolved_model_and_lists_every_option_with_rules_between_models(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(rtx(), cx);
        show(2, cx);
        let choices = draft(&dialog, cx).models;

        for (index, enhancement) in ENHANCEMENTS.iter().enumerate() {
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
        show(2, cx);
        let second = model_options(Family::Denoise)[1].choice;

        click("settings-model-0-trigger", cx);
        click("settings-model-0-item-1", cx);
        click("settings-autopilot-2", cx);

        let draft = draft(&dialog, cx);
        assert_eq!(draft.models.get(Family::Denoise), Some(second));
        assert!(draft.autopilot_excluded.contains(Family::Colorization));
        assert_eq!(draft.autopilot_excluded.iter().count(), 1);
        assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default(), "an edit reached the store");
    }

    /// What was written to `dir`'s settings file.
    fn written(dir: &rust_sak::fs::TempDir) -> Option<serde_json::Value> {
        let bytes = std::fs::read(dir.path().join(settings::FILE)).ok()?;
        Some(serde_json::from_slice(&bytes).unwrap())
    }

    /// Changes the processor to CUDA, Denoise's model to its second option and Colorization's Autopilot to off, through
    /// the pages.
    fn change_the_three(cx: &mut VisualTestContext) {
        show(1, cx);
        click("settings-processor-card-2", cx);
        show(2, cx);
        click("settings-model-0-trigger", cx);
        click("settings-model-0-item-1", cx);
        click("settings-autopilot-2", cx);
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
    fn save_writes_the_processor_the_model_and_the_exclusion_in_the_references_spellings(cx: &mut TestAppContext) {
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

        show(1, cx);
        click("settings-reset", cx);
        click("settings-save", cx);

        let json = written(&dir).unwrap();
        assert_eq!(json["processor"], "Auto");
        assert_eq!(json["tensorrt_asked"], true, "the reset cleared the answer");
        assert!(cx.update(|_, cx| settings::tensorrt_asked(cx)));
    }
}
