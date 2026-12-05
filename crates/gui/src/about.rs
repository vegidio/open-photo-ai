//! Screen 20: the About dialog, what this application is, which build is running and who made it. `gui_tauri`'s
//! `features/navbar/AboutDialog.tsx`.
//!
//! Drawn by the shell while the user has it open (see `app::Modal`), so it has no "is open" flag of its own, and it holds
//! no state: a render function is enough. Its close control, Escape and a press on the backdrop all dismiss it, as
//! Radix's `onOpenChange` does in the reference.
//!
//! The version and the copyright line are selectable, because they are what a user copies into a bug report. Nothing
//! else here is, as nothing else in the window is.
//!
//! The links are Kit's base `Link`, not its styled one: the styled link is always underlined, dims on hover rather than
//! turning `link-hover`, and takes no keyboard focus, where the reference's is underlined only under the pointer and is
//! a focusable control with a ring. Which address a link opens is fixed here by [`Link`], a closed set, so nothing can
//! ask the dialog to open an arbitrary one. GPUI's `open_url` reports nothing back, so a browser that refuses is not
//! logged, as the reference logs it; the dialog stays open and unchanged either way.

use gpui_kit::base::SelectableText;
use gpui_kit::base::actions::Confirm;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::image;
use crate::theme::{RADIUS_SM, TEXT_13};
use crate::ui::modal::{self, OnDismiss};

/// `w-96`.
pub const WIDTH: Pixels = px(384.0);

/// The icon's `size-36`.
const ICON: Pixels = px(144.0);

/// `text-xl`, at Tailwind's 28px line height.
const NAME_SIZE: Pixels = px(20.0);
const NAME_LINE: Pixels = px(28.0);

/// `text-[13px]` at the 1.5 line height the reference inherits from the page.
const LINE_13: Pixels = px(19.5);

/// The rule between the links: `h-3 w-px`.
const RULE_HEIGHT: Pixels = px(12.0);

/// The reference's `focus-visible:ring-2`.
const FOCUS_RING: Pixels = px(2.0);

/// `gui_tauri`'s `APP_COPYRIGHT`. Not translated, as the reference does not translate it.
pub const COPYRIGHT: &str = "© 2025—2026, Vinicius Egidio";

/// The pages the dialog links to: a closed set, so the dialog can only ever open one of these addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// The source repository.
    Repository,
    /// The author's website.
    Website,
}

impl Link {
    /// Every link, in the order the dialog draws them, left to right.
    pub const ALL: [Self; 2] = [Self::Repository, Self::Website];

    /// The address the link opens: `gui_tauri`'s `ipc/links` targets.
    pub fn url(self) -> &'static str {
        match self {
            Self::Repository => "https://github.com/vegidio/open-photo-ai",
            Self::Website => "https://vinicius.io",
        }
    }

    /// What the link reads: `gui_tauri`'s `APP_LINKS`, not translated.
    pub fn label(self) -> &'static str {
        match self {
            Self::Repository => "Github",
            Self::Website => "vinicius.io",
        }
    }

    /// The link's id and debug selector.
    fn id(self) -> &'static str {
        match self {
            Self::Repository => "about-link-repository",
            Self::Website => "about-link-website",
        }
    }
}

/// Opens `link`'s page in the system's default browser. It takes only a [`Link`], so no other address reaches it.
fn open(link: Link, cx: &mut App) {
    cx.open_url(link.url());
}

/// The dialog's overlay and card, for the shell to draw last while it is open. `on_close` is what its close control,
/// Escape and a press on the backdrop do.
pub fn overlay(focus: &FocusHandle, on_close: OnDismiss, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("navbar.about").to_string());
    let card = card(title.clone(), on_close.clone(), cx);
    modal::overlay("about", focus, Some(title), card, modal::Dismiss::Anywhere(on_close), cx)
}

