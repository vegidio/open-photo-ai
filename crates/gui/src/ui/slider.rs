//! `gui_tauri`'s `components/ui/slider.tsx`, in raw GPUI: an `h-1.5 muted` track with a `primary` range, and a
//! `size-4` white thumb with a `primary` border. Kit's slider paints its own proportions.
//!
//! Drawn from a value in a range, with no dragging yet: the only slider so far is the zoom, which is disabled until an
//! image is open, and dragging arrives with the zoom itself.

use std::ops::RangeInclusive;

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::DISABLED_OPACITY;

/// `h-1.5`.
const TRACK_HEIGHT: Pixels = px(6.0);
/// `size-4`.
const THUMB: Pixels = px(16.0);

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    range: RangeInclusive<f32>,
    disabled: bool,
    label: Option<SharedString>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f32, range: RangeInclusive<f32>) -> Self {
        Self { id: id.into(), value, range, disabled: false, label: None }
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

    /// Where `value` sits in the range, from 0 at the start to 1 at the end, clamped.
    fn fraction(&self) -> f32 {
        let (min, max) = (*self.range.start(), *self.range.end());
        if max <= min {
            return 0.0;
        }
        ((self.value - min) / (max - min)).clamp(0.0, 1.0)
    }
}

impl RenderOnce for Slider {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let fraction = self.fraction();

        div()
            .id(self.id)
            .role(accesskit::Role::Slider)
            .aria_numeric_value(f64::from(self.value))
            .aria_min_numeric_value(f64::from(*self.range.start()))
            .aria_max_numeric_value(f64::from(*self.range.end()))
            .when_some(self.label, |this, label| this.aria_label(label))
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(THUMB)
            .when(self.disabled, |this| this.opacity(DISABLED_OPACITY))
            // The range fills the fraction of the whole track.
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(TRACK_HEIGHT)
                    .rounded_full()
                    .overflow_hidden()
                    .bg(theme.muted)
                    .child(div().absolute().top_0().left_0().h_full().w(relative(fraction)).bg(theme.primary)),
            )
            // The thumb stays inside the track, as Radix keeps it: its left edge travels the track's width less its
            // own, so it is flush with the start at the minimum and with the end at the maximum.
            .child(
                div().absolute().top_0().bottom_0().left_0().right(THUMB).child(
                    div()
                        .debug_selector(|| "slider-thumb".into())
                        .absolute()
                        .top_0()
                        .left(relative(fraction))
                        .size(THUMB)
                        .rounded_full()
                        .border_1()
                        .border_color(theme.primary)
                        .bg(white())
                        .shadow_sm(),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window, div, px};

    use super::Slider;

    struct Harness(f32);

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(116.0)).child(Slider::new("slider", self.0, 1.0..=8.0).disabled(true))
        }
    }

    /// The thumb's left edge for `value`, in a 116px slider whose thumb can travel 100px.
    fn thumb_left(value: f32, cx: &mut TestAppContext) -> f32 {
        cx.update(crate::ui::test_init);
        let (_, cx) = cx.add_window_view(move |_, _| Harness(value));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("slider-thumb").expect("the thumb is drawn");
        assert_eq!(bounds.size.width, px(16.0));
        f32::from(bounds.origin.x)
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
}
