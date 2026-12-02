//! The file options menu: close this image, close every open image, and show this image in the platform's file
//! manager. `gui_tauri`'s `features/files/FileOptionsMenu.tsx`, offered at two anchors (screens 09 and 09b): beside the
//! navbar's file name, where it acts on the current image, and on each drawer thumbnail, where it acts on that image.
//!
//! One element, [`FileMenu`], parameterised by its [`MenuAnchor`] and by nothing else, so the items, their order, the
//! separator and the platform's label are written once and the two copies cannot drift apart.
//!
//! **Which GPUI-Kit layer, and why.** Kit's styled `DropdownMenu` and `PopupMenu` were tried first. They give items,
//! separators, focus and dismissal, but `DropdownMenu` places its popover only by a corner `Anchor` of the trigger, plus
//! an offset along one axis: it can hang the navbar's menu centred under its trigger, but not set the thumbnail's
//! lower-left corner a gap *past* the trigger's upper-right one in both axes. `PopupMenu`'s items are drawn at its own
//! `text-sm` and its own paddings, which the reference's 13px items do not use. Kit's base `Popover` has the same
//! corner-plus-one-offset placement; reaching the thumbnail's corner with it needs the reference's margin "nudge"
//! inside the popup's box, and that box occludes, so it would cover the thumbnail's checkbox while the menu is open.
//!
//! So the menu is built one step down, as `ui/select.rs` is: Kit's base [`PopoverState`] owns the open state, focus
//! capture and restoration, and Escape; Kit's [`Positioner`] places the menu and keeps it inside the window; the
//! trigger, the surface, the items, the separator and their colours are drawn here.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::actions::{Cancel, Confirm, SelectDown, SelectUp};
use gpui_kit::base::{Align, POPUP_PRIORITY, Placement, PopoverState, Positioner};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::images::{ImageRecord, files, reveal};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_13};
use crate::ui::{Button, ButtonSize, ButtonVariant};

/// The trigger's box: the glyph's own size, so the control is the glyph (`FILE_MENU_GLYPH`).
pub const FILE_MENU_GLYPH: Pixels = px(15.0);

/// The gap between the menu and the control that opened it, per the mockup (`FILE_MENU_GAP`).
pub const FILE_MENU_GAP: Pixels = px(16.0);

/// The menu's `min-w-[8rem]`.
const MENU_MIN_WIDTH: Pixels = px(128.0);

/// The menu's key context, where the bindings [`init`] installs apply.
const CONTEXT: &str = "FileMenu";

/// How many items the menu has.
const ITEMS: usize = 3;

/// Installs the menu's keys: Escape dismisses it, the arrows move the highlight, Enter and Space choose.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
        KeyBinding::new("space", Confirm { secondary: false }, Some(CONTEXT)),
    ]);
}

/// Where the menu sits relative to the control that opened it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAnchor {
    /// Below its control, centred on it (screen 09b), two gaps down. Half of that is spent inside the 48px navbar,
    /// whose 15px trigger leaves 16.5px under it, so the menu ends the design's one gap clear of the bar.
    Navbar,
    /// Above its control and away from it (screen 09): the menu's lower leading corner a gap up and a gap right of the
    /// control's upper trailing corner, so it does not cover the thumbnail it was opened from.
    Thumbnail,
}

impl MenuAnchor {
    /// The positioner that places the menu for a trigger laid out at `trigger`.
    fn positioner(self, trigger: Bounds<Pixels>) -> Positioner {
        let positioner = match self {
            Self::Navbar => Positioner::side(trigger)
                .placement(Placement::Bottom)
                .align(Align::Center)
                .offset(FILE_MENU_GAP * 2.0),
            Self::Thumbnail => Positioner::corner(Anchor::BottomLeft, thumbnail_corner(trigger)),
        };
        // Radix's collision padding is 0: the menu may reach the window's edge, and no further.
        positioner.margin(px(0.0))
    }
}

