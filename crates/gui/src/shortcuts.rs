//! The main window's keyboard shortcuts, and the dialog that lists them.
//!
//! **Which keys.** Zoom in, zoom out, fit to window and actual pixels on the platform key (⌘ on macOS, Ctrl elsewhere)
//! with `=`, `-`, `0` and `1`; Z between fitted and actual pixels; Backslash held to show the original; V through the
//! comparisons; E to open the Add enhancement menu; Left and Right through the open images; and the platform key with O, S (or Shift+E), W, Shift+W and `,` for Add images, Export,
//! Close image, Close all images and Settings. `?`, or the platform key with `/`, lists them all. The defaults follow
//! Topaz Photo AI first and Lightroom Classic second. The original is shown on Backslash rather than Space, which
//! presses whichever control has focus.
//!
//! **Where they apply.** Each is bound under [`CONTEXT`], the shell's own key context, and answered by the shell (see
//! `app::Shell`), which does nothing while a dialog is up. A key with no modifier is the canvas's only while the shell's
//! own focus has the keyboard, so it never takes an arrow or a letter from a text field, a popup, a slider, the split's
//! divider or a roving list: the shell lets it go on to them instead. A press on the canvas gives the shell its focus
//! back. Backslash is read from the key events themselves rather than bound, since it acts until it is let go.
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

/// The dialog's width: two columns of rows.
pub const WIDTH: Pixels = px(640.0);

/// One row's height.
const ROW: Pixels = px(28.0);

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
}

/// The shortcuts that act on the image on the canvas.
pub const VIEW: [Shortcut; 9] = [
    Shortcut::ZoomIn,
    Shortcut::ZoomOut,
    Shortcut::Fit,
    Shortcut::Actual,
    Shortcut::ToggleZoom,
    Shortcut::ShowOriginal,
    Shortcut::CycleMode,
    Shortcut::Previous,
    Shortcut::Next,
];

/// The shortcuts that act on the open files and the application.
pub const FILE: [Shortcut; 6] = [
    Shortcut::AddImages,
    Shortcut::Export,
    Shortcut::CloseImage,
    Shortcut::CloseAll,
    Shortcut::Settings,
    Shortcut::Shortcuts,
];

/// The shortcuts that act on the current image's enhancements.
pub const ENHANCEMENTS: [Shortcut; 1] = [Shortcut::AddEnhancement];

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
        }
    }

    /// Keys [`Self::keys`] binds only so the same press is heard however a platform reports it, which the dialog
    /// leaves out.
    fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::ZoomIn => &["ctrl-shift-="],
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
        }
        .to_string()
    }

    /// `keys` bound to this shortcut's action in [`CONTEXT`]: `None` for Backslash, which the shell reads from the
    /// key events.
    fn binding(self, keys: &'static str) -> Option<KeyBinding> {
        let context = Some(CONTEXT);
        Some(match self {
            Self::ZoomIn => KeyBinding::new(keys, ZoomIn, context),
            Self::ZoomOut => KeyBinding::new(keys, ZoomOut, context),
            Self::Fit => KeyBinding::new(keys, ZoomToFit, context),
            Self::Actual => KeyBinding::new(keys, ZoomToActual, context),
            Self::ToggleZoom => KeyBinding::new(keys, ToggleZoom, context),
            Self::ShowOriginal => return None,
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
        })
    }
}

/// The platform this build runs on, as [`Shortcut::keys`] and `removal::dialog::bindings` take it.
fn target_os() -> &'static str {
    if cfg!(target_os = "macos") { "macos" } else { "other" }
}

/// Whether `keystroke` is Backslash with no modifier, the key that shows the original while it is held.
pub fn is_show_original(keystroke: &Keystroke) -> bool {
    keystroke.key == "\\" && !keystroke.modifiers.modified()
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
/// elsewhere, and Quit, on macOS only.
fn edit_keys(target_os: &str) -> Vec<(String, &'static str)> {
    let mac = target_os == "macos";
    let mut rows = vec![
        (t!("appMenu.cut").to_string(), if mac { "cmd-x" } else { "ctrl-x" }),
        (t!("appMenu.copy").to_string(), if mac { "cmd-c" } else { "ctrl-c" }),
        (t!("appMenu.paste").to_string(), if mac { "cmd-v" } else { "ctrl-v" }),
        (t!("appMenu.selectAll").to_string(), if mac { "cmd-a" } else { "ctrl-a" }),
    ];
    if mac {
        rows.push((t!("appMenu.quit").to_string(), "cmd-q"));
    }
    rows
}

/// The dialog's overlay and card, for the shell to draw last while it is open. `on_close` is what its close control,
/// Escape and a press on the backdrop do.
pub fn overlay(focus: &FocusHandle, on_close: OnDismiss, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("shortcuts.title").to_string());
    let os = target_os();

    let view = VIEW.iter().map(|shortcut| row(shortcut.label(), listed(*shortcut, os), cx));
    let file = FILE.iter().map(|shortcut| row(shortcut.label(), listed(*shortcut, os), cx));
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

/// The keys the dialog lists for `shortcut` on `target_os`: all it binds but its aliases.
fn listed(shortcut: Shortcut, target_os: &str) -> Vec<&'static str> {
    shortcut
        .keys(target_os)
        .iter()
        .copied()
        .filter(|keys| !shortcut.aliases().contains(keys))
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

/// One row: what the shortcut does, and its keys at the right.
fn row(label: String, keys: Vec<&'static str>, cx: &App) -> Div {
    let os = cx.platform_info().os;
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .h(ROW)
        .text_size(TEXT_13)
        .child(div().min_w_0().truncate().child(label))
        .child(
            div().flex().flex_none().gap_1().children(
                keys.into_iter()
                    .filter_map(|keys| Keystroke::parse_with_os(keys, os).ok())
                    .map(|keystroke| Kbd::new(keystroke).outline()),
            ),
        )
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
        for shortcut in FILE.into_iter().chain([Shortcut::ZoomIn, Shortcut::ZoomOut, Shortcut::Fit, Shortcut::Actual]) {
            let first = Keystroke::parse(shortcut.keys("macos")[0]).expect("the key parses");
            assert!(first.modifiers.platform, "{shortcut:?}'s menu item would take {first:?} from typing");
        }
    }

    #[test]
    fn the_dialog_leaves_out_the_aliases() {
        assert_eq!(listed(Shortcut::ZoomIn, "other"), ["ctrl-=", "ctrl-+"]);
        assert_eq!(listed(Shortcut::ZoomIn, "macos"), ["cmd-=", "cmd-+"]);
        assert_eq!(listed(Shortcut::Export, "macos"), ["cmd-s", "cmd-shift-e"]);
    }
}
