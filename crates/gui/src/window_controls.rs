//! The minimize, maximize and close buttons the application draws where the system draws none.
//!
//! GNOME on Wayland gives a window no title bar: the window is *client-decorated*, and a window that draws no buttons
//! has none (issue #87). Everywhere else the system draws them - macOS over the navbar, Windows and the other Linux
//! desktops in a title bar of their own - and [`WindowControls::current`] is empty.
//!
//! Kit draws the same buttons inside its `TitleBar` only, and keeps them private, so they are drawn here at Kit's size
//! and with Kit's icons, in the navbar's height.
//!
//! **Drawn by the shell, over the navbar**, which keeps a slot as wide at either end. A dialog that must be answered
//! cannot be dismissed, and setup's can be up for minutes, so the shell [raises](overlay) the buttons over those: the
//! window can always be minimized and closed. Over the other dialogs they would cover the card's own close control.

use gpui_kit::base::TOP_PRIORITY;
use gpui_kit::component::{ActiveTheme, Icon, IconName};
use gpui_kit::*;
use rust_i18n::t;

use crate::navbar;

/// One button's width, Kit's.
const WIDTH: Pixels = px(34.0);

/// An icon's size, Kit's `small`.
const ICON: Pixels = px(14.0);

/// The buttons where the desktop does not say which it wants.
const DEFAULT_LAYOUT: WindowButtonLayout = WindowButtonLayout {
    left: [None; MAX_BUTTONS_PER_SIDE],
    right: [Some(WindowButton::Minimize), Some(WindowButton::Maximize), Some(WindowButton::Close)],
};

/// The buttons to draw at each end of the navbar, in order from the left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowControls {
    left: Vec<WindowButton>,
    right: Vec<WindowButton>,
    maximized: bool,
}

impl WindowControls {
    /// What `window` needs drawn now: nothing where the system decorates it, and otherwise the buttons the desktop's
    /// settings ask for, on the side they ask for, without those the compositor cannot honour.
    pub fn current(window: &Window, cx: &App) -> Self {
        #[cfg(test)]
        if let Some(simulated) = cx.try_global::<tests::Simulated>() {
            return simulated.0.clone();
        }
        Self::of(
            window.window_decorations(),
            cx.button_layout().unwrap_or(DEFAULT_LAYOUT),
            window.window_controls(),
            window.is_maximized(),
        )
    }

    fn of(
        decorations: Decorations,
        layout: WindowButtonLayout,
        supported: gpui_kit::WindowControls,
        maximized: bool,
    ) -> Self {
        if decorations == Decorations::Server {
            return Self::default();
        }
        let side = |buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE]| {
            buttons
                .into_iter()
                .flatten()
                .filter(|button| match button {
                    WindowButton::Minimize => supported.minimize,
                    WindowButton::Maximize => supported.maximize,
                    WindowButton::Close => true,
                })
                .collect()
        };
        Self { left: side(layout.left), right: side(layout.right), maximized }
    }

    /// The width the buttons take at the navbar's left end; zero with none there.
    pub fn left_width(&self) -> Pixels {
        WIDTH * self.left.len() as f32
    }

    /// The width the buttons take at the navbar's right end; zero with none there.
    pub fn right_width(&self) -> Pixels {
        WIDTH * self.right.len() as f32
    }
}

/// Redraws the window when what [`WindowControls::current`] reads changes with no resize to redraw it: the compositor
/// answers who decorates the window after it opens, and the user can move the buttons in the desktop's settings. The
/// whole window, because the navbar is a cached view.
pub fn follow(window: &mut Window) -> [Subscription; 2] {
    [
        window.observe_window_appearance(|window, _| window.refresh()),
        window.observe_button_layout_changed(|window, _| window.refresh()),
    ]
}