/// Where the thumbnail's menu puts its lower leading corner: the trigger's upper trailing corner, moved a gap right
/// and a gap up.
fn thumbnail_corner(trigger: Bounds<Pixels>) -> Point<Pixels> {
    point(trigger.right() + FILE_MENU_GAP, trigger.top() - FILE_MENU_GAP)
}

/// The catalogue key of each item, in order.
fn item_keys() -> [&'static str; ITEMS] {
    ["menu.file.close", "menu.file.closeAll", reveal::show_in_key()]
}

/// The file menu that is open, if any: at most one per window, since opening one dismisses any other.
struct OpenMenu {
    popover: WeakEntity<PopoverState>,
    anchor: MenuAnchor,
    /// Where the menu was last placed, in window coordinates.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

#[derive(Default)]
struct OpenFileMenu(Option<OpenMenu>);

impl Global for OpenFileMenu {}

/// The menu that is open, with its popover. `None` once it has closed or its trigger has gone.
fn open_menu(cx: &App) -> Option<(&OpenMenu, Entity<PopoverState>)> {
    let menu = cx.try_global::<OpenFileMenu>()?.0.as_ref()?;
    let popover = menu.popover.upgrade()?;
    popover.read(cx).is_open().then_some((menu, popover))
}

/// Whether a thumbnail's menu is open and `position` is inside it. The drawer folds on a press outside itself, and the
/// thumbnail's menu rises above it: a press in that menu is a press in the drawer.
pub fn drawer_menu_contains(position: Point<Pixels>, cx: &App) -> bool {
    open_menu(cx).is_some_and(|(menu, _)| {
        menu.anchor == MenuAnchor::Thumbnail && menu.bounds.get().is_some_and(|bounds| bounds.contains(&position))
    })
}

/// Dismisses the thumbnail menu that is open, if any: the strip scrolled from under the trigger it hangs from.
pub fn dismiss_drawer_menu(window: &mut Window, cx: &mut App) {
    let Some((menu, popover)) = open_menu(cx) else { return };
    if menu.anchor == MenuAnchor::Thumbnail {
        popover.update(cx, |popover, cx| popover.dismiss(window, cx));
    }
}

/// What one trigger keeps between frames.
struct MenuState {
    popover: Entity<PopoverState>,
    /// Where the trigger was last laid out, which the menu is placed from.
    trigger: Bounds<Pixels>,
    /// The file the open menu acts on, captured when it opened: an index would shift when another image closes.
    path: Option<PathBuf>,
    /// The item the pointer or the arrows are on.
    highlighted: Option<usize>,
    /// Where the menu was last placed, shared with [`OpenFileMenu`].
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    _popover: Subscription,
}

impl MenuState {
    fn new(cx: &mut Context<Self>) -> Self {
        let popover = cx.new(|cx| PopoverState::new(false, cx));
        // The popover opening or closing redraws the view the trigger is in, which the keyed state notifies.
        let subscription = cx.observe(&popover, |_, _, cx| cx.notify());
        Self {
            popover,
            trigger: Bounds::default(),
            path: None,
            highlighted: None,
            bounds: Rc::default(),
            _popover: subscription,
        }
    }
}

/// The file options control for `record` and the menu it opens, placed per `anchor`.
pub fn file_menu(id: impl Into<ElementId>, record: &ImageRecord, anchor: MenuAnchor) -> FileMenu {
    FileMenu { id: id.into(), path: record.path.clone(), name: record.name(), anchor, color: None }
}

/// See [`file_menu`].
#[derive(IntoElement)]
pub struct FileMenu {
    id: ElementId,
    path: PathBuf,
    name: String,
    anchor: MenuAnchor,
    color: Option<Hsla>,
}

impl FileMenu {
    /// The ellipsis glyph's colour, which follows what it is drawn over.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

/// Opens the menu of `state` on `path`, or closes it. `was_open` is whether it was open when the trigger was drawn: a
/// press on the trigger of an open menu has already dismissed it as a press outside the menu, and must not reopen it.
fn toggle(
    state: &Entity<MenuState>,
    path: &Path,
    anchor: MenuAnchor,
    was_open: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let popover = state.read(cx).popover.clone();
    if popover.read(cx).is_open() != was_open {
        return;
    }
    if was_open {
        popover.update(cx, |popover, cx| popover.dismiss(window, cx));
        return;
    }

    // Only one file menu is open at a time. A press normally dismisses the other as a press outside it first; this is
    // for the keyboard, which presses nothing outside.
    if let Some((_, other)) = open_menu(cx)
        && other != popover
    {
        other.update(cx, |other, cx| other.dismiss(window, cx));
    }
    let bounds = state.update(cx, |state, _| {
        state.path = Some(path.to_path_buf());
        state.highlighted = None;
        state.bounds.set(None);
        state.bounds.clone()
    });
    cx.set_global(OpenFileMenu(Some(OpenMenu { popover: popover.downgrade(), anchor, bounds })));
    popover.update(cx, |popover, cx| popover.show(window, cx));
}

/// Closes the menu of `state`, then runs item `index` on the file it opened on. Closed first: two of the three remove
/// the trigger the menu hangs from, and closing first means focus is not handed back into a subtree that has gone.
fn act(state: &Entity<MenuState>, index: usize, window: &mut Window, cx: &mut App) {
    let (popover, path) = {
        let state = state.read(cx);
        (state.popover.clone(), state.path.clone())
    };
    popover.update(cx, |popover, cx| popover.dismiss(window, cx));
    let Some(path) = path else { return };

    match index {
        0 => files::files(cx).update(cx, |files, cx| {
            files.close(&path);
            cx.notify();
        }),
        1 => files::files(cx).update(cx, |files, cx| {
            files.close_all();
            cx.notify();
        }),
        _ => reveal::reveal(&path, window, cx),
    }
}

/// Moves the highlight of `state` to `index`, or clears it.
fn highlight(state: &Entity<MenuState>, index: Option<usize>, cx: &mut App) {
    state.update(cx, |state, cx| {
        if state.highlighted != index {
            state.highlighted = index;
            cx.notify();
        }
    });
}

impl RenderOnce for FileMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| MenuState::new(cx));
        let (popover, trigger_bounds, highlighted, bounds) = {
            let state = state.read(cx);
            (state.popover.clone(), state.trigger, state.highlighted, state.bounds.clone())
        };
        let open = popover.read(cx).is_open();
        let color = self.color.unwrap_or(cx.theme().muted_foreground);
        let anchor = self.anchor;

