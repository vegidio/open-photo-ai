//! `gui_tauri`'s `SettingsSelect` (`features/settings/rows.tsx` over `components/ui/select.tsx`), on Kit's base
//! `Select`.
//!
//! Kit's styled `Select` was tried first: its trigger and menu draw in `input` and `popover`, its sizes come from its own
//! size scale, and its hover lifts the trigger, which are exactly the things the reference pins (a 180×34 well on
//! `background` in every state, hover and open included, and a menu on the same `background`). The base primitive brings
//! the combobox role, keyboard opening and dismissal, and the focus hand-off between the trigger and the menu; the
//! trigger, the menu and the items are drawn here.
//!
//! The menu opens the way Radix's `item-aligned` content does: the chosen item laid over the trigger with its text on
//! the trigger's, and the menu clamped into the window, scrolled so the chosen item stays over the trigger where
//! clamping moved it. Kit's positioner has no such placement, so the menu is placed at a corner computed here. Radix's
//! scroll arrows at the menu's ends are not drawn; the menu scrolls with the wheel and the keyboard.
//!
//! Generic over its items, so the Enhancements page's per-family model choice can use it too.
//!
//! It can also show a value it does not offer ([`Select::shown`]): the export dialog's Save to shows the folder that was
//! browsed while its menu offers only Original directory and Browse..., as the reference's hidden `SelectItem` does.

use std::rc::Rc;

use gpui_kit::base::actions::{SelectDown, SelectUp};
use gpui_kit::base::{POPUP_PRIORITY, Positioner, Select as BaseSelect};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{DISABLED_OPACITY, focus_ring, keyboard_focused, popup};
use crate::assets::icon;
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_13};

/// The settings rows' control column: `h-[34px] w-[180px]`.
pub const WIDTH: Pixels = px(180.0);
/// `h-[34px]`.
pub const HEIGHT: Pixels = px(34.0);
/// The menu's `min-w-32`.
const MENU_MIN_WIDTH: Pixels = px(128.0);
/// An item's height: `py-1.5` around `text-sm`'s 20px line.
const ITEM_HEIGHT: Pixels = px(32.0);
/// From the menu's outer edge to its first item: the 1px border and the viewport's `p-1`.
const MENU_INSET: Pixels = px(5.0);
/// The least room Radix keeps between the menu and the window's edge (`CONTENT_MARGIN`).
const MENU_MARGIN: Pixels = px(10.0);
/// The gap between the trigger and a menu opened below it: Radix's popper `translate-y-1`.
const POPPER_GAP: Pixels = px(4.0);
/// A separator's `-mx-1 my-1 h-px`: the 1px rule and the 4px above and below it.
const SEPARATOR_HEIGHT: Pixels = px(9.0);

/// One choice: the value reported when it is chosen, the text drawn for it, and whether a rule is drawn above it.
pub struct SelectItem<T> {
    pub value: T,
    pub label: SharedString,
    /// Draws the reference's `SelectSeparator` above this item: a rule between groups. It is not an item: the pointer
    /// and the keyboard pass over it.
    pub separator_before: bool,
}

/// Where the menu's items sit: each one's top, measured from the first item's, and the height of them all with their
/// separators.
#[derive(Debug, Clone, PartialEq)]
struct Rows {
    tops: Vec<Pixels>,
    height: Pixels,
}

impl Rows {
    /// The rows of items with a separator above each one `separators` marks.
    fn new(separators: impl IntoIterator<Item = bool>) -> Self {
        let mut tops = Vec::new();
        let mut y = px(0.0);
        for separator in separators {
            if separator {
                y += SEPARATOR_HEIGHT;
            }
            tops.push(y);
            y += ITEM_HEIGHT;
        }
        Self { tops, height: y }
    }
}

type OnChange<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// Chooses the option at an index.
type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// What the select keeps across frames: whether its menu is open, which item the keyboard or pointer is on, where its
/// trigger was laid out, and the two focus handles the base primitive hands focus between.
struct State {
    open: bool,
    highlighted: usize,
    trigger: Bounds<Pixels>,
    trigger_focus: FocusHandle,
    menu_focus: FocusHandle,
    menu_scroll: ScrollHandle,
    /// Set when the menu opens, until its first frame has scrolled the chosen item over the trigger.
    align_scroll: bool,
}

