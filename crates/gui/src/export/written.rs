//! The files this session's exports wrote, and showing one of them in the file manager. `gui_tauri`'s
//! `src/export/written.rs`, re-derived.
//!
//! Its own record rather than [`Files`](crate::images::Files)'s: an export's output is not an open image, and admitting
//! it there would make it one. Nothing is ever removed, and the record is a GPUI global, so a file written by an earlier
//! batch stays revealable after its dialog has closed; it dies with the process, so it covers this session only.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Global, Window};

/// Every path an export of this session wrote: the only files the export dialog will reveal.
#[derive(Debug, Default)]
pub struct Written(HashSet<PathBuf>);

impl Global for Written {}

impl Written {
    /// Records `path`, the one an export answered it wrote: the numbered name where the destination asked for was taken.
    pub fn keep(&mut self, path: PathBuf) {
        self.0.insert(path);
    }

    /// Whether an export of this session wrote `path`. Compared verbatim, not canonicalised: both sides come from the
    /// same path the export answered.
    pub fn holds(&self, path: &Path) -> bool {
        self.0.contains(path)
    }
}

/// Records `path` as written, in the application's record.
pub fn keep(path: PathBuf, cx: &mut App) {
    cx.default_global::<Written>().keep(path);
}

/// Why a written file was not revealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// No export of this session wrote the path.
    NotExported(PathBuf),
    /// An export wrote it, but it is no longer a file on disk: moved or deleted since.
    Missing(PathBuf),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotExported(path) => write!(f, "{} is not a file this session has exported", path.display()),
            Self::Missing(path) => write!(f, "{} is no longer a file on disk", path.display()),
        }
    }
}

impl crate::reveal::Refusal for Refusal {
    fn reason(&self) -> &'static str {
        match self {
            Self::NotExported(_) => "not a file this session has exported",
            Self::Missing(_) => "no longer a file on disk",
        }
    }
}

/// The path to reveal for `path`, or why it may not be revealed: refused when `written` does not hold it, which is
/// defence in depth since the control is drawn only for a written row, then when it is no longer a file.
pub fn reveal_target(written: &Written, path: &Path) -> Result<PathBuf, Refusal> {
    if !written.holds(path) {
        return Err(Refusal::NotExported(path.to_path_buf()));
    }
    if !path.is_file() {
        return Err(Refusal::Missing(path.to_path_buf()));
    }
    Ok(path.to_path_buf())
}

/// Shows the written file at `path` selected in the platform's file manager. Under test, the path is recorded in
/// [`TestRevealed`] instead, so a test opens nothing.
pub fn reveal(path: &Path, window: &mut Window, cx: &mut App) {
    reveal_with(path, window, cx, |path, cx| {
        #[cfg(test)]
        cx.default_global::<TestRevealed>().0.push(path.to_path_buf());
        #[cfg(not(test))]
        cx.reveal_path(path);
    });
}

/// What [`reveal`] would have shown, in order, under test.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct TestRevealed(pub Vec<PathBuf>);

#[cfg(test)]
impl Global for TestRevealed {}

/// Reveals the written file at `path` with `reveal`, or says why it cannot: the refusal to the log, and
/// `errors.revealFailed`, which adds that the file is still saved where it was exported, to the user.
pub fn reveal_with(path: &Path, window: &mut Window, cx: &mut App, reveal: impl FnOnce(&Path, &mut App)) {
    let target = match cx.try_global::<Written>() {
        Some(written) => reveal_target(written, path),
        None => Err(Refusal::NotExported(path.to_path_buf())),
    };
    crate::reveal::show(
        crate::command::Command::RevealExport,
        target,
        "errors.revealFailed",
        "reveal-export-failed-notice",
        window,
        cx,
        reveal,
    );
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Refusal, Written, reveal_target};

    /// A real file in a fresh temporary folder, kept alive by the returned handle.
    fn on_disk(name: &str) -> (rust_sak::fs::TempDir, PathBuf) {
        let dir = rust_sak::fs::mk_temp_dir("gui-written-test").unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, b"written").unwrap();
        (dir, path)
    }

    #[test]
    fn a_recorded_file_on_disk_is_revealed() {
        let (_dir, path) = on_disk("beach-opai_1.png");
        let mut written = Written::default();
        written.keep(path.clone());

        assert_eq!(reveal_target(&written, &path), Ok(path.clone()));
    }

    #[test]
    fn a_path_no_export_wrote_is_refused_even_when_it_exists() {
        let (_dir, path) = on_disk("beach-opai.png");
        let mut written = Written::default();
        written.keep(path.with_file_name("beach-opai_1.png"));

        assert_eq!(reveal_target(&written, &path), Err(Refusal::NotExported(path.clone())));
        assert_eq!(
            reveal_target(&written, Path::new("/etc/passwd")),
            Err(Refusal::NotExported("/etc/passwd".into()))
        );
    }

    #[test]
    fn a_recorded_file_deleted_since_is_refused() {
        let (_dir, path) = on_disk("beach-opai_1.png");
        let mut written = Written::default();
        written.keep(path.clone());
        std::fs::remove_file(&path).unwrap();

        assert_eq!(reveal_target(&written, &path), Err(Refusal::Missing(path.clone())));
    }
}
