//! `gui_tauri`'s `components/ui/progress.tsx`, on Kit's base `Progress`: Kit's styled progress bar has a fixed height,
//! and the reference's is set per use (`h-1` for a setup row, `h-1.5` for the overall bar). The primitive brings the
//! `ProgressIndicator` role and its 0-100 value; the track and the indicator are drawn here.
//!
//! The reference's indicator is a full-width bar translated left inside a `rounded-full overflow-hidden` track, so its
//! left end follows the track's rounding and its right edge is square. GPUI clips to rectangles, so the indicator is
//! drawn at `value` of the track's width with that rounding on its own corners. Radix's `transition-all` is not
//! reproduced: a report moves the width directly, and at download rates the steps are a few pixels.
//!
//! The indicator is a `div`, not Kit's `ProgressIndicator`: that part is an unstyled `div` with no behaviour of its own,
//! and it cannot carry the debug selector the tests measure it by.

use std::rc::Rc;

use gpui_kit::base::Progress as BaseProgress;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// A horizontal progress bar filling its parent's width.
#[derive(IntoElement)]
pub struct Progress {
    id: ElementId,
    value: f32,
    height: Pixels,
    /// The corners' radius, or `None` for a pill.
    radius: Option<Pixels>,
    selector: Option<Rc<dyn Fn() -> String>>,
}

impl Progress {
    /// A bar at `value`, in `0..=1`, clamped, on a `secondary` track - the one every use in the reference sets. 8px tall
    /// unless set, as shadcn's default is.
    pub fn new(id: impl Into<ElementId>, value: f64) -> Self {
        Self {
            id: id.into(),
            value: value.clamp(0.0, 1.0) as f32,
            height: px(8.0),
            radius: None,
            selector: None,
        }
    }

    /// Rounds the track's corners, and the indicator's left ones (and right ones once full), by `radius` rather than
    /// into a pill: the canvas's progress chip is `rounded-lg`.
    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = Some(radius);
        self
    }

    /// The track's height.
    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    /// Names the track `<selector>` and the indicator `<selector>-indicator` for a test's `debug_bounds`. Lazy, like
    /// GPUI's own `debug_selector`, so a release frame formats nothing.
    pub fn debug_selector(mut self, selector: impl Fn() -> String + 'static) -> Self {
        self.selector = Some(Rc::new(selector));
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx)
    }
}

impl Progress {
    /// The primitive with its track and indicator, which a test reads the accessibility node of.
    fn build(self, cx: &App) -> BaseProgress {
        let theme = cx.theme();
        let indicator = self.selector.clone();
        let full = self.value >= 1.0;

        BaseProgress::new(self.id)
            .value(self.value * 100.0)
            .when_some(self.selector, |this, selector| this.debug_selector(move || selector()))
            .relative()
            .w_full()
            .flex_none()
            .h(self.height)
            .map(|this| match self.radius {
                Some(radius) => this.rounded(radius),
                None => this.rounded_full(),
            })
            .overflow_hidden()
            .bg(theme.secondary)
            .child(
                div()
                    .when_some(indicator, |this, selector| {
                        this.debug_selector(move || format!("{}-indicator", selector()))
                    })
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(relative(self.value))
                    .map(|this| match self.radius {
                        Some(radius) => this
                            .rounded_tl(radius)
                            .rounded_bl(radius)
                            .when(full, |this| this.rounded_tr(radius).rounded_br(radius)),
                        None => this.rounded_l_full().when(full, |this| this.rounded_r_full()),
                    })
                    .bg(theme.primary),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{
        Context, Element, IntoElement, ParentElement, Render, RenderOnce, Role, Styled, TestAppContext, Window,
        accesskit, div, px, size,
    };

    use super::Progress;

    struct Harness(f64);

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(200.0))
                .child(Progress::new("bar", self.0).height(px(4.0)).debug_selector(|| "bar".into()))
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

    #[gpui::test]
    fn the_bar_is_a_progress_indicator_with_its_value_in_percent(cx: &mut TestAppContext) {
        cx.update(crate::ui::test_init);
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let element = Progress::new("bar", 0.25).build(cx).render(window, cx).into_element();
            assert_eq!(element.a11y_role(), Some(Role::ProgressIndicator));

            let mut node = accesskit::Node::new(Role::ProgressIndicator);
            element.write_a11y_info(&mut node);
            assert_eq!(node.numeric_value(), Some(25.0));
            assert_eq!(node.min_numeric_value(), Some(0.0));
            assert_eq!(node.max_numeric_value(), Some(100.0));
        });
    }
}
