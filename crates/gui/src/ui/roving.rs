//! Roving focus over a row of options: one tab stop, and the arrows moving focus between the options, wrapping
//! at either end, without choosing. The model tray, the Scale shortcuts and the segmented control rove this way; the
//! radio group moves its choice with the same step.

use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::*;

/// Installs the arrows in `context`: left and up step back, right and down step forward.
pub fn bind_keys(context: &'static str, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", SelectLeft, Some(context)),
        KeyBinding::new("right", SelectRight, Some(context)),
        KeyBinding::new("up", SelectUp, Some(context)),
        KeyBinding::new("down", SelectDown, Some(context)),
    ]);
}

/// The index `by` places along `focus` from the focused one, wrapping at either end. `None` while none has focus.
pub fn step(focus: &[FocusHandle], by: isize, window: &Window) -> Option<usize> {
    let at = focus.iter().position(|handle| handle.is_focused(window))?;
    Some((at as isize + by).rem_euclid(focus.len() as isize) as usize)
}

/// Moves focus from the focused option `by` places along `focus`, wrapping at either end. Nothing moves while no
/// option has focus.
pub fn rove(focus: &[FocusHandle], by: isize, window: &mut Window, cx: &mut App) {
    let Some(next) = step(focus, by, window) else { return };
    focus[next].focus(window, cx);
    window.refresh();
}

/// An arrow's handler: moves focus `by` places along `focus`.
pub fn rover<A: Action>(by: isize, focus: &[FocusHandle]) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    let focus = focus.to_vec();
    move |_, window, cx| rove(&focus, by, window, cx)
}
