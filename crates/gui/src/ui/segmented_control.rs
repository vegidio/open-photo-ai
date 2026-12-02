//! The drawer header's preview-comparison control: `gui_tauri`'s `ToggleGroup` as `DrawerHeader.tsx` styles it, on
//! Kit's base `ToggleGroup` of base `Toggle`s.
//!
//! Kit's styled `ToggleGroup` paints the chosen item in `accent`, which in this palette is the tray's own colour - the
//! same thing `gui_tauri` had to override. The reference raises the chosen item a tier instead (`input` on
//! `secondary`) and dims the others to `muted-foreground`. The primitives bring the roles, the pressed state, focus and
//! Space/Enter; the tray and the items are styled here.
//!
//! Disabled, the items fade to 50% and the tray does not: Radix disables each item (`disabled:opacity-50`), and the
//! group's root carries no opacity of its own.
//!
//! An item can carry a tooltip, shown above it on hover while the control is enabled, as the reference wraps each item
//! in a `Tooltip`. The control keeps the one overlay its items' tooltips share.

use std::rc::Rc;

use gpui_kit::base::{Toggle, ToggleGroup};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{DISABLED_OPACITY, focus_handle, focus_ring, keyboard_focused, tooltip};
use crate::theme::{RADIUS_LG, RADIUS_MD};

/// The tray's `p-0.5`, and the `spacing={0.5}` between items.
const INSET: Pixels = px(2.0);
/// An item's `w-11`.
const ITEM_WIDTH: Pixels = px(44.0);
/// An item's `h-7`.
const ITEM_HEIGHT: Pixels = px(28.0);
/// An icon's `size-4.5`.
const ICON: Pixels = px(18.0);

/// One choice: its value, its icon's asset path, its announced name, and the tooltip shown over it, if any.
pub struct Segment<T> {
    pub value: T,
    pub icon: &'static str,
    pub label: SharedString,
    pub tooltip: Option<SharedString>,
}

type OnChange<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SegmentedControl<T: Copy + PartialEq + 'static> {
    id: ElementId,
    segments: Vec<Segment<T>>,
    selected: Option<T>,
    disabled: bool,
    on_change: Option<OnChange<T>>,
}

impl<T: Copy + PartialEq + 'static> SegmentedControl<T> {
    pub fn new(id: impl Into<ElementId>, segments: Vec<Segment<T>>) -> Self {
        Self { id: id.into(), segments, selected: None, disabled: false, on_change: None }
    }

    /// The chosen value. `None` chooses nothing, which is what the reference shows while disabled.
    pub fn selected(mut self, selected: Option<T>) -> Self {
        self.selected = selected;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with an item's value when it is clicked, or pressed with Space or Enter while focused. Never called while
    /// disabled.
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Copy + PartialEq + 'static> RenderOnce for SegmentedControl<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let disabled = self.disabled;
        // Each item's focus handle, kept under the control's id and the item's index.
        let focus: Vec<FocusHandle> = (0..self.segments.len())
            .map(|index| {
                focus_handle(&ElementId::NamedChild(self.id.clone().into(), index.to_string().into()), window, cx)
            })
            .collect();
        // The bubble the items' tooltips share, kept under the control's id.
        let overlay = tooltip::overlay(ElementId::NamedChild(self.id.clone().into(), "tooltip".into()), window, cx);
        let theme = cx.theme();

        let group = ToggleGroup::new(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(INSET)
            .h_8()
            .p(INSET)
            .rounded(RADIUS_LG)
            .bg(theme.secondary)
            .children(self.segments.into_iter().zip(focus).enumerate().map(|(index, (segment, focus))| {
                let chosen = self.selected == Some(segment.value);
                let ring = keyboard_focused(&focus, window);
                let value = segment.value;

                let item = Toggle::new(index)
                    .pressed(chosen)
                    .disabled(disabled)
                    .track_focus(&focus)
                    .accessibility_label(segment.label)
                    .when_some(self.on_change.clone(), |this, handler| {
                        this.on_change(move |_, _, window, cx| handler(&value, window, cx))
                    })
                    .w(ITEM_WIDTH)
                    .h(ITEM_HEIGHT)
                    .rounded(RADIUS_MD)
                    .text_color(theme.muted_foreground)
                    .styles(|styles| {
                        styles
                            .pressed(|style| style.bg(theme.input).text_color(theme.foreground))
                            .disabled(|style| style.opacity(DISABLED_OPACITY))
                    })
                    .when(!disabled, |this| this.hover(|style| style.text_color(theme.foreground)))
                    .child(Icon::default().path(segment.icon).size(ICON))
                    .when_some(segment.tooltip.filter(|_| !disabled), |this, text| {
                        tooltip::hover(this, text, &overlay)
                    });

                focus_ring(item, ring, theme.transparent, window, cx)
            }));

        // A disabled item takes no hover, so a bubble still up when the control was disabled under the pointer goes.
        if disabled {
            overlay.update(cx, |overlay, cx| overlay.hide(cx));
        }

        div().flex_none().child(group).child(overlay)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, point, px};

    use super::{Segment, SegmentedControl};
    use crate::assets::icon;
    use crate::ui::Reported;

    fn harness(disabled: bool, cx: &mut TestAppContext) -> (Reported<u8>, &mut VisualTestContext) {
        crate::ui::test_harness(cx, move |reported: Reported<u8>| {
            let segment = |value, icon| Segment { value, icon, label: "segment".into(), tooltip: None };
            SegmentedControl::new(
                "modes",
                vec![segment(1, icon::PREVIEW_FULL), segment(2, icon::PREVIEW_SIDE), segment(3, icon::PREVIEW_SPLIT)],
            )
            .selected(Some(1))
            .disabled(disabled)
            .on_change(move |value, _, _| reported.borrow_mut().push(*value))
        })
    }

    /// Clicks the middle of the second item: 2px inset, one 44px item, a 2px gap, then half an item.
    fn click_second(disabled: bool, cx: &mut TestAppContext) -> Vec<u8> {
        let (reported, cx) = harness(disabled, cx);
        cx.simulate_click(point(px(2.0 + 44.0 + 2.0 + 22.0), px(16.0)), Modifiers::default());
        reported.take()
    }

    #[gpui::test]
    fn clicking_an_item_reports_its_value(cx: &mut TestAppContext) {
        assert_eq!(click_second(false, cx), [2]);
    }

    #[gpui::test]
    fn a_disabled_control_reports_nothing(cx: &mut TestAppContext) {
        assert_eq!(click_second(true, cx), Vec::<u8>::new());
    }

    #[gpui::test]
    fn tab_reaches_each_item_in_turn_and_space_chooses_it(cx: &mut TestAppContext) {
        let (reported, cx) = harness(false, cx);
        crate::ui::test_tab(cx);
        crate::ui::test_tab(cx);
        crate::ui::test_press("space", cx);
        assert_eq!(reported.take(), [2]);
    }

    #[gpui::test]
    fn tab_skips_a_disabled_control(cx: &mut TestAppContext) {
        let (_, cx) = harness(true, cx);
        crate::ui::assert_tab_skips(cx);
    }
}
