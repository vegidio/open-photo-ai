//! `gui_tauri`'s `components/ui/checkbox.tsx`, on Kit's base `Checkbox` > `CheckboxIndicator`: `size-4 rounded-sm
//! border-input`, filled `primary` with a tick when checked, and a dash on the bare box when indeterminate (Radix's
//! `data-state` is then not `checked`). Kit's styled checkbox draws its own box; the primitive brings the role, the
//! three states, focus and Space, and the sizes and colours are set here.

use std::rc::Rc;

use gpui_kit::base::{Checkbox as BaseCheckbox, CheckboxIndicator, CheckboxState};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{DISABLED_OPACITY, focus_handle, focus_ring, keyboard_focused};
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

impl From<CheckState> for CheckboxState {
    fn from(state: CheckState) -> Self {
        match state {
            CheckState::Unchecked => Self::Unchecked,
            CheckState::Checked => Self::Checked,
            CheckState::Indeterminate => Self::Indeterminate,
        }
    }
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

    /// Called when the checkbox is clicked, or pressed with Space or Enter while focused. Never called while disabled.
    #[allow(dead_code, reason = "select-all is disabled until opening images lands")]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.id, window, cx);
        let ring = keyboard_focused(&focus, window);
        let theme = cx.theme();
        let state = CheckboxState::from(self.state);

        // The tick is Kit's (stroke 2): the frame this slice draws never shows a checked box, so it is not among the
        // vendored stroke-1.5 icons yet.
        let mark = match self.state {
            CheckState::Unchecked => None,
            CheckState::Checked => Some(Icon::default().path("icons/check.svg").text_color(theme.primary_foreground)),
            CheckState::Indeterminate => Some(Icon::default().path(icon::MINUS).text_color(theme.foreground)),
        };
        let border = if self.state == CheckState::Checked { theme.primary } else { theme.input };

        let checkbox = BaseCheckbox::new(self.id)
            .state(state)
            .disabled(self.disabled)
            .track_focus(&focus)
            .when_some(self.label, |this, label| this.accessibility_label(label))
            .when_some(self.on_change, |this, handler| {
                this.on_change(move |next, _, window, cx| handler(&(next == CheckboxState::Checked), window, cx))
            })
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(BOX)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(border)
            .styles(|styles| {
                styles
                    .checked(|style| style.bg(theme.primary))
                    .disabled(|style| style.opacity(DISABLED_OPACITY))
            })
            .when_some(mark, |this, mark| {
                this.child(CheckboxIndicator::new().state(state).flex().child(mark.size(INDICATOR)))
            });

        focus_ring(checkbox, ring, border, window, cx)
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

    #[gpui::test]
    fn tab_reaches_the_checkbox_and_space_asks_to_check_it(cx: &mut TestAppContext) {
        let (reported, cx) = harness(false, cx);
        crate::ui::test_tab(cx);
        assert!(cx.update(|window, cx| window.focused(cx).is_some()), "Tab did not reach the checkbox");

        crate::ui::test_press("space", cx);
        assert_eq!(reported.take(), [true]);
    }

    #[gpui::test]
    fn tab_skips_a_disabled_checkbox(cx: &mut TestAppContext) {
        let (_, cx) = harness(true, cx);
        crate::ui::test_tab(cx);
        assert!(cx.update(|window, cx| window.focused(cx).is_none()), "Tab reached a disabled checkbox");
    }
}
