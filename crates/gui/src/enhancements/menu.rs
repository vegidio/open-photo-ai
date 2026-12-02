//! The sidebar's Add enhancement button and the menu it opens (screen 10): `gui_tauri`'s
//! `features/enhancements/AddEnhancement.tsx`.
//!
//! The menu offers the seven enhancements in [`ENHANCEMENTS`] order. One the current image already carries stays in the
//! menu, drawn unavailable, so the menu does not change shape under the pointer as a list is built up. Choosing an
//! entry closes the menu, then adds the enhancement to the current image's list. It does not open its options.
//!
//! **Which GPUI-Kit layer, and why.** As `file_menu.rs` records: Kit's styled `PopupMenu` draws its items at its own
//! `text-sm` and paddings, which this menu's 44px rows with 20px glyphs and 13px names do not use, and Kit's
//! `DropdownMenu` places its popover only by a corner of the trigger plus one offset, which cannot hang the menu to the
//! *left* of a full-width button inside a padded panel *and* walk it down the button. So it is built one step down:
//! Kit's base [`PopoverState`] owns the open state, focus capture and restoration, and Escape; Kit's [`Positioner`]
//! places it and keeps it inside the window; the trigger, surface and items are drawn here.

use gpui_kit::base::actions::{Cancel, Confirm, SelectDown, SelectUp};
use gpui_kit::base::{Align, POPUP_PRIORITY, Placement, PopoverState, Positioner};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::{enhancements, new_enhancement};
use crate::assets::icon;
use crate::images::files;
use crate::settings;
use crate::settings::enhancements::ENHANCEMENTS;
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_13};
use crate::ui::{Button, ButtonVariant};

/// The sidebar's padding: `SIDEBAR_PADDING`.
const SIDEBAR_PADDING: Pixels = px(24.0);

/// How far the menu's trailing edge sits clear of the sidebar: `ADD_MENU_GAP`.
const ADD_MENU_GAP: Pixels = px(16.0);

/// How far down the button the menu's top edge starts: `MENU_ALIGN`.
const MENU_ALIGN: Pixels = px(20.0);

/// The menu's `w-[230px]`.
const MENU_WIDTH: Pixels = px(230.0);

/// An item's `h-11`.
const ITEM_HEIGHT: Pixels = px(44.0);

/// An item's glyph, `[&_svg]:size-5`.
const ITEM_GLYPH: Pixels = px(20.0);

/// An entry already in the list: drawn at this opacity, and inert. `gui_tauri`'s `data-[disabled]:opacity-50`, which
/// the running reference draws; the design artifact's 0.4 gives way to it.
const UNAVAILABLE_OPACITY: f32 = 0.5;

/// The menu's key context, where the bindings [`init`] installs apply.
const CONTEXT: &str = "AddEnhancementMenu";

/// How many entries the menu offers.
const ITEMS: usize = ENHANCEMENTS.len();

/// How far the menu sits from the button: the reference's `MENU_OFFSET`. The design puts it a gap clear of the
/// *sidebar*, and the button is inset by the sidebar's padding, so the distance from the button is the sum.
fn menu_offset() -> Pixels {
    SIDEBAR_PADDING + ADD_MENU_GAP
}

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

/// The bounds the menu is placed beside: the button's, walked [`MENU_ALIGN`] down, so the menu's top edge, aligned to
/// their start, sits that far down the button. Kit's positioner has no cross-axis offset of its own.
fn anchor(trigger: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds { origin: point(trigger.origin.x, trigger.origin.y + MENU_ALIGN), size: trigger.size }
}

/// The entry the highlight moves to from `from`, `down` or up, skipping the unavailable ones and stopping at either
/// end. With nothing highlighted, down starts at the first available entry and up at the last. `None` only when no
/// entry is available.
fn step(available: &[bool; ITEMS], from: Option<usize>, down: bool) -> Option<usize> {
    let candidates: Vec<usize> = (0..ITEMS).filter(|&index| available[index]).collect();
    let next = match (from, down) {
        (None, true) => candidates.first(),
        (None, false) => candidates.last(),
        (Some(from), true) => candidates.iter().find(|&&index| index > from),
        (Some(from), false) => candidates.iter().rev().find(|&&index| index < from),
    };
    next.copied().or(from.filter(|&index| available[index]))
}

/// Which entries the current image can still be given: those it does not carry yet. None with no image open.
fn availability(cx: &App) -> [bool; ITEMS] {
    let Some(path) = files::files(cx).read(cx).current().map(|record| record.path.clone()) else {
        return [false; ITEMS];
    };
    let list = enhancements(cx);
    let list = list.read(cx);
    ENHANCEMENTS.map(|enhancement| !list.contains(&path, enhancement.family))
}