/// The buttons over both ends of the navbar, for the shell to draw last. `raised` draws them over a dialog too.
pub fn overlay(controls: &WindowControls, raised: bool, cx: &App) -> Vec<AnyElement> {
    let group = |buttons: &[WindowButton]| {
        div()
            .absolute()
            .top_0()
            // Short of the navbar's bottom rule.
            .h(navbar::HEIGHT - px(1.0))
            .flex()
            .occlude()
            .children(buttons.iter().map(|&kind| button(kind, controls.maximized, cx)))
    };
    let mut groups = Vec::new();
    if !controls.left.is_empty() {
        groups.push(group(&controls.left).left_0());
    }
    if !controls.right.is_empty() {
        groups.push(group(&controls.right).right_0());
    }
    groups
        .into_iter()
        .map(|group| {
            if raised {
                deferred(group).with_priority(TOP_PRIORITY).into_any_element()
            } else {
                group.into_any_element()
            }
        })
        .collect()
}

/// One button. Not a tab stop, as a title bar's are not.
fn button(kind: WindowButton, maximized: bool, cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (id, icon, label) = match kind {
        WindowButton::Minimize => ("window-minimize", IconName::WindowMinimize, t!("navbar.window.minimize")),
        WindowButton::Maximize if maximized => ("window-restore", IconName::WindowRestore, t!("navbar.window.restore")),
        WindowButton::Maximize => ("window-maximize", IconName::WindowMaximize, t!("navbar.window.maximize")),
        WindowButton::Close => ("window-close", IconName::WindowClose, t!("navbar.window.close")),
    };
    let (hover, hover_text) = match kind {
        WindowButton::Close => (theme.danger, theme.danger_foreground),
        WindowButton::Minimize | WindowButton::Maximize => (theme.accent, theme.accent_foreground),
    };

    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Button)
        .aria_label(label.to_string())
        .flex()
        .flex_none()
        .w(WIDTH)
        .h_full()
        .items_center()
        .justify_center()
        .text_color(theme.foreground)
        .hover(move |style| style.bg(hover).text_color(hover_text))
        .active(move |style| style.bg(hover.opacity(0.8)).text_color(hover_text))
        // The press is the button's alone: it never starts a window move.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            match kind {
                WindowButton::Minimize => window.minimize_window(),
                WindowButton::Maximize => window.zoom_window(),
                WindowButton::Close => window.remove_window(),
            }
        })
        .child(Icon::new(icon).size(ICON))
}

