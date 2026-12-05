//! The macOS menu bar: the application menu with Quit, and Edit with Cut, Copy, Paste and Select All.
//!
//! Without a main menu, AppKit has nothing to turn ⌘A, ⌘C, ⌘V or ⌘X into the `selectAll:`, `copy:`, `paste:` or `cut:`
//! the first responder handles, so they did nothing in the system's own windows - the file picker most visibly, where
//! ⌘A could not select every file.
//!
//! The Edit items are OS actions: AppKit sends their selector to whichever responder is first, so they work in the
//! picker and stay disabled over GPUI's views, which do not implement the selectors. The GPUI actions only exist
//! because a menu item takes its shortcut from the keymap binding of its action; they have no handlers.

use gpui_kit::*;
use rust_i18n::t;

actions!(app_menu, [Quit, Cut, Copy, Paste, SelectAll]);

/// Installs the menu bar. Call after the UI language is set, which the menu's labels are read in.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-x", Cut, None),
        KeyBinding::new("cmd-c", Copy, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-a", SelectAll, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());

    relabel(cx);
}

/// Sets the menu bar again in the UI language now in force: called by [`init`], and when the language changes, since
/// AppKit keeps the titles it was given.
pub fn relabel(cx: &mut App) {
    cx.set_menus([
        // AppKit titles the first menu with the application's name, whatever it is given.
        Menu::new(crate::TITLE).items([MenuItem::action(t!("appMenu.quit").to_string(), Quit)]),
        Menu::new(t!("appMenu.edit").to_string()).items([
            MenuItem::os_action(t!("appMenu.cut").to_string(), Cut, OsAction::Cut),
            MenuItem::os_action(t!("appMenu.copy").to_string(), Copy, OsAction::Copy),
            MenuItem::os_action(t!("appMenu.paste").to_string(), Paste, OsAction::Paste),
            MenuItem::separator(),
            MenuItem::os_action(t!("appMenu.selectAll").to_string(), SelectAll, OsAction::SelectAll),
        ]),
    ]);
}
