//! The queue column: its header, the rows, and the pills and controls a row draws.

use super::*;

impl ExportDialog {
    /// The left column: the header and the scrolled list of rows.
    pub(super) fn queue_column(
        &self,
        rows: &[(usize, PathBuf, RowFacts)],
        overlay: &Entity<TooltipOverlay>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let app = cx.app_theme();
        let header = div()
            .flex()
            .flex_none()
            .items_baseline()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(TEXT_13)
                    .line_height(LINE_13)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("export.queue.title", count = self.batch.queue().len()).to_string()),
            )
            .child(
                div()
                    .text_xs()
                    .line_height(LINE_XS)
                    .text_color(app.foreground_faint)
                    .child(t!("export.queue.pipelineOrder").to_string()),
            );

        let list = div()
            .id("export-queue")
            .debug_selector(|| "export-queue".into())
            .track_scroll(&self.queue_scroll)
            .overflow_y_scroll()
            // A scroll by hand leaves the list where it was put until the next run. The wheel covers touchpads; the
            // list takes no keyboard focus, so no scroll keys reach it.
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, _| this.following = false))
            .flex()
            .flex_col()
            .size_full()
            .gap(px(6.0))
            .children(
                rows.iter()
                    .enumerate()
                    .map(|(index, (queued, path, facts))| self.row(index, *queued, path, facts, overlay, cx)),
            );

        div()
            .debug_selector(|| "export-queue-column".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_3()
            .p_4()
            .child(header)
            // Scrolled rather than clipped: a batch can be forty photographs.
            .child(
                div().relative().flex_1().min_h_0().child(list).child(
                    div()
                        .absolute()
                        .inset_0()
                        // A press on the scrollbar's strip, seen before the scrollbar takes it: a grab by hand.
                        .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                            if event.position.x >= this.queue_scroll.bounds().right() - Scrollbar::width() {
                                this.following = false;
                            }
                        }))
                        .child(Scrollbar::vertical(&self.queue_scroll)),
                ),
            )
    }

    /// One queued file: its thumbnail, the name it will be written under, its dimensions before and after, its types,
    /// its stage, its size and the size written, and the reveal control once it is written.
    fn row(
        &self,
        index: usize,
        queued: usize,
        path: &Path,
        facts: &RowFacts,
        overlay: &Entity<TooltipOverlay>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let theme = cx.theme();
        let app = cx.app_theme();
        let stage = self.batch.stage_at(queued);
        let current = self.batch.current().is_some_and(|current| current.path == path);
        let (dim, input) = (app.foreground_dim, theme.input);

        let image = match self.thumbnails.get(path) {
            Some(Thumb::Ready(image)) => Some(
                img(ImageSource::Render(image.clone()))
                    .debug_selector(move || format!("export-thumbnail-{index}"))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            ),
            _ => None,
        };
        let thumbnail = div()
            .flex_none()
            .size(THUMBNAIL)
            .overflow_hidden()
            .rounded(RADIUS_SM)
            .bg(app.surface_thumbnail)
            .children(image);

        let arrow = || Icon::default().path("icons/arrow-right.svg").size(px(12.0)).text_color(dim);
        let info = div()
            .flex()
            .items_center()
            .gap(PAIR_GAP)
            .text_xs()
            .line_height(LINE_XS)
            .text_color(dim)
            .when_some(facts.dimensions.clone(), |info, (framed, output)| {
                info.child(framed)
                    .child(arrow())
                    .child(div().text_color(rgb(ZINC_200)).child(output))
                    .child(div().text_color(input).child("·"))
            })
            .child(facts.types.0.clone())
            .child(arrow())
            .child(div().text_color(rgb(ZINC_200)).child(facts.types.1.clone()));

        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(3.0))
            .child(
                div()
                    .debug_selector(move || format!("export-row-name-{index}"))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(TEXT_13)
                    .line_height(LINE_13)
                    .child(facts.name.clone()),
            )
            .child(info);

        let right = div()
            .flex()
            .flex_none()
            .flex_col()
            .items_end()
            .w(RIGHT_COLUMN)
            .gap(px(3.0))
            .child(stage_pill(index, stage, overlay, cx))
            .child(
                div()
                    .debug_selector(move || format!("export-row-size-{index}"))
                    .flex()
                    .items_center()
                    .gap(PAIR_GAP)
                    .text_xs()
                    .line_height(LINE_XS)
                    .text_color(dim)
                    .child(facts.size.clone())
                    // The size written, after the source's: a Failed or stopped row shows the source's alone.
                    .when_some(written_bytes(stage), |line, bytes| {
                        line.child(arrow()).child(
                            div()
                                .debug_selector(move || format!("export-row-written-{index}"))
                                .text_color(rgb(ZINC_200))
                                .child(queue::format_size(bytes)),
                        )
                    }),
            );
        let reveal = match stage.written() {
            Some((path, _)) => reveal_button(index, path.to_path_buf(), self.reveal_hovered == Some(index), &this, cx)
                .into_any_element(),
            // The control's place, empty until a file is written.
            _ => div().flex_none().size(REVEAL).into_any_element(),
        };

        div()
            .debug_selector(move || format!("export-row-{index}"))
            .flex()
            .flex_none()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded(RADIUS_LG)
            .border_1()
            .border_color(theme.border)
            .when(current, |row| row.bg(app.surface_thumbnail))
            .child(div().flex().items_center().gap_3().child(thumbnail).child(text).child(right).child(reveal))
            // Only the row being worked on has a bar of its own.
            .when(current, |row| {
                row.child(
                    Progress::new(("export-row-bar", index), row_fraction(stage))
                        .height(px(2.0))
                        .radius(px(0.0))
                        .debug_selector(move || format!("export-row-bar-{index}")),
                )
            })
            .into_any_element()
    }
}