/// The card: the title bar over the icon, the name and version, and the copyright line over the links.
fn card(title: SharedString, on_close: OnDismiss, cx: &App) -> Div {
    let theme = cx.theme();
    let muted = theme.muted_foreground;

    modal::surface("about", WIDTH, cx)
        .child(modal::closable_title_bar("about", title, on_close, cx))
        .child(
            div()
                .debug_selector(|| "about-body".into())
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .pt(px(10.0))
                .px_6()
                .pb_7()
                .child(
                    div()
                        .id("about-icon")
                        .debug_selector(|| "about-icon".into())
                        .role(Role::Image)
                        .aria_label(t!("navbar.about_dialog.iconAlt").to_string())
                        .child(img(image::APP_ICON).size(ICON)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .debug_selector(|| "about-name".into())
                                .font_weight(FontWeight::BOLD)
                                .text_size(NAME_SIZE)
                                .line_height(NAME_LINE)
                                .child(crate::TITLE),
                        )
                        .child(selectable_line(
                            "about-version",
                            t!("navbar.about_dialog.version", version = opai::version()).to_string(),
                            muted,
                        )),
                )
                .child(
                    div()
                        .mt_1p5()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1p5()
                        .child(selectable_line("about-copyright", COPYRIGHT.to_string(), muted))
                        .child(div().flex().items_center().gap_2p5().children(Link::ALL.iter().enumerate().flat_map(
                            |(index, &link)| {
                                let rule = (index > 0).then(|| {
                                    div()
                                        .debug_selector(|| "about-link-rule".into())
                                        .w(px(1.0))
                                        .h(RULE_HEIGHT)
                                        .bg(theme.input)
                                        .into_any_element()
                                });
                                rule.into_iter().chain([link_control(link, cx).into_any_element()])
                            },
                        ))),
                ),
        )
}

/// One of the two selectable lines: `select-text text-[13px] text-muted-foreground`, under the debug selector `id`.
///
/// Kit's base `SelectableText`, not its styled `TextView`: the styled view lays its text out as a Markdown paragraph,
/// and copies it with the paragraph's line break after it, so a version pasted into a bug report would carry a newline
/// the reference's `<span>` never copies. Its base `TextView` is the same engine. `SelectableText` is one plain run, which
/// copies exactly the line.
fn selectable_line(id: &'static str, text: String, color: Hsla) -> Div {
    div()
        .debug_selector(move || id.into())
        .text_size(TEXT_13)
        .line_height(LINE_13)
        .text_color(color)
        .child(SelectableText::new(id, text))
}

