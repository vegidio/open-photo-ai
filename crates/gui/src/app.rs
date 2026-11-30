//! The root view: the window's four regions, as `gui_tauri`'s `App.tsx` arranges them.
//!
//! The navbar over `main`, a row of the canvas region and the sidebar. The canvas region positions both the canvas,
//! inset 48px from its bottom, and the drawer drawn over that inset, so the canvas keeps its size whatever the drawer
//! does. All four regions are present whatever is loaded: what they contain changes, where each one sits does not.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::drawer::Drawer;
use crate::navbar::Navbar;
use crate::preview::Preview;
use crate::sidebar::Sidebar;

/// Whether an image is open: never, until opening images lands. Each region derives its unavailable controls from this
/// one value, which that change replaces with the real query.
const HAS_IMAGE: bool = false;

/// The window's content.
pub struct Shell {
    navbar: Entity<Navbar>,
    sidebar: Entity<Sidebar>,
}

impl Shell {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { navbar: cx.new(|_| Navbar::default()), sidebar: cx.new(|cx| Sidebar::new(HAS_IMAGE, cx)) }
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
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    // The positioning context for both the inset canvas and the drawer over it.
                    .child(
                        div()
                            .debug_selector(|| "canvas-region".into())
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Preview::new(HAS_IMAGE))
                            .child(Drawer::new(HAS_IMAGE)),
                    )
                    .child(self.sidebar.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{TestAppContext, px, size};

    use super::Shell;
    use crate::drawer::DRAWER_BLEEDING;
    use crate::navbar;

    #[gpui::test]
    fn the_canvas_fills_below_the_navbar_and_stops_above_the_drawer(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            crate::settings::init_in(cx, None);
        });
        let (_, cx) = cx.add_window_view(|_, cx| Shell::new(cx));
        cx.simulate_resize(size(px(1280.0), px(720.0)));
        cx.run_until_parked();

        let window = cx.update(|window, _| window.viewport_size());
        let region = cx.debug_bounds("canvas-region").expect("the canvas region is drawn");
        let preview = cx.debug_bounds("preview").expect("the canvas is drawn");

        assert_eq!(region.origin.y, navbar::HEIGHT);
        assert_eq!(region.size.height, window.height - navbar::HEIGHT);
        assert_eq!(preview.origin, region.origin);
        assert_eq!(preview.bottom(), window.height - DRAWER_BLEEDING);
        assert_eq!(region.size.width, window.width - crate::sidebar::WIDTH);
    }
}