/// Where an item-aligned menu goes: its top edge, its height, and how far it is scrolled, for items laid out as `rows`
/// with the one at `chosen` laid over a trigger at `trigger` in a window `viewport` high.
///
/// Radix's arithmetic: the chosen item's middle sits on the trigger's middle, the menu reaches as far above and below
/// that line as its items need or the window allows (less [`MENU_MARGIN`]), and what is cut off above is scrolled past.
/// Read off the rows' offsets rather than an item count, so a separator above the chosen item moves it down by exactly
/// the separator's height.
fn menu_geometry(trigger: Bounds<Pixels>, rows: &Rows, chosen: usize, viewport: Pixels) -> (Pixels, Pixels, Pixels) {
    let content = rows.height + MENU_INSET * 2.0;
    let middle = trigger.center().y;
    let chosen_top = rows.tops.get(chosen).copied().unwrap_or_default();
    let needed_above = MENU_INSET + chosen_top + ITEM_HEIGHT / 2.0;
    let needed_below = content - needed_above;

    let above = needed_above.min(middle - MENU_MARGIN).max(px(0.0));
    let below = needed_below.min(viewport - MENU_MARGIN - middle).max(px(0.0));
    (middle - above, above + below, needed_above - above)
}

/// Where a popper menu goes: its top edge, its height, and how far it is scrolled, for items laid out as `rows` with the
/// one at `chosen` chosen, beside a trigger at `trigger` in a window `viewport` high.
///
/// Radix's `position="popper"` with `side="bottom"`: [`POPPER_GAP`] under the trigger where the menu fits there. Where it
/// does not, floating-ui's `flip` moves it [`POPPER_GAP`] above the trigger if it fits there, and otherwise to the side
/// with more room; either way it is cut to the room left inside [`MENU_MARGIN`]. A menu that is cut is scrolled so the
/// chosen item is in view, as Radix's focusing of the selected item scrolls it.
fn popper_geometry(trigger: Bounds<Pixels>, rows: &Rows, chosen: usize, viewport: Pixels) -> (Pixels, Pixels, Pixels) {
    let content = rows.height + MENU_INSET * 2.0;
    let below = trigger.bottom() + POPPER_GAP;
    let room_below = (viewport - MENU_MARGIN - below).max(px(0.0));
    let room_above = (trigger.top() - POPPER_GAP - MENU_MARGIN).max(px(0.0));

    let (top, height) = if content <= room_below || room_below >= room_above {
        (below, content.min(room_below))
    } else {
        let height = content.min(room_above);
        (trigger.top() - POPPER_GAP - height, height)
    };
    let chosen_bottom = MENU_INSET + rows.tops.get(chosen).copied().unwrap_or_default() + ITEM_HEIGHT + MENU_INSET;
    (top, height, (chosen_bottom - height).max(px(0.0)))
}

#[derive(IntoElement)]
pub struct Select<T: Copy + PartialEq + 'static> {
    id: ElementId,
    items: Vec<SelectItem<T>>,
    selected: Option<T>,
    /// What the trigger shows in place of the chosen item's label, which no item then stands for.
    shown: Option<SharedString>,
    label: Option<SharedString>,
    size: Size<Pixels>,
    /// The trigger's padding either side: `px-3` unless set.
    padding_x: Pixels,
    /// The menu opens below the trigger, as wide as it, on `popover`, rather than item-aligned on `background`.
    popper: bool,
    disabled: bool,
    on_change: Option<OnChange<T>>,
}

