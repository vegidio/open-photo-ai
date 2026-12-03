//! Screen 17e: the Storage page's cards, table and auto-delete row.

use super::*;

/// The table's columns after the name: `128px 72px 88px 28px`, with `gap-3`.
pub(super) const FAMILY_COLUMN: Pixels = px(128.0);
pub(super) const SIZE_COLUMN: Pixels = px(72.0);
pub(super) const USED_COLUMN: Pixels = px(88.0);
pub(super) const TRASH: Pixels = px(28.0);
/// The column header's `h-8` and a row's `h-10`.
pub(super) const HEADER_HEIGHT: Pixels = px(32.0);
pub(super) const ROW_HEIGHT: Pixels = px(40.0);
/// The Free cache button's `120×34`.
pub(super) const FREE_SIZE: Size<Pixels> = size(px(120.0), px(34.0));
/// The days box's `56×30`.
pub(super) const DAYS_SIZE: Size<Pixels> = size(px(56.0), px(30.0));
/// The design's red, `rgba(239,68,68,…)` (Tailwind's `red-500`): the asked-about row's 8% tint and the trash button's
/// 14% under the pointer. No token: `danger` is the lighter `#f87171`, which the icon takes.
pub(super) const RED: u32 = 0xef4444;

/// A label with its figure beside it in 13px mono, `items-baseline gap-2`: "Image cache  1.8 GB".
pub(super) fn titled(title: String, figure: String, cx: &App) -> Div {
    let theme = cx.theme();
    div().flex().items_baseline().gap_2().text_sm().line_height(px(20.0)).child(title).child(
        div()
            .debug_selector(|| "storage-figure".into())
            .text_size(TEXT_13)
            .text_color(theme.muted_foreground)
            .font_family(theme.mono_font_family.clone())
            .child(figure),
    )
}

/// The Default pill: `h-[18px] px-1.5 rounded-full text-[11px]` on `muted`.
pub(super) fn default_pill(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.0))
        .px(px(6.0))
        .rounded_full()
        .text_size(px(11.0))
        .text_color(theme.muted_foreground)
        .bg(theme.muted)
        .child(t!("settings.storage.default").to_string())
}

/// The page: the image cache card over the models card, which fills the pane and scrolls only its list.
pub fn body(page: &StoragePage, draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap_5()
        .child(cache_card(page, dialog, cx))
        .child(models_card(page, draft, dialog, cx))
}

