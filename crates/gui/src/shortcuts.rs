//! The main window's keyboard shortcuts, and the dialog that lists them.
//!
//! **Which keys.** Zoom in, zoom out, fit to window and actual pixels on the platform key (⌘ on macOS, Ctrl elsewhere)
//! with `=`, `-`, `0` and `1`; Z between fitted and actual pixels; Backslash held to show the original; V through the
//! comparisons; E to open the Add enhancement menu; Left and Right through the open images; 1 to 8 for the options of
//! the enhancement list's rows; and the platform key with O, S (or Shift+E), W, Shift+W and `,` for Add images,
//! Export, Close image, Close all images and Settings. `?`, or the platform key with `/`, lists them all. The defaults
//! follow Topaz Photo AI first and Lightroom Classic second. The original is shown on Backslash rather than Space,
//! which presses whichever control has focus.
//!
//! **Where they apply.** Each is bound under [`CONTEXT`], the shell's own key context, and answered by the shell (see
//! `app::Shell`), which does nothing while a dialog is up. A key with no modifier is the canvas's only while the shell's
//! own focus has the keyboard, so it never takes an arrow or a letter from a text field, a popup, a slider, the split's
//! divider or a roving list: the shell lets it go on to them instead. The shell takes its focus back on a press on the
//! canvas, after a press on a button, a thumbnail or a switch, which read none of these keys, and when whatever had
//! focus is removed. Backslash is read from the key events themselves rather than bound, since it acts until it is let
//! go; on a layout where Backslash is typed with Option or AltGr, the key that types it serves.
//!
//! **Which GPUI-Kit layer.** The dialog is [`ui::modal`](crate::ui::modal), as the About dialog is, and each key is
//! Kit's styled `Kbd`, which spells a keystroke the platform's way (`⇧⌘W`, `Ctrl+Shift+W`).

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::*;
use rust_i18n::t;

use crate::theme::TEXT_13;
use crate::ui::modal::{self, OnDismiss};

/// The shell's key context, where every shortcut is bound.
pub const CONTEXT: &str = "Shell";

/// The dialog's width: two columns of rows, wide enough for most languages' labels on one line within the window's
/// smallest width (1280).
pub const WIDTH: Pixels = px(880.0);

/// One row's height, and its least where its label wraps.
const ROW: Pixels = px(28.0);

/// The line height of a label that wraps onto a second line, so the two lines fit a row little taller than one.
const LABEL_LINE: Pixels = px(18.0);

/// The dash of a run of keys, such as 1–8, which the dialog draws as text rather than as a key.
const RUN_DASH: &str = "–";

actions!(
    shortcuts,
    [
        ZoomIn,
        ZoomOut,
        ZoomToFit,
        ZoomToActual,
        ToggleZoom,
        CyclePreviewMode,
        PreviousImage,
        NextImage,
        AddImages,
        OpenEnhancementMenu,
        Export,
        CloseImage,
        CloseAllImages,
        OpenSettings,
        ShowShortcuts,
        PanLeft,
        PanRight,
        PanUp,
        PanDown,
        ToggleDrawer,
        RevealImage,
        ToggleAutopilot,
        OpenCrop,
    ]
);

/// What a shortcut does, in the order the dialog lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    ToggleZoom,
    ShowOriginal,
    CycleMode,
    Previous,
    Next,
    AddImages,
    Export,
    CloseImage,
    CloseAll,
    Settings,
    Shortcuts,
    AddEnhancement,
    Pan,
    Drawer,
    Reveal,
    Autopilot,
    Crop,
    Options,
    Remove,
}

/// The shortcuts that act on the image on the canvas.
pub const VIEW: [Shortcut; 11] = [
    Shortcut::ZoomIn,
    Shortcut::ZoomOut,
    Shortcut::Fit,
    Shortcut::Actual,
    Shortcut::ToggleZoom,
    Shortcut::ShowOriginal,
    Shortcut::CycleMode,
    Shortcut::Pan,
    Shortcut::Previous,
    Shortcut::Next,
    Shortcut::Drawer,
];

/// The shortcuts that act on the open files and the application.
pub const FILE: [Shortcut; 7] = [
    Shortcut::AddImages,
    Shortcut::Export,
    Shortcut::CloseImage,
    Shortcut::CloseAll,
    Shortcut::Reveal,
    Shortcut::Settings,
    Shortcut::Shortcuts,
];

