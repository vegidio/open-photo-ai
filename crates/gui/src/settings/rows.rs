//! What every settings page is built from: `gui_tauri`'s `features/settings/rows.tsx`.
//!
//! One frame rather than one per control, so a row's padding, label size and description cannot drift between pages.

use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::component::{ActiveTheme, WindowExt};
use gpui_kit::*;

use crate::theme::{ActiveAppTheme, RADIUS_LG};
use crate::ui::Switch;

/// The control column, `h-[34px] w-[180px]`: what the select draws at, and what an action in the column is sized to.
pub const CONTROL: Size<Pixels> = size(crate::ui::SELECT_WIDTH, crate::ui::SELECT_HEIGHT);
/// The control column's `text-[13px]`.
pub const CONTROL_TEXT: Pixels = px(13.0);

/// `SettingsCard`: a bordered group of rows, `rounded-lg`, with a `border` rule between each child, so a row never
/// draws its own.
pub fn card(children: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let border = cx.theme().border;
    let mut card = div().flex().flex_col().rounded(RADIUS_LG).border_1().border_color(border);

    for (index, child) in children.into_iter().enumerate() {
        card = card.child(if index == 0 {
            div().child(child)
        } else {
            div().border_t_1().border_color(border).child(child)
        });
    }
    card
}

/// `SettingsRow`'s label over its description: the 14px label and the 12px `foreground-dim` line saying what it means.
pub fn heading(label: impl Into<SharedString>, description: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap_1()
        .child(div().text_sm().line_height(px(20.0)).child(label.into()))
        .child(
            div()
                .text_xs()
                .line_height(relative(1.5))
                .text_color(cx.app_theme().foreground_dim)
                .child(description.into()),
        )
}

/// `SettingsSwitch`: the switch the settings pages draw, its off track on `input` and its thumb on `foreground` in both
/// states, where `background` on the accent track would read as a hole rather than a knob.
pub fn switch(id: impl Into<ElementId>, cx: &App) -> Switch {
    Switch::new(id).thumb_color(cx.theme().foreground)
}

/// `SettingsRow`: `px-4 py-3.5` with `gap-6`, the [`heading`] on the left and the control on the right.
pub fn row(
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .px_4()
        .py(px(14.0))
        .child(heading(label, description, cx))
        .child(control)
        .into_any_element()
}

/// What a typed number commits as: rounded and brought inside `min..=max`, or `None` for text that is not a finite
/// number, which the box answers by going back to the value it held. The rule every typed box on the settings pages
/// shares: the Export page's qualities and the Storage page's days.
///
/// An empty box is `None` rather than the minimum: a user who cleared it has not finished, not asked for the minimum.
pub fn parse_clamped(text: &str, min: f64, max: f64) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let value = text.parse::<f64>().ok().filter(|value| value.is_finite())?;
    Some(value.round().clamp(min, max))
}

/// Raises an error notice: `gui_tauri`'s error tint, the destructive colour at 12% over the popover for the card and 28%
/// for its border, with the text in `destructive-bright`. `selector` names the notice's text for tests.
pub fn notify_failure(selector: &'static str, message: String, window: &mut Window, cx: &mut App) {
    let theme = cx.theme();
    let (popover, danger) = (theme.popover, theme.danger);
    let text = cx.app_theme().destructive_bright;

    let note = Notification::new()
        .with_type(NotificationType::Error)
        .content(move |_, _, _| {
            div()
                .debug_selector(move || selector.into())
                .text_sm()
                .child(message.clone())
                .into_any_element()
        })
        .bg(popover.blend(danger.opacity(0.12)))
        .border_color(popover.blend(danger.opacity(0.28)))
        .text_color(text);

    window.push_notification(note, cx);
}