/// The bytes a Done or Warning row wrote, which its size line shows after the source's.
pub(super) fn written_bytes(stage: &Stage) -> Option<u64> {
    stage.written().map(|(_, bytes)| bytes)
}

/// A row's stage, as a pill: Queued on `secondary`, the three in progress on `primary` at 14%, Done on `success-bright`
/// at 12%, and Failed in red with its icon, which explains itself ([`failed_pill`]).
fn stage_pill(index: usize, stage: &Stage, overlay: &Entity<TooltipOverlay>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let app = cx.app_theme();
    let (key, background, color) = match stage {
        Stage::Queued => ("export.queue.queued", theme.secondary, app.foreground_dim),
        Stage::Analysing => ("export.queue.analysing", theme.primary.opacity(0.14), theme.primary),
        Stage::Enhancing(_) => ("export.queue.enhancing", theme.primary.opacity(0.14), theme.primary),
        Stage::Writing => ("export.queue.writing", theme.primary.opacity(0.14), theme.primary),
        Stage::Done { .. } => ("export.queue.done", app.success_bright.opacity(0.12), app.success_bright),
        Stage::Warning { message, .. } => return warning_pill(index, message, overlay, cx),
        Stage::Failed(failure) => return failed_pill(index, failure, overlay),
    };
    pill(index).bg(background).text_color(color).child(t!(key).to_string()).into_any_element()
}

/// What every stage's pill shares: a 20px-tall rounded pill with 8px horizontal padding and 12px text.
fn pill(index: usize) -> Stateful<Div> {
    div()
        .id(("export-stage", index))
        .debug_selector(move || format!("export-stage-{index}"))
        .flex()
        .items_center()
        .gap(px(5.0))
        .h_5()
        .px_2()
        .rounded_full()
        .text_xs()
        .line_height(LINE_XS)
}

