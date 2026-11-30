//! The root view: the navbar strip over the theme background. Slice 2 of the shell port adds the regions below it.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::navbar::Navbar;

/// The window's content.
pub struct Shell {
    navbar: Entity<Navbar>,
}

impl Shell {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { navbar: cx.new(|_| Navbar::default()) }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.navbar.clone())
    }
}