        let trigger = Button::new((self.id.clone(), "trigger"))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .w(FILE_MENU_GLYPH)
            .h(FILE_MENU_GLYPH)
            .text_color(color)
            .icon(Icon::default().path(icon::ELLIPSIS).size(FILE_MENU_GLYPH).text_color(color))
            .accessibility_label(t!("menu.file.options", name = self.name).to_string())
            // The pointer opens the menu on the press, below; Enter and Space reach it as a click.
            .on_click({
                let (state, path) = (state.clone(), self.path.clone());
                move |event, window, cx| {
                    if event.is_keyboard() {
                        let was_open = state.read(cx).popover.read(cx).is_open();
                        toggle(&state, &path, anchor, was_open, window, cx);
                    }
                }
            });

        let root = div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .size(FILE_MENU_GLYPH)
            .on_mouse_down(MouseButton::Left, {
                let (state, path) = (state.clone(), self.path.clone());
                move |_, window, cx| {
                    cx.stop_propagation();
                    toggle(&state, &path, anchor, open, window, cx);
                }
            })
            .child(trigger)
            // Measures the trigger, which the menu is placed from.
            .child({
                let state = state.clone();
                canvas(
                    move |laid_out, _, cx| {
                        if state.read(cx).trigger != laid_out {
                            state.update(cx, |state, _| state.trigger = laid_out);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            });

        if !open {
            return root;
        }

        let theme = cx.theme();
        let (accent, accent_foreground, border) = (theme.accent, theme.accent_foreground, theme.border);
        let item = |index: usize, selector: &'static str, label: String| {
            div()
                .id(("file-menu-item", index))
                .debug_selector(move || selector.into())
                .relative()
                .flex()
                .items_center()
                .gap_2()
                .rounded(RADIUS_SM)
                .px_2()
                .py(px(6.0))
                // The reference's `text-[13px]`, at the line height it inherits.
                .text_size(TEXT_13)
                .line_height(px(19.5))
                .whitespace_nowrap()
                .when(highlighted == Some(index), |this| this.bg(accent).text_color(accent_foreground))
                .on_hover({
                    let state = state.clone();
                    move |hovered, _, cx| {
                        let now = state.read(cx).highlighted;
                        if *hovered {
                            highlight(&state, Some(index), cx);
                        } else if now == Some(index) {
                            highlight(&state, None, cx);
                        }
                    }
                })
                .on_click({
                    let state = state.clone();
                    move |_, window, cx| act(&state, index, window, cx)
                })
                .child(label)
        };
        let [close, close_all, show_in] = item_keys().map(|key| t!(key).to_string());

        let surface = div()
            .id("file-menu")
            .debug_selector(|| "file-menu".into())
            .track_focus(&popover.focus_handle(cx))
            .key_context(CONTEXT)
            .on_action({
                let popover = popover.clone();
                move |_: &Cancel, window, cx| popover.update(cx, |popover, cx| popover.dismiss(window, cx))
            })
            .on_action({
                let state = state.clone();
                move |_: &SelectUp, _, cx| {
                    let now = state.read(cx).highlighted;
                    highlight(&state, Some(now.map_or(ITEMS - 1, |index| index.saturating_sub(1))), cx);
                }
            })
            .on_action({
                let state = state.clone();
                move |_: &SelectDown, _, cx| {
                    let now = state.read(cx).highlighted;
                    highlight(&state, Some(now.map_or(0, |index| (index + 1).min(ITEMS - 1))), cx);
                }
            })
            .on_action({
                let state = state.clone();
                move |_: &Confirm, window, cx| {
                    if let Some(index) = state.read(cx).highlighted {
                        act(&state, index, window, cx);
                    }
                }
            })
            // A press anywhere else dismisses it, the trigger's included: the trigger then sees the menu has already
            // closed and leaves it closed. A press on another file menu's trigger opens that one in the same press.
            .on_mouse_down_out({
                let popover = popover.clone();
                move |_, window, cx| popover.update(cx, |popover, cx| popover.dismiss(window, cx))
            })
            .flex()
            .flex_col()
            .min_w(MENU_MIN_WIDTH)
            .p_1()
            .rounded(RADIUS_MD)
            .border_1()
            .border_color(border)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow_md()
            .child(item(0, "file-menu-close", close))
            .child(item(1, "file-menu-close-all", close_all))
            // `-mx-1 my-1 h-px bg-border`, out to the menu's padding.
            .child(
                div()
                    .debug_selector(|| "file-menu-separator".into())
                    .flex_none()
                    .h(px(1.0))
                    .my_1()
                    .mx(-px(4.0))
                    .bg(border),
            )
            .child(item(2, "file-menu-reveal", show_in));

        root.child(
            deferred(
                anchor
                    .positioner(trigger_bounds)
                    .on_position(move |position| bounds.set(Some(position.bounds)))
                    .occlude()
                    .child(surface),
            )
            .with_priority(POPUP_PRIORITY),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use gpui_kit as gpui;
    use gpui_kit::{
        Bounds, Modifiers, Pixels, Point, ScrollStrategy, TestAppContext, VisualTestContext, point, px, size,
    };

    use super::{FILE_MENU_GAP, item_keys, thumbnail_corner};
    use crate::app::test_frame;
    use crate::drawer::tests::{drawer_frame, is_open, records, settle};
    use crate::images::{files, reveal, test_admit, test_record};

    #[test]
    fn the_thumbnails_corner_is_a_gap_past_the_triggers_upper_trailing_corner() {
        let trigger = Bounds::new(point(px(100.0), px(500.0)), size(px(15.0), px(15.0)));

        assert_eq!(thumbnail_corner(trigger), point(px(115.0) + FILE_MENU_GAP, px(500.0) - FILE_MENU_GAP));
    }

    #[test]
    fn the_items_are_close_close_all_and_the_platforms_reveal() {
        assert_eq!(item_keys(), ["menu.file.close", "menu.file.closeAll", reveal::show_in_key()]);
    }

    fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    fn menu(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds("file-menu")
    }

    fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn click_on(selector: &'static str, cx: &mut VisualTestContext) {
        let at = bounds(selector, cx).center();
        click(at, cx);
    }

    /// The paths of what the window has open, and the current one's.
    fn open(cx: &mut VisualTestContext) -> (Vec<PathBuf>, Option<PathBuf>) {
        cx.update(|_, cx| {
            let files = files::files(cx);
            let files = files.read(cx);
            (
                files.records().iter().map(|record| record.path.clone()).collect(),
                files.current().map(|record| record.path.clone()),
            )
        })
    }

    fn set_current(index: usize, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.set_current(index);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    #[track_caller]
    fn assert_near(actual: Pixels, expected: Pixels, what: &str) {
        assert!((actual - expected).abs() <= px(0.5), "{what}: {actual:?}, expected {expected:?}");
    }

    /// A shell with three images open, `/photos/a.jpg` current.
    fn shell(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_, cx) = test_frame(cx);
        test_admit(
            vec![
                test_record("/photos/a.jpg", 40, 30),
                test_record("/photos/b.jpg", 40, 30),
                test_record("/photos/c.jpg", 40, 30),
            ],
            cx,
        );
        set_current(0, cx);
        cx
    }

    // ── The menu ────────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn the_menu_lists_close_close_all_a_separator_then_reveal(cx: &mut TestAppContext) {
        let cx = shell(cx);
        assert!(menu(cx).is_none());

        click_on("navbar-file-options", cx);

        let menu = menu(cx).expect("the trigger did not open the menu");
        let rows = ["file-menu-close", "file-menu-close-all", "file-menu-separator", "file-menu-reveal"]
            .map(|selector| bounds(selector, cx));
        for pair in rows.windows(2) {
            assert!(pair[0].bottom() <= pair[1].top(), "the items are not in order: {rows:?}");
        }
        assert!(rows.iter().all(|row| menu.contains(&row.center())), "an item is outside the menu");
        assert_eq!(rows[2].size.height, px(1.0), "the separator is not a 1px rule");
        assert!(menu.size.width >= px(128.0), "the menu is narrower than min-w-32");
    }

    #[gpui::test]
    fn each_item_closes_the_menu(cx: &mut TestAppContext) {
        let cx = shell(cx);

        // The reveal first: the files do not exist, so it shows the notice and closes the menu.
        click_on("navbar-file-options", cx);
        click_on("file-menu-reveal", cx);
        assert!(menu(cx).is_none(), "Show in did not close the menu");
        assert!(
            cx.debug_bounds("reveal-file-failed-notice").is_some(),
            "a missing file revealed nothing silently"
        );

        click_on("navbar-file-options", cx);
        click_on("file-menu-close", cx);
        assert!(menu(cx).is_none(), "Close image did not close the menu");

        click_on("navbar-file-options", cx);
        click_on("file-menu-close-all", cx);
        assert!(menu(cx).is_none(), "Close all images did not close the menu");
        assert_eq!(open(cx), (vec![], None));
    }

    #[gpui::test]
    fn escape_closes_the_menu(cx: &mut TestAppContext) {
        let cx = shell(cx);
        click_on("navbar-file-options", cx);

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();

        assert!(menu(cx).is_none());
    }

    // ── The navbar ──────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn the_navbar_trigger_is_drawn_only_with_an_image_open(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        assert!(cx.debug_bounds("navbar-file-options").is_none(), "a trigger is drawn with nothing open");

        test_admit(vec![test_record("/photos/a.jpg", 40, 30)], cx);
        click_on("navbar-file-options", cx);

        assert!(menu(cx).is_some(), "the trigger is not live");
    }

    #[gpui::test]
    fn the_navbar_menu_hangs_centred_two_gaps_below_its_trigger(cx: &mut TestAppContext) {
        let cx = shell(cx);
        let trigger = bounds("navbar-file-options", cx);

        click_on("navbar-file-options", cx);

        let menu = menu(cx).unwrap();
        assert_near(menu.center().x, trigger.center().x, "the menu's centre");
        assert_near(menu.top(), trigger.bottom() + FILE_MENU_GAP * 2.0, "the menu's top");
        // About one gap under the bar: the 15px trigger centred in the 48px bar leaves 16.5px under it, so two gaps
        // from the trigger are 15.5px from the bar, which layout snaps to the pixel.
        let under_bar = menu.top() - crate::navbar::HEIGHT;
        assert!((under_bar - FILE_MENU_GAP).abs() <= px(1.0), "the gap under the navbar is {under_bar:?}");
    }

    #[gpui::test]
    fn the_navbar_menus_close_image_closes_the_current_one_and_the_next_becomes_current(cx: &mut TestAppContext) {
        let cx = shell(cx);
        set_current(1, cx);

        click_on("navbar-file-options", cx);
        click_on("file-menu-close", cx);

        let paths = ["/photos/a.jpg", "/photos/c.jpg"].map(PathBuf::from).to_vec();
        assert_eq!(open(cx), (paths, Some(PathBuf::from("/photos/c.jpg"))));
    }

    #[gpui::test]
    fn the_navbar_trigger_folds_an_unfolded_drawer_and_opens_its_menu(cx: &mut TestAppContext) {
        let cx = shell(cx);
        settle(cx);
        assert!(is_open(cx), "three images did not unfold the drawer");

        click_on("navbar-file-options", cx);
        settle(cx);

        assert!(menu(cx).is_some(), "the trigger did not open the menu");
        assert!(!is_open(cx), "a press on the navbar's trigger, outside the drawer, left it unfolded");
    }

    // ── The thumbnails ──────────────────────────────────────────────────────────────────────────────────────────────

    /// A window drawing only the drawer, unfolded, with `count` images open and the first current.
    fn strip(
        count: usize,
        cx: &mut TestAppContext,
    ) -> (gpui_kit::Entity<crate::drawer::Drawer>, &mut VisualTestContext) {
        let (_, drawer, cx) = drawer_frame(cx);
        test_admit(records(count), cx);
        set_current(0, cx);
        settle(cx);
        assert!(is_open(cx), "the drawer did not unfold");
        (drawer, cx)
    }

    fn options(index: usize) -> &'static str {
        Box::leak(format!("drawer-item-{index}-options").into_boxed_str())
    }

