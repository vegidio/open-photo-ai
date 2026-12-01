//! What every dialog that must be answered is drawn on: the backdrop, the card surface and the close-less title bar.
//!
//! **On Kit's base `Dialog`, controlled by the caller** (`gui-kit-base-primitives`, D5). The caller draws it only while
//! its own state says the dialog is up, so it has no "is open" flag beside that state, and it cannot be dismissed:
//! Escape and a press on the backdrop are both turned off. The backdrop is `black/50` over the whole window, occluding
//! the mouse (the navbar, so the window does not drag, as in `gui_tauri`, and the Autopilot switch included), and the
//! dialog traps focus, so neither a click nor a key, Tab included, reaches anything behind it. The backdrop and the card
//! keep Radix's 200ms fade in; the dialog adds no motion of its own. Kit's *styled* `Dialog` stays rejected: it is
//! opened and closed imperatively and brings a surface the reference does not have.

use std::time::Duration;

use gpui_kit::base::DialogTitle;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::theme::{ActiveAppTheme, RADIUS_XL};

/// Radix's `duration-200` on the overlay's and the card's `fade-in-0`.
const FADE: Duration = Duration::from_millis(200);

/// `DialogTitleBar`'s `h-12`.
pub const TITLE_BAR: Pixels = px(48.0);

/// The backdrop and `card` on it, for a view to draw last while its dialog is up. `name` prefixes the debug selectors
/// (`<name>-overlay`) and the animations; `label` is the dialog's accessible name, its title where it has one.
pub fn overlay(
    name: &'static str,
    focus: &FocusHandle,
    label: Option<SharedString>,
    card: Div,
    cx: &mut App,
) -> AnyElement {
    let overlay = SharedString::from(format!("{name}-overlay"));

    gpui_kit::base::Dialog::new(cx)
        .focus_handle(focus.clone())
        // The caller draws the overlay only while its dialog is up.
        .open(true)
        .close_on_escape(false)
        .close_on_backdrop_press(false)
        .when_some(label, |dialog, label| dialog.accessibility_label(label))
        .backdrop(
            div()
                .id(overlay.clone())
                .debug_selector({
                    let overlay = overlay.clone();
                    move || overlay.to_string()
                })
                .size_full()
                .occlude()
                .bg(black().opacity(0.5))
                .with_animation(
                    SharedString::from(format!("{overlay}-fade")),
                    Animation::new(FADE),
                    |overlay, delta| overlay.opacity(delta),
                ),
        )
        .popup(card.with_animation(
            SharedString::from(format!("{name}-card-fade")),
            Animation::new(FADE),
            |card, delta| card.opacity(delta),
        ))
        .into_any_element()
}

/// The card: `width` wide, `rounded-xl`, `border`, `bg-card`, no padding, `shadow-[0_24px_60px_rgb(0_0_0/0.7)]`. Its
/// debug selector is `<name>-card`.
pub fn surface(name: &'static str, width: Pixels, cx: &App) -> Div {
    div()
        .debug_selector(move || format!("{name}-card"))
        .flex()
        .flex_col()
        .w(width)
        .overflow_hidden()
        .rounded(RADIUS_XL)
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.app_theme().card)
        .text_color(cx.theme().foreground)
        .shadow(vec![BoxShadow::new(px(0.0), px(24.0), black().opacity(0.7)).blur_radius(px(60.0))])
}

/// `DialogTitleBar` with `showCloseButton={false}`: the 48px bar with the `font-semibold text-sm` title at `pl-5`, over
/// a `border-b` rule, and no close box, for a dialog that has to be answered rather than dismissed.
pub fn title_bar(title: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .h(TITLE_BAR)
        .items_center()
        .justify_between()
        .gap_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .pr(px(10.0))
        .pl_5()
        // `text-sm`, at Tailwind's 20px line height.
        .child(
            DialogTitle::new()
                .text_sm()
                .line_height(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
}
