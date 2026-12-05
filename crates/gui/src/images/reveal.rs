//! Showing an open image in the platform's file manager: the third item of the file options menu.
//!
//! `gui_tauri`'s `reveal_image` command and the guard around it in `FileOptionsMenu.tsx`, re-derived. There is no
//! boundary to cross, so the entitlement ("only files the user has opened can be revealed") is checked against
//! [`Files`] directly, and the step that reveals or gives notice is [`crate::reveal`]'s, shared with the export dialog.

use std::fmt;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Window};

use super::Files;
use crate::command::Command;

/// Why a path was not revealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The path is not among the window's open images.
    NotOpen(PathBuf),
    /// The path is open, but no longer a file on disk: moved or deleted after it was opened.
    Missing(PathBuf),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOpen(path) => write!(f, "{} is not an open image", path.display()),
            Self::Missing(path) => write!(f, "{} is no longer a file on disk", path.display()),
        }
    }
}

impl crate::reveal::Refusal for Refusal {
    fn reason(&self) -> &'static str {
        match self {
            Self::NotOpen(_) => "not an open image",
            Self::Missing(_) => "no longer a file on disk",
        }
    }
}

/// The path to reveal for `path`, or why it may not be revealed.
///
/// Refuses a path that is not among `files`' records, which is defence in depth: every menu is built from a record. Then
/// refuses one that is no longer a file. A record without dimensions or identity is revealed like any other: an image
/// that could not be read is still a file the user can go and look at.
pub fn reveal_target(files: &Files, path: &Path) -> Result<PathBuf, Refusal> {
    if files.record(path).is_none() {
        return Err(Refusal::NotOpen(path.to_path_buf()));
    }
    if !path.is_file() {
        return Err(Refusal::Missing(path.to_path_buf()));
    }
    Ok(path.to_path_buf())
}

/// Shows the open image at `path` selected in the platform's file manager.
pub fn reveal(path: &Path, window: &mut Window, cx: &mut App) {
    reveal_with(path, window, cx, |path, cx| cx.reveal_path(path));
}

/// Reveals the open image at `path` with `reveal`, or says why it cannot, through [`crate::reveal::show`]: the refusal
/// to the log, and `errors.revealFileFailed` to the user.
pub fn reveal_with(path: &Path, window: &mut Window, cx: &mut App, reveal: impl FnOnce(&Path, &mut App)) {
    let target = reveal_target(super::files::files(cx).read(cx), path);
    crate::reveal::show(
        Command::RevealImage,
        target,
        "errors.revealFileFailed",
        "reveal-file-failed-notice",
        window,
        cx,
        reveal,
    );
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;

    use super::{Refusal, reveal_target, reveal_with};
    use crate::images::{Files, ImageRecord, test_admit, test_record};

    /// A real file in a fresh temporary folder, kept alive by the returned handle.
    fn on_disk(name: &str) -> (rust_sak::fs::TempDir, PathBuf) {
        let dir = rust_sak::fs::mk_temp_dir("gui-reveal-test").unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, b"not really a jpeg").unwrap();
        (dir, path)
    }

    fn opened(paths: &[&Path]) -> Files {
        let mut files = Files::default();
        files.admit(paths.iter().map(|path| test_record(path.to_str().unwrap(), 4, 3)).collect());
        files
    }

    #[test]
    fn an_open_file_on_disk_is_revealed() {
        let (_dir, path) = on_disk("a.jpg");

        assert_eq!(reveal_target(&opened(&[&path]), &path), Ok(path.clone()));
    }

    #[test]
    fn a_path_that_is_not_open_is_refused_even_when_it_exists() {
        let (_dir, path) = on_disk("a.jpg");
        let (_other_dir, other) = on_disk("b.jpg");

        assert_eq!(reveal_target(&opened(&[&path]), &other), Err(Refusal::NotOpen(other.clone())));
    }

    #[test]
    fn an_open_file_deleted_since_is_refused() {
        let (_dir, path) = on_disk("a.jpg");
        let files = opened(&[&path]);
        std::fs::remove_file(&path).unwrap();

        assert_eq!(reveal_target(&files, &path), Err(Refusal::Missing(path.clone())));
    }

    #[test]
    fn an_open_record_without_dimensions_or_identity_is_still_revealed() {
        let (_dir, path) = on_disk("a.jpg");
        let mut files = Files::default();
        files.admit(vec![ImageRecord {
            path: path.clone(),
            identity: None,
            dimensions: None,
            extension: "jpg".into(),
            size: None,
        }]);

        assert_eq!(reveal_target(&files, &path), Ok(path.clone()));
    }

    /// Opens `path` in a window under Kit's `Root`, runs [`reveal_with`] on it, and returns what it revealed and whether
    /// the notice is up.
    fn reveal(path: &Path, delete_first: bool, cx: &mut TestAppContext) -> (Vec<PathBuf>, bool) {
        let (_, cx) = crate::app::test_frame(cx);
        test_admit(vec![test_record(path.to_str().unwrap(), 4, 3)], cx);
        if delete_first {
            std::fs::remove_file(path).unwrap();
        }
        let revealed = Rc::new(RefCell::new(Vec::new()));

        cx.update({
            let (revealed, path) = (revealed.clone(), path.to_path_buf());
            move |window, cx| reveal_with(&path, window, cx, |path, _| revealed.borrow_mut().push(path.into()))
        });
        cx.run_until_parked();

        let notice = cx.debug_bounds("reveal-file-failed-notice").is_some();
        (revealed.take(), notice)
    }

    #[gpui::test]
    fn a_file_deleted_after_opening_shows_the_notice_and_reveals_nothing(cx: &mut TestAppContext) {
        let (_dir, path) = on_disk("a.jpg");

        assert_eq!(reveal(&path, true, cx), (vec![], true));
    }

    #[gpui::test]
    fn an_open_file_is_revealed_and_nothing_is_shown(cx: &mut TestAppContext) {
        let (_dir, path) = on_disk("a.jpg");

        assert_eq!(reveal(&path, false, cx), (vec![path.clone()], false));
    }
}
