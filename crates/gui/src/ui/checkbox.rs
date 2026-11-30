//! `gui_tauri`'s `components/ui/checkbox.tsx`, in raw GPUI: `size-4 rounded-sm border-input`, filled `primary` with a
//! tick when checked, and a dash on the bare box when indeterminate (Radix's `data-state` is then not `checked`).

use std::rc::Rc;

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::DISABLED_OPACITY;
use crate::assets::icon;
use crate::theme::RADIUS_SM;

/// `size-4`.
const BOX: Pixels = px(16.0);
/// The indicator's `size-3.5`.
const INDICATOR: Pixels = px(14.0);

/// What a checkbox shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CheckState {
    #[default]
    Unchecked,
    Checked,
    /// Some but not all: Radix's `"indeterminate"`.
    #[allow(dead_code, reason = "a partial selection, which needs images to pick")]
    Indeterminate,
}

/// What a change handler is handed: the value the checkbox asks to be set to - `false` from checked, `true` from
/// either of the other two, as Radix reports it.
type OnChange = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    state: CheckState,
    disabled: bool,
    label: Option<SharedString>,
    on_change: Option<OnChange>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), state: CheckState::default(), disabled: false, label: None, on_change: None }
    }

    pub fn state(mut self, state: CheckState) -> Self {
        self.state = state;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The name announced for the checkbox.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Called when the checkbox is clicked. Never called while disabled.
    #[allow(dead_code, reason = "select-all is disabled until opening images lands")]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let state = self.state;
        let next = state != CheckState::Checked;

        // The tick is Kit's (stroke 2): the frame this slice draws never shows a checked box, so it is not among the
        // vendored stroke-1.5 icons yet.
        let indicator = match state {
            CheckState::Unchecked => None,
            CheckState::Checked => Some(Icon::default().path("icons/check.svg").text_color(theme.primary_foreground)),
            CheckState::Indeterminate => Some(Icon::default().path(icon::MINUS).text_color(theme.foreground)),
        };

        div()
            .id(self.id)
            .role(accesskit::Role::CheckBox)
            .aria_toggled(match state {
                CheckState::Unchecked => accesskit::Toggled::False,
                CheckState::Checked => accesskit::Toggled::True,
                CheckState::Indeterminate => accesskit::Toggled::Mixed,
            })
            .when_some(self.label, |this, label| this.aria_label(label))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(BOX)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(theme.input)
            .when(state == CheckState::Checked, |this| this.bg(theme.primary).border_color(theme.primary))
            .when(self.disabled, |this| this.opacity(DISABLED_OPACITY))
            .when_some(self.on_change.filter(|_| !self.disabled), |this, handler| {
                this.on_click(move |_, window, cx| handler(&next, window, cx))
            })
            .when_some(indicator, |this, indicator| this.child(indicator.size(INDICATOR)))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{Context, IntoElement, Modifiers, ParentElement, Render, TestAppContext, Window, div, point, px};

    use super::{CheckState, Checkbox};

    struct Harness {
        disabled: bool,
        reported: Rc<RefCell<Vec<bool>>>,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let reported = self.reported.clone();
            div().child(
                Checkbox::new("checkbox")
                    .state(CheckState::Unchecked)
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
        cx.simulate_click(point(px(8.0), px(8.0)), Modifiers::default());
        reported.take()
    }

    #[gpui::test]
    fn clicking_an_enabled_checkbox_asks_to_check_it(cx: &mut TestAppContext) {
        assert_eq!(click(false, cx), [true]);
    }

    #[gpui::test]
    fn a_disabled_checkbox_ignores_a_click(cx: &mut TestAppContext) {
        assert_eq!(click(true, cx), Vec::<bool>::new());
    }
}
