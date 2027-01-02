//! Screen 17: the Settings dialog, its page nav and the draft its pages edit.
//!
//! **Every preference on it is a draft until Save.** The draft is this view's own copy of the settings, taken when the
//! view is created (the Settings button creates one, closing drops it), and every control writes to it and nowhere
//! else. Nothing outside the dialog can read it, so nothing outside can act on a preference the user has not kept, and a
//! draft is never written to `gui-settings.json`: [`settings::update`] is the only way to the store and the file, and
//! only Save calls it. Cancel, the close control and Escape drop the view, and the draft with it.
//!
//! A new dialog is a new view, so it always opens on the first page with a fresh draft. Moving between pages keeps the
//! draft. Reset to defaults puts the current page's preferences back to their defaults, in the draft.
//!
//! The Storage page's actions (Free cache, Delete model) are the exception: they act on disk at once and are not
//! drafts, so neither Save nor Cancel changes them. See [`storage`].

use std::rc::Rc;

use gpui_kit::base::{Button as BaseButton, Scrollbar};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use opai::SupportedProviders;

use super::export::{self, ExportControls};
use super::pages::{self, Page, PageId};
use super::storage::{self, StoragePage};
use super::{Settings, enhancements, general, performance};
use crate::analytics;
use crate::i18n::{self, Language};
use crate::settings;
use crate::theme::{RADIUS_MD, TEXT_13};
use crate::ui::{Button, ButtonVariant, modal};

/// The card's width.
pub const WIDTH: Pixels = px(768.0);
/// The card's height.
pub const HEIGHT: Pixels = px(640.0);
/// The nav's width.
pub const NAV_WIDTH: Pixels = px(184.0);
/// A nav item's height.
const NAV_ITEM_HEIGHT: Pixels = px(34.0);
/// The nav's background, `#141417`: the design's own and without a token, a step below `card`, so the nav reads as a
/// column beside the page rather than as part of it.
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
    /// The language the system asked for when the dialog opened, which the General page's select shows while none is
    /// chosen. Asked once rather than per frame: the page draws a live particle sample, so it is drawn every frame.
    detected: Language,
    /// The Export page's sliders and boxes, whose state outlives a render. They show the draft, and write to it.
    export: ExportControls,
    /// The Storage page's measures, its actions in flight, the confirmation and the days box. Not preferences: none of
    /// it is in the draft.
    storage: StoragePage,
    /// Where focus goes when a press inside the dialog lands on nothing focusable, so a box being typed in commits
    /// when the user clicks elsewhere. Inside the overlay, so Escape still reaches the dialog from here.
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// How many times the dialog has been rendered, for the test that it is rebuilt with the modal layer.
    #[cfg(test)]
    pub(crate) renders: usize,
}

impl EventEmitter<Closed> for SettingsDialog {}

impl SettingsDialog {
    /// A dialog on the first page, its draft a copy of the settings in force, offering the processors `providers`
    /// names.
    pub fn new(providers: Option<SupportedProviders>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A previous opt-out Save still waiting for telemetry to stop is drafted from, not drafted over.
        analytics::settle_pending(cx);
        let draft = settings::get(cx);
        let export = ExportControls::new(&draft, window, cx);
        let storage = StoragePage::new(&draft, window, cx);
        let focus = cx.focus_handle();
        let detected = Language::detected();
        Self {
            draft,
            page: pages::PAGES[0].id,
            providers,
            detected,
            export,
            storage,
            focus,
            scroll: ScrollHandle::new(),
            #[cfg(test)]
            renders: 0,
        }
    }

    /// The Storage page's state.
    pub fn storage(&self) -> &StoragePage {
        &self.storage
    }

    pub(super) fn storage_mut(&mut self) -> &mut StoragePage {
        &mut self.storage
    }

    /// The dialog's own focus, which a closed confirmation hands focus back to.
    pub(super) fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The draft as it stands.
    pub fn draft(&self) -> Settings {
        self.draft
    }

    /// The Export page's controls.
    #[cfg(test)]
    pub fn export_controls(&self) -> &ExportControls {
        &self.export
    }

    /// Changes the draft. Nothing outside the dialog sees it.
    pub fn edit(&mut self, edit: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        edit(&mut self.draft);
        cx.notify();
    }

    /// Shows `page`, keeping the draft. The Storage page measures the disk the first time it is shown.
    fn show(&mut self, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        self.page = page;
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        if page == PageId::Storage {
            storage::show(self, window, cx);
        }
        cx.notify();
    }

    /// Commits every box typed in since its last commit, as leaving it would.
    fn flush(&mut self, cx: &App) {
        self.export.flush(&mut self.draft, cx);
        self.storage.flush(&mut self.draft, cx);
    }