/// The image cache: its size, what it holds, and Free cache.
pub(super) fn cache_card(page: &StoragePage, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> Div {
    let theme = cx.theme();
    let size = match &page.measured {
        Measure::Ready { cache: Some(bytes), .. } => format_bytes(*bytes),
        _ => "—".to_string(),
    };
    let ready = matches!(page.measured, Measure::Ready { .. });
    let label = if page.freed { t!("settings.storage.cache.empty") } else { t!("settings.storage.cache.free") };
    let page_freed = page.freed;

    let button = action_button("storage-free-cache", cx)
        .w(FREE_SIZE.width)
        .h(FREE_SIZE.height)
        // The design centres the label in the 120px box with no padding of its own; the variant's `px-4` would leave
        // 88px, which "Cache is empty" does not fit.
        .px_1()
        .disabled(page.freed || page.freeing || !ready)
        // "Cache is empty" is a statement rather than a dimmed action: dimmed text, at full opacity.
        .when(page.freed, |button| button.disabled_opacity(1.0).text_color(theme.muted_foreground))
        .label(label.to_string())
        .on_click({
            let dialog = dialog.clone();
            move |_, window, cx| {
                let _ = dialog.update(cx, |dialog, cx| free_cache(dialog, window, cx));
            }
        });

    let row = row(
        titled(t!("settings.storage.cache.title").to_string(), size, cx),
        t!("settings.storage.cache.description").to_string(),
        div()
            .debug_selector(move || if page_freed { "storage-cache-empty" } else { "storage-free-cache" }.into())
            .child(button),
        cx,
    );
    card([row], cx).debug_selector(|| "storage-cache".into()).flex_none()
}

/// The models: the header with the total, the auto-delete row, the column header and the scrolling list.
pub(super) fn models_card(page: &StoragePage, draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> Div {
    let border = cx.theme().border;
    let (models, total): (&[ModelEntry], String) = match &page.measured {
        Measure::Ready { models, .. } => {
            let bytes = format_bytes(models.iter().map(|entry| entry.bytes).sum());
            (models, t_plural_with("settings.storage.modelsTotal", models.len(), &[("size", &bytes)]))
        }
        _ => (&[], "—".to_string()),
    };
    let now = SystemTime::now();

    let header = div()
        .debug_selector(|| "storage-models-header".into())
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .px_4()
        .py(px(14.0))
        .border_b_1()
        .border_color(border)
        .child(titled(t!("settings.storage.models.title").to_string(), total, cx))
        .child(description(t!("settings.storage.models.description").to_string(), cx));

    let list = div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .id("storage-list")
                .debug_selector(|| "storage-list".into())
                .track_scroll(&page.scroll)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .children(
                    models
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| model_row(index, entry, page, draft, now, dialog, cx)),
                ),
        )
        .child(div().absolute().inset_0().child(Scrollbar::vertical(&page.scroll)));

    div()
        .debug_selector(|| "storage-models".into())
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .rounded(RADIUS_LG)
        .border_1()
        .border_color(border)
        .child(header)
        .child(auto_delete_row(page, draft, dialog, cx))
        .child(column_header(cx))
        .child(list)
}

/// "Delete models not used for [30] days" and its switch. The sentence and the box are dimmed, and the box disabled,
/// while the switch is off.
pub(super) fn auto_delete_row(
    page: &StoragePage,
    draft: &Settings,
    dialog: &WeakEntity<SettingsDialog>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let on = draft.auto_delete;
    let (before, after) = (t!("settings.storage.autoDelete.before"), t!("settings.storage.autoDelete.after"));
    let sentence = format!("{before} {} {after}", draft.auto_delete_days).trim().to_string();

    let input = Input::new("storage-days-box", &page.days.input)
        .label(t!("settings.storage.autoDelete.label").to_string())
        .height(DAYS_SIZE.height)
        .disabled(!on);
    let toggle = switch("storage-auto-delete", cx).checked(on).label(sentence).on_change({
        let dialog = dialog.clone();
        move |on, _, cx| {
            let on = *on;
            edit(&dialog, cx, |draft| draft.auto_delete = on);
        }
    });

    div()
        .debug_selector(|| "storage-auto-delete-row".into())
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap_6()
        .px_4()
        .py(px(10.0))
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .debug_selector(|| "storage-auto-delete-sentence".into())
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .text_size(TEXT_13)
                .text_color(if on { theme.foreground } else { theme.muted_foreground })
                // Each part wraps rather than pushing the switch out of the row, as a longer language's sentence would.
                .when(!before.is_empty(), |this| this.child(div().min_w_0().child(before.to_string())))
                .child(
                    div()
                        .debug_selector(|| "storage-days".into())
                        .flex()
                        .flex_none()
                        .w(DAYS_SIZE.width)
                        .child(input),
                )
                .when(!after.is_empty(), |this| this.child(div().min_w_0().child(after.to_string()))),
        )
        .child(div().debug_selector(|| "storage-auto-delete".into()).flex().flex_none().child(toggle))
}