#[cfg(test)]
pub(crate) mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{
        App, Decorations, Global, TestAppContext, Tiling, VisualTestContext, WindowButton, WindowButtonLayout, px,
    };

    use super::{DEFAULT_LAYOUT, WindowControls};
    use crate::app::test_frame;
    use crate::update::{self, UpdateCheck};

    const CLIENT: Decorations =
        Decorations::Client { tiling: Tiling { top: false, left: false, right: false, bottom: false } };

    /// Stands in for the window's own answer: GPUI's test window cannot be made client-decorated from here.
    pub(crate) struct Simulated(pub(super) WindowControls);

    impl Global for Simulated {}

    /// Draws every window of the test as GNOME on Wayland has it, with the default buttons.
    pub(crate) fn simulate(cx: &mut App) {
        simulate_layout(DEFAULT_LAYOUT, false, cx);
    }

    fn simulate_layout(layout: WindowButtonLayout, maximized: bool, cx: &mut App) {
        cx.set_global(Simulated(WindowControls::of(CLIENT, layout, Default::default(), maximized)));
    }

    fn redraw(cx: &mut VisualTestContext) {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    #[test]
    fn a_window_the_system_decorates_gets_no_buttons() {
        let controls = WindowControls::of(Decorations::Server, DEFAULT_LAYOUT, Default::default(), true);

        assert_eq!(controls, WindowControls::default());
        assert_eq!((controls.left_width(), controls.right_width()), (px(0.0), px(0.0)));
    }

    #[test]
    fn the_buttons_follow_the_layout_and_what_the_compositor_supports() {
        let layout = WindowButtonLayout {
            left: [Some(WindowButton::Close), Some(WindowButton::Minimize), None],
            right: [Some(WindowButton::Maximize), None, None],
        };
        let supported = gpui_kit::WindowControls { maximize: false, ..Default::default() };

        let controls = WindowControls::of(CLIENT, layout, supported, false);

        assert_eq!(controls.left, [WindowButton::Close, WindowButton::Minimize]);
        assert_eq!(controls.right, [], "a button the compositor cannot honour was kept");
    }

    #[gpui::test]
    fn no_button_is_drawn_where_the_system_has_its_own(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);

        for selector in ["window-minimize", "window-maximize", "window-restore", "window-close"] {
            assert!(cx.debug_bounds(selector).is_none(), "{selector} was drawn");
        }
    }

    #[gpui::test]
    fn the_buttons_end_the_navbar_and_everything_else_makes_room(cx: &mut TestAppContext) {
        cx.update(simulate);
        let (_, cx) = test_frame(cx);
        cx.update(|_, cx| update::set(UpdateCheck::Outdated, cx));
        cx.run_until_parked();

        let [minimize, maximize, close] = ["window-minimize", "window-maximize", "window-close"]
            .map(|selector| cx.debug_bounds(selector).expect("a button is not drawn"));
        assert_eq!(close.right(), px(1280.0));
        assert_eq!((minimize.right(), maximize.right()), (maximize.left(), close.left()));

        let update = cx.debug_bounds("navbar-update").expect("drawn with a newer release published");
        let slot = cx.debug_bounds("navbar-update-slot").expect("the navbar kept no slot");
        assert!((update.left() - slot.left()).abs() <= px(0.5), "the update button is not over its slot");
        assert!(
            (minimize.left() - update.right() - px(12.0)).abs() <= px(0.5),
            "the update button did not make room"
        );
    }

    #[gpui::test]
    fn buttons_on_the_left_come_before_the_name(cx: &mut TestAppContext) {
        let layout = WindowButtonLayout { left: DEFAULT_LAYOUT.right, right: DEFAULT_LAYOUT.left };
        cx.update(|cx| simulate_layout(layout, false, cx));
        let (_, cx) = test_frame(cx);

        assert_eq!(cx.debug_bounds("window-minimize").expect("drawn").left(), px(0.0));
        let close = cx.debug_bounds("window-close").expect("drawn");
        let name = cx.debug_bounds("navbar-name").expect("drawn");
        assert!((name.left() - close.right() - px(12.0)).abs() <= px(0.5), "the name did not make room");
    }

    #[gpui::test]
    fn a_maximized_window_offers_restore(cx: &mut TestAppContext) {
        cx.update(simulate);
        let (_, cx) = test_frame(cx);
        cx.update(|_, cx| simulate_layout(DEFAULT_LAYOUT, true, cx));
        redraw(cx);

        assert!(cx.debug_bounds("window-restore").is_some());
        assert!(cx.debug_bounds("window-maximize").is_none());
    }

    #[gpui::test]
    fn close_closes_the_window(cx: &mut TestAppContext) {
        cx.update(simulate);
        let (_, cx) = test_frame(cx);
        let close = cx.debug_bounds("window-close").expect("drawn").center();

        cx.simulate_click(close, Default::default());
        cx.run_until_parked();

        assert!(cx.cx.windows().is_empty(), "the window is still open");
    }

    /// GPUI's test window leaves `minimize` and `zoom` unimplemented, so reaching one is a panic.
    #[gpui::test]
    #[should_panic(expected = "not implemented")]
    fn minimize_reaches_the_window(cx: &mut TestAppContext) {
        cx.update(simulate);
        let (_, cx) = test_frame(cx);
        let minimize = cx.debug_bounds("window-minimize").expect("drawn").center();

        cx.simulate_click(minimize, Default::default());
    }
}