/// What the button keeps between frames.
struct MenuState {
    popover: Entity<PopoverState>,
    /// Where the button was last laid out, which the menu is placed from.
    trigger: Bounds<Pixels>,
    /// The entry the pointer or the arrows are on.
    highlighted: Option<usize>,
    _popover: Subscription,
}

impl MenuState {
    fn new(cx: &mut Context<Self>) -> Self {
        let popover = cx.new(|cx| PopoverState::new(false, cx));
        // The popover opening or closing redraws the view the button is in, which the keyed state notifies.
        let subscription = cx.observe(&popover, |_, _, cx| cx.notify());
        Self { popover, trigger: Bounds::default(), highlighted: None, _popover: subscription }
    }
}

/// Opens the menu, or closes it. `was_open` is whether it was open when the button was drawn: a press on the button of
/// an open menu has already dismissed it as a press outside the menu, and must not reopen it.
fn toggle(state: &Entity<MenuState>, was_open: bool, window: &mut Window, cx: &mut App) {
    let popover = state.read(cx).popover.clone();
    if popover.read(cx).is_open() != was_open {
        return;
    }
    if was_open {
        popover.update(cx, |popover, cx| popover.dismiss(window, cx));
        return;
    }
    if files::files(cx).read(cx).current().is_none() {
        return;
    }
    state.update(cx, |state, _| state.highlighted = None);
    popover.update(cx, |popover, cx| popover.show(window, cx));
}

/// Closes the menu, then adds entry `index` to the current image's list. Closed first, so the list's redraw never
/// happens under an open popover. An entry the image already carries adds nothing.
fn choose(state: &Entity<MenuState>, index: usize, window: &mut Window, cx: &mut App) {
    let popover = state.read(cx).popover.clone();
    popover.update(cx, |popover, cx| popover.dismiss(window, cx));
    add(index, cx);
}