/// The Warning pill of screen 16f: `warning` text on `warning` at 14%, with the `triangle-alert` icon. Hovering it
/// shows `message`, what the enhancement list says about the first skipped enhancement, in a yellow tooltip to its
/// left. Unlike the Failed pill, a click copies nothing.
fn warning_pill(index: usize, message: &str, overlay: &Entity<TooltipOverlay>, cx: &App) -> AnyElement {
    let yellow = cx.theme().warning;
    let pill = pill(index)
        .cursor_default()
        .bg(yellow.opacity(0.14))
        .text_color(yellow)
        .child(Icon::default().path("icons/triangle-alert.svg").size(px(12.0)).text_color(yellow))
        .child(t!("export.queue.warning").to_string());
    tooltip::hover_with(pill, message.to_string().into(), overlay, WARNING_TOOLTIP).into_any_element()
}

/// The Failed pill: [`RED_500`] at 14%, 24% under the pointer, with [`RED_400`] text and its icon.
///
/// Hovering it shows [`batch::describe`]'s reason in a red tooltip to its left; clicking it copies that reason to the
/// clipboard, and the tooltip then reads "Copied to the clipboard" until the pointer leaves. A second hover reads the
/// reason again. The queue takes no keyboard focus, so hover and click are the only routes.
fn failed_pill(index: usize, failure: &Failure, overlay: &Entity<TooltipOverlay>) -> AnyElement {
    let (red, text) = (Hsla::from(rgb(RED_500)), Hsla::from(rgb(RED_400)));
    let anchor = tooltip::Anchor::default();
    let pill = pill(index)
        .cursor_pointer()
        .bg(red.opacity(0.14))
        .hover(move |pill| pill.bg(red.opacity(0.24)))
        .text_color(text)
        .child(Icon::default().path("icons/circle-alert.svg").size(px(12.0)).text_color(text))
        .child(t!("export.queue.failed").to_string())
        .on_click({
            let (failure, overlay, anchor) = (failure.clone(), overlay.clone(), anchor.clone());
            move |_, window, cx| {
                // Composed as the bubble's is, so what is copied is what was read.
                cx.write_to_clipboard(ClipboardItem::new_string(batch::describe(&failure)));
                let copied = t!("export.queue.copied").to_string().into();
                tooltip::show(&overlay, &anchor, copied, FAILED_TOOLTIP, window, cx);
            }
        });

    tooltip::hover_anchored(pill, batch::describe(failure).into(), overlay, FAILED_TOOLTIP, anchor).into_any_element()
}

/// A Done row's reveal control: 28px, rounded, on `secondary` with a `muted-foreground` folder, `input` and
/// `foreground` under the pointer, named as the drawer's menu names the same act. Shows `path`, the file written,
/// selected in the file manager, or the notice where it cannot.
fn reveal_button(
    index: usize,
    path: PathBuf,
    hovered: bool,
    this: &WeakEntity<ExportDialog>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let glyph = if hovered { theme.foreground } else { theme.muted_foreground };
    let this = this.clone();

    div()
        .id(("export-reveal-slot", index))
        .debug_selector(move || format!("export-reveal-{index}"))
        .flex_none()
        .size(REVEAL)
        // The folder lights with the fill, which the button changes on its own.
        .on_hover(move |hovered, _, cx| {
            let _ = this.update(cx, |dialog, cx| {
                let hovered = hovered.then_some(index);
                if dialog.reveal_hovered != hovered {
                    dialog.reveal_hovered = hovered;
                    cx.notify();
                }
            });
        })
        .child(
            Button::new(("export-reveal", index))
                .variant(ButtonVariant::Secondary)
                .hover_bg(theme.input)
                .w(REVEAL)
                .h(REVEAL)
                .px_0()
                .accessibility_label(t!(show_in_key()).to_string())
                .icon(Icon::default().path(icon::FOLDER).size(REVEAL_GLYPH).text_color(glyph))
                .on_click(move |_, window, cx| written::reveal(&path, window, cx)),
        )
}
