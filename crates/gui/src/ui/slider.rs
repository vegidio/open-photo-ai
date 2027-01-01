//! The application's slider, on Kit's base `Slider` > `SliderTrack` > `SliderIndicator` and `SliderThumb`: a 6px `muted`
//! track with a `primary` range, and a 16px white thumb with a `primary` border.
//! Kit's styled slider paints its own proportions.
//!
//! The value lives in a `SliderState` the caller owns, so it survives renders and a drag can move it; a caller hears of
//! each change through the state's `SliderEvent::Change`. The primitives bring the role, the value range, the pointer
//! drag and the arrow keys; the parts are styled here.
//!
//! **Keyboard focus is the caller's to give.** With a handle ([`Slider::focus`]), which the caller creates as a tab
//! stop, the slider takes Tab, the arrow keys step it, and the thumb draws a 4px ring in `ring` at 50% while the focus
//! came from the keyboard. Without one it is not a tab stop. An enabled thumb also draws that ring under the pointer.
//!
//! **The value bubble is opt-in** ([`Slider::value_label`]): the drawer's zoom is the one slider that prints its value
//! nowhere else. The tooltip's bubble and arrow, 6px above the thumb (clear of the ring), while the pointer rests on the
//! thumb, through a drag, and after a key moved it while it has focus; never while the slider is disabled.
//!
//! The track is `muted` unless the caller names another ([`Slider::track`]): the Settings dialog's Export page draws it
//! on `input`, where `muted` all but vanishes on the card.
//!
//! The `primary` range fills the track from its start to the thumb unless the caller turns it off ([`Slider::fill`]):
//! a bare track about a neutral value, where a fill would read as "this much of a
//! quantity".

use gpui_kit::base::slider::SliderState;
use gpui_kit::base::{POPUP_PRIORITY, Placement, Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{DISABLED_OPACITY, keyboard_focused, ring_shadow, tooltip};

/// The slider's key context. It binds no key: the base slider reads the arrows itself, and the context is how the shell
/// knows, after a press, that the keys are the slider's and leaves it the focus.
const CONTEXT: &str = "Slider";
/// The track's height.
const TRACK_HEIGHT: Pixels = px(6.0);
/// The thumb's side.
const THUMB: Pixels = px(16.0);
/// The thumb's ring's width.
const RING: Pixels = px(4.0);
/// The thumb's `border`, inside which its children are placed.
const THUMB_BORDER: Pixels = px(1.0);
/// How far above the thumb the value bubble's arrow box ends: `sideOffset={6}`.
const BUBBLE_OFFSET: Pixels = px(6.0);

/// What the pointer and the keys are doing to one slider, which the value bubble and the hover ring are drawn from.
/// Kept per slider state, across frames, since Kit's state keeps its own drag private.
#[derive(Debug, Clone, Copy, Default)]
struct Pointer {
    /// The pointer is resting on the thumb.
    hovered: bool,
    /// A press on the slider has not been released yet, wherever the pointer went.
    dragging: bool,
    /// A key has moved the slider since it took focus.
    adjusting: bool,
}

/// How a value reads in the bubble.
type ValueLabel = Box<dyn Fn(f32) -> SharedString>;

#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    disabled: bool,
    label: Option<SharedString>,
    track: Option<Hsla>,
    fill: bool,
    focus: Option<FocusHandle>,
    value_label: Option<ValueLabel>,
}

