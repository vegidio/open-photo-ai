//! The root view: the application's name and `opai`'s version, centred on the theme background.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

/// The window's content.
pub struct Scaffold;

impl Render for Scaffold {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(div().text_3xl().font_weight(FontWeight::SEMIBOLD).child(super::TITLE))
            .child(div().text_sm().child(format!("v{}", opai::version())))
    }
}
