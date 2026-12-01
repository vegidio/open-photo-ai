//! `gui_tauri`'s `components/ui/progress.tsx`, in raw GPUI: Kit's progress bar has a fixed height, and the reference's
//! is set per use (`h-1` for a setup row, `h-1.5` for the overall bar).
//!
//! The reference's indicator is a full-width bar translated left inside a `rounded-full overflow-hidden` track, so its
//! left end follows the track's rounding and its right edge is square. GPUI clips to rectangles, so the indicator is
//! drawn at `value` of the track's width with that rounding on its own corners. Radix's `transition-all` is not
//! reproduced: a report moves the width directly, and at download rates the steps are a few pixels.

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// A horizontal progress bar filling its parent's width.
#[derive(IntoElement)]
pub struct Progress {
    value: f32,
    height: Pixels,
    track: Option<Hsla>,
    selector: Option<SharedString>,
}

impl Progress {
    /// A bar at `value`, in `0..=1`, clamped. 8px tall on `primary/20` unless set, as shadcn's default is.
    pub fn new(value: f64) -> Self {
        Self { value: value.clamp(0.0, 1.0) as f32, height: px(8.0), track: None, selector: None }
    }

    /// The track's height.
    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    /// The track's colour.
    pub fn track(mut self, color: Hsla) -> Self {
        self.track = Some(color);
        self
    }

    /// Names the track `<selector>` and the indicator `<selector>-indicator` for a test's `debug_bounds`.
    pub fn debug_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.selector = Some(selector.into());
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let track = self.track.unwrap_or(theme.primary.opacity(0.2));
        let indicator = self.selector.as_ref().map(|selector| format!("{selector}-indicator"));

        div()
            .when_some(self.selector, |this, selector| this.debug_selector(move || selector.to_string()))
            .relative()
            .w_full()
            .flex_none()
            .h(self.height)
            .rounded_full()
            .overflow_hidden()
            .bg(track)
            .child(
                div()
                    .when_some(indicator, |this, indicator| this.debug_selector(move || indicator))
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(relative(self.value))
                    .rounded_l_full()
                    .when(self.value >= 1.0, |this| this.rounded_r_full())
                    .bg(theme.primary),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window, div, px, size};

    use super::Progress;

    struct Harness(f64);

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(200.0)).child(Progress::new(self.0).height(px(4.0)).debug_selector("bar"))
        }
    }

    fn widths(value: f64, cx: &mut TestAppContext) -> (f32, f32) {
        cx.update(crate::ui::test_init);
        let (_, cx) = cx.add_window_view(move |_, _| Harness(value));
        cx.simulate_resize(size(px(400.0), px(100.0)));
        cx.run_until_parked();

        let track = cx.debug_bounds("bar").expect("the track is drawn");
        let indicator = cx.debug_bounds("bar-indicator").expect("the indicator is drawn");
        assert_eq!(track.size.height, px(4.0));
        assert_eq!(indicator.origin, track.origin);
        (f32::from(track.size.width), f32::from(indicator.size.width))
    }

    #[gpui::test]
    fn the_indicator_is_empty_at_zero(cx: &mut TestAppContext) {
        assert_eq!(widths(0.0, cx), (200.0, 0.0));
    }

    #[gpui::test]
    fn the_indicator_is_half_the_track_at_one_half(cx: &mut TestAppContext) {
        assert_eq!(widths(0.5, cx), (200.0, 100.0));
    }

    #[gpui::test]
    fn the_indicator_fills_the_track_at_one(cx: &mut TestAppContext) {
        assert_eq!(widths(1.0, cx), (200.0, 200.0));
    }
}
