//! The application's theme: Kit's dark theme carrying every colour token, radius and typeface of the design.
//!
//! Each colour is a named constant below with the design's token name in its doc comment.
//!
//! Where a token has a field on Kit's [`Theme`] it is written there, so Kit's own components draw in the app's colours
//! without per-call styling. The tokens Kit has no field for live in [`AppTheme`], a GPUI global that views read
//! through [`ActiveAppTheme::app_theme`]. Kit's fields are never repurposed for them: Kit's components read those
//! fields for their own purposes, and the mapping would be invisible at the call site.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

use crate::fonts;

// Surfaces, and the content that sits on them.

/// `background`.
pub const BACKGROUND: u32 = 0x09090b;
/// `foreground`.
pub const FOREGROUND: u32 = 0xfafafa;
/// `card`. Not on Kit's theme: [`AppTheme::card`].
pub const CARD: u32 = 0x18181b;
/// `card-foreground`. Not on Kit's theme: [`AppTheme::card_foreground`].
pub const CARD_FOREGROUND: u32 = 0xfafafa;
/// `popover`.
pub const POPOVER: u32 = 0x18181b;
/// `popover-foreground`.
pub const POPOVER_FOREGROUND: u32 = 0xfafafa;

// The action colour and its hover.

/// `primary`.
pub const PRIMARY: u32 = 0x009aff;
/// `primary-hover`.
pub const PRIMARY_HOVER: u32 = 0x007eff;
/// `primary-foreground`.
pub const PRIMARY_FOREGROUND: u32 = 0xfafafa;

/// `secondary`.
pub const SECONDARY: u32 = 0x27272a;
/// `secondary-foreground`.
pub const SECONDARY_FOREGROUND: u32 = 0xfafafa;
/// `muted`.
pub const MUTED: u32 = 0x27272a;
/// `muted-foreground`.
pub const MUTED_FOREGROUND: u32 = 0xa1a1aa;
/// `accent`.
pub const ACCENT: u32 = 0x27272a;
/// `accent-foreground`.
pub const ACCENT_FOREGROUND: u32 = 0xfafafa;

/// `destructive`, Kit's `danger`.
pub const DESTRUCTIVE: u32 = 0xf87171;
/// `destructive-foreground`, Kit's `danger_foreground`.
pub const DESTRUCTIVE_FOREGROUND: u32 = 0xfafafa;

/// `border`.
pub const BORDER: u32 = 0x27272a;
/// `input`.
pub const INPUT: u32 = 0x3f3f46;
/// `ring`.
pub const RING: u32 = 0x71717a;

// Outside Kit's standard tokens. Kit has a field only for `success`, `warning`, `link` and `link-hover`.

/// `surface-dot`: the dot of the empty-state canvas pattern. Not on Kit's theme: [`AppTheme::surface_dot`].
pub const SURFACE_DOT: u32 = 0x27272a;
/// `surface-thumbnail`: what a thumbnail is drawn on. Not on Kit's theme: [`AppTheme::surface_thumbnail`].
pub const SURFACE_THUMBNAIL: u32 = 0x1f1f23;
/// `foreground-dim`: the text tier between muted and faint. Not on Kit's theme: [`AppTheme::foreground_dim`].
pub const FOREGROUND_DIM: u32 = 0x71717a;
/// `foreground-faint`: the faintest text tier. Not on Kit's theme: [`AppTheme::foreground_faint`].
pub const FOREGROUND_FAINT: u32 = 0x52525b;
/// `success`.
pub const SUCCESS: u32 = 0x22c55e;
/// `success-bright`: the Autopilot label. Not on Kit's theme: [`AppTheme::success_bright`].
pub const SUCCESS_BRIGHT: u32 = 0x4ade80;
/// `activity`: the application working or ready to. Not on Kit's theme: [`AppTheme::activity`].
pub const ACTIVITY: u32 = 0x22d3ee;
/// `destructive-bright`: a failure's reason line. Not on Kit's theme: [`AppTheme::destructive_bright`].
pub const DESTRUCTIVE_BRIGHT: u32 = 0xfca5a5;
/// `warning`.
pub const WARNING: u32 = 0xfacc15;
/// The destructive action's fill, `#dc2626`: the design's, for 17f's Delete model. Kit's
/// `danger` is `#f87171`, the lighter red drawn as text and tints, so it does not match. Not on Kit's theme:
/// [`AppTheme::destructive_fill`].
pub const DESTRUCTIVE_FILL: u32 = 0xdc2626;
/// The design's amber text, `#fbbf24`: a model the next sweep would take, and the delete
/// confirmation's default-model warning. A step warmer than [`WARNING`], with no token of its own.
pub const WARNING_TEXT: u32 = 0xfbbf24;
/// `link`.
pub const LINK: u32 = 0x38bdf8;
/// `link-hover`.
pub const LINK_HOVER: u32 = 0x7dd3fc;

