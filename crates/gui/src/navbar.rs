//! The strip across the top of the window, and on macOS the window's title bar.
//!
//! `gui_tauri`'s `Navbar.tsx`: 48px on `card` with a `border` bottom rule, 12px side padding and 86px on the left on
//! macOS, where the system's window controls are drawn over it. It moves the window, as the `data-tauri-drag-region` on
//! the Tauri header does. With no image open it holds the application's name, Settings, About and the version.

use gpui_kit::component::{ActiveTheme, InteractiveElementExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::theme::ActiveAppTheme;
use crate::ui::{Button, ButtonSize, ButtonVariant};

/// The strip's height: `h-12`.
pub const HEIGHT: Pixels = px(48.0);

/// The left padding that keeps the name clear of the window controls drawn over the strip on macOS: `pl-[86px]`, the
/// Wails app's value. Elsewhere the system keeps its own title bar and the strip has the ordinary `px-3`.
const LEFT_PADDING: Pixels = if cfg!(target_os = "macos") { px(86.0) } else { px(12.0) };

/// The navbar, which remembers whether a press on it may still become a window move.
#[derive(Default)]
pub struct Navbar {
    /// Set by a press that no child control took, and cleared by the release or by the move it starts. The pattern
    /// Kit's `TitleBar` uses, so a click on a control inside the strip never drags the window.
    should_move: bool,
}

impl Render for Navbar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let app = cx.app_theme();

        div()
            .id("navbar")
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(HEIGHT)
            .pl(LEFT_PADDING)
            .pr_3()
            .border_b_1()
            .border_color(theme.border)
            .bg(app.card)
            .text_color(theme.foreground)
            // Windows' hit test: the strip is a caption, so the system moves and maximizes the window by it.
            .window_control_area(WindowControlArea::Drag)
            // The system's title-bar double-click action (zoom, minimise or nothing, per System Settings).
            .when(cfg!(target_os = "macos"), |this| {
                this.on_double_click(|_, window, _| window.titlebar_double_click())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| this.should_move = !window.default_prevented()),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.should_move = false))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.should_move = false))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.should_move = false;
                } else if this.should_move {
                    this.should_move = false;
                    window.start_window_move();
                }
            }))
            // `font-medium text-base`.
            .child(div().font_weight(FontWeight::MEDIUM).text_base().line_height(rems(1.5)).child(crate::TITLE))
            .child(div().flex_1())
            // Inert until their dialogs land. Kit's button prevents the default on press, so pressing one never starts a
            // window move.
            .child(
                Button::new("navbar-settings")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label(t!("settings.title").to_string()),
            )
            .child(
                Button::new("navbar-about")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label(t!("navbar.about").to_string()),
            )
            // `mr-2 font-mono text-xs text-foreground-faint`.
            .child(
                div()
                    .mr_2()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .line_height(rems(1.0))
                    .text_color(app.foreground_faint)
                    .child(t!("navbar.version", version = opai::version()).to_string()),
            )
    }
}