/// The shortcuts that act on the current image's enhancements.
pub const ENHANCEMENTS: [Shortcut; 5] = [
    Shortcut::AddEnhancement,
    Shortcut::Options,
    Shortcut::Remove,
    Shortcut::Autopilot,
    Shortcut::Crop,
];

impl Shortcut {
    /// Its keys on `target_os`, as GPUI spells them, the first the one the menu bar shows. All of them are bound, and
    /// the dialog lists all but [`Self::aliases`].
    pub fn keys(self, target_os: &str) -> &'static [&'static str] {
        let mac = target_os == "macos";
        match self {
            // Shift and `=` is `+`, the zoom-in key most keyboards print, and the keypad's `+`. AppKit reports it as
            // `+` with ⌘ held; the other platforms report `=` with Shift, which `Self::aliases` adds.
            Self::ZoomIn if mac => &["cmd-=", "cmd-+"],
            Self::ZoomIn => &["ctrl-=", "ctrl-+", "ctrl-shift-="],
            Self::ZoomOut if mac => &["cmd--"],
            Self::ZoomOut => &["ctrl--"],
            Self::Fit if mac => &["cmd-0"],
            Self::Fit => &["ctrl-0"],
            Self::Actual if mac => &["cmd-1"],
            Self::Actual => &["ctrl-1"],
            Self::ToggleZoom => &["z"],
            Self::ShowOriginal => &["\\"],
            Self::CycleMode => &["v"],
            Self::AddEnhancement => &["e"],
            Self::Previous => &["left"],
            Self::Next => &["right"],
            Self::AddImages if mac => &["cmd-o"],
            Self::AddImages => &["ctrl-o"],
            Self::Export if mac => &["cmd-s", "cmd-shift-e"],
            Self::Export => &["ctrl-s", "ctrl-shift-e"],
            Self::CloseImage if mac => &["cmd-w"],
            Self::CloseImage => &["ctrl-w"],
            Self::CloseAll if mac => &["cmd-shift-w"],
            Self::CloseAll => &["ctrl-shift-w"],
            Self::Settings if mac => &["cmd-,"],
            Self::Settings => &["ctrl-,"],
            // The platform key's first: a menu item takes its key from the first binding, and a key equivalent with
            // no modifier would take `?` from a text field.
            Self::Shortcuts if mac => &["cmd-/", "?"],
            Self::Shortcuts => &["ctrl-/", "?"],
            Self::Pan if mac => &["cmd-left", "cmd-right", "cmd-up", "cmd-down"],
            Self::Pan => &["ctrl-left", "ctrl-right", "ctrl-up", "ctrl-down"],
            Self::Drawer if mac => &["cmd-\\"],
            Self::Drawer => &["ctrl-\\"],
            Self::Reveal if mac => &["cmd-shift-r"],
            Self::Reveal => &["ctrl-shift-r"],
            Self::Autopilot => &["a"],
            Self::Crop => &["c"],
            // Object Removal and the seven other enhancements: eight rows at most.
            Self::Options => &["1", "2", "3", "4", "5", "6", "7", "8"],
            // macOS spells the Backspace key Delete, and its glyph is the same for both.
            Self::Remove => &["backspace", "delete"],
        }
    }

    /// Keys [`Self::keys`] binds only so the same press is heard however a platform reports it, which the dialog
    /// leaves out.
    fn aliases(self, target_os: &str) -> &'static [&'static str] {
        match self {
            Self::ZoomIn => &["ctrl-shift-="],
            Self::Remove if target_os == "macos" => &["delete"],
            _ => &[],
        }
    }

    /// What the dialog calls it, in the language in force.
    fn label(self) -> String {
        match self {
            Self::ZoomIn => t!("drawer.zoomIn"),
            Self::ZoomOut => t!("drawer.zoomOut"),
            Self::Fit => t!("shortcuts.fit"),
            Self::Actual => t!("shortcuts.actual"),
            Self::ToggleZoom => t!("shortcuts.toggleZoom"),
            Self::ShowOriginal => t!("shortcuts.showOriginal"),
            Self::Previous => t!("shortcuts.previous"),
            Self::Next => t!("shortcuts.next"),
            Self::AddImages => t!("drawer.addImages"),
            Self::Export => t!("export.title"),
            Self::CloseImage => t!("menu.file.close"),
            Self::CloseAll => t!("menu.file.closeAll"),
            Self::Settings => t!("settings.title"),
            Self::Shortcuts => t!("shortcuts.title"),
            Self::CycleMode => t!("shortcuts.cycleMode"),
            Self::AddEnhancement => t!("enhancements.add"),
            Self::Pan => t!("shortcuts.pan"),
            Self::Drawer => t!("shortcuts.drawer"),
            Self::Reveal => t!(crate::reveal::show_in_key()),
            Self::Autopilot => t!("shortcuts.autopilot"),
            Self::Crop => t!("crop.open"),
            Self::Options => t!("shortcuts.options"),
            Self::Remove => t!("enhancements.remove"),
        }
        .to_string()
    }

    /// `keys` bound to this shortcut's action in [`CONTEXT`]: `None` for Backslash and the digits, which the shell
    /// reads from the key events, and for Delete and Backspace, which an enhancement's row reads.
    fn binding(self, keys: &'static str) -> Option<KeyBinding> {
        let context = Some(CONTEXT);
        Some(match self {
            Self::ZoomIn => KeyBinding::new(keys, ZoomIn, context),
            Self::ZoomOut => KeyBinding::new(keys, ZoomOut, context),
            Self::Fit => KeyBinding::new(keys, ZoomToFit, context),
            Self::Actual => KeyBinding::new(keys, ZoomToActual, context),
            Self::ToggleZoom => KeyBinding::new(keys, ToggleZoom, context),
            Self::Previous => KeyBinding::new(keys, PreviousImage, context),
            Self::Next => KeyBinding::new(keys, NextImage, context),
            Self::AddImages => KeyBinding::new(keys, AddImages, context),
            Self::Export => KeyBinding::new(keys, Export, context),
            Self::CloseImage => KeyBinding::new(keys, CloseImage, context),
            Self::CloseAll => KeyBinding::new(keys, CloseAllImages, context),
            Self::Settings => KeyBinding::new(keys, OpenSettings, context),
            Self::Shortcuts => KeyBinding::new(keys, ShowShortcuts, context),
            Self::CycleMode => KeyBinding::new(keys, CyclePreviewMode, context),
            Self::AddEnhancement => KeyBinding::new(keys, OpenEnhancementMenu, context),
            Self::Pan => match keys.rsplit('-').next() {
                Some("left") => KeyBinding::new(keys, PanLeft, context),
                Some("right") => KeyBinding::new(keys, PanRight, context),
                Some("up") => KeyBinding::new(keys, PanUp, context),
                _ => KeyBinding::new(keys, PanDown, context),
            },
            Self::Drawer => KeyBinding::new(keys, ToggleDrawer, context),
            Self::Reveal => KeyBinding::new(keys, RevealImage, context),
            Self::Autopilot => KeyBinding::new(keys, ToggleAutopilot, context),
            Self::Crop => KeyBinding::new(keys, OpenCrop, context),
            Self::ShowOriginal | Self::Options | Self::Remove => return None,
        })
    }
}

