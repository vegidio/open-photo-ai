//! The application's theme: Kit's dark theme carrying the colour tokens of the Tauri version.
//!
//! Only the tokens the scaffold draws are set; the full token table and the Geist font come with the shell port. The
//! values are `gui_tauri/frontend/style.css`'s, which are the design's.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

/// `--background`.
const BACKGROUND: u32 = 0x09090b;
/// `--foreground`.
const FOREGROUND: u32 = 0xfafafa;
/// `--primary`.
const PRIMARY: u32 = 0x009aff;
/// `--primary-hover`.
const PRIMARY_HOVER: u32 = 0x007eff;

/// Switches to Kit's dark theme and lays the Tauri version's tokens over it. Call once, after `gpui_kit::init`.
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);

    // A second `update`, not part of the `change` above: switching mode reloads the mode's registered colours, which
    // would replace edits made in the same step.
    Theme::update(cx, |theme| {
        theme.background = rgb(BACKGROUND).into();
        theme.foreground = rgb(FOREGROUND).into();
        theme.primary = rgb(PRIMARY).into();
        theme.primary_hover = rgb(PRIMARY_HOVER).into();
    });
}
