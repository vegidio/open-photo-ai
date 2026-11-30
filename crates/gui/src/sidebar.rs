//! The panel on the right: `gui_tauri`'s `features/sidebar/Sidebar.tsx` and `SidebarMiniature.tsx`.
//!
//! With no image open it reports that there is no preview, offers Autopilot - the one control that works with nothing
//! open - and shows Add enhancement and Export, unavailable.

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::i18n::t_plural;
use crate::settings;
use crate::theme::ActiveAppTheme;
use crate::ui::{Button, ButtonVariant, Switch};

/// `w-64`.
pub const WIDTH: Pixels = px(256.0);

/// The miniature area's `h-36`.
const MINIATURE_HEIGHT: Pixels = px(144.0);

/// The Export button's `disabled:opacity-35`.
const EXPORT_DISABLED_OPACITY: f32 = 0.35;

/// Which of the sidebar's controls are disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Availability {
    /// Unavailable until an image is open.
    add_enhancement: bool,
    /// Unavailable until an image is picked, which it asks of the drawer, not of whether one is open.
    export: bool,
}

impl Availability {
    fn new(has_image: bool, picked: usize) -> Self {
        Self { add_enhancement: !has_image, export: picked == 0 }
    }
}

/// The sidebar. An entity because it observes the settings, which any writer may change.
pub struct Sidebar {
    has_image: bool,
    _settings: Subscription,
}

impl Sidebar {
    pub fn new(has_image: bool, cx: &mut Context<Self>) -> Self {
        Self { has_image, _settings: settings::observe(cx) }
    }
}

/// Turns Autopilot to `on`. Written through the settings, which persist it in the background and re-render this view.
fn set_autopilot(on: bool, cx: &mut App) {
    settings::update(cx, |settings| settings.autopilot = on);
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let app = cx.app_theme();
        let autopilot = settings::get(cx).autopilot;
        // Nothing can be picked until opening images lands.
        let disabled = Availability::new(self.has_image, 0);

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(WIDTH)
            .border_l_1()
            .border_color(theme.border)
            .bg(app.card)
            // The miniature, which reports that there is nothing to show.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(MINIATURE_HEIGHT)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .px_6()
                            .text_center()
                            .text_size(px(13.0))
                            .text_color(app.foreground_faint)
                            .child(t!("sidebar.noPreview").to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .p_6()
                    // A `<label>` in the reference: the words are part of the switch's hit area.
                    .child(
                        div()
                            .id("autopilot")
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(move |_, _, cx| set_autopilot(!autopilot, cx))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(app.success_bright)
                                    .child(t!("sidebar.autopilot").to_string()),
                            )
                            .child(
                                div().debug_selector(|| "autopilot-switch".into()).child(
                                    Switch::new("autopilot-switch")
                                        .checked(autopilot)
                                        .on_color(theme.success)
                                        .off_color(theme.input)
                                        .label(t!("sidebar.autopilot").to_string())
                                        .on_change(|on, _, cx| set_autopilot(*on, cx)),
                                ),
                            ),
                    )
                    .child(
                        Button::new("add-enhancement")
                            .variant(ButtonVariant::Outline)
                            .h_10()
                            .w_full()
                            .icon(Icon::default().path(icon::PLUS).size(px(18.0)))
                            .label(t!("enhancements.add").to_string())
                            .disabled(disabled.add_enhancement),
                    ),
            )
            .child(div().flex_1())
            // The singular with nothing picked, as the empty window's design draws it.
            .child(
                Button::new("export")
                    .variant(ButtonVariant::Secondary)
                    .h_12()
                    .w_full()
                    .flex_none()
                    .rounded_none()
                    .border_t_1()
                    .border_color(theme.border)
                    .font_weight(FontWeight::NORMAL)
                    .icon(Icon::default().path(icon::UPLOAD).size(px(18.0)).text_color(theme.primary))
                    .label(t_plural("sidebar.exportImage", 1))
                    .disabled(disabled.export)
                    .disabled_opacity(EXPORT_DISABLED_OPACITY),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};

    use super::{Availability, Sidebar};
    use crate::settings;

    fn sidebar(cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
        });
        let (_, cx) = cx.add_window_view(|_, cx| Sidebar::new(false, cx));
        cx.run_until_parked();
        cx
    }

    fn autopilot(cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| settings::get(cx).autopilot)
    }

    fn click_switch(cx: &mut VisualTestContext) {
        let switch = cx.debug_bounds("autopilot-switch").expect("the Autopilot switch is drawn");
        cx.simulate_click(switch.center(), Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_switch_toggles_autopilot(cx: &mut TestAppContext) {
        let cx = sidebar(cx);
        assert!(autopilot(cx), "Autopilot is on by default");

        click_switch(cx);
        assert!(!autopilot(cx));

        click_switch(cx);
        assert!(autopilot(cx));
    }

    #[test]
    fn with_no_image_add_enhancement_and_export_are_disabled() {
        assert_eq!(Availability::new(false, 0), Availability { add_enhancement: true, export: true });
        assert_eq!(Availability::new(true, 1), Availability { add_enhancement: false, export: false });
    }
}
