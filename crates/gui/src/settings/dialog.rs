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

use super::pages::{self, Page, PageId};
use super::{Settings, general};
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
    /// The table the nav, the header and Reset read: [`pages::PAGES`], or a test's.
    pages: &'static [Page],
    scroll: ScrollHandle,
}

impl EventEmitter<Closed> for SettingsDialog {}

impl SettingsDialog {
    /// A dialog on the first page, its draft a copy of the settings in force.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::with_pages(pages::PAGES, cx)
    }

    /// [`Self::new`] over another page table.
    pub fn with_pages(pages: &'static [Page], cx: &mut Context<Self>) -> Self {
        Self { draft: settings::get(cx), page: pages[0].id, pages, scroll: ScrollHandle::new() }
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
        for field in pages::page(self.pages, self.page).fields {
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
    /// Not yet sent: `gui_tauri` tracks `settings_saved`, `language_changed`, `background_changed` and
    /// `analytics_changed` here. This crate has no analytics; the `gui-analytics` port adds them.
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
        let page = *pages::page(self.pages, self.page);
        let this = cx.entity().downgrade();
        let theme = cx.theme();
        let (border, muted, foreground) = (theme.border, theme.muted_foreground, theme.foreground);

        let body = match page.id {
            PageId::General => general::body(&self.draft, &this, cx).into_any_element(),
            #[cfg(test)]
            PageId::Test => div().into_any_element(),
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
            .child(nav(self.pages, self.page, cx))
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
    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext};

    use super::{Closed, SettingsDialog};
    use crate::i18n::Language;
    use crate::settings::pages::{PageId, TEST_PAGES};
    use crate::settings::{self, Background, Settings};

    /// A dialog over [`TEST_PAGES`] drawn in a window, with whether it has said it closed.
    fn dialog(
        cx: &mut TestAppContext,
    ) -> (Entity<SettingsDialog>, std::rc::Rc<std::cell::Cell<bool>>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
        });
        let closed = std::rc::Rc::new(std::cell::Cell::new(false));
        let dialog = cx.new(|cx| SettingsDialog::with_pages(TEST_PAGES, cx));
        cx.update({
            let closed = closed.clone();
            |cx| cx.subscribe(&dialog, move |_, _: &Closed, _| closed.set(true)).detach()
        });
        let (_, cx) = cx.add_window_view({
            let dialog = dialog.clone();
            move |_, _| Host(dialog)
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(768.0), gpui_kit::px(640.0)));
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

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn it_opens_on_the_first_page_with_its_title_and_description(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(cx);

        assert_eq!(cx.update(|_, cx| dialog.read(cx).page), PageId::General);
        assert!(cx.debug_bounds("settings-page-title").is_some());
        assert!(cx.debug_bounds("settings-page-description").is_some());
        assert!(cx.debug_bounds("settings-nav-0").is_some() && cx.debug_bounds("settings-nav-1").is_some());
    }

    #[gpui::test]
    fn a_page_change_keeps_the_draft(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(cx);
        edit_all(&dialog, cx);
        let edited = cx.update(|_, cx| dialog.read(cx).draft());

        click("settings-nav-1", cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).page), PageId::Test);
        click("settings-nav-0", cx);

        assert_eq!(cx.update(|_, cx| dialog.read(cx).page), PageId::General);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).draft()), edited);
    }

    #[gpui::test]
    fn reset_changes_only_the_current_pages_fields(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(cx);
        edit_all(&dialog, cx);
        cx.update(|_, cx| dialog.update(cx, |dialog, cx| dialog.edit(|draft| draft.autopilot = false, cx)));

        // The test page holds nothing: Reset there changes nothing.
        click("settings-nav-1", cx);
        click("settings-reset", cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).draft().background), Background::Dotted);

        click("settings-nav-0", cx);
        click("settings-reset", cx);
        let draft = cx.update(|_, cx| dialog.read(cx).draft());
        assert_eq!(draft, Settings { autopilot: false, ..Settings::default() });
        assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default(), "Reset reached the store");
    }

    #[gpui::test]
    fn cancel_closes_and_writes_nothing(cx: &mut TestAppContext) {
        let (dialog, closed, cx) = dialog(cx);
        edit_all(&dialog, cx);

        click("settings-cancel", cx);

        assert!(closed.get(), "Cancel did not close");
        assert_eq!(cx.update(|_, cx| settings::get(cx)), Settings::default());
    }

    #[gpui::test]
    fn toggling_the_analytics_switch_changes_only_the_draft(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(cx);

        click("settings-analytics", cx);

        assert!(!cx.update(|_, cx| dialog.read(cx).draft().analytics), "the switch did not reach the draft");
        assert!(cx.update(|_, cx| settings::get(cx).analytics), "the switch reached the store");
    }

    #[gpui::test]
    fn choosing_the_other_background_changes_only_the_draft(cx: &mut TestAppContext) {
        let (dialog, _, cx) = dialog(cx);
        assert!(cx.debug_bounds("settings-background-particles").is_some(), "the particle sample is not drawn");
        assert!(cx.debug_bounds("settings-background-dotted").is_some(), "the dotted sample is not drawn");

        click("settings-background-dotted", cx);

        assert_eq!(cx.update(|_, cx| dialog.read(cx).draft().background), Background::Dotted);
        assert_eq!(cx.update(|_, cx| settings::get(cx).background), Background::Particles);
    }
}
