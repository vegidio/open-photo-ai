//! The split comparison's divider: where it starts again, how it is announced, and the clip it cuts the enhanced pane
//! to.

use gpui_kit::*;

use super::DIVIDER_START;

/// The divider after the window's images changed: back at the start once none is open, where it was otherwise.
pub(super) fn divider_after(divider: f32, has_images: bool) -> f32 {
    if has_images { divider } else { DIVIDER_START }
}

/// The divider's position as it is announced: a whole percentage from 0 to 100, `Math.round(divider)`.
pub(super) fn divider_value(divider: f32) -> f64 {
    f64::from((divider * 100.0).round())
}

/// The split's clip, for the box the panes are laid out in, `inset`, with the divider at `divider` of it: the box the
/// enhanced pane shows through, from the divider to the right edge, and how far left the pane is moved inside it.
///
/// The pane moves back by exactly as far as the box's left edge moves on, so the photograph stays where the original's
/// is: moving the divider uncovers more or less of the enhanced image, and moves neither photograph. GPUI has no
/// `clip-path`, which is how the reference does it.
pub(super) fn split_clip(inset: Bounds<Pixels>, divider: f32) -> (Bounds<Pixels>, Pixels) {
    let covered = inset.size.width * divider.clamp(0.0, 1.0);
    let clip =
        Bounds::new(point(inset.left() + covered, inset.top()), size(inset.size.width - covered, inset.size.height));
    (clip, px(0.0) - covered)
}