/// The platform this build runs on, as [`Shortcut::keys`] and `removal::dialog::bindings` take it.
fn target_os() -> &'static str {
    if cfg!(target_os = "macos") { "macos" } else { "other" }
}

/// Which row a digit with no modifier names, counted from 0: 1 to 8 for the eight rows the enhancement list can hold.
pub fn options_place(keystroke: &Keystroke) -> Option<usize> {
    if keystroke.modifiers.modified() {
        return None;
    }
    let place = Shortcut::Options.keys("any").iter().position(|key| *key == keystroke.key)?;
    Some(place)
}

/// Whether `keystroke` is Backslash with no modifier, the key that shows the original while it is held. On a layout
/// with no Backslash key of its own, where it is typed with Option (macOS) or AltGr (reported as Control and Alt), and
/// maybe Shift, the key is another (`/` with Option on a German Mac, where Shift is folded into the key) and the
/// character typed is Backslash: that counts too. Not with the platform key, which makes it another shortcut.
pub fn is_show_original(keystroke: &Keystroke) -> bool {
    let modifiers = &keystroke.modifiers;
    if keystroke.key == "\\" {
        return !modifiers.modified();
    }
    keystroke.key_char.as_deref() == Some("\\")
        && !modifiers.platform
        && !modifiers.function
        && (!modifiers.control || modifiers.alt)
}

