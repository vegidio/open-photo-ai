//! What every dialog is drawn on: the backdrop, the card surface and the title bar.
//!
//! **On Kit's base `Dialog`, controlled by the caller** (`gui-kit-base-primitives`, D5). The caller draws it only while
//! its own state says the dialog is up, so it has no "is open" flag beside that state. How a dialog may be dismissed is
//! the caller's [`Dismiss`]: one that must be answered cannot be, as Escape and a press on the backdrop are both turned
//! off; a dismissible one routes Escape, and its title bar's close control, to the caller, and ignores a press on the
//! backdrop, as `gui_tauri`'s Settings dialog does; and one that any way out answers, the Select faces dialog, routes a
//! press on the backdrop to the same callback as Escape. The backdrop is `black/50` over the whole window, occluding
//! the mouse (the navbar, so the window does not drag, as in `gui_tauri`, and the Autopilot switch included), and the
//! dialog traps focus, so neither a click nor a key, Tab included, reaches anything behind it. The backdrop and the card
//! keep Radix's 200ms fade in; the dialog adds no motion of its own. Kit's *styled* `Dialog` stays rejected: it is
//! opened and closed imperatively and brings a surface the reference does not have.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{DialogChangeReason, DialogTitle};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use rust_i18n::t;

use crate::assets::icon;
use crate::theme::{ActiveAppTheme, RADIUS_MD, RADIUS_XL};

/// Radix's `duration-200` on the overlay's and the card's `fade-in-0`.
const FADE: Duration = Duration::from_millis(200);

/// `DialogTitleBar`'s `h-12`.
pub const TITLE_BAR: Pixels = px(48.0);

/// The close control's `size-7`.
const CLOSE: Pixels = px(28.0);

/// What a dismissal calls.
pub type OnDismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// How a dialog may be dismissed.
#[derive(Clone)]
pub enum Dismiss {
    /// It must be answered: neither Escape nor a press on the backdrop closes it (setup, TensorRT).
    None,
    /// Escape, and the title bar's close control ([`closable_title_bar`]), call this; a press on the backdrop does
    /// nothing (Settings).
    Escape(OnDismiss),
    /// Escape, the close control and a press on the backdrop all call this: a dialog where a stray click is an answer
    /// (Select faces).
    Anywhere(OnDismiss),
}

impl Dismiss {
    fn callback(&self) -> Option<&OnDismiss> {
        match self {
            Self::None => None,
            Self::Escape(on_dismiss) | Self::Anywhere(on_dismiss) => Some(on_dismiss),
        }
    }
}

/// The backdrop and `card` on it, for a view to draw last while its dialog is up. `name` prefixes the debug selectors
/// (`<name>-overlay`) and the animations; `label` is the dialog's accessible name, its title where it has one.
/// `dismiss` says what Escape and a press on the backdrop do.
pub fn overlay(
    name: &'static str,
    focus: &FocusHandle,
    label: Option<SharedString>,
    card: Div,
    dismiss: Dismiss,
    cx: &mut App,
) -> AnyElement {
    stacked(name, 0, focus, label, card, dismiss, cx)
}