// The thin scrollbar scrollable panels draw. Kit draws its own scrollbars, so its fields carry these.

/// The scrollbar thumb at rest.
pub const SCROLLBAR_THUMB: u32 = 0x424242;
/// The scrollbar thumb under the pointer.
pub const SCROLLBAR_THUMB_HOVER: u32 = 0x555555;

// The radius scale: steps around an 8px base radius.

/// `radius-sm`: `radius` - 4px.
pub const RADIUS_SM: Pixels = px(4.0);
/// `radius-md`: `radius` - 2px. What controls draw, so Kit's `radius`.
pub const RADIUS_MD: Pixels = px(6.0);
/// `radius-lg`: `radius`. Kit's `radius_lg`.
pub const RADIUS_LG: Pixels = px(8.0);
/// `radius-xl`: `radius` + 4px.
pub const RADIUS_XL: Pixels = px(12.0);

/// The design's 13px text, between the 12px and 14px sizes: the size of the controls' text, the settings pages'
/// dense lines and the dialogs' paragraphs.
pub const TEXT_13: Pixels = px(13.0);

/// The tokens Kit's [`Theme`] has no field for, read by this crate's views as `cx.app_theme()`.
#[expect(dead_code, reason = "the table is carried whole; the empty frame does not read all of it")]
#[derive(Debug, Clone, Copy)]
pub struct AppTheme {
    /// `card`.
    pub card: Hsla,
    /// `card-foreground`.
    pub card_foreground: Hsla,
    /// `surface-dot`.
    pub surface_dot: Hsla,
    /// `surface-thumbnail`.
    pub surface_thumbnail: Hsla,
    /// `foreground-dim`.
    pub foreground_dim: Hsla,
    /// `foreground-faint`.
    pub foreground_faint: Hsla,
    /// `success-bright`.
    pub success_bright: Hsla,
    /// `activity`.
    pub activity: Hsla,
    /// `destructive-bright`.
    pub destructive_bright: Hsla,
    /// [`WARNING_TEXT`]: the design's `#fbbf24`.
    pub warning_text: Hsla,
    /// [`DESTRUCTIVE_FILL`]: the design's `#dc2626`.
    pub destructive_fill: Hsla,
}

impl Default for AppTheme {
    fn default() -> Self {
        Self {
            card: color(CARD),
            card_foreground: color(CARD_FOREGROUND),
            surface_dot: color(SURFACE_DOT),
            surface_thumbnail: color(SURFACE_THUMBNAIL),
            foreground_dim: color(FOREGROUND_DIM),
            foreground_faint: color(FOREGROUND_FAINT),
            success_bright: color(SUCCESS_BRIGHT),
            activity: color(ACTIVITY),
            destructive_bright: color(DESTRUCTIVE_BRIGHT),
            warning_text: color(WARNING_TEXT),
            destructive_fill: color(DESTRUCTIVE_FILL),
        }
    }
}

impl Global for AppTheme {}

/// Reads [`AppTheme`], as Kit's `ActiveTheme::theme` reads Kit's.
pub trait ActiveAppTheme {
    /// The application's own tokens. Panics if [`apply`] has not run.
    fn app_theme(&self) -> &AppTheme;
}

