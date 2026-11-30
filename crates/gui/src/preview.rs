//! The canvas: `gui_tauri`'s `features/preview/Preview.tsx` and `PreviewEmpty.tsx`.
//!
//! Positioned over the canvas region with a 48px bottom inset, and the drawer is drawn over that inset rather than
//! beside it, so the canvas keeps its size whatever the drawer does. With no image open it invites one.

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::drawer::DRAWER_BLEEDING;
use crate::surface;
use crate::ui::Button;

/// The canvas, the dotted surface under whatever it shows.
#[derive(IntoElement)]
pub struct Preview {
    has_image: bool,
}

impl Preview {
    pub fn new(has_image: bool) -> Self {
        Self { has_image }
    }
}

impl RenderOnce for Preview {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // Always dotted for now: `gui_tauri`'s default is the particle field, which arrives with the background
        // setting.
        div()
            .debug_selector(|| "preview".into())
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom(DRAWER_BLEEDING)
            .child(surface::dotted(cx))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!self.has_image, |this| this.child(empty(cx))),
            )
    }
}

/// The invitation to supply an image. Browse images does nothing yet: opening images is a later change.
fn empty(cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        // `size-18`, at the stroke 1.25 the reference overrides the app's 1.5 with here.
        .child(Icon::default().path(icon::FOLDER_OPEN).size(px(72.0)).text_color(theme.primary))
        .child(
            div()
                .mt_4()
                .mb(px(18.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.0))
                .text_center()
                // `text-[15px]/[1.5]`, on the two lines the catalogue breaks it into.
                .child(div().text_size(px(15.0)).line_height(px(22.5)).child(t!("preview.empty.title").to_string()))
                // `text-xs font-medium tracking-wider`. GPUI has no letter spacing, so the 0.05em tracking is not
                // reproduced.
                .child(
                    div()
                        .text_xs()
                        .line_height(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted_foreground)
                        .child(t!("common.or").to_string()),
                ),
        )
        .child(Button::new("browse-images").label(t!("preview.empty.browse").to_string()))
}
