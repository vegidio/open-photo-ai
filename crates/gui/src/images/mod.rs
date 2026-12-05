//! The images the window has open, how they arrive, and how their pixels reach the screen.
//!
//! - [`files`]: what the window holds (the open images, the current one, the picked ones), as one GPUI entity.
//! - [`views`]: how closely each open image is looked at and which part of it is in view, one view per image.
//! - [`reveal`]: showing an open image in the platform's file manager, guarded by membership and existence.
//! - [`opening`]: the picker and the drop, both describing through the [`Backend`](backend::Backend) and admitting into [`Files`].
//! - [`backend`]: the seam to the platform: `rfd`'s picker, and describing and rendering on the tokio runtime.
//! - the pipeline behind [`Backend::render`](backend::Backend::render): decode through `opai`, reduce off the main thread to the size drawn, hand
//!   GPUI a `RenderImage`, with a decoded cache and a byte-bounded rendition cache.
//!
//! This replaces `gui_tauri`'s `opai://` scheme and its re-encoded rendition cache, which existed because a webview sat
//! between the pixels and the screen. "Only files the user has opened can be served" holds by construction: a request
//! is built from a record in [`Files`], and there is no route by which another path reaches the pipeline.

pub mod backend;
mod budgeted;
pub mod crop;
mod decoded;
pub mod files;
pub mod framings;
pub mod opening;
pub mod pixels;
mod record;
pub mod renditions;
pub mod reveal;
pub mod showing;
pub mod views;

pub use files::Files;
pub use record::ImageRecord;
pub use renditions::Rendition;

#[cfg(test)]
pub(crate) use files::tests::record as test_record;

/// `width x height`, as `gui_tauri`'s `formatDimensions` spells it: the navbar's dimensions and the export queue's.
pub fn format_dimensions((width, height): (u32, u32)) -> String {
    format!("{width} x {height}")
}

/// The size `dimensions` comes out at once its list enlarges it by `scale`: each edge rounded, as `gui_tauri` rounds
/// it.
pub fn output_dimensions((width, height): (u32, u32), scale: f64) -> (u32, u32) {
    let enlarge = |edge: u32| (f64::from(edge) * scale).round() as u32;
    (enlarge(width), enlarge(height))
}

/// Admits `records` straight into the window's [`Files`], as a finished describe would, and draws the frame.
#[cfg(test)]
pub fn test_admit(records: Vec<ImageRecord>, cx: &mut gpui_kit::VisualTestContext) {
    cx.update(|_, cx| {
        files::files(cx).update(cx, |files, cx| {
            files.admit(records);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// Installs the window's empty [`Files`] and the [`Views`](views::Views) and [`Enhancements`](crate::enhancements::Enhancements) beside it, the folded drawer's state that follows it, the native
/// [`Backend`](backend::Backend), and the notices' place above the folded drawer.
pub fn init(cx: &mut gpui_kit::App) {
    files::init(cx);
    framings::init(cx);
    views::init(cx);
    crate::enhancements::init(cx);
    crate::faces::init(cx);
    crate::enhancements::run::init(cx);
    crate::autopilot::init(cx);
    crate::drawer::state::init(cx);
    crate::crop::init(cx);
    backend::install(std::rc::Rc::new(backend::Native::default()), cx);
    opening::place_notices(false, cx);
}

/// What a GPUI test of a region needs: the window's empty [`Files`], its [`Views`](views::Views) and [`Enhancements`](crate::enhancements::Enhancements), the folded drawer's state, a scripted
/// [`Backend`](backend::Backend) it controls, and the notices placed.
#[cfg(test)]
pub fn test_init(cx: &mut gpui_kit::App) -> backend::scripted::Scripted {
    files::init(cx);
    framings::init(cx);
    views::init(cx);
    crate::enhancements::init(cx);
    crate::faces::init(cx);
    crate::enhancements::run::init(cx);
    crate::autopilot::init(cx);
    crate::drawer::state::init(cx);
    crate::crop::init(cx);
    opening::place_notices(false, cx);
    backend::scripted::Scripted::install(cx)
}