/// Binds every shortcut in [`CONTEXT`], as this platform spells it.
pub fn init(cx: &mut App) {
    let os = target_os();
    cx.bind_keys(
        VIEW.iter()
            .chain(&FILE)
            .chain(&ENHANCEMENTS)
            .flat_map(|shortcut| shortcut.keys(os).iter().filter_map(|keys| shortcut.binding(keys))),
    );
}

/// The keys the application had before these, which the dialog lists too: the Edit menu's on macOS and a text field's
/// elsewhere.
fn edit_keys(target_os: &str) -> Vec<(String, &'static str)> {
    let mac = target_os == "macos";
    vec![
        (t!("appMenu.cut").to_string(), if mac { "cmd-x" } else { "ctrl-x" }),
        (t!("appMenu.copy").to_string(), if mac { "cmd-c" } else { "ctrl-c" }),
        (t!("appMenu.paste").to_string(), if mac { "cmd-v" } else { "ctrl-v" }),
        (t!("appMenu.selectAll").to_string(), if mac { "cmd-a" } else { "ctrl-a" }),
    ]
}

/// Quit, which the application had before these too, listed under File: on macOS only, where it is bound.
fn quit_key(target_os: &str) -> Option<(String, &'static str)> {
    (target_os == "macos").then(|| (t!("appMenu.quit").to_string(), "cmd-q"))
}

/// The dialog's overlay and card, for the shell to draw last while it is open. `on_close` is what its close control,
/// Escape and a press on the backdrop do.
pub fn overlay(focus: &FocusHandle, on_close: OnDismiss, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("shortcuts.title").to_string());
    let os = target_os();

    let view = VIEW.iter().map(|shortcut| row(shortcut.label(), listed(*shortcut, os), cx));
    let file = FILE
        .iter()
        .map(|shortcut| row(shortcut.label(), listed(*shortcut, os), cx))
        .chain(quit_key(os).map(|(label, keys)| row(label, vec![keys], cx)));
    let enhancements = ENHANCEMENTS.iter().map(|shortcut| row(shortcut.label(), listed(*shortcut, os), cx));
    let edit = edit_keys(os).into_iter().map(|(label, keys)| row(label, vec![keys], cx));
    // Undo's keys on one row and Redo's on another, however many each has.
    let removal = [(false, t!("shortcuts.undo")), (true, t!("shortcuts.redo"))].map(|(redo, label)| {
        let keys = crate::removal::dialog::bindings(os)
            .into_iter()
            .filter(|(_, of)| *of == redo)
            .map(|(keys, _)| keys);
        row(label.to_string(), keys.collect(), cx)
    });

    let card = modal::surface("shortcuts", WIDTH, cx)
        .child(modal::closable_title_bar("shortcuts", title.clone(), on_close.clone(), cx))
        .child(
            div()
                .debug_selector(|| "shortcuts-body".into())
                .flex()
                .gap_8()
                .px_5()
                .pt_3()
                .pb_5()
                .child(column().child(group(t!("appMenu.view").to_string(), view, cx)).child(group(
                    t!("settings.pages.enhancements.title").to_string(),
                    enhancements,
                    cx,
                )))
                .child(
                    column()
                        .child(group(t!("appMenu.file").to_string(), file, cx))
                        .child(group(t!("appMenu.edit").to_string(), edit, cx))
                        .child(group(t!("removal.title").to_string(), removal, cx)),
                ),
        );
    modal::overlay("shortcuts", focus, Some(title), card, modal::Dismiss::Anywhere(on_close), cx)
}

/// The keys the dialog lists for `shortcut` on `target_os`: all it binds but its aliases, and the digits as the run
/// they are.
fn listed(shortcut: Shortcut, target_os: &str) -> Vec<&'static str> {
    if shortcut == Shortcut::Options {
        let digits = shortcut.keys(target_os);
        return vec![digits[0], RUN_DASH, digits[digits.len() - 1]];
    }
    shortcut
        .keys(target_os)
        .iter()
        .copied()
        .filter(|keys| !shortcut.aliases(target_os).contains(keys))
        .collect()
}

