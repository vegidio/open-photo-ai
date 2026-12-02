//! `gui_tauri`'s `components/ui/checkbox.tsx`, on Kit's base `Checkbox` > `CheckboxIndicator`: `size-4 rounded-sm
//! border-input`, filled `primary` with a tick when checked, and a dash on the bare box when indeterminate (Radix's
//! `data-state` is then not `checked`). Kit's styled checkbox draws its own box; the primitive brings the role, the
//! three states, focus and Space, and the sizes and colours are set here.
//!
//! The drawer's thumbnails draw it larger and over a photograph (`DrawerItem.tsx`: `size-[18px] border-white/70
//! bg-background/55`): [`Checkbox::size`] and [`Checkbox::overlay`], the same primitive with the application's other
//! size and colours rather than a second checkbox.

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

/// What a change handler is handed: the value the checkbox asks to be set to - `false` from checked, `true` from
/// either of the other two, as Radix reports it.
type OnChange = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    state: CheckboxState,
    disabled: bool,
    label: Option<SharedString>,
    on_change: Option<OnChange>,
    size: Pixels,
    overlay: bool,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            state: CheckboxState::Unchecked,
            disabled: false,
            label: None,
            on_change: None,
            size: BOX,
            overlay: false,
        }
    }

    /// What the checkbox shows. `Unchecked` unless set; `Indeterminate` is Radix's some-but-not-all.
    pub fn state(mut self, state: CheckboxState) -> Self {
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
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The box's side, when it is not the reference's `size-4`. The mark inside keeps its own size.
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Drawn over a photograph rather than a surface: a `white/70` border, on `background/55` while not checked, so it
    /// reads against whatever is behind it. Checked, it is filled `primary` as anywhere else.
    pub fn overlay(mut self, overlay: bool) -> Self {
        self.overlay = overlay;
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.id, window, cx);
        let ring = keyboard_focused(&focus, window);
        let theme = cx.theme();
        let state = self.state;

        // The tick is Kit's (stroke 2): the frame this slice draws never shows a checked box, so it is not among the
        // vendored stroke-1.5 icons yet.
        let mark = match state {
            CheckboxState::Unchecked => None,
            CheckboxState::Checked => {
                Some(Icon::default().path("icons/check.svg").text_color(theme.primary_foreground))
            }
            CheckboxState::Indeterminate => Some(Icon::default().path(icon::MINUS).text_color(theme.foreground)),
        };
        // The overlay's border is the design's `white/70` in every state, as the reference's class replaces the
        // border colour outright.
        let border = match (self.overlay, state) {
            (true, _) => white().opacity(0.7),
            (false, CheckboxState::Checked) => theme.primary,
            (false, _) => theme.input,
        };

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
            .size(self.size)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(border)
            .when(self.overlay, |this| this.bg(theme.background.opacity(0.55)))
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
    use gpui_kit as gpui;
    use gpui_kit::{
        InteractiveElement, Modifiers, ParentElement, Styled, TestAppContext, VisualTestContext, point, px,
    };

    use super::Checkbox;
    use crate::ui::Reported;

    fn harness(disabled: bool, cx: &mut TestAppContext) -> (Reported<bool>, &mut VisualTestContext) {
        crate::ui::test_harness(cx, move |reported: Reported<bool>| {
            Checkbox::new("checkbox")
                .disabled(disabled)
                .on_change(move |value, _, _| reported.borrow_mut().push(*value))
        })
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
    fn the_overlay_checkbox_is_eighteen_pixels_and_still_asks_to_check(cx: &mut TestAppContext) {
        let (reported, cx) = crate::ui::test_harness(cx, |reported: Reported<bool>| {
            gpui_kit::div().flex().child(
                gpui_kit::div().debug_selector(|| "overlay-box".into()).child(
                    Checkbox::new("overlay")
                        .size(px(18.0))
                        .overlay(true)
                        .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
                ),
            )
        });

        let bounds = cx.debug_bounds("overlay-box").expect("the checkbox is drawn");
        assert_eq!((bounds.size.width, bounds.size.height), (px(18.0), px(18.0)));
        cx.simulate_click(bounds.center(), Modifiers::default());
        assert_eq!(reported.take(), [true]);
    }

    #[gpui::test]
    fn tab_skips_a_disabled_checkbox(cx: &mut TestAppContext) {
        let (_, cx) = harness(true, cx);
        crate::ui::assert_tab_skips(cx);
    }
}
