//! Screen 17f: the confirmation before a model is deleted.

use super::*;

/// The confirmation's width.
pub(super) const CONFIRM_WIDTH: Pixels = px(440.0);

/// 17f: the delete confirmation over the settings dialog, while it is up. For [`crate::settings::dialog::overlay`] to draw after
/// the settings overlay, as a sibling of it.
pub fn confirmation(dialog: &Entity<SettingsDialog>, cx: &mut App) -> Option<AnyElement> {
    let page = dialog.read(cx).storage();
    let entry = page.asking.clone()?;
    let focus = page.confirm_focus.clone();
    let draft = dialog.read(cx).draft();

    let cancel: modal::OnDismiss = Rc::new({
        let dialog = dialog.downgrade();
        move |window, cx| {
            let _ = dialog.update(cx, |dialog, cx| cancel_ask(dialog, window, cx));
        }
    });
    let theme = cx.theme();
    let (muted, danger, border) = (theme.muted_foreground, theme.danger, theme.border);
    let default = is_default(entry.model, &draft);
    let family = family_label(entry.model.family);
    let size = format_bytes(entry.bytes);
    let title = t!("dialogs.deleteModel.title", model = entry.label).to_string();

    let top = div()
        .flex()
        .gap_4()
        .p_6()
        .pb_5()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(40.0))
                .rounded(px(10.0))
                .bg(danger.opacity(0.12))
                .border_1()
                .border_color(danger.opacity(0.28))
                .child(Icon::default().path(icon::TRASH_2).size(px(20.0)).text_color(danger)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .min_w_0()
                .child(
                    div()
                        .debug_selector(|| "delete-model-title".into())
                        .text_base()
                        .line_height(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.clone()),
                )
                .child(
                    div()
                        .text_size(TEXT_13)
                        .line_height(relative(1.6))
                        .text_color(muted)
                        .child(t!("dialogs.deleteModel.body", size = size.clone()).to_string()),
                ),
        );

    let strip = div()
        .flex()
        .items_center()
        .gap_3()
        .mx_6()
        .px_3()
        .py(px(10.0))
        .rounded(RADIUS_LG)
        .bg(theme.background)
        .border_1()
        .border_color(border)
        .text_size(TEXT_13)
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(div().min_w_0().truncate().child(entry.label))
                .when(default, |this| this.child(default_pill(cx))),
        )
        .child(div().flex_none().text_color(muted).child(family.clone()))
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .font_family(theme.mono_font_family.clone())
                .child(size),
        )
        .when_some(used_label(days_since(entry.last_used, SystemTime::now())), |this, used| {
            this.child(div().flex_none().text_xs().text_color(muted).child(used))
        });

    let warning = default.then(|| {
        div()
            .debug_selector(|| "delete-model-warning".into())
            .mt_3()
            .mx_6()
            .text_xs()
            .line_height(relative(1.6))
            .text_color(cx.app_theme().warning_text)
            .child(t!("dialogs.deleteModel.defaultWarning", enhancement = family).to_string())
    });

    let footer = div()
        .flex()
        .items_center()
        .justify_end()
        .gap_3()
        .mt_5()
        .px_4()
        .py_3()
        .border_t_1()
        .border_color(border)
        .child(
            div().debug_selector(|| "delete-model-cancel".into()).child(
                Button::new("delete-model-cancel")
                    .variant(ButtonVariant::Secondary)
                    .label(t!("common.cancel").to_string())
                    .on_click({
                        let cancel = cancel.clone();
                        move |_, window, cx| cancel(window, cx)
                    }),
            ),
        )
        .child(
            div().debug_selector(|| "delete-model-confirm".into()).child(
                Button::new("delete-model-confirm")
                    .variant(ButtonVariant::Destructive)
                    .label(t!("dialogs.deleteModel.confirm").to_string())
                    .on_click({
                        let dialog = dialog.downgrade();
                        move |_, window, cx| {
                            let _ = dialog.update(cx, |dialog, cx| confirm_delete(dialog, window, cx));
                        }
                    }),
            ),
        );

    let card = modal::surface("delete-model", CONFIRM_WIDTH, cx)
        .child(top)
        .child(strip)
        .children(warning)
        .child(footer);
    Some(modal::stacked(
        "delete-model",
        1,
        &focus,
        Some(title.into()),
        card,
        modal::Dismiss::Escape(cancel),
        cx,
    ))
}