impl Slider {
    /// A slider drawing, and dragging, the value in `state`.
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self {
            state: state.clone(),
            disabled: false,
            label: None,
            track: None,
            fill: true,
            focus: None,
            value_label: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The name announced for the slider.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The colour of the track behind the range, in place of `muted`.
    pub fn track(mut self, color: impl Into<Hsla>) -> Self {
        self.track = Some(color.into());
        self
    }

    /// Whether the `primary` range is drawn from the start to the thumb, which it is by default. Without it only the
    /// track is drawn.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// Makes the slider focusable with `focus`: the arrow keys then step it while it has focus. The caller creates the
    /// handle as a tab stop (`cx.focus_handle().tab_stop(true)`) for Tab to reach it.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Shows the value above the thumb, read through `label`, while it is hovered, dragged or moved by a key.
    pub fn value_label(mut self, label: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.value_label = Some(Box::new(label));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Where the value sits in the range, from 0 at the start to 1 at the end.
        let fraction = self.state.read(cx).percentage().end;
        let value = self.state.read(cx).value().end();
        let disabled = self.disabled;
        let id = self.state.entity_id().as_u64();
        let pointer = window
            .use_keyed_state(ElementId::NamedInteger("ui-slider-pointer".into(), id), cx, |_, _| Pointer::default());
        let focused = self.focus.as_ref().is_some_and(|focus| focus.is_focused(window));
        // A key's adjustment lasts while the focus does, and is cleared on blur. Not notified: nothing drawn changes,
        // since the bubble already reads the focus.
        if !focused && pointer.read(cx).adjusting {
            pointer.update(cx, |pointer, _| pointer.adjusting = false);
        }
        let now = *pointer.read(cx);
        let ring =
            !disabled && (now.hovered || self.focus.as_ref().is_some_and(|focus| keyboard_focused(focus, window)));
        let bubble = self
            .value_label
            .filter(|_| !disabled && (now.hovered || now.dragging || (now.adjusting && focused)))
            .map(|label| label(value));
        // The thumb of a named slider also answers to `slider-thumb:<name>`, so a test can tell it from another slider's.
        // Formatted lazily, as GPUI's own `debug_selector` is, so a release frame formats nothing.
        let thumb_label = self.label.clone();
        let theme = cx.theme();
        let track = self.track.unwrap_or(theme.muted);
        let ring_color = theme.ring.opacity(0.5);
        // Heard on every release in the window, inside the slider or out, so it draws only when a drag ends.
        let release = || {
            window.listener_for(&pointer, |pointer: &mut Pointer, _: &MouseUpEvent, _, cx| {
                if pointer.dragging {
                    pointer.dragging = false;
                    cx.notify();
                }
            })
        };
        // A press anywhere on the slider gives it the keyboard. Taken here because the thumb stops its press from
        // reaching the base slider, which would otherwise take focus.
        let press_focus = self.focus.clone();
        let press = window.listener_for(&pointer, move |pointer: &mut Pointer, _: &MouseDownEvent, window, cx| {
            if let Some(focus) = &press_focus {
                focus.focus(window, cx);
            }
            pointer.dragging = true;
            pointer.adjusting = false;
            cx.notify();
        });
        let key = window.listener_for(&pointer, |pointer: &mut Pointer, _: &KeyDownEvent, _, cx| {
            if !pointer.adjusting {
                pointer.adjusting = true;
                cx.notify();
            }
        });
        let hover = window.listener_for(&pointer, |pointer: &mut Pointer, hovered: &bool, _, cx| {
            if pointer.hovered != *hovered {
                pointer.hovered = *hovered;
                cx.notify();
            }
        });

        // Kit's slider takes no listeners of its own, so a box around it hears the press, the release and the keys: a
        // capture, since the thumb stops a press on it from bubbling, and an ancestor of the focused slider for keys.
        let base = BaseSlider::new(&self.state)
            .disabled(disabled)
            .when_some(self.focus.filter(|_| !disabled), |this, focus| this.track_focus(&focus))
            .when_some(self.label, |this, label| this.accessibility_label(label))
            .flex()
            .items_center()
            .w_full()
            .h(THUMB)
            .when(disabled, |this| this.opacity(DISABLED_OPACITY))
            // The whole 16px row takes a press; the visible track is the 6px bar in it, whose
            // width is what a pointer position is measured against.
            .child(
                SliderTrack::new(&self.state)
                    .disabled(disabled)
                    .relative()
                    .flex()
                    .items_center()
                    .size_full()
                    .child(
                        SliderIndicator::new(&self.state)
                            .relative()
                            .w_full()
                            .h(TRACK_HEIGHT)
                            .rounded_full()
                            .overflow_hidden()
                            .bg(track)
                            .when(self.fill, |this| {
                                this.child(
                                    div()
                                        .debug_selector(|| "slider-range".into())
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .h_full()
                                        .w(relative(fraction))
                                        // The track's `overflow_hidden` clips to its rectangle, not its rounded
                                        // corners, so the fill rounds its own start. Its end is under the thumb.
                                        .rounded_l_full()
                                        .bg(theme.primary),
                                )
                            }),
                    )
                    // The thumb stays inside the track: its left edge travels the track's width
                    // less its own, so it is flush with the start at the minimum and with the end at the maximum.
                    .child(
                        div().absolute().top_0().bottom_0().left_0().right(THUMB).child(
                            SliderThumb::new(&self.state)
                                .disabled(disabled)
                                .debug_selector(|| "slider-thumb".into())
                                .absolute()
                                .top_0()
                                .left(relative(fraction))
                                .size(THUMB)
                                .rounded_full()
                                .border(THUMB_BORDER)
                                .border_color(theme.primary)
                                .bg(white())
                                .shadow_sm()
                                .when(ring, |this| ring_shadow(this, RING, ring_color))
                                .when(!disabled, |this| this.on_hover(hover))
                                .when_some(thumb_label, |this, label| {
                                    this.child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .debug_selector(move || format!("slider-thumb:{label}")),
                                    )
                                })
                                .when_some(bubble, |this, text| this.child(value_bubble(text, cx))),
                        ),
                    ),
            );

        div()
            .w_full()
            .key_context(CONTEXT)
            .when(!disabled, |this| {
                this.capture_any_mouse_down(press)
                    .capture_key_down(key)
                    .on_mouse_up(MouseButton::Left, release())
                    .on_mouse_up_out(MouseButton::Left, release())
            })
            .child(base)
    }
}