impl<T: Copy + PartialEq + 'static> Select<T> {
    pub fn new(id: impl Into<ElementId>, items: Vec<SelectItem<T>>) -> Self {
        Self {
            id: id.into(),
            items,
            selected: None,
            shown: None,
            label: None,
            size: size(WIDTH, HEIGHT),
            padding_x: px(12.0),
            popper: false,
            disabled: false,
            on_change: None,
        }
    }

    /// The trigger's size, [`WIDTH`] × [`HEIGHT`] unless set: the Enhancements table draws it 32px high. The menu keeps
    /// its own item metrics.
    pub fn size(mut self, size: Size<Pixels>) -> Self {
        self.size = size;
        self
    }

    /// The trigger's padding either side, where it is not `px-3`: the export dialog's selects are `px-2.5`.
    pub fn padding_x(mut self, padding: Pixels) -> Self {
        self.padding_x = padding;
        self
    }

    /// Opens the menu below the trigger, as Radix's `position="popper"` content does: [`POPPER_GAP`] under it, at
    /// least as wide as it, on shadcn's `popover`. The export dialog's selects open this way; the settings rows' open
    /// item-aligned.
    pub fn popper(mut self) -> Self {
        self.popper = true;
        self
    }

    /// The chosen value, which the trigger shows.
    pub fn selected(mut self, selected: Option<T>) -> Self {
        self.selected = selected;
        self
    }

    /// A value the trigger shows that is not one of the items: with it set, the trigger draws `shown` rather than the
    /// chosen item's label, and no item in the menu is checked. The menu is unchanged. `None` leaves the select as it
    /// is.
    pub fn shown(mut self, shown: Option<impl Into<SharedString>>) -> Self {
        self.shown = shown.map(Into::into);
        self
    }

    /// The trigger's accessible name: a Radix trigger announces its value and nothing else, so without one every select
    /// on a page would sound alike.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Unavailable: drawn faded and answering nothing, as the export dialog's settings are while a batch runs.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with an item's value when it is chosen by a click, or by Enter or Space on the highlighted item.
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// Sets the menu open or closed, highlighting the chosen item as it opens.
fn set_open(state: &Entity<State>, open: bool, chosen: usize, cx: &mut App) {
    state.update(cx, |state, cx| {
        state.open = open;
        if open {
            state.highlighted = chosen;
            state.align_scroll = true;
        }
        cx.notify();
    });
}

