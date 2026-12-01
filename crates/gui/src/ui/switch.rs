//! `gui_tauri`'s `components/ui/switch.tsx`, on Kit's base `Switch` > `SwitchTrack` > `SwitchThumb`: Kit's styled
//! switch comes only in 28×16 and 36×20, and the reference's is 32×18.4. The primitive brings the role, the toggled
//! state, focus and Space/Enter; the sizes and colours are set here.

use std::rc::Rc;

use gpui_kit::base::{Switch as BaseSwitch, SwitchThumb, SwitchTrack};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{DISABLED_OPACITY, focus_handle, focus_ring, keyboard_focused};

/// `w-8`.
const TRACK_WIDTH: Pixels = px(32.0);
/// `h-[1.15rem]`.
const TRACK_HEIGHT: Pixels = px(18.4);
/// `size-4`.
const THUMB: Pixels = px(16.0);
/// `translate-x-[calc(100%-2px)]`: the thumb's own width less 2px.
const THUMB_TRAVEL: Pixels = px(14.0);

/// What a change handler is handed: the value the switch was moved to.
type OnChange = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// A two-state switch. The track's colours are the caller's, as the reference's `className` sets them per use.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    on_color: Option<Hsla>,
    off_color: Option<Hsla>,
    label: Option<SharedString>,
    on_change: Option<OnChange>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            checked: false,
            disabled: false,
            on_color: None,
            off_color: None,
            label: None,
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    #[allow(dead_code, reason = "the only switch so far, Autopilot, is never disabled")]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The track while on. `primary` unless set, as in the reference.
    pub fn on_color(mut self, color: Hsla) -> Self {
        self.on_color = Some(color);
        self
    }

    /// The track while off. `input` unless set.
    pub fn off_color(mut self, color: Hsla) -> Self {
        self.off_color = Some(color);
        self
    }

    /// The name announced for the switch.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Called with the new value when the switch is clicked, or pressed with Space or Enter while focused. Never called
    /// while disabled.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.id, window, cx);
        let ring = keyboard_focused(&focus, window);
        let theme = cx.theme();
        let on = self.on_color.unwrap_or(theme.primary);
        let off = self.off_color.unwrap_or(theme.input);
        let (checked, disabled) = (self.checked, self.disabled);

        let track = SwitchTrack::new((self.id.clone(), "track"))
            .checked(checked)
            .disabled(disabled)
            .flex()
            .flex_none()
            .items_center()
            .w(TRACK_WIDTH)
            .h(TRACK_HEIGHT)
            .rounded_full()
            .border_1()
            .border_color(theme.transparent)
            .bg(off)
            .styles(|styles| styles.checked(|style| style.bg(on)))
            .child(
                SwitchThumb::new(checked)
                    .size(THUMB)
                    .rounded_full()
                    .bg(theme.background)
                    .styles(|styles| styles.checked(|style| style.ml(THUMB_TRAVEL))),
            );

        BaseSwitch::new(self.id)
            .checked(checked)
            .disabled(disabled)
            .track_focus(&focus)
            .when_some(self.label, |this, label| this.accessibility_label(label))
            .when_some(self.on_change, |this, handler| {
                this.on_change(move |value, _, window, cx| {
                    // The switch's own click, so a clickable row it sits in (a `<label>` in the reference) does not
                    // toggle it a second time.
                    cx.stop_propagation();
                    handler(&value, window, cx);
                })
            })
            .flex_none()
            .styles(|styles| styles.disabled(|style| style.opacity(DISABLED_OPACITY)))
            .child(focus_ring(track, ring, theme.transparent, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{
        Context, IntoElement, Modifiers, ParentElement, Render, TestAppContext, VisualTestContext, Window, div, point,
        px,
    };

    use super::Switch;

    struct Harness {
        disabled: bool,
        reported: Rc<RefCell<Vec<bool>>>,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let reported = self.reported.clone();
            div().child(
                Switch::new("switch")
                    .checked(true)
                    .disabled(self.disabled)
                    .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
            )
        }
    }

    fn harness(disabled: bool, cx: &mut TestAppContext) -> (Rc<RefCell<Vec<bool>>>, &mut VisualTestContext) {
        cx.update(crate::ui::test_init);
        let reported = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view({
            let reported = reported.clone();
            move |_, _| Harness { disabled, reported }
        });
        cx.run_until_parked();
        (reported, cx)
    }

    fn click(disabled: bool, cx: &mut TestAppContext) -> Vec<bool> {
        let (reported, cx) = harness(disabled, cx);
        cx.simulate_click(point(px(10.0), px(8.0)), Modifiers::default());
        reported.take()
    }

    #[gpui::test]
    fn clicking_an_enabled_switch_reports_the_new_value(cx: &mut TestAppContext) {
        assert_eq!(click(false, cx), [false]);
    }

    #[gpui::test]
    fn clicking_a_disabled_switch_reports_nothing(cx: &mut TestAppContext) {
        assert_eq!(click(true, cx), Vec::<bool>::new());
    }

    #[gpui::test]
    fn tab_reaches_the_switch_and_space_toggles_it(cx: &mut TestAppContext) {
        let (reported, cx) = harness(false, cx);
        crate::ui::test_tab(cx);
        assert!(cx.update(|window, cx| window.focused(cx).is_some()), "Tab did not reach the switch");

        crate::ui::test_press("space", cx);
        assert_eq!(reported.take(), [false]);
    }

    #[gpui::test]
    fn tab_skips_a_disabled_switch(cx: &mut TestAppContext) {
        let (_, cx) = harness(true, cx);
        crate::ui::test_tab(cx);
        assert!(cx.update(|window, cx| window.focused(cx).is_none()), "Tab reached a disabled switch");
    }
}