/// The value bubble over a thumb: the tooltip's bubble reading `text` over its arrow, centred on the thumb with the
/// arrow box's foot [`BUBBLE_OFFSET`] above it. Deferred, so it is drawn over whatever is laid out after the slider.
fn value_bubble(text: SharedString, cx: &App) -> impl IntoElement {
    deferred(
        // A zero-width column on the thumb's centre line: a wider child overflows both sides equally. Placed from inside
        // the thumb's border, as an absolute child is.
        div()
            .absolute()
            .left(THUMB / 2.0 - THUMB_BORDER)
            .bottom(THUMB + BUBBLE_OFFSET - THUMB_BORDER)
            .w(px(0.0))
            .flex()
            .flex_col()
            .items_center()
            .child(
                tooltip::bubble(div(), cx).debug_selector(|| "slider-bubble".into()).child(
                    div()
                        .debug_selector({
                            let text = text.clone();
                            move || format!("slider-bubble:{text}")
                        })
                        .child(text),
                ),
            )
            .child(tooltip::arrow(Placement::Top, cx)),
    )
    // Kit's priority for what must appear above a dialog: a slider inside one (the Crop/Rotate dialog's fine rotation)
    // would otherwise have its bubble painted under the card, which Kit's dialog defers at `10 + layer`.
    .with_priority(POPUP_PRIORITY)
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::base::slider::SliderState;
    use gpui_kit::{
        AppContext, Context, Entity, FocusHandle, IntoElement, Modifiers, MouseButton, ParentElement, Render, Styled,
        TestAppContext, VisualTestContext, Window, div, point, px,
    };

    use super::Slider;

    struct Harness {
        state: Entity<SliderState>,
        disabled: bool,
        focus: Option<FocusHandle>,
        bubble: bool,
        fill: bool,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let slider = Slider::new(&self.state).disabled(self.disabled).fill(self.fill);
            let slider = if self.bubble { slider.value_label(|value| format!("{value:.1}x").into()) } else { slider };
            let slider = match &self.focus {
                Some(focus) => slider.focus(focus),
                None => slider,
            };
            div().w(px(116.0)).child(slider)
        }
    }

    /// A 116px slider over `1..=8` at `value`, in steps of 0.1 as the zoom's are: its thumb can travel 100px.
    fn harness(value: f32, disabled: bool, cx: &mut TestAppContext) -> (Entity<SliderState>, &mut VisualTestContext) {
        cx.update(crate::ui::test_init);
        let state = cx.new(|_| SliderState::new().min(1.0).max(8.0).step(0.1).default_value(value));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, _| Harness { state, disabled, focus: None, bubble: false, fill: true }
        });
        cx.run_until_parked();
        (state, cx)
    }

    /// The thumb's left edge for `value`.
    fn thumb_left(value: f32, cx: &mut TestAppContext) -> f32 {
        let (_, cx) = harness(value, true, cx);
        let bounds = cx.debug_bounds("slider-thumb").expect("the thumb is drawn");
        assert_eq!(bounds.size.width, px(16.0));
        f32::from(bounds.origin.x)
    }

    /// Presses the track a quarter of the way along, drags to three quarters and lets go; the value afterwards.
    fn drag(disabled: bool, cx: &mut TestAppContext) -> f32 {
        let (state, cx) = harness(1.0, disabled, cx);
        let (from, to) = (point(px(29.0), px(8.0)), point(px(87.0), px(8.0)));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.update(|_, cx| state.read(cx).value().end())
    }

    #[gpui::test]
    fn the_thumb_is_at_the_start_for_the_minimum(cx: &mut TestAppContext) {
        assert_eq!(thumb_left(1.0, cx), 0.0);
    }

    #[gpui::test]
    fn the_thumb_is_in_the_middle_for_the_midpoint(cx: &mut TestAppContext) {
        assert_eq!(thumb_left(4.5, cx), 50.0);
    }

    #[gpui::test]
    fn the_thumb_is_at_the_end_for_the_maximum(cx: &mut TestAppContext) {
        assert_eq!(thumb_left(8.0, cx), 100.0);
    }

    #[gpui::test]
    fn a_drag_moves_an_enabled_slider(cx: &mut TestAppContext) {
        assert_ne!(drag(false, cx), 1.0);
    }

    #[gpui::test]
    fn a_disabled_slider_ignores_a_drag(cx: &mut TestAppContext) {
        assert_eq!(drag(true, cx), 1.0);
    }

    /// A 116px slider over `1..=100` at 50 in steps of 1, as an export quality's, focusable when `focusable`.
    fn quality(focusable: bool, cx: &mut TestAppContext) -> (Entity<SliderState>, &mut VisualTestContext) {
        cx.update(crate::ui::test_init);
        let state = cx.new(|_| SliderState::new().min(1.0).max(100.0).step(1.0).default_value(50.0));
        let (_, cx) = cx.add_window_view({
            let state = state.clone();
            move |_, cx| Harness {
                state,
                disabled: false,
                focus: focusable.then(|| cx.focus_handle().tab_stop(true)),
                bubble: false,
                fill: true,
            }
        });
        cx.run_until_parked();
        (state, cx)
    }

    #[gpui::test]
    fn with_a_focus_handle_tab_reaches_the_slider_and_the_right_arrow_steps_it(cx: &mut TestAppContext) {
        let (state, cx) = quality(true, cx);

        crate::ui::test_tab(cx);
        assert!(cx.update(|window, cx| window.focused(cx).is_some()), "Tab did not reach the slider");
        crate::ui::test_press("right", cx);

        assert_eq!(cx.update(|_, cx| state.read(cx).value().end()), 51.0);
    }

    #[gpui::test]
    fn without_a_focus_handle_the_slider_is_not_a_tab_stop(cx: &mut TestAppContext) {
        let (state, cx) = quality(false, cx);

        crate::ui::assert_tab_skips(cx);
        crate::ui::test_press("right", cx);

        assert_eq!(cx.update(|_, cx| state.read(cx).value().end()), 50.0);
    }

    /// A 116px slider over `1..=8` at 1, with or without its value bubble.
    fn with_bubble(bubble: bool, cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(crate::ui::test_init);
        let state = cx.new(|_| SliderState::new().min(1.0).max(8.0).step(0.1).default_value(1.0));
        let (_, cx) =
            cx.add_window_view(move |_, _| Harness { state, disabled: false, focus: None, bubble, fill: true });
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    fn the_bubble_stays_up_through_a_drag_and_reads_the_value(cx: &mut TestAppContext) {
        let cx = with_bubble(true, cx);
        let thumb = cx.debug_bounds("slider-thumb").expect("the thumb is drawn").center();
        let to = point(thumb.x + px(50.0), thumb.y);

        cx.simulate_mouse_down(thumb, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(thumb.x + px(10.0), thumb.y), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        // The pointer has left the thumb behind it: the drag keeps the bubble up, reading the value dragged to.
        assert!(cx.debug_bounds("slider-bubble:4.5x").is_some(), "the bubble does not follow the drag");

        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(px(200.0), px(150.0)), None, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("slider-bubble").is_none(), "the bubble outlived the drag");
    }

    #[gpui::test]
    fn a_slider_without_a_value_label_shows_no_bubble(cx: &mut TestAppContext) {
        let cx = with_bubble(false, cx);
        let thumb = cx.debug_bounds("slider-thumb").expect("the thumb is drawn").center();

        cx.simulate_mouse_move(thumb, None, Modifiers::default());
        cx.run_until_parked();

        assert!(cx.debug_bounds("slider-bubble").is_none());
    }

    /// A 116px slider over `1..=8` at 4.5, with or without its range fill.
    fn filled(fill: bool, cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(crate::ui::test_init);
        let state = cx.new(|_| SliderState::new().min(1.0).max(8.0).step(0.1).default_value(4.5));
        let (_, cx) =
            cx.add_window_view(move |_, _| Harness { state, disabled: false, focus: None, bubble: false, fill });
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    fn the_range_is_filled_by_default(cx: &mut TestAppContext) {
        let cx = filled(true, cx);
        let range = cx.debug_bounds("slider-range").expect("the range is not drawn");
        assert_eq!(range.size.width, px(58.0));

        // Its start is as round as the track's, and its end, under the thumb, is square.
        let corners = cx.update(|window, _| {
            let scaled = range.scale(window.scale_factor());
            window
                .painted_quads()
                .into_iter()
                // The last paint at the range's bounds: the test frame also holds an earlier, square copy of each
                // element (the track's and the thumb's too), which is not what the window shows.
                .rfind(|quad| quad.bounds == scaled)
                .expect("the range is not painted")
                .corner_radii
        });
        let half = f32::from(range.size.height) / 2.0;
        assert!(
            corners.top_left.0 >= half && corners.bottom_left.0 >= half,
            "the range's start is not round: {corners:?}"
        );
        assert_eq!((corners.top_right.0, corners.bottom_right.0), (0.0, 0.0), "the range's end is rounded");
    }

    #[gpui::test]
    fn without_its_fill_only_the_track_is_drawn(cx: &mut TestAppContext) {
        let cx = filled(false, cx);
        assert!(cx.debug_bounds("slider-range").is_none(), "the range is drawn");
        assert!(cx.debug_bounds("slider-thumb").is_some(), "the thumb is not drawn");
    }
}