impl ActiveAppTheme for App {
    #[inline]
    fn app_theme(&self) -> &AppTheme {
        self.global::<AppTheme>()
    }
}

/// Switches to Kit's dark theme, lays the design's tokens, radii and typefaces over it, and registers
/// [`AppTheme`]. Call once, after `gpui_kit::init` and [`fonts::register`].
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);

    // A second `update`, not part of the `change` above: switching mode reloads the mode's registered colours, which
    // would replace edits made in the same step.
    Theme::update(cx, |theme| {
        theme.background = color(BACKGROUND);
        theme.foreground = color(FOREGROUND);
        theme.popover = color(POPOVER);
        theme.popover_foreground = color(POPOVER_FOREGROUND);

        theme.primary = color(PRIMARY);
        theme.primary_hover = color(PRIMARY_HOVER);
        theme.primary_foreground = color(PRIMARY_FOREGROUND);
        // Kit's Button reads its own fields rather than `primary`, so they carry the same values. The design has no
        // pressed state of its own; pressing keeps the hover colour.
        theme.primary_active = color(PRIMARY_HOVER);
        theme.button_primary = color(PRIMARY);
        theme.button_primary_hover = color(PRIMARY_HOVER);
        theme.button_primary_active = color(PRIMARY_HOVER);
        theme.button_primary_foreground = color(PRIMARY_FOREGROUND);

        theme.secondary = color(SECONDARY);
        theme.secondary_foreground = color(SECONDARY_FOREGROUND);
        theme.button_secondary = color(SECONDARY);
        theme.button_secondary_foreground = color(SECONDARY_FOREGROUND);
        theme.muted = color(MUTED);
        theme.muted_foreground = color(MUTED_FOREGROUND);
        theme.accent = color(ACCENT);
        theme.accent_foreground = color(ACCENT_FOREGROUND);

        theme.danger = color(DESTRUCTIVE);
        theme.danger_foreground = color(DESTRUCTIVE_FOREGROUND);
        theme.button_danger = color(DESTRUCTIVE);
        theme.button_danger_foreground = color(DESTRUCTIVE_FOREGROUND);

        theme.border = color(BORDER);
        theme.input = color(INPUT);
        theme.ring = color(RING);

        theme.success = color(SUCCESS);
        theme.warning = color(WARNING);
        theme.link = color(LINK);
        theme.link_hover = color(LINK_HOVER);

        theme.scrollbar_thumb = color(SCROLLBAR_THUMB);
        theme.scrollbar_thumb_hover = color(SCROLLBAR_THUMB_HOVER);

        theme.radius = RADIUS_MD;
        theme.radius_lg = RADIUS_LG;

        theme.font_family = fonts::SANS.into();
        theme.mono_font_family = fonts::MONO.into();
    });

    cx.set_global(AppTheme::default());
}

/// A `0xRRGGBB` token as GPUI's colour.
fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

#[cfg(test)]
mod tests {
    // Named rather than `super::*`, which would bring `gpui_kit::*` and with it GPUI's own `test` attribute, shadowing
    // the standard one.
    use super::{
        AppTheme, CARD, DESTRUCTIVE_BRIGHT, FOREGROUND_FAINT, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL, SURFACE_DOT,
        color,
    };
    use gpui_kit::px;

    #[test]
    fn the_radius_scale_steps_around_the_large_radius() {
        assert_eq!(RADIUS_SM, RADIUS_LG - px(4.0));
        assert_eq!(RADIUS_MD, RADIUS_LG - px(2.0));
        assert_eq!(RADIUS_XL, RADIUS_LG + px(4.0));
    }

    #[test]
    fn the_app_theme_carries_the_tokens_kit_has_no_field_for() {
        let theme = AppTheme::default();

        assert_eq!(theme.card, color(CARD));
        assert_eq!(theme.surface_dot, color(SURFACE_DOT));
        assert_eq!(theme.foreground_faint, color(FOREGROUND_FAINT));
        assert_eq!(theme.destructive_bright, color(DESTRUCTIVE_BRIGHT));
    }
}
