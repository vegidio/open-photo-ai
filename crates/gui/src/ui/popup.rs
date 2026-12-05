//! The pieces every hand-built popover in this crate shares: the file menu, the Add enhancement menu and an enhancement
//! row's options panel. Kit's base [`PopoverState`] owns the open state, focus capture and restoration; these are the
//! parts each popover otherwise wrote out again around it: its trigger measured into state, the toggle a press on its
//! own trigger needs, its surface's dismissal and look, a menu's keys and highlight, and placement to the left of a box.

use gpui_kit::base::actions::{Cancel, Confirm, SelectDown, SelectUp};
use gpui_kit::base::{Align, POPUP_PRIORITY, Placement, PopoverState, Positioner};
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

/// Installs a menu's keys in `context`: Escape dismisses it, the arrows move the highlight, Enter and Space choose.
pub fn bind_menu_keys(context: &'static str, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, Some(context)),
        KeyBinding::new("up", SelectUp, Some(context)),
        KeyBinding::new("down", SelectDown, Some(context)),
        KeyBinding::new("enter", Confirm { secondary: false }, Some(context)),
        KeyBinding::new("space", Confirm { secondary: false }, Some(context)),
    ]);
}

/// Closes the popover `popover` holds.
pub fn dismiss(popover: &Entity<PopoverState>, window: &mut Window, cx: &mut App) {
    popover.update(cx, |popover, cx| popover.dismiss(window, cx));
}

/// A press on the trigger of `popover`: closes it where it was open, and answers whether the caller should open it.
/// `was_open` is whether it was open when the trigger was drawn: a press on the trigger of an open popover has already
/// dismissed it as a press outside the surface, and must not reopen it.
pub fn toggle(popover: &Entity<PopoverState>, was_open: bool, window: &mut Window, cx: &mut App) -> bool {
    if popover.read(cx).is_open() != was_open {
        return false;
    }
    if was_open {
        dismiss(popover, window, cx);
    }
    !was_open
}

/// An invisible canvas over the whole of its parent, writing where the parent was laid out into the `bounds` of
/// `state`: what a popover is placed from.
pub fn measure<S: 'static>(state: Entity<S>, bounds: fn(&mut S) -> &mut Bounds<Pixels>) -> impl IntoElement {
    measure_outset(state, bounds, px(0.0))
}

/// [`measure`], reaching `outset` past each edge of the parent: its border, for a parent with one, since an absolute
/// child's insets are measured inside the border.
pub fn measure_outset<S: 'static>(
    state: Entity<S>,
    bounds: fn(&mut S) -> &mut Bounds<Pixels>,
    outset: Pixels,
) -> impl IntoElement {
    canvas(
        move |laid_out, _, cx| {
            state.update(cx, |state, _| {
                let bounds = bounds(state);
                if *bounds != laid_out {
                    *bounds = laid_out;
                }
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top(-outset)
    .left(-outset)
    .right(-outset)
    .bottom(-outset)
}

/// A menu's rule between groups: a 1px `border` line with 4px above and below, out over the menu's 4px padding.
pub fn separator(cx: &App) -> Div {
    div().flex_none().h(px(1.0)).my_1().mx(-px(4.0)).bg(cx.theme().border)
}

/// Moves the highlight `highlighted` picks out of `state` to `index`, or clears it, redrawing only on a change.
pub fn highlight<S: 'static>(
    state: &Entity<S>,
    highlighted: fn(&mut S) -> &mut Option<usize>,
    index: Option<usize>,
    cx: &mut App,
) {
    state.update(cx, |state, cx| {
        let highlighted = highlighted(state);
        if *highlighted != index {
            *highlighted = index;
            cx.notify();
        }
    });
}

/// A menu item's hover handler: the pointer entering item `index` highlights it, and leaving it clears the highlight
/// where it is still on it.
pub fn hover_highlight<S: 'static>(
    state: Entity<S>,
    highlighted: fn(&mut S) -> &mut Option<usize>,
    index: usize,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |hovered, _, cx| {
        if *hovered {
            highlight(&state, highlighted, Some(index), cx);
        } else if state.update(cx, |state, _| *highlighted(state)) == Some(index) {
            highlight(&state, highlighted, None, cx);
        }
    }
}

/// A popover's surface, `id`, holding the focus of `popover` in the key `context`: Escape and a press anywhere outside
/// it dismiss it, a press on its trigger included. It is drawn on `popover` with a 1px `border` and a medium shadow, at
/// `radius`.
pub fn surface(
    id: impl Into<ElementId>,
    popover: &Entity<PopoverState>,
    context: &'static str,
    radius: Pixels,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    div()
        .id(id)
        .track_focus(&popover.focus_handle(cx))
        .key_context(context)
        .on_action({
            let popover = popover.clone();
            move |_: &Cancel, window, cx| dismiss(&popover, window, cx)
        })
        .on_mouse_down_out({
            let popover = popover.clone();
            move |_, window, cx| dismiss(&popover, window, cx)
        })
        .flex()
        .flex_col()
        .rounded(radius)
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .shadow_md()
}

/// `surface` placed to the left of `trigger`, `offset` clear of it, its top edge `walk_down` down the trigger: Kit's
/// positioner has no cross-axis offset of its own, so the trigger's bounds are walked down instead. It keeps no margin
/// from the window's edge: the popover may reach it, and no further.
pub fn beside_left(trigger: Bounds<Pixels>, walk_down: Pixels, offset: Pixels, surface: impl IntoElement) -> Deferred {
    let anchor = Bounds { origin: point(trigger.origin.x, trigger.origin.y + walk_down), size: trigger.size };
    deferred(
        Positioner::side(anchor)
            .placement(Placement::Left)
            .align(Align::Start)
            .offset(offset)
            .margin(px(0.0))
            .occlude()
            .child(surface),
    )
    .with_priority(POPUP_PRIORITY)
}