/// Adds entry `index` to the current image's list, with the model and amount it starts at. A refusal to build it, such
/// as a stale Settings choice of a model the catalogue no longer publishes, is logged and adds nothing.
fn add(index: usize, cx: &mut App) {
    let Some(record) = files::files(cx).read(cx).current().cloned() else { return };
    let family = ENHANCEMENTS[index].family;
    let Some(enhancement) = new_enhancement(family, &record, &settings::get(cx)) else {
        tracing::warn!(?family, "the catalogue publishes no model to add");
        return;
    };
    super::update(cx, |list| match list.add(&record.path, enhancement) {
        Ok(added) => added,
        Err(error) => {
            tracing::warn!(?family, %error, "the enhancement could not be added");
            false
        }
    });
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

/// The Add enhancement button and its menu, live while an image is open.
#[derive(IntoElement)]
pub struct AddEnhancement {
    id: ElementId,
    disabled: bool,
}

impl AddEnhancement {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), disabled: false }
    }

    /// Unavailable, as it is with no image open. It is also unavailable whenever no image is current, whatever this
    /// says, since there is then nothing to add to.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for AddEnhancement {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| MenuState::new(cx));
        let (popover, trigger_bounds, highlighted) = {
            let state = state.read(cx);
            (state.popover.clone(), state.trigger, state.highlighted)
        };
        let has_image = !self.disabled && files::files(cx).read(cx).current().is_some();
        let open = popover.read(cx).is_open() && has_image;
        let secondary = cx.theme().secondary;

        let trigger = Button::new((self.id.clone(), "trigger"))
            .variant(ButtonVariant::Outline)
            .h_10()
            .w_full()
            .icon(Icon::default().path(icon::PLUS).size(px(18.0)))
            .label(t!("enhancements.add").to_string())
            .disabled(!has_image)
            // The design keeps the button lit while its menu is open (screen 10).
            .when(open, |this| this.bg(secondary))
            // The pointer opens the menu on the press, below; Enter and Space reach it as a click.
            .on_click({
                let state = state.clone();
                move |event, window, cx| {
                    if event.is_keyboard() {
                        let was_open = state.read(cx).popover.read(cx).is_open();
                        toggle(&state, was_open, window, cx);
                    }
                }
            });

        let root = div()
            .id(self.id.clone())
            .debug_selector(|| "add-enhancement".into())
            .relative()
            .w_full()
            .when(has_image, |this| {
                this.on_mouse_down(MouseButton::Left, {
                    let state = state.clone();
                    move |_, window, cx| {
                        cx.stop_propagation();
                        toggle(&state, open, window, cx);
                    }
                })
            })
            .child(trigger)
            // Measures the button, which the menu is placed from.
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

        let available = availability(cx);
        let theme = cx.theme();
        let item = |index: usize| {
            let enhancement = &ENHANCEMENTS[index];
            let live = available[index];
            div()
                .id(("add-enhancement-item", index))
                .debug_selector(move || format!("add-enhancement-item-{index}"))
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .h(ITEM_HEIGHT)
                .px(px(10.0))
                .rounded(RADIUS_SM)
                .text_size(TEXT_13)
                .whitespace_nowrap()
                .when(highlighted == Some(index) && live, |this| this.bg(theme.secondary))
                .when(!live, |this| this.opacity(UNAVAILABLE_OPACITY))
                .when(live, |this| {
                    this.on_hover({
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
                        move |_, window, cx| choose(&state, index, window, cx)
                    })
                })
                // The muted foreground, not the foreground the reference's `[&_svg]:text-foreground` asks for: shadcn's
                // item rule `[&_svg:not([class*='text-'])]:text-muted-foreground` is the more specific selector, so it
                // wins and the running `gui_tauri` draws the glyphs muted.
                .child(
                    Icon::default()
                        .path(enhancement.icon)
                        .size(ITEM_GLYPH)
                        .flex_none()
                        .text_color(theme.muted_foreground),
                )
                .child(t!(enhancement.name).to_string())
        };

        let surface = div()
            .id("add-enhancement-menu")
            .debug_selector(|| "add-enhancement-menu".into())
            .track_focus(&popover.focus_handle(cx))
            .key_context(CONTEXT)
            .on_action({
                let popover = popover.clone();
                move |_: &Cancel, window, cx| popover.update(cx, |popover, cx| popover.dismiss(window, cx))
            })
            .on_action({
                let state = state.clone();
                move |_: &SelectUp, _, cx| {
                    let to = step(&availability(cx), state.read(cx).highlighted, false);
                    highlight(&state, to, cx);
                }
            })
            .on_action({
                let state = state.clone();
                move |_: &SelectDown, _, cx| {
                    let to = step(&availability(cx), state.read(cx).highlighted, true);
                    highlight(&state, to, cx);
                }
            })
            .on_action({
                let state = state.clone();
                move |_: &Confirm, window, cx| {
                    if let Some(index) = state.read(cx).highlighted
                        && availability(cx)[index]
                    {
                        choose(&state, index, window, cx);
                    }
                }
            })
            // A press anywhere else dismisses it, the button's included: the button then sees the menu has already
            // closed and leaves it closed.
            .on_mouse_down_out({
                let popover = popover.clone();
                move |_, window, cx| popover.update(cx, |popover, cx| popover.dismiss(window, cx))
            })
            .flex()
            .flex_col()
            .w(MENU_WIDTH)
            .p_1()
            .rounded(RADIUS_MD)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow_md()
            .children((0..ITEMS).map(item));

        root.child(
            deferred(
                Positioner::side(anchor(trigger_bounds))
                    .placement(Placement::Left)
                    .align(Align::Start)
                    .offset(menu_offset())
                    // Radix's collision padding is 0: the menu may reach the window's edge, and no further.
                    .margin(px(0.0))
                    .occlude()
                    .child(surface),
            )
            .with_priority(POPUP_PRIORITY),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, px};
    use opai::Family;

    use super::{ITEMS, MENU_ALIGN, MENU_WIDTH, menu_offset, step};
    use crate::app::test_frame;
    use crate::enhancements::{enhancements, new_enhancement};
    use crate::images::{files, test_admit, test_record};
    use crate::settings::Settings;
    use crate::settings::enhancements::ENHANCEMENTS;

    #[test]
    fn the_arrows_skip_unavailable_entries_and_stop_at_the_ends() {
        let mut available = [true; ITEMS];
        // Face recovery and upscale already added.
        available[1] = false;
        available[6] = false;

        assert_eq!(step(&available, None, true), Some(0));
        assert_eq!(step(&available, None, false), Some(5));
        assert_eq!(step(&available, Some(0), true), Some(2), "down did not skip face recovery");
        assert_eq!(step(&available, Some(2), false), Some(0), "up did not skip face recovery");
        assert_eq!(step(&available, Some(5), true), Some(5), "down went past the last available entry");
        assert_eq!(step(&available, Some(0), false), Some(0));
        assert_eq!(step(&[false; ITEMS], None, true), None);
    }

    fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    fn item(index: usize) -> &'static str {
        Box::leak(format!("add-enhancement-item-{index}").into_boxed_str())
    }

    /// The sidebar row of the family at menu `index`.
    fn item_row(index: usize) -> &'static str {
        Box::leak(format!("enhancement-row-{index}").into_boxed_str())
    }

    fn click_on(selector: &'static str, cx: &mut VisualTestContext) {
        let at = bounds(selector, cx).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn menu(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds("add-enhancement-menu")
    }

    /// The families of the current image's list.
    fn list(cx: &mut VisualTestContext) -> Vec<Family> {
        cx.update(|_, cx| {
            let path = files::files(cx).read(cx).current().unwrap().path.clone();
            enhancements(cx).read(cx).get(&path).iter().map(|enhancement| enhancement.family).collect()
        })
    }

    fn shell(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 1600, 1200)], cx);
        cx
    }

    fn add(family: Family, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            let record = test_record("/photos/a.jpg", 1600, 1200);
            let enhancement = new_enhancement(family, &record, &Settings::default()).unwrap();
            crate::enhancements::update(cx, |list| list.add(Path::new("/photos/a.jpg"), enhancement).unwrap());
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_menu_offers_the_seven_entries_in_order_to_the_left_of_the_button(cx: &mut TestAppContext) {
        let cx = shell(cx);
        let trigger = bounds("add-enhancement", cx);
        click_on("add-enhancement", cx);

        let menu = menu(cx).expect("the button did not open the menu");
        let items: Vec<_> = (0..ITEMS).map(|index| bounds(item(index), cx)).collect();
        for pair in items.windows(2) {
            assert!(pair[0].bottom() <= pair[1].top(), "the entries are not in order: {items:?}");
        }
        assert!(items.iter().all(|row| row.size.height == px(44.0)), "an entry is not 44px high");
        assert_eq!(menu.size.width, MENU_WIDTH);
        assert!(
            (menu.right() - (trigger.left() - menu_offset())).abs() <= px(0.5),
            "{menu:?} beside {trigger:?}"
        );
        assert!((menu.top() - (trigger.top() + MENU_ALIGN)).abs() <= px(0.5), "{menu:?} beside {trigger:?}");
        assert_eq!(ENHANCEMENTS.len(), 7);
    }

    #[gpui::test]
    fn choosing_upscale_adds_one_row_and_closes_the_menu(cx: &mut TestAppContext) {
        let cx = shell(cx);
        click_on("add-enhancement", cx);

        click_on(item(6), cx);

        assert!(menu(cx).is_none(), "choosing left the menu open");
        assert_eq!(list(cx), [Family::Upscale]);
        // One row drawn, and it is the upscale's: the rows are selected by their family's menu index.
        assert!(cx.debug_bounds("enhancement-row-6").is_some(), "the upscale's row is not drawn");
        assert!((0..6).all(|index| cx.debug_bounds(item_row(index)).is_none()), "another row is drawn");
        assert!(cx.debug_bounds("enhancement-options").is_none(), "choosing opened the options");
    }

    #[gpui::test]
    fn an_entry_already_added_cannot_be_chosen(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add(Family::Upscale, cx);
        click_on("add-enhancement", cx);

        click_on(item(6), cx);

        assert!(menu(cx).is_some(), "an unavailable entry responded");
        assert_eq!(list(cx), [Family::Upscale]);
    }

    #[gpui::test]
    fn the_keyboard_alone_opens_navigates_and_chooses(cx: &mut TestAppContext) {
        // The sidebar alone, so the only other stops Enter can land on are the Autopilot switch and Export.
        cx.update(|cx| {
            crate::ui::test_init(cx);
            crate::settings::init_in(cx, None);
            crate::images::test_init(cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            gpui_kit::base::Root::new(cx.new(|cx| crate::sidebar::Sidebar::new(window, cx)), window, cx)
        });
        cx.run_until_parked();
        test_admit(vec![test_record("/photos/a.jpg", 1600, 1200)], cx);
        // Denoise already added: the first Down lands on Face Recovery.
        add(Family::Denoise, cx);
        // Tab order reaches the button: Enter opens, Escape closes and returns, Enter reopens.
        let mut focused_button = false;
        for _ in 0..3 {
            cx.simulate_keystrokes("tab");
            cx.run_until_parked();
            crate::ui::test_press("enter", cx);
            cx.run_until_parked();
            if menu(cx).is_some() {
                focused_button = true;
                break;
            }
        }
        assert!(focused_button, "the button is not reachable from the keyboard");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(menu(cx).is_none(), "Escape did not close the menu");
        crate::ui::test_press("enter", cx);
        cx.run_until_parked();
        assert!(menu(cx).is_some(), "Escape did not return focus to the button");

        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();

        assert!(menu(cx).is_none());
        assert_eq!(list(cx), [Family::Denoise, Family::FaceRecovery]);
    }

    #[gpui::test]
    fn with_no_image_open_the_button_opens_nothing(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        click_on("add-enhancement", cx);
        assert!(menu(cx).is_none());
    }
}
