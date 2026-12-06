//! The progress chip over the enhanced pane while an enhancement chain runs.

use gpui_kit::*;

use crate::enhancements::progress::Indicator;

/// How far the chip stands in from the canvas's top and right.
const CHIP_INSET: Pixels = px(16.0);

/// The progress chip ([`crate::ui::progress_chip`]) at 16px from the canvas's top-right corner, filled to the chain's
/// fraction.
pub(super) fn progress_chip(indicator: Indicator) -> impl IntoElement {
    crate::ui::progress_chip("preview-progress", indicator.fraction, indicator.text())
        .debug_selector(|| "preview-progress".into())
        .absolute()
        .top(CHIP_INSET)
        .right(CHIP_INSET)
}
