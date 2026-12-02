//! `gui_tauri`'s `components/ui/slider.tsx`, on Kit's base `Slider` > `SliderTrack` > `SliderIndicator` and
//! `SliderThumb`: an `h-1.5 muted` track with a `primary` range, and a `size-4` white thumb with a `primary` border.
//! Kit's styled slider paints its own proportions.
//!
//! The value lives in a `SliderState` the caller owns, so it survives renders and a drag can move it; a caller hears of
//! each change through the state's `SliderEvent::Change`. The primitives bring the role, the value range, the pointer
//! drag and the arrow keys; the parts are styled here.
//!
//! **Keyboard focus is the caller's to give.** With a handle ([`Slider::focus`]), which the caller creates as a tab
//! stop, the slider takes Tab, the arrow keys step it, and the thumb draws the reference's `focus-visible:ring-4
//! ring-ring/50` while the focus came from the keyboard. Without one it is not a tab stop: the zoom's case, which is
//! disabled until an image is open and gains its handle, the thumb's `hover:ring-4` and its value bubble with the zoom
//! itself.
//!
//! The track is `muted` unless the caller names another ([`Slider::track`]): the Settings dialog's Export page draws it
//! on `input`, where `muted` all but vanishes on the card.

use gpui_kit::base::slider::SliderState;
use gpui_kit::base::{Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{DISABLED_OPACITY, keyboard_focused};

/// `h-1.5`.
const TRACK_HEIGHT: Pixels = px(6.0);
/// `size-4`.
const THUMB: Pixels = px(16.0);
/// The thumb's `ring-4`.
const RING: Pixels = px(4.0);

#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    disabled: bool,
    label: Option<SharedString>,
    track: Option<Hsla>,
    focus: Option<FocusHandle>,
}

impl Slider {
    /// A slider drawing, and dragging, the value in `state`.
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self { state: state.clone(), disabled: false, label: None, track: None, focus: None }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The name announced for the slider: the reference's `thumbLabel`.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The colour of the track behind the range, in place of `muted`.
    pub fn track(mut self, color: impl Into<Hsla>) -> Self {
        self.track = Some(color.into());
        self
    }

    /// Makes the slider focusable with `focus`: the arrow keys then step it while it has focus. The caller creates the
    /// handle as a tab stop (`cx.focus_handle().tab_stop(true)`) for Tab to reach it.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        // Where the value sits in the range, from 0 at the start to 1 at the end.
        let fraction = self.state.read(cx).percentage().end;
        let disabled = self.disabled;
        let ring = !disabled && self.focus.as_ref().is_some_and(|focus| keyboard_focused(focus, window));
        let track = self.track.unwrap_or(theme.muted);
        let ring_color = theme.ring.opacity(0.5);

        BaseSlider::new(&self.state)
            .disabled(disabled)
            .when_some(self.focus.filter(|_| !disabled), |this, focus| this.track_focus(&focus))
            .when_some(self.label, |this, label| this.accessibility_label(label))
            .flex()
            .items_center()
            .w_full()
            .h(THUMB)
            .when(disabled, |this| this.opacity(DISABLED_OPACITY))
            // The whole 16px row takes a press, as Radix's root does; the visible track is the 6px bar in it, whose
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
                            .child(div().absolute().top_0().left_0().h_full().w(relative(fraction)).bg(theme.primary)),
                    )
                    // The thumb stays inside the track, as Radix keeps it: its left edge travels the track's width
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
                                .border_1()
                                .border_color(theme.primary)
                                .bg(white())
                                .shadow_sm()
                                // The ring is a 4px spread beneath `shadow-sm`'s two layers, which it replaces, so
                                // those are restated with it.
                                .when(ring, |this| {
                                    this.shadow(vec![
                                        BoxShadow::new(px(0.0), px(0.0), ring_color).spread_radius(RING),
                                        BoxShadow::new(px(0.0), px(1.0), hsla(0.0, 0.0, 0.0, 0.1)).blur_radius(px(3.0)),
                                        BoxShadow::new(px(0.0), px(1.0), hsla(0.0, 0.0, 0.0, 0.1))
                                            .blur_radius(px(2.0))
                                            .spread_radius(px(-1.0)),
                                    ])
                                }),
                        ),
                    ),
            )
    }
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
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let slider = Slider::new(&self.state).disabled(self.disabled);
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
            move |_, _| Harness { state, disabled, focus: None }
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
            move |_, cx| Harness { state, disabled: false, focus: focusable.then(|| cx.focus_handle().tab_stop(true)) }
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
}
