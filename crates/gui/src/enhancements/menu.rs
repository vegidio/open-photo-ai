//! The sidebar's Add enhancement button and the menu it opens (screen 10).
//!
//! The menu offers Object Removal first (screen 10a), since removal runs before the rest of the pipeline, then the seven
//! enhancements in [`ENHANCEMENTS`] order. One the current image already carries stays in the menu, drawn unavailable,
//! so the menu does not change shape under the pointer as a list is built up; Object Removal is unavailable in the same
//! way while the image carries a mask. Choosing an enhancement closes the menu, then adds it to the current image's
//! list without opening its options. Choosing Object Removal closes the menu and opens its dialog (screen
//! 20b) directly, as the first mask is made there: it adds nothing. Once the image has a mask, its Object Removal row
//! opens the row's options (screen 20a), whose Edit mask is the way back to the dialog.
//!
//! **Which GPUI-Kit layer, and why.** As `file_menu.rs` records: Kit's styled `PopupMenu` draws its items at its own
//! 14px text and paddings, which this menu's 44px rows with 20px glyphs and 13px names do not use, and Kit's
//! `DropdownMenu` places its popover only by a corner of the trigger plus one offset, which cannot hang the menu to the
//! *left* of a full-width button inside a padded panel *and* walk it down the button. So it is built one step down:
//! Kit's base [`PopoverState`] owns the open state, focus capture and restoration, and Escape; Kit's [`Positioner`]
//! places it and keeps it inside the window; the trigger, surface and items are drawn here.

use gpui_kit::base::PopoverState;
use gpui_kit::base::actions::{Confirm, SelectDown, SelectUp};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::{enhancements, new_enhancement};
use crate::assets::icon;
use crate::images::files;
use crate::settings;
use crate::settings::enhancements::{ENHANCEMENTS, PRESENTED};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_13};
use crate::ui::{Button, ButtonVariant, popup};

/// The sidebar's padding: `SIDEBAR_PADDING`.
const SIDEBAR_PADDING: Pixels = px(24.0);

/// How far the menu's trailing edge sits clear of the sidebar: `ADD_MENU_GAP`.
const ADD_MENU_GAP: Pixels = px(16.0);

/// How far down the button the menu's top edge starts: `MENU_ALIGN`.
const MENU_ALIGN: Pixels = px(20.0);

/// The menu's width.
const MENU_WIDTH: Pixels = px(230.0);

/// An item's height.
const ITEM_HEIGHT: Pixels = px(44.0);

/// An item's glyph.
const ITEM_GLYPH: Pixels = px(20.0);

/// An entry already in the list: drawn at 50% opacity, and inert.
const UNAVAILABLE_OPACITY: f32 = 0.5;

/// The menu's key context, where the bindings [`init`] installs apply.
const CONTEXT: &str = "AddEnhancementMenu";

/// How many entries the menu offers: Object Removal, then every enhancement.
const ITEMS: usize = PRESENTED.len();

/// The enhancement at menu entry `index`, or `None` for Object Removal's.
fn enhancement_at(index: usize) -> Option<&'static crate::settings::enhancements::Enhancement> {
    index.checked_sub(1).and_then(|index| ENHANCEMENTS.get(index))
}

/// How far the menu sits from the button. The design puts it a gap clear of the
/// *sidebar*, and the button is inset by the sidebar's padding, so the distance from the button is the sum.
fn menu_offset() -> Pixels {
    SIDEBAR_PADDING + ADD_MENU_GAP
}

