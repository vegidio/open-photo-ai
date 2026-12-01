//! App-styled controls: each one looks like its namesake in `gui_tauri`'s `components/ui/`, the vendored shadcn/ui
//! primitives, with the reference's variants and sizes.
//!
//! Built on Kit where Kit can be styled to match (the button, the separator), and in raw GPUI where Kit's geometry is
//! fixed and differs (the switch, the checkbox, the slider, the segmented control, the progress bar). Each input takes
//! `disabled` and a change handler, so a later slice only wires it to state.

mod button;
mod checkbox;
mod progress;
mod segmented_control;
mod slider;
mod switch;

pub use button::{Button, ButtonSize, ButtonVariant, DISABLED_OPACITY};
pub use checkbox::{CheckState, Checkbox};
pub use progress::Progress;
pub use segmented_control::{Segment, SegmentedControl};
pub use slider::Slider;
pub use switch::Switch;

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::separator::Separator;
use gpui_kit::{App, Pixels, Styled};

/// The reference's `<Separator orientation="vertical" className="data-[orientation=vertical]:h-<n>">`: a 1px `border`
/// rule of the given height.
pub fn vertical_separator(height: Pixels, cx: &App) -> Separator {
    Separator::vertical().color(cx.theme().border).h(height)
}

/// What a GPUI test of a control needs: Kit's globals and the application's theme.
#[cfg(test)]
pub fn test_init(cx: &mut App) {
    gpui_kit::init(cx);
    crate::theme::apply(cx);
}
