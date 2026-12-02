//! The strip of open images along the bottom of the canvas: `gui_tauri`'s `features/drawer/Drawer.tsx` and
//! `DrawerHeader.tsx`.
//!
//! Drawn over the canvas's 48px bottom inset. Folded, only its header shows; the body, the unfold and the click-away
//! fold arrive with the drawer's own change.

use gpui_kit::base::slider::SliderState;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::theme::ActiveAppTheme;
use crate::ui::{
    Button, ButtonSize, ButtonVariant, Checkbox, DISABLED_OPACITY, Segment, SegmentedControl, Slider,
    vertical_separator,
};

/// The header's height, which the canvas is inset by permanently: `DRAWER_BLEEDING` in `lib/constants.ts`.
pub const DRAWER_BLEEDING: Pixels = px(48.0);

/// The body's height, which unfolding slides over the canvas: `DRAWER_HEIGHT` in `lib/constants.ts`.
pub const DRAWER_HEIGHT: Pixels = px(128.0);

/// The zoom's range: `ZOOM_MIN` and `ZOOM_MAX`.
const ZOOM: std::ops::RangeInclusive<f32> = 1.0..=8.0;

/// The zoom slider's `step={0.1}`.
const ZOOM_STEP: f32 = 0.1;

/// The three preview comparisons, in the order the design draws them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewMode {
    Full,
    Side,
    Split,
}

/// The folded drawer. It reads what is open from the window's [`Files`](crate::images::Files), so its owner only has
/// to redraw it when that changes.
#[derive(IntoElement)]
pub struct Drawer;

impl RenderOnce for Drawer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let has_image = crate::images::files::files(cx).read(cx).has_images();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(DRAWER_BLEEDING)
            .bg(cx.app_theme().card)
            .child(DrawerHeader { has_image })
    }
}

/// Which of the header's controls have their behaviour yet, each switched on by the change that brings it. A control
/// that is not live stays disabled with an image open; one that is live is available as soon as an image is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Live {
    /// The fold toggle: the drawer's body, in slice 2.
    fold: bool,
    /// Select all: the selection's checkboxes, in slice 2.
    select_all: bool,
    /// The comparison control: Full and Split, in slice 3.
    preview_mode: bool,
    /// The zoom buttons and slider: zoom and pan, in their own change.
    zoom: bool,
}

/// What is live in this slice: nothing in the header but Add images, which is always available.
const LIVE: Live = Live { fold: false, select_all: false, preview_mode: false, zoom: false };

/// Which of the header's controls are disabled: the one place the rule "shown, and unavailable until an image is open
/// and until the control's behaviour exists" is written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Availability {
    fold: bool,
    /// Always `false`: adding images is how the empty state stops being empty.
    add_images: bool,
    select_all: bool,
    preview_mode: bool,
    zoom_out: bool,
    zoom: bool,
    zoom_in: bool,
}

impl Availability {
    fn new(has_image: bool, live: Live) -> Self {
        let disabled = |live: bool| !(has_image && live);
        Self {
            fold: disabled(live.fold),
            add_images: false,
            select_all: disabled(live.select_all),
            preview_mode: disabled(live.preview_mode),
            zoom_out: disabled(live.zoom),
            zoom: disabled(live.zoom),
            zoom_in: disabled(live.zoom),
        }
    }
}

/// The 48px strip that stays visible when the drawer is folded. Every `disabled` comes from [`Availability`].
#[derive(IntoElement)]
struct DrawerHeader {
    has_image: bool,
}