    #[gpui::test]
    fn the_thumbnails_trigger_opens_its_menu_and_chooses_nothing(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);

        click_on(options(1), cx);

        assert!(menu(cx).is_some(), "the trigger is not live");
        assert_eq!(open(cx).1.as_deref(), Some(Path::new("/photos/000.jpg")), "opening the menu chose the image");
    }

    #[gpui::test]
    fn the_thumbnails_menu_sits_a_gap_past_its_triggers_upper_trailing_corner(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);
        let trigger = bounds(options(1), cx);

        click_on(options(1), cx);

        let menu = menu(cx).unwrap();
        assert_near(menu.left(), trigger.right() + FILE_MENU_GAP, "the menu's left");
        assert_near(menu.bottom(), trigger.top() - FILE_MENU_GAP, "the menu's bottom");
    }

    #[gpui::test]
    fn a_thumbnail_at_the_strips_right_end_keeps_its_menu_inside_the_window(cx: &mut TestAppContext) {
        let (drawer, cx) = strip(40, cx);
        cx.update(|_, cx| drawer.read(cx).test_strip().scroll().scroll_to_item(39, ScrollStrategy::Top));
        cx.run_until_parked();
        settle(cx);
        let trigger = bounds(options(39), cx);
        let window = cx.update(|window, _| window.viewport_size());
        assert!(
            trigger.right() + FILE_MENU_GAP + px(128.0) > window.width,
            "the trigger is not near the right edge"
        );

        click_on(options(39), cx);

        let menu = menu(cx).unwrap();
        assert!(menu.right() <= window.width, "the menu runs off the window: {menu:?}");
        assert_near(menu.bottom(), trigger.top() - FILE_MENU_GAP, "the menu's bottom");
    }

    #[gpui::test]
    fn closing_another_thumbnails_image_leaves_the_current_one(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);
        set_current(2, cx);

        click_on(options(0), cx);
        click_on("file-menu-close", cx);

        let (paths, current) = open(cx);
        assert_eq!(paths, ["/photos/001.jpg", "/photos/002.jpg"].map(PathBuf::from));
        assert_eq!(current.as_deref(), Some(Path::new("/photos/002.jpg")));
        assert!(is_open(cx), "choosing an item folded the drawer");
    }

    #[gpui::test]
    fn a_press_inside_the_thumbnails_menu_does_not_fold_the_drawer(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);
        click_on(options(1), cx);
        let menu_bounds = menu(cx).unwrap();
        let drawer = bounds("drawer-strip", cx);
        // The menu's padding, above the drawer: inside the menu, on no item.
        let padding = point(menu_bounds.left() + px(2.0), menu_bounds.top() + px(2.0));
        assert!(!drawer.contains(&padding));

        click(padding, cx);

        assert!(menu(cx).is_some(), "a press inside the menu closed it");
        assert!(is_open(cx), "a press inside the menu folded the drawer");
    }

    #[gpui::test]
    fn choosing_reveal_from_a_thumbnail_does_not_fold_the_drawer(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);
        click_on(options(1), cx);

        click_on("file-menu-reveal", cx);

        assert!(menu(cx).is_none());
        assert!(is_open(cx), "choosing an item folded the drawer");
    }

    #[gpui::test]
    fn a_press_outside_the_menu_and_the_drawer_closes_both(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);
        click_on(options(1), cx);

        click(point(px(900.0), px(40.0)), cx);
        settle(cx);

        assert!(menu(cx).is_none(), "the menu stayed open");
        assert!(!is_open(cx), "the drawer stayed unfolded");
    }

    #[gpui::test]
    fn a_second_trigger_opens_its_menu_in_one_press(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);
        click_on(options(0), cx);
        let first = menu(cx).unwrap();

        click_on(options(2), cx);

        let second = menu(cx).expect("the second trigger needed a second press");
        assert_ne!(first, second, "the first menu is still the one drawn");
        assert_near(second.left(), bounds(options(2), cx).right() + FILE_MENU_GAP, "the second menu's left");
        // And it acts on its own image.
        click_on("file-menu-close", cx);
        assert_eq!(open(cx).0, ["/photos/000.jpg", "/photos/001.jpg"].map(PathBuf::from));
    }

    #[gpui::test]
    fn pressing_an_open_menus_trigger_closes_it(cx: &mut TestAppContext) {
        let (_, cx) = strip(3, cx);
        click_on(options(1), cx);

        click_on(options(1), cx);

        assert!(menu(cx).is_none());
    }

    #[gpui::test]
    fn scrolling_the_strip_closes_the_thumbnails_menu(cx: &mut TestAppContext) {
        let (_, cx) = strip(20, cx);
        click_on(options(1), cx);
        let at = bounds("drawer-strip", cx).center();

        cx.simulate_event(gpui_kit::ScrollEvent {
            position: at,
            delta: gpui_kit::ScrollDelta::Pixels(point(px(-40.0), px(0.0))),
            ..Default::default()
        });
        cx.run_until_parked();

        assert!(menu(cx).is_none(), "the menu stayed behind as the strip scrolled");
    }
}