/// [`overlay`] at `layer`, for a dialog opened from inside another: layer 1 is drawn over layer 0, with its own focus
/// trap, so the newer dialog is the one Escape and Tab reach and its backdrop occludes the dialog below. Draw it as a
/// sibling of the lower overlay, not inside its card, so Escape in it never bubbles to the dialog below.
pub fn stacked(
    name: &'static str,
    layer: usize,
    focus: &FocusHandle,
    label: Option<SharedString>,
    card: Div,
    dismiss: Dismiss,
    cx: &mut App,
) -> AnyElement {
    let overlay = SharedString::from(format!("{name}-overlay"));
    // The press is taken on the backdrop drawn here rather than through Kit's `close_on_backdrop_press`: Kit listens on
    // the host beneath, and this backdrop occludes it, which is what keeps a press from reaching the navbar.
    let answers_backdrop = matches!(dismiss, Dismiss::Anywhere(_));
    let on_backdrop = match &dismiss {
        Dismiss::Anywhere(on_dismiss) => Some(on_dismiss.clone()),
        Dismiss::None | Dismiss::Escape(_) => None,
    };

    gpui_kit::base::Dialog::new(cx)
        .layer(layer, true)
        .focus_handle(focus.clone())
        // The caller draws the overlay only while its dialog is up.
        .open(true)
        .close_on_escape(dismiss.callback().is_some())
        .close_on_backdrop_press(false)
        .when_some(dismiss.callback().cloned(), |dialog, on_dismiss| {
            // Only Escape reaches here: the backdrop is answered below, and the dialog has no trigger or Confirm of its
            // own to close it.
            dialog.on_open_change(move |open, reason, window, cx| {
                if !open && reason == DialogChangeReason::Cancel {
                    on_dismiss(window, cx);
                }
            })
        })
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
                .when_some(on_backdrop, |backdrop, on_dismiss| {
                    backdrop.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        on_dismiss(window, cx);
                    })
                })
                .bg(black().opacity(0.5))
                .with_animation(
                    SharedString::from(format!("{overlay}-fade")),
                    Animation::new(FADE),
                    |overlay, delta| overlay.opacity(delta),
                ),
        )
        // A press on the card is not one on the backdrop beneath it.
        .popup(card.when(answers_backdrop, Div::occlude).with_animation(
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
pub fn title_bar(title: impl Into<SharedString>, cx: &App) -> Div {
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

/// `DialogTitleBar` with its close box: [`title_bar`] with a 28px ghost control on the right holding Lucide's `x` at
/// 16px, `muted-foreground` turning `foreground` on `accent` under the pointer. `on_close` is what pressing it does,
/// which for a dismissible dialog is what Escape does.
pub fn closable_title_bar(
    name: &'static str,
    title: impl Into<SharedString>,
    on_close: OnDismiss,
    cx: &App,
) -> impl IntoElement {
    title_bar(title, cx).child(
        close_button(format!("{name}-close"), move |window, cx| on_close(window, cx), cx)
            .flex()
            .items_center()
            .justify_center(),
    )
}

/// A dialog's or panel's close box, `id` and selected by it: a 28px ghost control holding Lucide's `x` at 16px,
/// `muted-foreground` turning `foreground` on `accent` under the pointer, named Close. `on_close` is what pressing it
/// does.
pub fn close_button(
    id: impl Into<SharedString>,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> gpui_kit::base::Button {
    let id: SharedString = id.into();
    let theme = cx.theme();
    let (muted, foreground, accent) = (theme.muted_foreground, theme.foreground, theme.accent);
    let selector = id.clone();
    gpui_kit::base::Button::new(id)
        .debug_selector(move || selector.to_string())
        .accessibility_label(t!("common.close").to_string())
        .flex_none()
        .size(CLOSE)
        .rounded(RADIUS_MD)
        .text_color(muted)
        .hover(move |style| style.bg(accent).text_color(foreground))
        .on_click(move |_, window, cx| on_close(window, cx))
        // The heavier 1.75 stroke every close box in this design is drawn at.
        .child(Icon::default().path(icon::X).size(px(16.0)))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{
        AnyElement, Context, FocusHandle, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext,
        VisualTestContext, Window, div, point, px, size,
    };

    use super::{Dismiss, OnDismiss, overlay, surface};

    /// How the harness's overlay may be dismissed.
    #[derive(Clone, Copy, Debug)]
    enum Kind {
        Answered,
        Escape,
        Anywhere,
    }

    /// A window drawing one overlay, dismissible or not, that counts what reached its dismissal.
    struct Harness {
        focus: FocusHandle,
        kind: Kind,
        dismissed: Rc<Cell<usize>>,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let dismissed = self.dismissed.clone();
            let count: OnDismiss = Rc::new(move |_, _| dismissed.set(dismissed.get() + 1));
            let dismiss = match self.kind {
                Kind::Answered => Dismiss::None,
                Kind::Escape => Dismiss::Escape(count),
                Kind::Anywhere => Dismiss::Anywhere(count),
            };
            let card = surface("test", px(200.0), cx).h(px(100.0)).child(div().child("card"));
            let overlay: AnyElement = overlay("test", &self.focus, None, card, dismiss, cx);
            div().size_full().child(overlay)
        }
    }

    fn harness(kind: Kind, cx: &mut TestAppContext) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
        cx.update(crate::ui::test_init);
        let dismissed = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let dismissed = dismissed.clone();
            move |window, cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                Harness { focus, kind, dismissed }
            }
        });
        cx.simulate_resize(size(px(800.0), px(600.0)));
        cx.run_until_parked();
        (dismissed, cx)
    }

    #[gpui::test]
    fn escape_reaches_a_dismissible_overlay(cx: &mut TestAppContext) {
        let (dismissed, cx) = harness(Kind::Escape, cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(dismissed.get(), 1);
    }

    #[gpui::test]
    fn escape_does_nothing_to_an_overlay_that_must_be_answered(cx: &mut TestAppContext) {
        let (dismissed, cx) = harness(Kind::Answered, cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(dismissed.get(), 0);
        assert!(cx.debug_bounds("test-overlay").is_some());
    }

    #[gpui::test]
    fn a_backdrop_press_never_dismisses_a_dialog_that_does_not_ask_for_it(cx: &mut TestAppContext) {
        for kind in [Kind::Escape, Kind::Answered] {
            let (dismissed, cx) = harness(kind, cx);
            cx.simulate_click(point(px(10.0), px(10.0)), Modifiers::default());
            assert_eq!(dismissed.get(), 0, "{kind:?}");
        }
    }

    #[gpui::test]
    fn a_dialog_dismissed_anywhere_answers_a_backdrop_press_and_escape(cx: &mut TestAppContext) {
        let (dismissed, cx) = harness(Kind::Anywhere, cx);
        cx.simulate_click(point(px(10.0), px(10.0)), Modifiers::default());
        assert_eq!(dismissed.get(), 1, "a backdrop press did not dismiss");

        let (dismissed, cx) = harness(Kind::Anywhere, cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(dismissed.get(), 1, "Escape did not dismiss");

        // A press on the card itself is not one on the backdrop.
        let (dismissed, cx) = harness(Kind::Anywhere, cx);
        cx.simulate_click(point(px(400.0), px(300.0)), Modifiers::default());
        assert_eq!(dismissed.get(), 0, "a press on the card dismissed");
    }
}