    /// Puts the current page's preferences back to their defaults, in the draft. On Storage, the two auto-delete
    /// preferences only: no cache is emptied and no model is deleted or brought back.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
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
    /// What the Save does to analytics is [`analytics::saved`]'s: `settings_saved` names the preferences that changed,
    /// if any did, and never the analytics choice. A Save that turns analytics off first stops telemetry, off the main
    /// thread, and only then puts the settings in force: the dialog closes at once, and the settings follow when the
    /// stop has sent what it held, or sooner if the application quits or Settings opens again.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        // A quality or a number of days typed but not yet committed is kept, as leaving its box would keep it.
        self.flush(cx);
        let before = settings::get(cx);
        let draft = self.draft;
        let after = pages::merge(before, &draft);
        analytics::saved(before, after, cx, move |cx| {
            let language = settings::get(cx).language;
            settings::update(cx, |settings| *settings = pages::merge(*settings, &draft));

            let after = settings::get(cx).language;
            if after != language {
                i18n::apply(general::shown_language(after));
                #[cfg(target_os = "macos")]
                crate::app_menu::relabel(cx);
                cx.refresh_windows();
            }
        });
        cx.emit(Closed);
    }

    /// Cancel, the close control and Escape: closed, with nothing written.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }
}

/// The dialog over its backdrop, for the shell to draw last while it is up. Escape and the close control cancel; a
/// press on the backdrop does nothing. While the Storage page asks to confirm a delete, the confirmation is drawn over
/// it, a sibling of the settings overlay rather than inside it, so Escape in the confirmation reaches only it.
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
        // Not cached: the dialog is drawn inside the overlay's deferred draw, and GPUI 0.3.14 lays out a deferred
        // draw after a re-rendering parent has stopped forcing its cached children to redraw. A cached view there
        // replays a range saved in an older frame, which draws the wrong output or panics in `Scene`. The modal
        // layer around it is cached, which is what keeps the particle field's frames from redrawing the dialog.
        .child(div().flex().flex_1().min_h_0().child(dialog.clone()));

    let settings = modal::overlay("settings", focus, Some(title), card, modal::Dismiss::Escape(cancel), cx);
    match storage::confirmation(dialog, cx) {
        Some(confirmation) => div().child(settings).child(confirmation).into_any_element(),
        None => settings,
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let page = *pages::page(self.page);
        let this = cx.entity().downgrade();
        let theme = cx.theme();
        let (border, muted, foreground) = (theme.border, theme.muted_foreground, theme.foreground);

        let body = match page.id {
            PageId::General => general::body(&self.draft, self.detected, &this, cx).into_any_element(),
            PageId::Performance => {
                performance::body(&self.draft, self.providers.as_ref(), &this, cx).into_any_element()
            }
            PageId::Enhancements => enhancements::body(&self.draft, &this, cx).into_any_element(),
            PageId::Export => {
                self.export.sync(&self.draft, window, cx);
                export::body(&self.export, &self.draft, &this, cx).into_any_element()
            }
            PageId::Storage => {
                self.storage.sync(&self.draft, window, cx);
                storage::body(&self.storage, &self.draft, &this, cx).into_any_element()
            }
        };

        let column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_5()
            .p_6()
            .child(page_header(&page, muted))
            .child(body);
        let pane = self.pane(page.id, column);
        let footer = footer((border, muted, foreground), cx);

        div()
            // A press on anything not focusable in the dialog takes focus here, as GPUI gives it to the innermost tracked
            // handle, so a box being typed in commits when the user clicks elsewhere. A focusable element pressed keeps
            // it.
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .min_h_0()
            .child(nav(pages::PAGES, self.page, cx))
            .child(div().flex().flex_col().flex_1().min_w_0().child(pane).child(footer))
    }
}

impl SettingsDialog {
    /// The pane `column` of page `page` is drawn in: scrolling, except Storage's, which fills it.
    fn pane(&self, page: PageId, column: Div) -> Div {
        if page == PageId::Storage {
            // Storage fills the pane rather than scrolling it: only its list of models scrolls, and a child that fills
            // its parent gets no height inside a scrolling one.
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(column.debug_selector(|| "settings-pane".into()))
        } else {
            // Scrolls rather than clips when a page outgrows the pane, with Kit's thin scrollbar over it.
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    column
                        .id("settings-pane")
                        .debug_selector(|| "settings-pane".into())
                        .track_scroll(&self.scroll)
                        .overflow_y_scroll(),
                )
                .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
        }
    }
}

/// The page's title and description, over its body.
fn page_header(page: &Page, muted: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(6.0))
        // The design's -0.01em letter spacing is not drawn: GPUI has none.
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
                .text_size(TEXT_13)
                .line_height(relative(1.5))
                .text_color(muted)
                .child(t!(page.description).to_string()),
        )
}

/// Reset on the left, Cancel and Save on the right, in the theme's `(border, muted, foreground)`.
///
/// Reset is a quiet text action rather than a third filled button competing with Save. Always enabled: a reset
/// of a page at its defaults is harmless.
fn footer((border, muted, foreground): (Hsla, Hsla, Hsla), cx: &mut Context<SettingsDialog>) -> Div {
    div()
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
                .text_size(TEXT_13)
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
        )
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
                // Selected for assistive technology too: which page is showing is information, not only a colour.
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
                .text_size(TEXT_13)
                .text_color(if selected { foreground } else { muted })
                .when(selected, |this| this.bg(accent))
                .hover(move |style| style.bg(if selected { accent } else { hover }))
                .on_click(cx.listener(move |this, _, window, cx| this.show(id, window, cx)))
                .child(Icon::default().path(page.icon).size(px(16.0)).flex_none())
                .child(div().min_w_0().truncate().child(title))
        }))
}

#[cfg(test)]
mod tests;
