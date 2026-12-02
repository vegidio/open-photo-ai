//! The panel on the right: `gui_tauri`'s `features/sidebar/Sidebar.tsx` and `SidebarMiniature.tsx`.
//!
//! With no image open it reports that there is no preview, offers Autopilot - the one control that works with nothing
//! open - and shows Add enhancement and Export, unavailable. With one open, the miniature draws it.

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::i18n::t_plural;
use crate::images::showing::{Showing, fit_inside};
use crate::images::{Files, files};
use crate::settings;
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::{Button, ButtonVariant, Switch};

/// `w-64`.
pub const WIDTH: Pixels = px(256.0);

/// The panel's place at the window's right: [`WIDTH`] wide, the full height of the row it ends. The shell draws
/// [`Sidebar`] as a cached view in this place.
pub fn place() -> StyleRefinement {
    StyleRefinement::default().flex_none().w(WIDTH)
}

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

/// The sidebar. An entity because it observes the settings, which any writer may change, and the open images, and holds
/// the miniature it draws.
pub struct Sidebar {
    files: Entity<Files>,
    miniature: Showing,
    /// The window's scale factor when the miniature was last asked for, which its bound is in.
    scale: f32,
    /// How many times it was drawn, for the test that the particle field redraws nothing around it.
    #[cfg(test)]
    pub(crate) renders: usize,
    _settings: Subscription,
    _files: Subscription,
}

impl Sidebar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let subscription = cx.observe_in(&files, window, |this, _, window, cx| {
            this.follow(window.scale_factor(), cx);
            cx.notify();
        });
        Self {
            files,
            miniature: Showing::default(),
            scale: window.scale_factor(),
            #[cfg(test)]
            renders: 0,
            _settings: settings::observe(cx),
            _files: subscription,
        }
    }

    /// Asks for the current image at the miniature's size: the area's longest edge in device pixels.
    fn follow(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.scale = scale;
        let record = self.files.read(cx).current().cloned();
        let bound = (f32::from(WIDTH.max(MINIATURE_HEIGHT)) * scale).ceil() as u32;
        self.miniature.follow(record.as_ref(), bound, |this: &mut Self| &mut this.miniature, cx);
    }
}

/// Turns Autopilot to `on`. Written through the settings, which persist it in the background and re-render this view.
fn set_autopilot(on: bool, cx: &mut App) {
    settings::update(cx, |settings| settings.autopilot = on);
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        // A window moved to a display of another density asks for the miniature again, at the new one's pixels.
        if window.scale_factor() != self.scale {
            self.follow(window.scale_factor(), cx);
        }
        let (has_image, picked) = {
            let files = self.files.read(cx);
            (files.has_images(), files.picked_count())
        };
        let theme = cx.theme();
        let app = cx.app_theme();
        let autopilot = settings::get(cx).autopilot;
        let disabled = Availability::new(has_image, picked);

        // Fills the place [`place`] gives it.
        div()
            .size_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(theme.border)
            .bg(app.card)
            // The miniature: the current image whole and in proportion, or the words saying there is nothing to show. A
            // file whose pixels cannot be drawn shows neither, as `gui_tauri`'s broken image shows nothing.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(MINIATURE_HEIGHT)
                    .border_b_1()
                    .border_color(theme.border)
                    .map(|this| match (has_image, self.miniature.shown()) {
                        (true, Some(shown)) => {
                            // `max-h-36 max-w-full` on the `<img>`: the area less its rules, and a photograph smaller
                            // than that drawn at its own size rather than enlarged.
                            let area = (f32::from(WIDTH) - 1.0, f32::from(MINIATURE_HEIGHT) - 1.0);
                            let (width, height) = fit_inside(area, shown.dimensions, false);
                            this.child(
                                img(ImageSource::Render(shown.image.clone()))
                                    .debug_selector(|| "sidebar-miniature".into())
                                    .w(px(width))
                                    .h(px(height)),
                            )
                        }
                        (true, None) => this,
                        (false, _) => this.child(
                            div()
                                .debug_selector(|| "sidebar-no-preview".into())
                                .px_6()
                                .text_center()
                                .text_size(TEXT_13)
                                .text_color(app.foreground_faint)
                                .child(t!("sidebar.noPreview").to_string()),
                        ),
                    }),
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
                                    .text_size(TEXT_13)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(app.success_bright)
                                    .child(t!("sidebar.autopilot").to_string()),
                            )
                            .child(
                                div().debug_selector(|| "autopilot-switch".into()).child(
                                    Switch::new("autopilot-switch")
                                        .checked(autopilot)
                                        .on_color(theme.success)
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
            // The plural form for what is picked, and the singular with nothing picked, as the empty window's design
            // draws it.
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
                    .label(t_plural("sidebar.exportImage", picked.max(1)))
                    .disabled(disabled.export)
                    .disabled_opacity(EXPORT_DISABLED_OPACITY),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, px};

    use super::{Availability, Sidebar};
    use crate::images::{test_admit, test_record};
    use crate::settings;

    fn sidebar(cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
            crate::images::test_init(cx);
        });
        let (_, cx) = cx.add_window_view(Sidebar::new);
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

    #[gpui::test]
    fn the_miniature_replaces_the_words_and_follows_the_current_image(cx: &mut TestAppContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        assert!(cx.debug_bounds("sidebar-no-preview").is_some());
        assert!(cx.debug_bounds("sidebar-miniature").is_none());

        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        test_admit(vec![wide.clone()], cx);
        assert!(cx.debug_bounds("sidebar-no-preview").is_none(), "the words outlived the first image");
        scripted.land(wide.identity.as_deref().unwrap(), Some((512, 171)));
        cx.run_until_parked();
        let miniature = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        // Whole and in proportion in the 255 x 143 area inside the sidebar's rules.
        assert_eq!((miniature.size.width, miniature.size.height.round()), (px(255.0), px(85.0)));

        let tall = test_record("/photos/tall.jpg", 1000, 3000);
        test_admit(vec![tall.clone()], cx);
        scripted.land(tall.identity.as_deref().unwrap(), Some((171, 512)));
        cx.run_until_parked();
        let miniature = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        assert_eq!(miniature.size.height, px(143.0), "the miniature did not follow the current image");
    }

    #[gpui::test]
    fn a_small_photograph_is_not_enlarged_in_the_miniature(cx: &mut TestAppContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        let small = test_record("/photos/icon.png", 64, 48);
        test_admit(vec![small.clone()], cx);
        scripted.land(small.identity.as_deref().unwrap(), Some((64, 48)));
        cx.run_until_parked();

        let miniature = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        assert_eq!((miniature.size.width, miniature.size.height), (px(64.0), px(48.0)));
    }

    #[gpui::test]
    fn the_first_open_picks_a_file_so_export_is_enabled(cx: &mut TestAppContext) {
        let (_, cx) = crate::app::test_frame(cx);
        let export = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let files = crate::images::files::files(cx);
                let files = files.read(cx);
                Availability::new(files.has_images(), files.picked_count())
            })
        };
        assert_eq!(export(cx), Availability { add_enhancement: true, export: true });

        test_admit(vec![test_record("/photos/a.jpg", 4, 3), test_record("/photos/b.jpg", 4, 3)], cx);

        assert_eq!(export(cx), Availability { add_enhancement: false, export: false });
    }

    #[test]
    fn with_no_image_add_enhancement_and_export_are_disabled() {
        assert_eq!(Availability::new(false, 0), Availability { add_enhancement: true, export: true });
        assert_eq!(Availability::new(true, 1), Availability { add_enhancement: false, export: false });
    }
}
