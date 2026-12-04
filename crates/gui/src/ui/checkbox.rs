//! `gui_tauri`'s `components/ui/checkbox.tsx`, on Kit's base `Checkbox` > `CheckboxIndicator`: `size-4 rounded-sm
//! border-input`, filled `primary` with a tick when checked, and a dash on the bare box when indeterminate (Radix's
//! `data-state` is then not `checked`). Kit's styled checkbox draws its own box; the primitive brings the role, the
//! three states, focus and Space, and the sizes and colours are set here.
//!
//! The drawer's thumbnails draw it larger and over a photograph (`DrawerItem.tsx`: `size-[18px] border-white/70
//! bg-background/55`): [`Checkbox::size`] and [`Checkbox::overlay`], the same primitive with the application's other
//! size and colours rather than a second checkbox.
//!
//! **With a label** ([`Checkbox::text`]) it is the reference's `<label htmlFor>` around its checkbox: the primitive's
//! root is the whole row, so a press anywhere on the label operates it and the label names it, and the 16px box is an
//! element inside, drawn from the known state, which carries the focus ring as the reference rings the Radix button
//! rather than the `<label>`. The row's own layout is the caller's, through [`Styled`]. Without a label the root is the
//! box, as before.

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
    text: Option<SharedString>,
    on_change: Option<OnChange>,
    size: Pixels,
    overlay: bool,
    selector: Option<String>,
    style: StyleRefinement,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            state: CheckboxState::Unchecked,
            disabled: false,
            label: None,
            text: None,
            on_change: None,
            size: BOX,
            overlay: false,
            selector: None,
            style: StyleRefinement::default(),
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

    /// The name announced for the checkbox, where it shows no [`text`](Self::text) of its own.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The label drawn after the box, as part of the checkbox: pressing it operates the checkbox and it names it. The
    /// row's layout (gap, height, padding, text size) is set on the checkbox through [`Styled`].
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// A selector the tests find the checkbox's root by.
    pub fn debug_selector(mut self, selector: impl FnOnce() -> String) -> Self {
        self.selector = Some(selector());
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

impl Styled for Checkbox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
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

        let mark = mark.map(|mark| CheckboxIndicator::new().state(state).flex().child(mark.size(INDICATOR)));
        let checkbox = BaseCheckbox::new(self.id)
            .state(state)
            .disabled(self.disabled)
            .track_focus(&focus)
            .when_some(self.label.or_else(|| self.text.clone()), |this, label| this.accessibility_label(label))
            .when_some(self.on_change, |this, handler| {
                this.on_change(move |next, _, window, cx| handler(&(next == CheckboxState::Checked), window, cx))
            })
            .when_some(self.selector, |this, selector| this.debug_selector(move || selector))
            .styles(|styles| styles.disabled(|style| style.opacity(DISABLED_OPACITY)));

        let Some(text) = self.text else {
            // The root is the box.
            let mut checkbox = checkbox
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(self.size)
                .rounded(RADIUS_SM)
                .border_1()
                .border_color(border)
                .when(self.overlay, |this| this.bg(theme.background.opacity(0.55)))
                .styles(|styles| styles.checked(|style| style.bg(theme.primary)))
                .when_some(mark, |this, mark| this.child(mark));
            checkbox.style().refine(&self.style);
            return focus_ring(checkbox, ring, border, window, cx).into_any_element();
        };

        // The root is the row; the box inside is drawn from the state, and rings with the root's focus.
        let checked = state == CheckboxState::Checked;
        let tick_box = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.size)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(border)
            .when(self.overlay && !checked, |this| this.bg(theme.background.opacity(0.55)))
            .when(checked, |this| this.bg(theme.primary))
            // The box keeps its own `disabled:opacity-50` inside the row's, as the reference's Radix button does
            // inside its `has-[:disabled]:opacity-50` label.
            .when(self.disabled, |this| this.opacity(DISABLED_OPACITY))
            .when_some(mark, |this, mark| this.child(mark));
        let mut checkbox =
            checkbox.flex().items_center().child(focus_ring(tick_box, ring, border, window, cx)).child(text);
        checkbox.style().refine(&self.style);
        checkbox.into_any_element()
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

    /// A labelled checkbox laid out as the drawer's Select all row, whose label reads `Select all`.
    fn labelled(disabled: bool, cx: &mut TestAppContext) -> (Reported<bool>, &mut VisualTestContext) {
        crate::ui::test_harness(cx, move |reported: Reported<bool>| {
            gpui_kit::div().flex().child(
                Checkbox::new("labelled")
                    .text("Select all")
                    .debug_selector(|| "labelled".into())
                    .disabled(disabled)
                    .gap_2()
                    .h_8()
                    .px_2()
                    .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
            )
        })
    }

    /// A point on the label's text: past the 8px padding, the 16px box and the 8px gap.
    fn on_the_text(cx: &mut VisualTestContext) -> gpui_kit::Point<gpui_kit::Pixels> {
        let row = cx.debug_bounds("labelled").expect("the checkbox is drawn");
        assert!(row.size.width > px(48.0), "the label is not inside the checkbox: {row:?}");
        point(row.left() + px(40.0), row.center().y)
    }

    #[gpui::test]
    fn pressing_the_label_asks_to_check_it(cx: &mut TestAppContext) {
        let (reported, cx) = labelled(false, cx);
        let at = on_the_text(cx);
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(reported.take(), [true]);
    }

    #[gpui::test]
    fn a_disabled_checkbox_ignores_a_press_on_its_label(cx: &mut TestAppContext) {
        let (reported, cx) = labelled(true, cx);
        let at = on_the_text(cx);
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(reported.take(), Vec::<bool>::new());
    }

    #[gpui::test]
    fn the_label_names_the_checkbox(cx: &mut TestAppContext) {
        let (_, cx) = labelled(false, cx);
        let named = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .filter(|node| node.role() == Some(gpui_kit::Role::CheckBox))
                .map(|node| node.label().map(str::to_owned))
                .collect::<Vec<_>>()
        });
        assert_eq!(named, [Some("Select all".to_owned())], "the label and the box are not one named checkbox");
    }

    #[gpui::test]
    fn the_labelled_box_is_sixteen_pixels_at_the_rows_start(cx: &mut TestAppContext) {
        let (_, cx) = labelled(false, cx);
        let row = cx.debug_bounds("labelled").unwrap();
        let tick_box = cx.update(|window, _| {
            let scaled = row.scale(window.scale_factor());
            let side = 16.0 * window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .rfind(|quad| {
                    (quad.bounds.size.width.0 - side).abs() < 0.5 && (quad.bounds.size.height.0 - side).abs() < 0.5
                })
                .map(|quad| (quad.bounds.origin.x - scaled.origin.x).0 / window.scale_factor())
        });
        assert_eq!(tick_box, Some(8.0), "the 16px box is not drawn after the row's 8px padding");
    }

    #[gpui::test]
    fn tab_skips_a_disabled_checkbox(cx: &mut TestAppContext) {
        let (_, cx) = harness(true, cx);
        crate::ui::assert_tab_skips(cx);
    }
}