/// One of the dialog's two columns.
fn column() -> Div {
    div().flex().flex_col().flex_1().min_w_0().gap_4()
}

/// A heading over its rows.
fn group(heading: String, rows: impl IntoIterator<Item = Div>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(TEXT_13)
                .line_height(ROW)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(heading),
        )
        .children(rows)
}

/// One row: what the shortcut does, and its keys at the right. A label too long for its column wraps onto a second
/// line rather than being cut off, and the row grows to hold it.
fn row(label: String, keys: Vec<&'static str>, cx: &App) -> Div {
    let os = cx.platform_info().os;
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .min_h(ROW)
        .py_0p5()
        .text_size(TEXT_13)
        .child(div().flex_1().min_w_0().line_height(LABEL_LINE).child(label))
        .child(div().flex().flex_none().items_center().gap_1().children(keys.into_iter().map(|keys| {
            // Before parsing: GPUI takes the dash for a key of its own.
            if keys == RUN_DASH {
                return div().text_color(cx.theme().muted_foreground).child(keys).into_any_element();
            }
            match Keystroke::parse_with_os(keys, os) {
                Ok(keystroke) => Kbd::new(keystroke).outline().into_any_element(),
                Err(_) => div().text_color(cx.theme().muted_foreground).child(keys).into_any_element(),
            }
        })))
}

#[cfg(test)]
mod tests {
    use gpui_kit::Keystroke;

    use super::{ENHANCEMENTS, FILE, Shortcut, VIEW, listed};

    fn every() -> impl Iterator<Item = Shortcut> {
        VIEW.into_iter().chain(FILE).chain(ENHANCEMENTS)
    }

    #[test]
    fn every_key_parses_and_the_platform_key_is_command_on_macos_and_control_elsewhere() {
        for shortcut in every() {
            for keys in shortcut.keys("macos") {
                let keystroke =
                    Keystroke::parse(keys).unwrap_or_else(|_| panic!("{shortcut:?}: {keys} does not parse"));
                assert!(!keystroke.modifiers.control, "{shortcut:?}: {keys} uses Control on macOS");
            }
            for keys in shortcut.keys("other") {
                let keystroke =
                    Keystroke::parse(keys).unwrap_or_else(|_| panic!("{shortcut:?}: {keys} does not parse"));
                assert!(!keystroke.modifiers.platform, "{shortcut:?}: {keys} uses the platform key off macOS");
            }
        }
    }

    #[test]
    fn the_defaults_are_the_documented_ones() {
        assert_eq!(Shortcut::ZoomIn.keys("macos"), ["cmd-=", "cmd-+"]);
        assert_eq!(Shortcut::ZoomOut.keys("macos"), ["cmd--"]);
        assert_eq!(Shortcut::Fit.keys("macos"), ["cmd-0"]);
        assert_eq!(Shortcut::Actual.keys("macos"), ["cmd-1"]);
        assert_eq!(Shortcut::ToggleZoom.keys("macos"), ["z"]);
        assert_eq!(Shortcut::ShowOriginal.keys("macos"), ["\\"]);
        assert_eq!(Shortcut::CycleMode.keys("macos"), ["v"]);
        assert_eq!(Shortcut::AddEnhancement.keys("other"), ["e"]);
        assert_eq!(Shortcut::Drawer.keys("macos"), ["cmd-\\"]);
        assert_eq!(Shortcut::Reveal.keys("other"), ["ctrl-shift-r"]);
        assert_eq!(Shortcut::Autopilot.keys("macos"), ["a"]);
        assert_eq!(Shortcut::Crop.keys("macos"), ["c"]);
        assert_eq!(Shortcut::Previous.keys("other"), ["left"]);
        assert_eq!(Shortcut::Next.keys("other"), ["right"]);
        assert_eq!(Shortcut::Export.keys("other"), ["ctrl-s", "ctrl-shift-e"]);
        assert_eq!(Shortcut::CloseAll.keys("other"), ["ctrl-shift-w"]);
        assert_eq!(Shortcut::Shortcuts.keys("macos"), ["cmd-/", "?"]);
    }