impl<T: Copy + PartialEq + 'static> RenderOnce for Select<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| State {
            open: false,
            highlighted: 0,
            trigger: Bounds::default(),
            trigger_focus: cx.focus_handle(),
            menu_focus: cx.focus_handle(),
            menu_scroll: ScrollHandle::new(),
            align_scroll: false,
        });
        let (open, highlighted, trigger_bounds, trigger_focus, menu_focus, menu_scroll, align_scroll) = {
            let state = state.read(cx);
            (
                state.open,
                state.highlighted,
                state.trigger,
                state.trigger_focus.clone(),
                state.menu_focus.clone(),
                state.menu_scroll.clone(),
                state.align_scroll,
            )
        };
        let open = open && !self.disabled;
        let count = self.items.len();
        // While a value outside the items is shown, none of them is the chosen one.
        let selected = if self.shown.is_some() { None } else { self.selected };
        let chosen = self.items.iter().position(|item| Some(item.value) == selected).unwrap_or(0);
        let rows = Rows::new(self.items.iter().map(|item| item.separator_before));
        let viewport = window.viewport_size().height;
        let (menu_top, menu_height, menu_offset) = if self.popper {
            popper_geometry(trigger_bounds, &rows, chosen, viewport)
        } else {
            menu_geometry(trigger_bounds, &rows, chosen, viewport)
        };
        // Each item's place among the menu's children, which the separators are too: what scrolling to it asks for.
        let children: Rc<Vec<usize>> = Rc::new(
            self.items
                .iter()
                .scan(0, |separators, item| {
                    *separators += usize::from(item.separator_before);
                    Some(*separators)
                })
                .enumerate()
                .map(|(index, separators)| index + separators)
                .collect(),
        );
        // The menu's first frame since it opened: scrolled so the chosen item is over the trigger, or for a popper menu,
        // in view.
        if open && align_scroll {
            menu_scroll.set_offset(point(px(0.0), -menu_offset));
            state.update(cx, |state, _| state.align_scroll = false);
        }
        let current = self
            .shown
            .clone()
            .or_else(|| self.items.iter().find(|item| Some(item.value) == selected).map(|item| item.label.clone()));
        let values: Rc<Vec<T>> = Rc::new(self.items.iter().map(|item| item.value).collect());
        let ring = keyboard_focused(&trigger_focus, window);
        let theme = cx.theme();
        let (background, input, border, accent) = (theme.background, theme.input, theme.border, theme.accent);
        let menu_background = if self.popper { theme.popover } else { background };
        let foreground = theme.foreground;

        // Chooses the item at `index`, closes the menu and gives focus back to the trigger.
        let choose: Choose = Rc::new({
            let (state, values, on_change, trigger_focus) =
                (state.clone(), values.clone(), self.on_change.clone(), trigger_focus.clone());
            move |index, window, cx| {
                set_open(&state, false, 0, cx);
                trigger_focus.focus(window, cx);
                if let (Some(value), Some(handler)) = (values.get(index), on_change.as_ref()) {
                    handler(value, window, cx);
                }
            }
        });

        let trigger = div()
            .id((self.id.clone(), "trigger"))
            // The positioning context of the canvas below that measures it.
            .relative()
            .debug_selector({
                let id = self.id.clone();
                move || format!("{id}-trigger")
            })
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_2()
            .w(self.size.width)
            .h(self.size.height)
            .px(self.padding_x)
            .rounded(RADIUS_MD)
            .border_1()
            .border_color(input)
            .bg(background)
            .shadow_xs()
            .text_size(TEXT_13)
            .line_height(px(20.0))
            .whitespace_nowrap()
            .when(!self.disabled, |this| {
                let (state, menu_focus) = (state.clone(), menu_focus.clone());
                this.on_click(move |_, window, cx| {
                    let opening = !state.read(cx).open;
                    set_open(&state, opening, chosen, cx);
                    if opening {
                        menu_focus.focus(window, cx);
                    }
                })
            })
            .child(
                div()
                    .debug_selector({
                        let id = self.id.clone();
                        move || format!("{id}-value")
                    })
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    // Clipped, as the reference's `line-clamp-1` value is: a long folder runs under the chevron's gap.
                    .children(current.clone()),
            )
            .child(Icon::default().path(icon::CHEVRON_DOWN).size(px(16.0)).text_color(foreground.opacity(0.5)))
            // Measures the trigger, which the menu is placed under: the whole of it, its 1px border included.
            .child(popup::measure_outset(state.clone(), |state| &mut state.trigger, px(1.0)));

        let menu = open.then(|| {
            let items = self.items.into_iter().enumerate().flat_map(|(index, item)| {
                let is_highlighted = index == highlighted;
                let is_chosen = Some(item.value) == selected;
                // The reference's `SelectSeparator`: `-mx-1 my-1 h-px bg-border`, out to the menu's padding.
                let separator = item.separator_before.then(|| popup::separator(cx).into_any_element());
                let item = div()
                    .id((self.id.clone(), format!("item-{index}")))
                    .debug_selector({
                        let id = self.id.clone();
                        move || format!("{id}-item-{index}")
                    })
                    .relative()
                    .flex()
                    .w_full()
                    .items_center()
                    .py(px(6.0))
                    .pl_2()
                    .pr_8()
                    .rounded(RADIUS_SM)
                    .text_sm()
                    .line_height(px(20.0))
                    .whitespace_nowrap()
                    .when(is_highlighted, |this| this.bg(accent))
                    .on_hover({
                        let state = state.clone();
                        move |hovered, _, cx| {
                            if *hovered && state.read(cx).highlighted != index {
                                state.update(cx, |state, cx| {
                                    state.highlighted = index;
                                    cx.notify();
                                });
                            }
                        }
                    })
                    .on_click({
                        let choose = choose.clone();
                        move |_, window, cx| choose(index, window, cx)
                    })
                    .child(item.label)
                    .when(is_chosen, |this| {
                        this.child(
                            div()
                                .debug_selector({
                                    let id = self.id.clone();
                                    move || format!("{id}-check")
                                })
                                .absolute()
                                .right_2()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(14.0))
                                .child(Icon::default().path(icon::CHECK_ITEM).size(px(16.0))),
                        )
                    });
                separator.into_iter().chain([item.into_any_element()])
            });

            let surface = div()
                .id((self.id.clone(), "menu"))
                .debug_selector({
                    let id = self.id.clone();
                    move || format!("{id}-menu")
                })
                .track_focus(&menu_focus)
                .occlude()
                .flex()
                .flex_col()
                .min_w(MENU_MIN_WIDTH.max(trigger_bounds.size.width))
                .h(menu_height)
                .track_scroll(&menu_scroll)
                .overflow_y_scroll()
                .p_1()
                .rounded(RADIUS_MD)
                .border_1()
                .border_color(border)
                .bg(menu_background)
                .text_color(foreground)
                .shadow_md()
                .on_action({
                    let (state, children) = (state.clone(), children.clone());
                    move |_: &SelectUp, _, cx| {
                        state.update(cx, |state, cx| {
                            // Clamped first: the items may have shrunk since `highlighted` was set.
                            state.highlighted = state.highlighted.min(count.saturating_sub(1)).saturating_sub(1);
                            if let Some(&child) = children.get(state.highlighted) {
                                state.menu_scroll.scroll_to_item(child);
                            }
                            cx.notify();
                        });
                    }
                })
                .on_action({
                    let (state, children) = (state.clone(), children.clone());
                    move |_: &SelectDown, _, cx| {
                        state.update(cx, |state, cx| {
                            state.highlighted = (state.highlighted + 1).min(count.saturating_sub(1));
                            if let Some(&child) = children.get(state.highlighted) {
                                state.menu_scroll.scroll_to_item(child);
                            }
                            cx.notify();
                        });
                    }
                })
                // A press anywhere else closes the menu, as Radix's does. A press on the trigger is left to the
                // trigger's own toggle, or the two would close and reopen it.
                .on_mouse_down_out({
                    let state = state.clone();
                    move |event, _, cx| {
                        if !state.read(cx).trigger.contains(&event.position) {
                            set_open(&state, false, 0, cx);
                        }
                    }
                })
                .children(items);

            // The left edges line up, and so do the item's text and the trigger's: the trigger's 1px border and `px-3`
            // against the menu's border, `p-1` and the item's `pl-2`.
            deferred(
                Positioner::corner(Anchor::TopLeft, point(trigger_bounds.left(), menu_top))
                    .margin(MENU_MARGIN)
                    .occlude()
                    .child(surface),
            )
            .with_priority(POPUP_PRIORITY)
        });

        BaseSelect::new(self.id)
            .open(open)
            .disabled(self.disabled)
            .focus_handle(&trigger_focus)
            .content_focus_handle(&menu_focus)
            .when_some(self.label, |this, label| this.accessibility_label(label))
            .when_some(current, |this, value| this.accessibility_value(value))
            .on_open_change({
                let state = state.clone();
                move |open, _, cx| set_open(&state, open, chosen, cx)
            })
            .on_confirm({
                let state = state.clone();
                move |window, cx| {
                    let index = state.read(cx).highlighted;
                    choose(index, window, cx);
                }
            })
            .flex_none()
            .rounded(RADIUS_MD)
            .when(self.disabled, |this| this.opacity(DISABLED_OPACITY))
            .child(focus_ring(trigger, ring, input, window, cx))
            .children(menu)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Modifiers, ParentElement, Styled, TestAppContext, VisualTestContext, div, point, px, size};

    use super::{Rows, Select, SelectItem, menu_geometry};
    use crate::ui::Reported;

    fn harness(cx: &mut TestAppContext) -> (Reported<u8>, &mut VisualTestContext) {
        crate::ui::test_harness(cx, move |reported: Reported<u8>| {
            let item = |value: u8, label: &'static str, separator_before| SelectItem {
                value,
                label: label.into(),
                separator_before,
            };
            // Clear of the window's edges, which the menu keeps its distance from.
            div().pl(px(40.0)).pt(px(100.0)).child(
                Select::new("select", vec![item(1, "One", false), item(2, "Two", true), item(3, "Three", false)])
                    .selected(Some(1))
                    .label("Number")
                    .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
            )
        })
    }

    fn open(cx: &mut VisualTestContext) {
        let trigger = cx.debug_bounds("select-trigger").expect("the trigger is drawn");
        cx.simulate_click(trigger.center(), Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn opening_lists_every_item(cx: &mut TestAppContext) {
        let (_, cx) = harness(cx);
        assert!(cx.debug_bounds("select-menu").is_none(), "the menu is open before it is asked to be");

        open(cx);
        assert!(cx.debug_bounds("select-menu").is_some(), "the menu did not open");
        for item in ["select-item-0", "select-item-1", "select-item-2"] {
            assert!(cx.debug_bounds(item).is_some(), "{item} is not listed");
        }
        // Item-aligned, as Radix places it: the chosen item over the trigger, the left edges together.
        let (menu, trigger) = (cx.debug_bounds("select-menu").unwrap(), cx.debug_bounds("select-trigger").unwrap());
        let chosen = cx.debug_bounds("select-item-0").unwrap();
        assert_eq!(menu.left(), trigger.left(), "the menu is not aligned with the trigger");
        assert!(
            (chosen.center().y - trigger.center().y).abs() <= px(0.5),
            "the chosen item is not over the trigger"
        );
    }

    #[gpui::test]
    fn choosing_an_item_reports_it_and_closes_the_menu(cx: &mut TestAppContext) {
        let (reported, cx) = harness(cx);
        open(cx);

        let item = cx.debug_bounds("select-item-2").unwrap();
        cx.simulate_click(item.center(), Modifiers::default());
        cx.run_until_parked();

        assert_eq!(reported.take(), [3]);
        assert!(cx.debug_bounds("select-menu").is_none(), "the menu stayed open");
    }

    #[gpui::test]
    fn the_keyboard_moves_the_highlight_and_enter_chooses_it(cx: &mut TestAppContext) {
        let (reported, cx) = harness(cx);
        crate::ui::test_tab(cx);
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        assert!(cx.debug_bounds("select-menu").is_some(), "Down did not open the menu");

        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(reported.take(), [2]);
    }

    #[gpui::test]
    fn the_arrows_on_an_empty_menu_do_nothing(cx: &mut TestAppContext) {
        let (reported, cx) = crate::ui::test_harness(cx, move |reported: Reported<u8>| {
            div().pl(px(40.0)).pt(px(100.0)).child(
                Select::new("select", Vec::new())
                    .label("Nothing")
                    .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
            )
        });
        open(cx);
        assert!(cx.debug_bounds("select-menu").is_some(), "the empty menu did not open");

        // Each indexed the menu's children before the highlight was checked against them, which panicked here.
        cx.simulate_keystrokes("down up down");
        cx.run_until_parked();
        assert!(reported.take().is_empty());
    }

    #[gpui::test]
    fn escape_closes_the_menu_and_goes_no_further(cx: &mut TestAppContext) {
        let (reported, cx) = harness(cx);
        open(cx);

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("select-menu").is_none(), "Escape left the menu open");
        assert!(reported.take().is_empty());
    }

    #[gpui::test]
    fn a_shown_value_is_drawn_in_the_trigger_and_checks_no_item(cx: &mut TestAppContext) {
        let shown = |shown: Option<&'static str>, cx: &mut TestAppContext| {
            let (_, cx) = crate::ui::test_harness(cx, move |reported: Reported<u8>| {
                let item =
                    |value: u8, label: &'static str| SelectItem { value, label: label.into(), separator_before: false };
                div().pl(px(40.0)).pt(px(100.0)).child(
                    Select::new("select", vec![item(1, "One"), item(2, "Two")])
                        .selected(Some(1))
                        .shown(shown)
                        .label("Where")
                        .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
                )
            });
            open(cx);
            assert!(cx.debug_bounds("select-value").is_some(), "the trigger draws no value");
            (cx.debug_bounds("select-check").is_some(), cx.debug_bounds("select-item-2").is_some())
        };

        let (checked, third) = shown(None, cx);
        assert!(checked, "the chosen item is not checked");
        assert!(!third);

        let (checked, third) = shown(Some("/Volumes/Exports/2026"), cx);
        assert!(!checked, "an item is checked while a value outside them is shown");
        assert!(!third, "the shown value was offered in the menu");
    }

    #[test]
    fn a_menu_that_fits_puts_the_chosen_item_over_the_trigger_unscrolled() {
        let trigger = Bounds::new(point(px(100.0), px(400.0)), size(px(180.0), px(34.0)));
        let (top, height, scroll) = menu_geometry(trigger, &Rows::new([false; 4]), 2, px(720.0));

        // The third item's top is 5 + 64 into the menu, 1px below the trigger's top.
        assert_eq!(top + px(5.0) + px(64.0), px(401.0));
        assert_eq!((height, scroll), (px(32.0 * 4.0 + 10.0), px(0.0)));
    }

    #[test]
    fn a_menu_that_would_leave_the_window_is_clamped_and_scrolled_to_keep_the_chosen_item_over_the_trigger() {
        // Svenska, the ninth of fourteen, from a trigger near the top of a 720px window.
        let trigger = Bounds::new(point(px(100.0), px(190.0)), size(px(180.0), px(34.0)));
        let (top, height, scroll) = menu_geometry(trigger, &Rows::new([false; 14]), 8, px(720.0));

        assert_eq!(top, px(10.0), "the menu is not kept inside the window");
        assert_eq!(height, px(197.0 + 181.0), "the menu is not cut to the room above and what is below");
        assert_eq!(top + px(5.0) + px(8.0 * 32.0) - scroll, px(191.0), "the chosen item is not over the trigger");
    }

    #[test]
    fn a_menu_taller_than_the_window_is_cut_to_it() {
        let trigger = Bounds::new(point(px(0.0), px(100.0)), size(px(180.0), px(34.0)));
        let (top, height, _) = menu_geometry(trigger, &Rows::new([false; 40]), 0, px(400.0));

        assert_eq!((top, height), (px(96.0), px(21.0 + 273.0)));
    }

    #[test]
    fn a_popper_menu_that_fits_opens_below_the_trigger_unscrolled() {
        let trigger = Bounds::new(point(px(100.0), px(200.0)), size(px(140.0), px(36.0)));
        let (top, height, scroll) = super::popper_geometry(trigger, &Rows::new([false; 9]), 8, px(720.0));

        assert_eq!((top, height, scroll), (px(240.0), px(298.0), px(0.0)));
    }

    #[test]
    fn a_popper_menu_that_does_not_fit_below_flips_above_the_trigger() {
        // The export dialog's format select in a 720px window: nine formats, 298px, with 270px below and 386px above.
        let trigger = Bounds::new(point(px(100.0), px(400.0)), size(px(140.0), px(36.0)));
        let (top, height, scroll) = super::popper_geometry(trigger, &Rows::new([false; 9]), 8, px(720.0));

        assert_eq!((top + height, height, scroll), (px(396.0), px(298.0), px(0.0)));
    }

    #[test]
    fn a_popper_menu_fitting_neither_side_takes_the_roomier_one_cut_and_scrolled_to_the_chosen_item() {
        let trigger = Bounds::new(point(px(100.0), px(400.0)), size(px(140.0), px(36.0)));
        let (top, height, scroll) = super::popper_geometry(trigger, &Rows::new([false; 20]), 19, px(720.0));
        assert_eq!((top, height), (px(10.0), px(386.0)), "not cut to the room above");
        // The last item's bottom, 5 + 20 * 32 + 5 = 650, at the menu's bottom edge.
        assert_eq!(scroll, px(650.0 - 386.0));

        let low = Bounds::new(point(px(100.0), px(200.0)), size(px(140.0), px(36.0)));
        let (top, height, _) = super::popper_geometry(low, &Rows::new([false; 20]), 0, px(720.0));
        assert_eq!((top, height), (px(240.0), px(470.0)), "the roomier side below was not kept");
    }

    #[test]
    fn a_separator_above_the_chosen_item_keeps_it_over_the_trigger() {
        // Two models of two precisions each, with a rule between them, and the second model's first chosen.
        let trigger = Bounds::new(point(px(100.0), px(400.0)), size(px(180.0), px(32.0)));
        let rows = Rows::new([false, false, true, false]);
        assert_eq!(rows.tops, [px(0.0), px(32.0), px(73.0), px(105.0)]);
        assert_eq!(rows.height, px(137.0));

        let (top, height, scroll) = menu_geometry(trigger, &rows, 2, px(720.0));
        assert_eq!(top + px(5.0) + px(73.0) + px(16.0), trigger.center().y, "the chosen item is not centred");
        assert_eq!((height, scroll), (px(137.0 + 10.0), px(0.0)));
    }

    #[gpui::test]
    fn the_keyboard_crosses_a_separator_onto_the_next_item(cx: &mut TestAppContext) {
        let (reported, cx) = harness(cx);
        crate::ui::test_tab(cx);
        cx.simulate_keystrokes("down");
        cx.run_until_parked();

        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(reported.take(), [2], "Down did not reach the item below the separator");
    }

    #[gpui::test]
    fn a_separator_is_drawn_between_the_items_and_the_chosen_one_stays_over_the_trigger(cx: &mut TestAppContext) {
        let (_, cx) = harness(cx);
        open(cx);

        let (first, second) = (cx.debug_bounds("select-item-0").unwrap(), cx.debug_bounds("select-item-1").unwrap());
        assert_eq!(second.top() - first.bottom(), px(9.0), "no separator's room between the two items");
        let (third, trigger) = (cx.debug_bounds("select-item-2").unwrap(), cx.debug_bounds("select-trigger").unwrap());
        assert_eq!(third.top(), second.bottom(), "a separator was drawn where none was asked for");
        assert!((first.center().y - trigger.center().y).abs() <= px(0.5));
    }
}
