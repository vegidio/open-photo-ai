//! Showing a file in the platform's file manager, selected: the step every reveal in the application ends with.
//!
//! Two callers decide what may be revealed, each against its own record: the drawer's "Show in Finder" against the open
//! images ([`images::reveal`](crate::images::reveal)), and the export dialog's reveal control against the files this
//! session's exports wrote ([`export::written`](crate::export::written)). Each hands its verdict here, where a refusal
//! becomes its notice and a target is revealed, so the two cannot drift apart.
//!
//! GPUI's `reveal_path` reports nothing back, so a file manager that fails to open cannot be reported. That is accepted
//! for both callers.

use std::path::{Path, PathBuf};

use gpui_kit::{App, Window};
use rust_i18n::t;

use crate::command::{self, Command, Ended};
use crate::settings::notify_failure;

/// The catalogue key for revealing a file: "Show in Finder" on macOS, "Show in Explorer" on Windows, and "Show in File
/// Manager" everywhere else.
pub fn show_in_key() -> &'static str {
    show_in_key_for(cfg!(target_os = "macos"), cfg!(target_os = "windows"))
}

/// [`show_in_key`] for a platform given by the two answers, so every branch is tested on any host.
fn show_in_key_for(macos: bool, windows: bool) -> &'static str {
    if macos {
        "menu.file.showIn_darwin"
    } else if windows {
        "menu.file.showIn_windows"
    } else {
        "menu.file.showIn"
    }
}

/// Why a reveal was refused: "{path} is {reason}" in full for the log, and the reason alone, naming no file, for the
/// action's span.
pub trait Refusal {
    /// The path refused.
    fn path(&self) -> &Path;
    /// The refusal, without the path it names.
    fn reason(&self) -> &'static str;
}

/// Reveals `target` with `reveal`, or says why it cannot, inside the span of `command`: `reveal_image` or
/// `reveal_export`. The span carries how it ended and, on a refusal, its [`Refusal::reason`]: never the path.
///
/// A refusal in full goes to the log, and the catalogue's sentence under `notice_key` to the user in a danger notice
/// drawn under `selector`, as Settings' "Show logs" does.
pub fn show(
    command: Command,
    target: Result<PathBuf, impl Refusal>,
    notice_key: &str,
    selector: &'static str,
    window: &mut Window,
    cx: &mut App,
    reveal: impl FnOnce(&Path, &mut App),
) {
    let span = command.span();
    let _entered = span.enter();
    match target {
        Ok(target) => {
            reveal(&target, cx);
            command::end(&span, Ended::Finished);
        }
        Err(refusal) => {
            let full = format!("{} is {}", refusal.path().display(), refusal.reason());
            tracing::warn!(reason = %full, "showing a file in the file manager failed");
            notify_failure(selector, t!(notice_key).to_string(), window, cx);
            command::end(&span, Ended::Failed(refusal.reason()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::show_in_key_for;

    #[test]
    fn the_label_names_each_platforms_file_manager() {
        assert_eq!(show_in_key_for(true, false), "menu.file.showIn_darwin");
        assert_eq!(show_in_key_for(false, true), "menu.file.showIn_windows");
        assert_eq!(show_in_key_for(false, false), "menu.file.showIn");
    }
}
