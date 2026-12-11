//! The macOS menu bar: the application menu with Settings and Quit, File with Add Images, Export, Close Image, Close
//! All Images and Show in Finder, Edit with Cut, Copy, Paste and Select All, View with the zoom and the drawer, and
//! Help with Keyboard Shortcuts.
//!
//! Without a main menu, AppKit has nothing to turn ⌘A, ⌘C, ⌘V or ⌘X into the `selectAll:`, `copy:`, `paste:` or `cut:`
//! the first responder handles, so they did nothing in the system's own windows - the file picker most visibly, where
//! ⌘A could not select every file.
//!
//! The Edit items are OS actions: AppKit sends their selector to whichever responder is first, so they work in the
//! picker and stay disabled over GPUI's views, which do not implement the selectors. The GPUI actions only exist
//! because a menu item takes its shortcut from the keymap binding of its action; they have no handlers.
//!
//! The other items carry the shell's own actions, bound by [`crate::shortcuts`], so a menu item and its key do the same
//! thing by one route and the item shows the key. The keys without a modifier (Left, Right, Z, V, E, A, C, the digits,
//! Backslash, `?`) are left out: a key equivalent with no modifier could take the key from a text field. So is the pan
//! on the platform key and the arrows, four items for one gesture.

use gpui_kit::*;
use rust_i18n::t;

use crate::shortcuts::{
    AddImages, CloseAllImages, CloseImage, Export, OpenSettings, RevealImage, ShowShortcuts, ToggleDrawer, ZoomIn,
    ZoomOut, ZoomToActual, ZoomToFit,
};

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
        Menu::new(crate::TITLE).items([
            MenuItem::action(t!("appMenu.settings").to_string(), OpenSettings),
            MenuItem::separator(),
            MenuItem::action(t!("appMenu.quit").to_string(), Quit),
        ]),
        Menu::new(t!("appMenu.file").to_string()).items([
            MenuItem::action(t!("appMenu.addImages").to_string(), AddImages),
            MenuItem::action(t!("appMenu.export").to_string(), Export),
            MenuItem::separator(),
            MenuItem::action(t!("appMenu.closeImage").to_string(), CloseImage),
            MenuItem::action(t!("appMenu.closeAll").to_string(), CloseAllImages),
            MenuItem::separator(),
            MenuItem::action(t!(crate::reveal::show_in_key()).to_string(), RevealImage),
        ]),
        Menu::new(t!("appMenu.edit").to_string()).items([
            MenuItem::os_action(t!("appMenu.cut").to_string(), Cut, OsAction::Cut),
            MenuItem::os_action(t!("appMenu.copy").to_string(), Copy, OsAction::Copy),
            MenuItem::os_action(t!("appMenu.paste").to_string(), Paste, OsAction::Paste),
            MenuItem::separator(),
            MenuItem::os_action(t!("appMenu.selectAll").to_string(), SelectAll, OsAction::SelectAll),
        ]),
        Menu::new(t!("appMenu.view").to_string()).items([
            MenuItem::action(t!("appMenu.zoomIn").to_string(), ZoomIn),
            MenuItem::action(t!("appMenu.zoomOut").to_string(), ZoomOut),
            MenuItem::action(t!("appMenu.fit").to_string(), ZoomToFit),
            MenuItem::action(t!("appMenu.actual").to_string(), ZoomToActual),
            MenuItem::separator(),
            MenuItem::action(t!("appMenu.drawer").to_string(), ToggleDrawer),
        ]),
        Menu::new(t!("appMenu.help").to_string())
            .items([MenuItem::action(t!("appMenu.shortcuts").to_string(), ShowShortcuts)]),
    ]);
}