impl RenderOnce for DrawerHeader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let disabled = Availability::new(self.has_image, LIVE);
        // Created on the first frame and kept while the header is drawn, so the zoom's value survives renders.
        let zoom = window.use_keyed_state("drawer-zoom", cx, |_, _| {
            SliderState::new()
                .min(*ZOOM.start())
                .max(*ZOOM.end())
                .step(ZOOM_STEP)
                .default_value(*ZOOM.start())
        });
        let theme = gpui_kit::component::ActiveTheme::theme(cx);
        let segment = |value, icon, key: &str| Segment { value, icon, label: t!(key).to_string().into() };

        div()
            .flex()
            .items_center()
            .gap_2()
            .h_12()
            .border_t_1()
            .border_color(theme.border)
            .pr_3()
            .pl(px(6.0))
            // The name is what the control will do; the icon is the state.
            .child(
                Button::new("drawer-fold")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconSm)
                    .icon(Icon::default().path(icon::CHEVRONS_UP).size(px(20.0)))
                    .accessibility_label(t!("drawer.showImages").to_string())
                    .disabled(disabled.fold),
            )
            .child(vertical_separator(px(20.0), cx))
            .child(
                div().debug_selector(|| "drawer-add-images".into()).child(
                    Button::new("drawer-add-images")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .font_weight(FontWeight::NORMAL)
                        .icon(Icon::default().path(icon::PLUS).size(px(18.0)))
                        .label(t!("drawer.addImages").to_string())
                        .disabled(disabled.add_images)
                        .on_click(|_, _, cx| crate::images::opening::browse(cx)),
                ),
            )
            .child(vertical_separator(px(20.0), cx))
            // The label fades with its checkbox (`has-[:disabled]:opacity-50`), on top of the checkbox's own fade.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h_8()
                    .px_2()
                    .text_size(px(13.0))
                    .when(disabled.select_all, |this| this.opacity(DISABLED_OPACITY))
                    .child(
                        Checkbox::new("drawer-select-all")
                            .label(t!("drawer.selectAll").to_string())
                            .disabled(disabled.select_all),
                    )
                    .child(t!("drawer.selectAll").to_string()),
            )
            .child(div().flex_1())
            // Nothing chosen while nothing is open, so the tray claims no comparison for an image that does not exist. With
            // one open it shows the comparison the canvas draws, which is the persisted default until slice 3 makes the
            // choice live.
            .child(
                SegmentedControl::new(
                    "drawer-preview-mode",
                    vec![
                        segment(PreviewMode::Full, icon::PREVIEW_FULL, "drawer.preview.full"),
                        segment(PreviewMode::Side, icon::PREVIEW_SIDE, "drawer.preview.sideBySide"),
                        segment(PreviewMode::Split, icon::PREVIEW_SPLIT, "drawer.preview.split"),
                    ],
                )
                .selected(self.has_image.then_some(PreviewMode::Side))
                .disabled(disabled.preview_mode),
            )
            .child(vertical_separator(px(20.0), cx).mx(px(6.0)))
            // `min-w-26 flex-[0_1_11.5rem] gap-2.5`.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .min_w(px(104.0))
                    .flex_grow(0.0)
                    .flex_shrink(1.0)
                    .flex_basis(px(184.0))
                    .child(
                        Button::new("drawer-zoom-out")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconSm)
                            .icon(Icon::default().path(icon::MINUS).size(px(18.0)))
                            .accessibility_label(t!("drawer.zoomOut").to_string())
                            .disabled(disabled.zoom_out),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Slider::new(&zoom).label(t!("drawer.zoom").to_string()).disabled(disabled.zoom)),
                    )
                    .child(
                        Button::new("drawer-zoom-in")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconSm)
                            .icon(Icon::default().path(icon::PLUS).size(px(18.0)))
                            .accessibility_label(t!("drawer.zoomIn").to_string())
                            .disabled(disabled.zoom_in),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window, div, px};

    use super::{Availability, DRAWER_BLEEDING, Drawer, LIVE, Live};

    struct Harness;

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().relative().w(px(1024.0)).h(px(300.0)).child(Drawer)
        }
    }

    /// Every control but Add images, disabled.
    const ONLY_ADD_IMAGES: Availability = Availability {
        fold: true,
        add_images: false,
        select_all: true,
        preview_mode: true,
        zoom_out: true,
        zoom: true,
        zoom_in: true,
    };

    #[test]
    fn with_no_image_every_control_but_add_images_is_disabled() {
        let every = Live { fold: true, select_all: true, preview_mode: true, zoom: true };

        assert_eq!(Availability::new(false, LIVE), ONLY_ADD_IMAGES);
        assert_eq!(
            Availability::new(false, every),
            ONLY_ADD_IMAGES,
            "a live control was available with nothing open"
        );
    }

    #[test]
    fn opening_an_image_enables_nothing_in_the_header_but_add_images_in_this_slice() {
        assert_eq!(Availability::new(true, LIVE), ONLY_ADD_IMAGES);
    }

    #[test]
    fn a_live_control_is_available_once_an_image_is_open() {
        let available = Availability::new(true, Live { fold: true, select_all: true, preview_mode: true, zoom: true });

        assert!(
            [
                available.fold,
                available.add_images,
                available.select_all,
                available.preview_mode,
                available.zoom_out,
                available.zoom,
                available.zoom_in
            ]
            .iter()
            .all(|disabled| !disabled)
        );
        let comparison_only = Availability::new(true, Live { preview_mode: true, ..LIVE });
        assert_eq!(comparison_only, Availability { preview_mode: false, ..ONLY_ADD_IMAGES });
    }

    #[gpui::test]
    fn the_folded_drawer_draws_its_disabled_header(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            crate::images::test_init(cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| Harness);
        cx.run_until_parked();

        // Drawn, and with the controls laid out in the header's 48px.
        let thumb = cx.debug_bounds("slider-thumb").expect("the zoom slider is drawn");
        assert!(thumb.origin.x + thumb.size.width <= px(1024.0));
        assert!(thumb.origin.y >= px(300.0) - DRAWER_BLEEDING);
    }
}
