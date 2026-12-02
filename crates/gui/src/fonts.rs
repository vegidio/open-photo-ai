//! Geist and Geist Mono, embedded in the binary so the GUI never falls back to a system face for Latin text.
//!
//! `gui_tauri` draws in `@fontsource-variable`'s Geist, which ships WOFF2 only. These are the static TTFs of Vercel's
//! `geist-font` release (v1.9.2) instead: GPUI's text stacks differ per platform (Core Text, DirectWrite,
//! cosmic-text) and selecting a named instance of a variable font is not guaranteed on all three, while static files
//! select by weight everywhere. Only the weights `gui_tauri` draws are embedded: 400, 500 and 600, and 400 for mono.
//!
//! Also Geist Italic at 400, for the enhancement rows' info line. `gui_tauri` loads only the upright face, and its
//! webview synthesises the slant; GPUI synthesises none, so the italic is the release's own face.
//!
//! Scripts Geist does not cover - Greek, Devanagari and CJK, for `el`, `hi`, `ja` and `zh` - fall through to the
//! platform's fonts, as the fallback stack in `style.css` does in the webview. The faces are SIL OFL 1.1, whose text
//! ships beside them in `assets/fonts/OFL.txt`.

use std::borrow::Cow;

use gpui_kit::App;

/// The sans family name the TTFs declare, set as Kit's `font_family`.
pub const SANS: &str = "Geist";

/// The monospace family name the TTF declares, set as Kit's `mono_font_family`.
pub const MONO: &str = "Geist Mono";

/// Every embedded face.
const FACES: [&[u8]; 5] = [
    include_bytes!("../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../assets/fonts/Geist-Italic.ttf"),
    include_bytes!("../assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
];

/// Registers the embedded faces with GPUI's text system. Call once, before the theme names them and before the first
/// window opens.
///
/// A failure is logged and the app carries on: text then renders in Kit's default faces, which is wrong but legible.
pub fn register(cx: &mut App) {
    let faces = FACES.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();

    if let Err(error) = cx.text_system().add_fonts(faces) {
        tracing::error!(%error, "could not register the Geist fonts; text falls back to the system faces");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_face_is_a_truetype_file() {
        for face in FACES {
            // The sfnt version a TrueType-outline font opens with.
            assert_eq!(&face[..4], &[0, 1, 0, 0]);
        }
    }
}