/// The four columns and the trash column, as a flex row the header and every row share: `grid
/// grid-cols-[minmax(0,1fr)_128px_72px_88px_28px] gap-3 pl-4 pr-2.5`.
pub(super) fn columns(
    height: Pixels,
    name: impl IntoElement,
    family: impl IntoElement,
    size: impl IntoElement,
    used: impl IntoElement,
    trash: impl IntoElement,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .h(height)
        .pl_4()
        .pr(px(10.0))
        .child(div().flex().flex_1().min_w_0().items_center().gap_2().child(name))
        .child(div().flex_none().w(FAMILY_COLUMN).truncate().child(family))
        .child(div().flex().flex_none().justify_end().w(SIZE_COLUMN).child(size))
        .child(div().flex_none().w(USED_COLUMN).truncate().child(used))
        .child(div().flex().flex_none().w(TRASH).child(trash))
}

/// Model, Enhancement, Size, Last used: 12px medium, dimmed.
pub(super) fn column_header(cx: &App) -> Div {
    let theme = cx.theme();
    columns(
        HEADER_HEIGHT,
        t!("settings.storage.columns.model").to_string(),
        t!("settings.storage.columns.enhancement").to_string(),
        t!("settings.storage.columns.size").to_string(),
        t!("settings.storage.columns.lastUsed").to_string(),
        div(),
    )
    .text_xs()
    .font_weight(FontWeight::MEDIUM)
    .text_color(theme.muted_foreground)
    .border_b_1()
    .border_color(theme.border)
}

/// One installed model: its name (and Default), its enhancement, its size, its last use (amber when the next sweep
/// would take it) and its trash button. Tinted red while the confirmation is up for it.
pub(super) fn model_row(
    index: usize,
    entry: &ModelEntry,
    page: &StoragePage,
    draft: &Settings,
    now: SystemTime,
    dialog: &WeakEntity<SettingsDialog>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let red: Hsla = rgb(RED).into();
    let asked = page.asking.as_ref().is_some_and(|asked| asked.model == entry.model);
    let days = days_since(entry.last_used, now);
    let stale = is_stale(entry.last_used, now, draft);

    let name = div()
        .flex()
        .min_w_0()
        .items_center()
        .gap_2()
        .child(div().min_w_0().truncate().child(entry.label))
        .when(is_default(entry.model, draft), |this| {
            this.child(default_pill(cx).debug_selector(move || format!("storage-default-{index}")))
        });
    let size = div()
        .text_xs()
        .text_color(muted)
        .font_family(theme.mono_font_family.clone())
        .child(format_bytes(entry.bytes));
    let used = div()
        .debug_selector(move || format!("storage-used-{index}{}", if stale { "-stale" } else { "" }))
        .text_color(if stale { cx.app_theme().warning_text } else { muted })
        .child(last_used_label(days));

    let (hover_bg, hover_fg) = (red.opacity(0.14), theme.danger);
    let trash = BaseButton::new(("storage-trash", index))
        .debug_selector(move || format!("storage-trash-{index}"))
        .accessibility_label(t!("settings.storage.deleteLabel").to_string())
        .disabled(page.deleting.is_some())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(TRASH)
        .rounded(RADIUS_MD)
        .text_color(if asked { hover_fg } else { muted })
        .when(asked, |this| this.bg(hover_bg))
        .when(page.deleting.is_none(), |this| this.hover(move |style| style.bg(hover_bg).text_color(hover_fg)))
        .when(page.deleting.is_some(), |this| this.opacity(DISABLED_OPACITY))
        .on_click({
            let dialog = dialog.clone();
            let entry = entry.clone();
            move |_, window, cx| {
                let entry = entry.clone();
                let _ = dialog.update(cx, |dialog, cx| ask(dialog, entry, window, cx));
            }
        })
        .child(Icon::default().path(icon::TRASH_2).size(px(15.0)));

    columns(ROW_HEIGHT, name, family_label(entry.model.family), size, used, trash)
        .debug_selector(move || format!("storage-row-{index}"))
        .text_size(TEXT_13)
        .border_b_1()
        .border_color(theme.border)
        .when(asked, |this| this.bg(red.opacity(0.08)))
        .into_any_element()
}
