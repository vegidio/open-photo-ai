//! The progress chip over the enhanced pane while an enhancement chain runs.

use gpui_kit::*;

use crate::enhancements::progress::Indicator;
use crate::ui::Progress;

/// The progress chip's box: `w-37 h-8`, `top-4 right-4`, `rounded-lg`.
const CHIP_SIZE: Size<Pixels> = size(px(148.0), px(32.0));
const CHIP_INSET: Pixels = px(16.0);
const CHIP_RADIUS: Pixels = px(8.0);

/// The progress chip: `gui_tauri`'s `ProgressBar`, 148x32px at 16px from the canvas's top-right corner.
///
/// - Three stacked drop shadows, a hairline contact shadow and two wider, softer casts, so it reads as raised over any
///   photograph.
/// - The track is the app's [`Progress`] (Kit's base primitive, which makes it a progress indicator to a screen reader)
///   filling the box, at the chain's fraction. Kit's styled bar has a fixed height, so it cannot be 32px.
/// - The bevel is drawn over the track and its fill: a 1px light top edge, a 1px dark bottom edge and an 8% white
///   hairline. GPUI has no inset shadow, so each is a bordered overlay.
/// - The label, centred, 13px medium white, on one line.
pub(super) fn progress_chip(indicator: Indicator) -> impl IntoElement {
    let overlay = || div().absolute().top_0().left_0().size_full().rounded(CHIP_RADIUS);

    div()
        .debug_selector(|| "preview-progress".into())
        .absolute()
        .top(CHIP_INSET)
        .right(CHIP_INSET)
        .w(CHIP_SIZE.width)
        .h(CHIP_SIZE.height)
        .rounded(CHIP_RADIUS)
        .overflow_hidden()
        .shadow(vec![
            BoxShadow::new(px(0.0), px(1.0), black().opacity(0.35)).blur_radius(px(2.0)),
            BoxShadow::new(px(0.0), px(4.0), black().opacity(0.45))
                .blur_radius(px(10.0))
                .spread_radius(px(-2.0)),
            BoxShadow::new(px(0.0), px(12.0), black().opacity(0.5))
                .blur_radius(px(28.0))
                .spread_radius(px(-8.0)),
        ])
        .child(
            Progress::new("preview-progress-bar", indicator.fraction)
                .height(CHIP_SIZE.height)
                .radius(CHIP_RADIUS)
                .debug_selector(|| "preview-progress-bar".into()),
        )
        .child(overlay().border_t_1().border_color(white().opacity(0.3)))
        .child(overlay().border_b_1().border_color(black().opacity(0.35)))
        .child(overlay().border_1().border_color(white().opacity(0.08)))
        .child(
            overlay()
                .debug_selector(|| "preview-progress-label".into())
                .flex()
                .items_center()
                .justify_center()
                .px_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(white())
                .whitespace_nowrap()
                .child(indicator.text()),
        )
}
