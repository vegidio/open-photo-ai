//! `gui_tauri`'s `components/ui/switch.tsx`, in raw GPUI: Kit's switch comes only in 28×16 and 36×20, and the
//! reference's is 32×18.4.

use std::rc::Rc;

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::DISABLED_OPACITY;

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

    /// Called with the new value when the switch is clicked. Never called while disabled.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let track = if self.checked {
            self.on_color.unwrap_or(theme.primary)
        } else {
            self.off_color.unwrap_or(theme.input)
        };
        let checked = self.checked;

        div()
            .id(self.id)
            .role(accesskit::Role::Switch)
            .aria_toggled(if checked { accesskit::Toggled::True } else { accesskit::Toggled::False })
            .when_some(self.label, |this, label| this.aria_label(label))
            .flex()
            .flex_none()
            .items_center()
            .w(TRACK_WIDTH)
            .h(TRACK_HEIGHT)
            .rounded_full()
            .border_1()
            .border_color(theme.transparent)
            .bg(track)
            .when(self.disabled, |this| this.opacity(DISABLED_OPACITY))
            .when_some(self.on_change.filter(|_| !self.disabled), |this, handler| {
                this.on_click(move |_, window, cx| {
                    // The switch's own click, so a clickable row it sits in (a `<label>` in the reference) does not
                    // toggle it a second time.
                    cx.stop_propagation();
                    handler(&!checked, window, cx);
                })
            })
            .child(
                div()
                    .size(THUMB)
                    .rounded_full()
                    .bg(theme.background)
                    .when(checked, |this| this.ml(THUMB_TRAVEL)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{Context, IntoElement, Modifiers, ParentElement, Render, TestAppContext, Window, div, point, px};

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

    fn click(disabled: bool, cx: &mut TestAppContext) -> Vec<bool> {
        cx.update(crate::ui::test_init);
        let reported = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view({
            let reported = reported.clone();
            move |_, _| Harness { disabled, reported }
        });
        cx.run_until_parked();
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
}