/// Installs the menu's keys: Escape dismisses it, the arrows move the highlight, Enter and Space choose.
pub fn init(cx: &mut App) {
    popup::bind_menu_keys(CONTEXT, cx);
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

/// Which entries the current image can still be given: those it does not carry yet, and Object Removal while it
/// carries no mask. None with no image open.
fn availability(cx: &App) -> [bool; ITEMS] {
    let Some(path) = files::files(cx).read(cx).current().map(|record| record.path.clone()) else {
        return [false; ITEMS];
    };
    let list = enhancements(cx);
    let list = list.read(cx);
    std::array::from_fn(|index| match enhancement_at(index) {
        Some(enhancement) => !list.contains(&path, enhancement.family),
        None => !crate::removal::store::contains(&path, cx),
    })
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

/// The Add enhancement button as it was last drawn, for [`open`] to reach: its state, and whether it was available.
/// The window draws one.
struct Drawn {
    state: WeakEntity<MenuState>,
    live: bool,
}

impl Global for Drawn {}

/// Opens the menu as a press on its button would, with the keyboard in it: what E does. Nothing while the button is
/// unavailable or not drawn, and nothing more while the menu is already open.
pub fn open(window: &mut Window, cx: &mut App) {
    let Some(state) = cx.try_global::<Drawn>().filter(|drawn| drawn.live).and_then(|drawn| drawn.state.upgrade())
    else {
        return;
    };
    if !state.read(cx).popover.read(cx).is_open() {
        toggle(&state, false, window, cx);
    }
}

/// Closes the menu if it is open: what closing an image from the keyboard does first.
pub fn dismiss(window: &mut Window, cx: &mut App) {
    let Some(state) = cx.try_global::<Drawn>().and_then(|drawn| drawn.state.upgrade()) else {
        return;
    };
    let popover = state.read(cx).popover.clone();
    if popover.read(cx).is_open() {
        popup::dismiss(&popover, window, cx);
    }
}

/// Opens the menu, or closes it. `was_open` is whether it was open when the button was drawn: a press on the button of
/// an open menu has already dismissed it as a press outside the menu, and must not reopen it.
fn toggle(state: &Entity<MenuState>, was_open: bool, window: &mut Window, cx: &mut App) {
    let popover = state.read(cx).popover.clone();
    if !popup::toggle(&popover, was_open, window, cx) {
        return;
    }
    if files::files(cx).read(cx).current().is_none() {
        return;
    }
    state.update(cx, |state, _| state.highlighted = None);
    popover.update(cx, |popover, cx| popover.show(window, cx));
}

/// Closes the menu, then adds entry `index` to the current image's list, or for Object Removal opens its dialog. Closed
/// first, so the list's redraw never happens under an open popover. An entry the image already carries adds nothing.
fn choose(state: &Entity<MenuState>, index: usize, window: &mut Window, cx: &mut App) {
    popup::dismiss(&state.read(cx).popover.clone(), window, cx);
    match enhancement_at(index) {
        Some(enhancement) => add(enhancement.family, cx),
        None => {
            if let Some(path) = files::files(cx).read(cx).current().map(|record| record.path.clone()) {
                crate::removal::open(&path, cx);
            }
        }
    }
}

/// Adds `family` to the current image's list, with the model and amount it starts at. A refusal to build it, such as a
/// stale Settings choice of a model the catalogue no longer publishes, is logged and adds nothing.
fn add(family: opai::Family, cx: &mut App) {
    let Some(record) = files::files(cx).read(cx).current().cloned() else { return };
    let Some(enhancement) = new_enhancement(family, &record, &settings::get(cx)) else {
        tracing::warn!(?family, "the catalogue publishes no model to add");
        return;
    };
    super::update(cx, |list| match list.add(&record.path, enhancement) {
        Ok(added) => {
            if added {
                crate::events::enhancement_added(family, crate::events::EnhancementSource::Manual);
            }
            added
        }
        Err(error) => {
            tracing::warn!(?family, %error, "the enhancement could not be added");
            false
        }
    });
}

/// Moves the highlight of `state` to `index`, or clears it.
fn highlight(state: &Entity<MenuState>, index: Option<usize>, cx: &mut App) {
    popup::highlight(state, highlight_slot, index, cx);
}

/// The highlight a [`MenuState`] keeps.
fn highlight_slot(state: &mut MenuState) -> &mut Option<usize> {
    &mut state.highlighted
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
        cx.set_global(Drawn { state: state.downgrade(), live: has_image });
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
            .child(popup::measure(state.clone(), |state| &mut state.trigger));

        if !open {
            return root;
        }

        let available = availability(cx);
        let theme = cx.theme();
        let item = |index: usize| {
            let (glyph, name) = (PRESENTED[index].icon, PRESENTED[index].name);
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
                    this.on_hover(popup::hover_highlight(state.clone(), highlight_slot, index)).on_click({
                        let state = state.clone();
                        move |_, window, cx| choose(&state, index, window, cx)
                    })
                })
                // The glyphs are drawn in the muted foreground, not the foreground.
                .child(Icon::default().path(glyph).size(ITEM_GLYPH).flex_none().text_color(theme.muted_foreground))
                .child(t!(name).to_string())
        };

        // A press anywhere else dismisses it, the button's included: the button then sees the menu has already closed and
        // leaves it closed.
        let surface = popup::surface("add-enhancement-menu", &popover, CONTEXT, RADIUS_MD, cx)
            .debug_selector(|| "add-enhancement-menu".into())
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
            .w(MENU_WIDTH)
            .p_1()
            .children((0..ITEMS).map(item));

        root.child(popup::beside_left(trigger_bounds, MENU_ALIGN, menu_offset(), surface))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, px};
    use opai::Family;

    use super::{ITEMS, MENU_ALIGN, MENU_WIDTH, enhancement_at, menu_offset, step};
    use crate::app::test_frame;
    use crate::enhancements::{enhancements, new_enhancement};
    use crate::images::{files, test_admit, test_record};
    use crate::settings::Settings;
    use crate::settings::enhancements::ENHANCEMENTS;

    #[test]
    fn the_arrows_skip_unavailable_entries_and_stop_at_the_ends() {
        let mut available = [true; ITEMS];
        // Face recovery and upscale already added.
        available[2] = false;
        available[7] = false;

        assert_eq!(step(&available, None, true), Some(0));
        assert_eq!(step(&available, None, false), Some(6));
        assert_eq!(step(&available, Some(1), true), Some(3), "down did not skip face recovery");
        assert_eq!(step(&available, Some(3), false), Some(1), "up did not skip face recovery");
        assert_eq!(step(&available, Some(6), true), Some(6), "down went past the last available entry");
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
    fn the_menu_offers_the_eight_entries_in_order_to_the_left_of_the_button(cx: &mut TestAppContext) {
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
        assert_eq!(ITEMS, 8);
    }

    #[test]
    fn object_removal_comes_first_then_the_enhancements_in_pipeline_order() {
        let order: Vec<Option<Family>> =
            (0..ITEMS).map(|index| enhancement_at(index).map(|entry| entry.family)).collect();
        assert_eq!(
            order,
            [
                None,
                Some(Family::Denoise),
                Some(Family::FaceRecovery),
                Some(Family::Colorization),
                Some(Family::LightAdjustment),
                Some(Family::ColorBalance),
                Some(Family::Sharpen),
                Some(Family::Upscale),
            ]
        );
    }

    #[gpui::test]
    fn choosing_object_removal_opens_its_dialog_and_adds_nothing(cx: &mut TestAppContext) {
        let cx = shell(cx);
        click_on("add-enhancement", cx);
        click_on(item(0), cx);

        assert!(menu(cx).is_none(), "choosing left the menu open");
        assert!(crate::app::test_removal_dialog(cx).is_some(), "the Object Removal dialog did not open");
        assert_eq!(list(cx), [], "choosing Object Removal added an entry");
    }

    #[gpui::test]
    fn object_removal_is_unavailable_while_the_image_carries_a_mask(cx: &mut TestAppContext) {
        let cx = shell(cx);
        let mut mask = opai::Mask::new(1600, 1200);
        mask.coverage_mut().put_pixel(10, 10, image::Luma([255]));
        cx.update(|_, cx| crate::removal::store::set(Path::new("/photos/a.jpg"), mask, cx));
        cx.run_until_parked();
        click_on("add-enhancement", cx);

        click_on(item(0), cx);

        assert!(menu(cx).is_some(), "an unavailable Object Removal responded");
        assert!(crate::app::test_removal_dialog(cx).is_none());
    }

    #[gpui::test]
    fn choosing_upscale_adds_one_row_and_closes_the_menu(cx: &mut TestAppContext) {
        let cx = shell(cx);
        click_on("add-enhancement", cx);

        click_on(item(7), cx);

        assert!(menu(cx).is_none(), "choosing left the menu open");
        assert_eq!(list(cx), [Family::Upscale]);
        // One row drawn, and it is the upscale's: the rows are selected by their family's menu index.
        assert!(cx.debug_bounds("enhancement-row-6").is_some(), "the upscale's row is not drawn");
        assert!((0..6).all(|index| cx.debug_bounds(item_row(index)).is_none()), "another row is drawn");
        assert!(cx.debug_bounds("row-options").is_none(), "choosing opened the options");
    }

    #[gpui::test]
    fn choosing_an_entry_sends_that_the_user_added_it_and_an_unavailable_one_sends_nothing(cx: &mut TestAppContext) {
        let cx = shell(cx);
        let recording = crate::test_log::Recording::start();
        click_on("add-enhancement", cx);
        click_on(item(7), cx);
        click_on("add-enhancement", cx);
        click_on(item(7), cx);

        let sent = recording.recorded().sent("enhancement_added");
        let [added] = sent.as_slice() else { panic!("{sent:#?}") };
        assert_eq!((added.field("family"), added.field("source")), (Some("upscale"), Some("manual")));
    }

    #[gpui::test]
    fn an_entry_already_added_cannot_be_chosen(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add(Family::Upscale, cx);
        click_on("add-enhancement", cx);

        click_on(item(7), cx);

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
        // Denoise already added: the first Down lands on Object Removal, the second on Face Recovery.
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

        cx.simulate_keystrokes("down down enter");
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
