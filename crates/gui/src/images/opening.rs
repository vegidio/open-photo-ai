//! The two routes images arrive by, the picker and a drop, and the one path both take: describe, then admit.
//!
//! `gui_tauri`'s `useOpenImages` and `useDroppedImages`, re-derived. The records are identical by both routes because
//! both go through [`Backend::describe`](super::backend::Backend::describe) and [`Files::admit`](super::Files::admit).

use std::path::{Path, PathBuf};

use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::component::{ActiveTheme, Theme, WindowExt};
use gpui_kit::{Anchor, App, InteractiveElement, IntoElement, ParentElement, Styled, Window, div, px};
use rust_i18n::t;

use super::record::extension_of;
use super::{backend, files};
use crate::drawer::{DRAWER_BLEEDING, DRAWER_HEIGHT};
use crate::i18n::t_plural_with_in;

/// The gap between a notice and the drawer under it: sonner's own 24px, which `gui_tauri`'s toaster measures from.
const NOTICE_GAP: gpui_kit::Pixels = px(24.0);

/// The width of a notice: sonner's default.
const NOTICE_WIDTH: gpui_kit::Pixels = px(356.0);

/// Opens the platform's picker and adds whatever the user chose. Browse images and Add images both call this: one
/// behaviour drawn in two places.
///
/// A dismissal is not a failure: nothing changes and the user is told nothing, since a notice about them changing their
/// mind is noise. It is logged, with both of the reasons it may have been.
pub fn browse(cx: &mut App) {
    let backend = backend::backend(cx);
    let picking = backend.pick(t!("dialogs.native.selectImage").into(), t!("dialogs.native.imagesFilter").into(), cx);

    cx.spawn(async move |cx| {
        let paths = picking.await;
        if paths.is_empty() {
            tracing::info!("the file picker added nothing: it was dismissed, or it could not be opened");
            return;
        }
        tracing::debug!(count = paths.len(), ?paths, "the file picker chose files");
        cx.update(|cx| open(paths, cx));
    })
    .detach();
}

/// Opens what was dropped on the canvas, and names in a notice the files the application cannot open.
///
/// Judged by extension against the decoder's own list, as `gui_tauri` judges a drop: reading a dropped video to learn
/// it is not a photograph would hash every byte of it first. Refusing a file never costs the user the rest of the drop.
pub fn drop_paths(paths: &[PathBuf], window: &mut Window, cx: &mut App) {
    let (accepted, refused) = split(paths, &opai::image::input_extensions());

    // Ahead of the describe: the notice is about what was dropped, and should not wait on hashing the rest.
    if !refused.is_empty() {
        notify_unsupported(&refused, window, cx);
    }
    if !accepted.is_empty() {
        open(accepted, cx);
    }
}

/// Describes `paths` and admits what they describe to, making the first new file current.
fn open(paths: Vec<PathBuf>, cx: &mut App) {
    let describing = backend::backend(cx).describe(paths, cx);

    cx.spawn(async move |cx| {
        let records = describing.await;
        cx.update(|cx| {
            files::files(cx).update(cx, |files, cx| {
                if files.admit(records) {
                    cx.notify();
                }
            });
        });
    })
    .detach();
}

/// `paths` split into those whose extension, lowercased, is one of `extensions` and those whose is not, each in the
/// order given.
pub fn split(paths: &[PathBuf], extensions: &[&str]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    paths.iter().cloned().partition(|path| extensions.contains(&extension_of(path).as_str()))
}

/// The notice naming the files that were not opened: the plural form for their count, the names joined as `gui_tauri`
/// joins them.
pub fn unsupported_message(refused: &[PathBuf]) -> String {
    unsupported_message_in(&rust_i18n::locale(), refused)
}

/// [`unsupported_message`] in `language`.
fn unsupported_message_in(language: &str, refused: &[PathBuf]) -> String {
    let names: Vec<String> = refused.iter().map(|path| name_of(path)).collect();
    t_plural_with_in(language, "toasts.unsupportedFiles", refused.len(), &[("names", &names.join(", "))])
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// Raises the warning for `refused`, at the bottom centre of the window and clear of the drawer.
fn notify_unsupported(refused: &[PathBuf], window: &mut Window, cx: &mut App) {
    let theme = cx.theme();
    // `gui_tauri`'s warning tint: the warning colour at 12% over the popover for the card and 28% for its border.
    let (popover, warning) = (theme.popover, theme.warning);
    let message = unsupported_message(refused);
    // The message as content rather than `.message`, drawn the same way (`text-sm`), so a test can find the notice.
    let note = Notification::new()
        .with_type(NotificationType::Warning)
        .content(move |_, _, _| {
            div()
                .debug_selector(|| "unsupported-files-notice".into())
                .text_sm()
                .child(message.clone())
                .into_any_element()
        })
        .placement(Anchor::BottomCenter)
        .bg(popover.blend(warning.opacity(0.12)))
        .border_color(popover.blend(warning.opacity(0.28)))
        .text_color(warning);

    window.push_notification(note, cx);
}

/// Places notices above the drawer in its current state, as `gui_tauri`'s toaster does: bottom centre, clear of the
/// folded header or of the unfolded body. Notices already up move with it.
pub fn place_notices(drawer_open: bool, cx: &mut App) {
    let covered = if drawer_open { DRAWER_HEIGHT + DRAWER_BLEEDING } else { DRAWER_BLEEDING };

    Theme::global_mut(cx).notification.placement = Anchor::BottomCenter;
    Theme::global_mut(cx).notification.margins.bottom = covered + NOTICE_GAP;
    Theme::global_mut(cx).notification.width = NOTICE_WIDTH;
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{split, unsupported_message_in};

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|name| PathBuf::from(format!("/photos/{name}"))).collect()
    }

    #[test]
    fn a_drop_is_split_by_extension_in_any_casing_keeping_its_order() {
        let (accepted, refused) = split(
            &paths(&["a.JPG", "notes.txt", "b.dng", "clip.mov", "c.heic", "no-extension"]),
            &["jpg", "dng", "heic"],
        );

        assert_eq!(accepted, paths(&["a.JPG", "b.dng", "c.heic"]));
        assert_eq!(refused, paths(&["notes.txt", "clip.mov", "no-extension"]));
    }

    #[test]
    fn the_notice_names_each_refused_file_and_counts_them() {
        assert_eq!(unsupported_message_in("en", &paths(&["notes.txt"])), "The file \"notes.txt\" is not supported.");
        assert_eq!(
            unsupported_message_in("en", &paths(&["notes.txt", "clip.mov"])),
            "2 files are not supported: notes.txt, clip.mov"
        );
    }
}
