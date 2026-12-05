//! The web pages this application links to, and how a user is sent to one. `gui_tauri`'s `src/links.rs`.
//!
//! A closed set: the About dialog and the navbar's "Update Available" name *which* page they want as a [`Link`], never
//! an address, so nothing can ask the window to open an arbitrary one.
//!
//! **Opened by the system's own opener, not GPUI's `open_url`.** GPUI's reports nothing back - on macOS it drops
//! `NSWorkspace`'s answer - so a page the system would not open could not be logged, as the reference logs it. The
//! application installs [`open::that`] at launch ([`install`]), and a refusal is logged naming the address. It runs on a
//! background thread, because it waits for the system's opener to answer. Where none is installed - GPUI's test platform
//! - the page goes to `open_url`, which that platform records.
//!
//! The repository the update check compares against ([`OWNER`]/[`REPO`]) is spelled here too, and the repository's and
//! releases' addresses are built from it, so the check and the links cannot name different projects.

use gpui_kit::{App, AppContext, Global};

// Macros rather than `const`s because `concat!` takes only literals, and the addresses are built from them at compile
// time.
macro_rules! owner {
    () => {
        "vegidio"
    };
}

macro_rules! repo {
    () => {
        "open-photo-ai"
    };
}

macro_rules! repository {
    () => {
        concat!("https://github.com/", owner!(), "/", repo!())
    };
}

/// The GitHub account the project's releases are published under.
pub const OWNER: &str = owner!();

/// The repository whose releases the running build is compared against.
pub const REPO: &str = repo!();

/// A page the application links to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// The project's source repository.
    Repository,
    /// The author's website.
    Website,
    /// The project's releases, where "Update Available" sends the user.
    Releases,
}

impl Link {
    /// The About dialog's links, in the order it draws them, left to right. [`Link::Releases`] is not one of them.
    pub const ABOUT: [Self; 2] = [Self::Repository, Self::Website];

    /// The address the link opens: `gui_tauri`'s `Link::url`.
    pub const fn url(self) -> &'static str {
        match self {
            Self::Repository => repository!(),
            Self::Website => "https://vinicius.io",
            Self::Releases => concat!(repository!(), "/releases"),
        }
    }
}

/// What opens an address in the system's default browser, and says when it could not.
type Opener = fn(&str) -> std::io::Result<()>;

/// The [`Opener`] the application opens pages with, once [`install`]ed.
struct SystemOpener(Opener);

impl Global for SystemOpener {}

/// Opens pages with the system's own opener from now on, so a page it would not open is logged. Called at launch.
pub fn install(cx: &mut App) {
    install_opener(|url| open::that(url), cx);
}

/// [`install`], with the opener passed in so a test can supply one that refuses.
pub(crate) fn install_opener(opener: Opener, cx: &mut App) {
    cx.set_global(SystemOpener(opener));
}

/// Opens `link`'s page in the system's default browser. It takes only a [`Link`], so no other address reaches it.
///
/// Nothing waits for it, and nothing in the window changes either way: a page that would not open is only logged.
pub fn open(link: Link, cx: &mut App) {
    let Some(&SystemOpener(opener)) = cx.try_global::<SystemOpener>() else {
        cx.open_url(link.url());
        return;
    };
    cx.background_spawn(async move { opened(link, opener(link.url())) }).detach();
}

/// Logs a page the system would not open, naming its address. Answers whether it opened.
fn opened(link: Link, result: std::io::Result<()>) -> bool {
    result
        .map_err(|error| tracing::warn!("{} could not be opened in the browser: {error}", link.url()))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;

    use super::{Link, OWNER, REPO, install_opener, open, opened};
    use crate::test_log::warnings_from;

    #[test]
    fn each_link_opens_its_own_page() {
        assert_eq!(Link::Repository.url(), "https://github.com/vegidio/open-photo-ai");
        assert_eq!(Link::Website.url(), "https://vinicius.io");
        assert_eq!(Link::Releases.url(), "https://github.com/vegidio/open-photo-ai/releases");
    }

    #[test]
    fn the_about_dialog_links_exclude_the_releases_page() {
        assert_eq!(Link::ABOUT, [Link::Repository, Link::Website]);
        assert!(!Link::ABOUT.contains(&Link::Releases));
    }

    #[test]
    fn the_releases_compared_against_are_the_projects() {
        assert_eq!(OWNER, "vegidio");
        assert_eq!(REPO, "open-photo-ai");
        assert_eq!(Link::Repository.url(), format!("https://github.com/{OWNER}/{REPO}"));
    }

    #[test]
    fn a_page_that_opened_is_not_logged() {
        let (ok, logged) = warnings_from(|| opened(Link::Releases, Ok(())));

        assert!(ok);
        assert_eq!(logged, Vec::<String>::new());
    }

    #[gpui::test]
    fn a_page_the_system_would_not_open_is_logged_naming_its_address(cx: &mut TestAppContext) {
        cx.update(|cx| install_opener(|_| Err(std::io::Error::other("no application is registered for https")), cx));

        let ((), logged) = warnings_from(|| {
            cx.update(|cx| open(Link::Releases, cx));
            cx.run_until_parked();
        });

        let [line] = logged.as_slice() else { panic!("expected one warning: {logged:?}") };
        assert!(line.contains("https://github.com/vegidio/open-photo-ai/releases"), "no address: {line}");
        assert!(line.contains("no application is registered for https"), "no reason: {line}");
        assert_eq!(cx.opened_url(), None, "the page also went to GPUI's opener");
    }

    #[gpui::test]
    fn the_installed_opener_is_handed_the_links_address(cx: &mut TestAppContext) {
        use std::sync::Mutex;
        static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

        cx.update(|cx| {
            install_opener(
                |url| {
                    ASKED.lock().unwrap().push(url.to_string());
                    Ok(())
                },
                cx,
            )
        });
        cx.update(|cx| open(Link::Website, cx));
        cx.run_until_parked();

        assert_eq!(*ASKED.lock().unwrap(), ["https://vinicius.io"]);
    }
}