/// A link drawn as the reference's: 13px in `link`, turning `link-hover` and underlined under the pointer, with the
/// `ring` band round it while it has focus from the keyboard. Pressing it opens its page and leaves the dialog up.
///
/// Enter opens it too, as it does the reference's `<button>`. Kit's base `Dialog` binds Enter to its own `Confirm` in
/// the dialog's key context, and GPUI dispatches a key binding before any element's key handling, so the link's own
/// Enter activation never sees it. The link answers `Confirm` itself instead: an action bubbles from the focused
/// element, so the link takes it before the dialog does, and only while it has focus.
fn link_control(link: Link, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let (color, hover, ring) = (theme.link, theme.link_hover, theme.ring);

    gpui_kit::base::Link::new(link.id())
        .debug_selector(move || link.id().into())
        .on_activate(move |_, _, cx| open(link, cx))
        .on_action(move |_: &Confirm, _, cx| open(link, cx))
        .cursor_pointer()
        .rounded(RADIUS_SM)
        .text_size(TEXT_13)
        .line_height(LINE_13)
        .text_color(color)
        .hover(move |style| style.text_color(hover).underline())
        .focus_visible(move |style| {
            style.shadow(vec![BoxShadow::new(px(0.0), px(0.0), ring).spread_radius(FOCUS_RING)])
        })
        .child(link.label())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui_kit as gpui;
    use gpui_kit::base::TextSelection;
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
    use rust_i18n::t;

    use super::{COPYRIGHT, Link, WIDTH};
    use crate::app::test_frame;
    use crate::images::files::files;
    use crate::images::{test_admit, test_record};

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn up(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("about-overlay").is_some()
    }

    /// What the dialog must leave as it was: the preferences, the open images and which one is current.
    fn shell_state(cx: &mut VisualTestContext) -> (crate::settings::Settings, Vec<PathBuf>, Option<PathBuf>) {
        cx.update(|_, cx| {
            let files = files(cx).read(cx);
            (
                crate::settings::get(cx),
                files.records().iter().map(|record| record.path.clone()).collect(),
                files.current().map(|record| record.path.clone()),
            )
        })
    }

    /// Selects from just left of `selector`'s text to just right of it, as a mouse drag across the line does.
    fn drag_across(selector: &'static str, cx: &mut VisualTestContext) {
        let line = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"));
        let y = line.center().y;
        cx.simulate_mouse_down(point(line.left() + px(1.0), y), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(line.right() - px(1.0), y), Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(point(line.right() - px(1.0), y), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    fn selected(cx: &mut VisualTestContext) -> String {
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            TextSelection::selected_text(window, cx)
        })
    }

    fn clear_selection(cx: &mut VisualTestContext) {
        cx.update(TextSelection::clear);
    }

    #[gpui::test]
    fn every_part_of_the_card_is_drawn_where_the_reference_puts_it(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        press("navbar-about", cx);

        for selector in [
            "about-card",
            "about-close",
            "about-icon",
            "about-name",
            "about-version",
            "about-copyright",
            "about-link-repository",
            "about-link-rule",
            "about-link-website",
        ] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector} is not drawn");
        }

        let card = cx.debug_bounds("about-card").unwrap();
        assert_eq!(card.size.width, WIDTH);
        // The 48px title bar, the body's 10 + 144 + 16 + 51.5 + 16 + 6 + 45 + 28, and the card's border.
        assert_eq!(card.size.height, px(366.5));
        assert_eq!(cx.debug_bounds("about-icon").unwrap().size, size(px(144.0), px(144.0)));
        assert_eq!(cx.debug_bounds("about-link-rule").unwrap().size, size(px(1.0), px(12.0)));
        // Every line is centred in the card.
        for selector in ["about-icon", "about-name", "about-version", "about-copyright"] {
            let line = cx.debug_bounds(selector).unwrap();
            assert!((line.center().x - card.center().x).abs() <= px(0.5), "{selector} is not centred");
        }
        let (github, website) = (
            cx.debug_bounds("about-link-repository").unwrap(),
            cx.debug_bounds("about-link-website").unwrap(),
        );
        assert!(
            ((github.left() + website.right()) / 2.0 - card.center().x).abs() <= px(0.5),
            "the links are off centre"
        );
    }

    #[gpui::test]
    fn the_version_line_names_the_running_build(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        press("navbar-about", cx);

        drag_across("about-version", cx);

        let expected = t!("navbar.about_dialog.version", version = opai::version()).to_string();
        assert!(expected.ends_with(opai::version()), "{expected}");
        assert_eq!(selected(cx), expected);
    }

    #[gpui::test]
    fn the_about_button_opens_the_dialog_with_or_without_an_image(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        assert!(!up(cx));
        press("navbar-about", cx);
        assert!(up(cx), "the button did not open the dialog with no image open");

        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 640, 480)], cx);
        press("navbar-about", cx);
        assert!(up(cx), "the button did not open the dialog with an image open");
    }

    #[gpui::test]
    fn the_close_control_escape_and_the_backdrop_each_dismiss_it_and_change_nothing(cx: &mut TestAppContext) {
        for way in ["close", "escape", "backdrop"] {
            let (_, cx) = test_frame(cx);
            test_admit(vec![test_record("/photos/a.jpg", 640, 480), test_record("/photos/b.jpg", 640, 480)], cx);
            let before = shell_state(cx);
            press("navbar-about", cx);
            assert!(up(cx));

            match way {
                "close" => press("about-close", cx),
                "escape" => {
                    cx.simulate_keystrokes("escape");
                    cx.run_until_parked();
                }
                _ => {
                    cx.simulate_click(point(px(20.0), px(700.0)), Modifiers::default());
                    cx.run_until_parked();
                }
            }

            assert!(!up(cx), "{way} did not dismiss the dialog");
            assert_eq!(shell_state(cx), before, "{way} changed the shell");
        }
    }

    #[gpui::test]
    fn a_press_on_the_card_leaves_it_up(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        press("navbar-about", cx);
        press("about-name", cx);
        assert!(up(cx));
    }

    #[gpui::test]
    fn each_link_opens_its_page_and_leaves_the_dialog_up(cx: &mut TestAppContext) {
        for link in Link::ALL {
            let (_, cx) = test_frame(cx);
            press("navbar-about", cx);
            press(link.id(), cx);

            assert_eq!(cx.opened_url().as_deref(), Some(link.url()));
            assert!(up(cx), "{link:?} took the dialog down");
        }
    }

    /// Tab reaches the close control and then each link in order, and Space or Enter follows the one with focus, as
    /// either does the reference's `<button>`.
    #[gpui::test]
    fn a_link_opens_from_the_keyboard(cx: &mut TestAppContext) {
        for key in ["space", "enter"] {
            let (_, cx) = test_frame(cx);
            press("navbar-about", cx);
            for key in ["tab", "tab", key] {
                crate::ui::test_press(key, cx);
                cx.run_until_parked();
            }

            assert_eq!(cx.opened_url().as_deref(), Some(Link::Repository.url()), "{key}");
            assert!(up(cx), "following the link with {key} took the dialog down");

            crate::ui::test_press("tab", cx);
            crate::ui::test_press(key, cx);
            cx.run_until_parked();
            assert_eq!(cx.opened_url().as_deref(), Some(Link::Website.url()), "{key}");
            assert!(up(cx), "following the link with {key} took the dialog down");
        }
    }

    /// Enter with no link focused, as when the dialog has just opened, opens nothing.
    #[gpui::test]
    fn enter_away_from_a_link_opens_nothing(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        press("navbar-about", cx);
        crate::ui::test_press("enter", cx);
        cx.run_until_parked();

        assert_eq!(cx.opened_url(), None);
    }

    #[gpui::test]
    fn the_version_and_copyright_lines_are_selectable_and_copied(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        press("navbar-about", cx);
        let version = t!("navbar.about_dialog.version", version = opai::version()).to_string();

        drag_across("about-version", cx);
        assert_eq!(selected(cx), version);
        cx.simulate_keystrokes("cmd-c");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(version.as_str()));

        clear_selection(cx);
        drag_across("about-copyright", cx);
        assert_eq!(selected(cx), COPYRIGHT);
    }

    #[gpui::test]
    fn nothing_else_in_the_dialog_is_selectable(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        press("navbar-about", cx);

        for selector in ["about-name", "about-link-repository", "about-link-website"] {
            clear_selection(cx);
            drag_across(selector, cx);
            assert_eq!(selected(cx), "", "{selector} is selectable");
        }
    }

    #[test]
    fn the_links_open_the_reference_addresses_under_its_labels() {
        assert_eq!(Link::Repository.url(), "https://github.com/vegidio/open-photo-ai");
        assert_eq!(Link::Repository.label(), "Github");
        assert_eq!(Link::Website.url(), "https://vinicius.io");
        assert_eq!(Link::Website.label(), "vinicius.io");
        assert_eq!(Link::ALL, [Link::Repository, Link::Website], "the order the dialog draws them in");
    }

    #[test]
    fn the_copyright_line_is_the_reference_one() {
        assert_eq!(COPYRIGHT, "© 2025—2026, Vinicius Egidio");
    }
}