    /// No two shortcuts share a key, on either platform.
    #[test]
    fn no_key_does_two_things() {
        for os in ["macos", "other"] {
            let mut seen = std::collections::HashMap::new();
            for shortcut in every() {
                for keys in shortcut.keys(os) {
                    if let Some(other) = seen.insert(*keys, shortcut) {
                        panic!("{os}: {keys} is bound to both {other:?} and {shortcut:?}");
                    }
                }
            }
        }
    }

    /// The menu bar shows the first key, so a shortcut with a key that has no modifier lists another first.
    #[test]
    fn the_first_key_has_a_modifier_wherever_the_menu_bar_shows_it() {
        let menus = [Shortcut::ZoomIn, Shortcut::ZoomOut, Shortcut::Fit, Shortcut::Actual, Shortcut::Drawer];
        for shortcut in FILE.into_iter().chain(menus) {
            let first = Keystroke::parse(shortcut.keys("macos")[0]).expect("the key parses");
            assert!(first.modifiers.platform, "{shortcut:?}'s menu item would take {first:?} from typing");
        }
    }

    #[test]
    fn the_dialog_leaves_out_the_aliases() {
        assert_eq!(listed(Shortcut::ZoomIn, "other"), ["ctrl-=", "ctrl-+"]);
        assert_eq!(listed(Shortcut::ZoomIn, "macos"), ["cmd-=", "cmd-+"]);
        assert_eq!(listed(Shortcut::Export, "macos"), ["cmd-s", "cmd-shift-e"]);
        assert_eq!(listed(Shortcut::Remove, "macos"), ["backspace"]);
        assert_eq!(listed(Shortcut::Remove, "other"), ["backspace", "delete"]);
        assert_eq!(listed(Shortcut::Options, "macos"), ["1", super::RUN_DASH, "8"]);
    }

    #[test]
    fn a_digit_names_its_row_and_only_with_no_modifier() {
        let place = |keys| super::options_place(&Keystroke::parse(keys).expect("the key parses"));
        assert_eq!(place("1"), Some(0));
        assert_eq!(place("7"), Some(6));
        assert_eq!(place("8"), Some(7));
        assert_eq!(place("9"), None);
        assert_eq!(place("cmd-1"), None);
    }

    /// Object Removal and every other enhancement the menu offers: one digit for each row the list can hold.
    #[test]
    fn there_is_a_digit_for_every_row_the_list_can_hold() {
        let rows = crate::settings::enhancements::ENHANCEMENTS.len() + 1;
        assert_eq!(Shortcut::Options.keys("macos").len(), rows);
    }

    fn keystroke(key: &str, key_char: Option<&str>, modifiers: gpui_kit::Modifiers) -> Keystroke {
        Keystroke { key: key.into(), key_char: key_char.map(Into::into), modifiers }
    }

    #[test]
    fn backslash_shows_the_original_however_the_layout_types_it() {
        use gpui_kit::Modifiers;

        let show = super::is_show_original;
        assert!(show(&keystroke("\\", Some("\\"), Modifiers::default())), "US layout");
        // A German Mac: Option, Shift and 7, which macOS reports as `/` with Option (Shift is folded into the key).
        let option = Modifiers { alt: true, ..Modifiers::default() };
        assert!(show(&keystroke("/", Some("\\"), option)), "German Mac layout");
        let option_shift = Modifiers { alt: true, shift: true, ..Modifiers::default() };
        // Windows and Linux report AltGr as Control and Alt.
        let alt_gr = Modifiers { control: true, alt: true, ..Modifiers::default() };
        assert!(show(&keystroke("ß", Some("\\"), alt_gr)), "AltGr layout");

        assert!(!show(&keystroke("\\", None, Modifiers::command())), "the drawer's key");
        assert!(!show(&keystroke("\\", None, Modifiers::control())), "the drawer's key elsewhere");
        assert!(!show(&keystroke("7", Some("7"), Modifiers::default())), "a plain 7");
        assert!(!show(&keystroke("7", Some("{"), option_shift)), "another character");
    }

    /// GPUI parses the dash as a key, so the dialog must tell it apart before parsing.
    #[test]
    fn the_run_dash_would_parse_as_a_key() {
        assert!(Keystroke::parse(super::RUN_DASH).is_ok());
    }
}
