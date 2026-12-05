//! Screen 03: a machine that supports TensorRT is asked, once, whether to use it. `gui_tauri`'s
//! `features/setup/TensorRTDialog.tsx`.
//!
//! Drawn by the shell while its rule says the question is up (see `app::Modal`), so it has no "is open" flag of its own,
//! and it cannot be dismissed: answering is the only way out, and answering is what takes it down. An unanswered
//! question would have to be asked again on the next launch, which is the repetition it exists to avoid. It is drawn on
//! the same overlay as the setup dialog, so it holds focus and blocks what is behind it the same way.
//!
//! The reference's paragraphs are `text-pretty`; GPUI wraps greedily (its `WhiteSpace` has only `Normal` and `Nowrap`),
//! so a paragraph may end on a lone word where the webview would rebalance it.
//!
//! Answering sends `tensorrt_prompt_answered { accepted }`, as `gui_tauri` does.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::image;
use crate::events;
use crate::settings;
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::{Button, ButtonVariant, modal, rich};

/// Records the answer, Yes being `accept`, and sends it.
fn answer(accept: bool, cx: &mut App) {
    settings::answer_tensorrt(cx, accept);
    events::tensorrt_prompt_answered(accept);
}

/// `w-lg`.
pub const WIDTH: Pixels = px(512.0);

/// The logo's `h-24`.
const LOGO_HEIGHT: Pixels = px(96.0);
/// `w-auto` at that height: the source is 474×216.
const LOGO_WIDTH: Pixels = px(96.0 * 474.0 / 216.0);

/// Each answer's `min-w-36`.
const ANSWER_MIN_WIDTH: Pixels = px(144.0);

/// `leading-[1.6]`, on the paragraphs and the footnote.
const LEADING: f32 = 1.6;

/// The question's overlay and card, for the shell to draw last while the question is up.
pub fn overlay(focus: &FocusHandle, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("dialogs.tensorRT.title").to_string());
    let card = card(title.clone(), cx);
    modal::overlay("tensorrt", focus, Some(title), card, modal::Dismiss::None, cx)
}

/// The card: the title bar over the logo, the three paragraphs, the two answers and the footnote.
fn card(title: SharedString, cx: &App) -> Div {
    let theme = cx.theme();
    let paragraph_size = TEXT_13;

    modal::surface("tensorrt", WIDTH, cx).child(modal::title_bar(title, cx)).child(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .p_6()
            .child(
                div()
                    .id("tensorrt-logo")
                    .role(Role::Image)
                    .aria_label(t!("dialogs.tensorRT.logoAlt").to_string())
                    .child(img(image::LOGO_TENSORRT).w(LOGO_WIDTH).h(LOGO_HEIGHT)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_center()
                    .text_size(paragraph_size)
                    .line_height(relative(LEADING))
                    .text_color(theme.foreground)
                    .child(div().child(t!("dialogs.tensorRT.intro").to_string()))
                    // The emphasis is inside the sentence, so it travels with it in translation.
                    .child(div().child(rich::styled(&t!("dialogs.tensorRT.optimization"), Some(white()))))
                    .child(div().child(t!("dialogs.tensorRT.question").to_string())),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div().debug_selector(|| "tensorrt-no".into()).child(
                            Button::new("tensorrt-no")
                                .variant(ButtonVariant::Secondary)
                                .min_w(ANSWER_MIN_WIDTH)
                                .label(t!("common.no").to_string())
                                .on_click(|_, _, cx| answer(false, cx)),
                        ),
                    )
                    .child(
                        div().debug_selector(|| "tensorrt-yes".into()).child(
                            Button::new("tensorrt-yes")
                                .min_w(ANSWER_MIN_WIDTH)
                                .label(t!("common.yes").to_string())
                                .on_click(|_, _, cx| answer(true, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "tensorrt-footer".into())
                    .text_center()
                    .text_xs()
                    .line_height(relative(LEADING))
                    .text_color(cx.app_theme().foreground_dim)
                    .child(rich::styled(&t!("dialogs.tensorRT.footer"), None)),
            ),
    )
}
