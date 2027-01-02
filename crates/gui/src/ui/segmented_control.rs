//! The drawer header's preview-comparison control, on Kit's base `ToggleGroup` of base `Toggle`s.
//!
//! Kit's styled `ToggleGroup` paints the chosen item in `accent`, which in this palette is the tray's own colour. The
//! design raises the chosen item a tier instead (`input` on `secondary`) and dims the others to `muted-foreground`. The
//! primitives bring the roles, the pressed state, focus and Space/Enter; the tray and the items are styled here. The
//! control is one tab stop, entered on the chosen item, and the arrows move focus between the items that are enabled. They
//! are bound in a context the control has while the keyboard is on it, ahead of the shell's, where left and right step
//! through the images.
//!
//! Disabled, the items fade to 50% and the tray does not: each item is disabled on its own, and the group's root
//! carries no opacity of its own.
//!
//! An item can carry a tooltip, shown above it on hover while the control is enabled. The control keeps the one overlay
//! its items' tooltips share.
//!
//! **Labelled** ([`SegmentedControl::labelled`]) is the Object Removal dialog's Mode and Tool (screen 20b): the items
//! share the control's whole width, each 32px tall with its 15px icon and its name in 13px text, on a `background` tray
//! padded 4px and rounded 8px. An item can be disabled on its own ([`Segment::disabled`]): it fades to 50%, takes no
//! press, and keeps its tooltip, which says why.
//!
//! An item without an icon ([`Segment::text`]) is for a labelled control, as the Settings dialog's Metadata (screen 18d)
//! is: 28px tall, and never narrower than its name, so a longer translation widens the control instead of being cut.

use std::rc::Rc;

use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::base::{Toggle, ToggleGroup};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::roving::{self, rover};
use super::{DISABLED_OPACITY, focus_ring, item_focus_handles, keyboard_focused, tooltip};
use crate::theme::{RADIUS_LG, RADIUS_MD, TEXT_13};

/// The key context the arrows are bound in.
const CONTEXT: &str = "SegmentedControl";

/// Installs the arrows that move focus between a control's items.
pub fn init(cx: &mut App) {
    roving::bind_keys(CONTEXT, cx);
}

/// The tray's padding, and the spacing between items.
const INSET: Pixels = px(2.0);
/// An item's width.
const ITEM_WIDTH: Pixels = px(44.0);
/// An item's height.
const ITEM_HEIGHT: Pixels = px(28.0);
/// An icon's side.
const ICON: Pixels = px(18.0);
/// A labelled control's tray padding and spacing between items.
const LABELLED_INSET: Pixels = px(4.0);
/// A labelled item's height.
const LABELLED_HEIGHT: Pixels = px(32.0);
/// A labelled item's height when it has no icon.
const TEXT_HEIGHT: Pixels = px(28.0);
/// A text-only item's horizontal padding.
const TEXT_PADDING: Pixels = px(8.0);
/// A labelled item's icon.
const LABELLED_ICON: Pixels = px(15.0);

/// One choice: its value, its icon's asset path, if it has one, its announced name, and the tooltip shown over it, if any.
pub struct Segment<T> {
    pub value: T,
    pub icon: Option<&'static str>,
    pub label: SharedString,
    pub tooltip: Option<SharedString>,
    /// Unavailable on its own, while the rest of the control is not.
    pub disabled: bool,
}

impl<T> Segment<T> {
    /// An available item.
    pub fn new(value: T, icon: &'static str, label: impl Into<SharedString>, tooltip: Option<SharedString>) -> Self {
        Self { value, icon: Some(icon), label: label.into(), tooltip, disabled: false }
    }

    /// An available item that is only its name, for a [labelled](SegmentedControl::labelled) control.
    pub fn text(value: T, label: impl Into<SharedString>) -> Self {
        Self { value, icon: None, label: label.into(), tooltip: None, disabled: false }
    }
}

type OnChange<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SegmentedControl<T: Copy + PartialEq + 'static> {
    id: ElementId,
    segments: Vec<Segment<T>>,
    selected: Option<T>,
    disabled: bool,
    labelled: bool,
    on_change: Option<OnChange<T>>,
}

impl<T: Copy + PartialEq + 'static> SegmentedControl<T> {
    pub fn new(id: impl Into<ElementId>, segments: Vec<Segment<T>>) -> Self {
        Self { id: id.into(), segments, selected: None, disabled: false, labelled: false, on_change: None }
    }

    /// The chosen value. `None` chooses nothing, which is what the drawer shows while disabled.
    pub fn selected(mut self, selected: Option<T>) -> Self {
        self.selected = selected;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draws each item with its name beside its icon, the items sharing the control's width.
    pub fn labelled(mut self) -> Self {
        self.labelled = true;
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
        let labelled = self.labelled;
        // Each item's focus handle, kept under the control's id and the item's index.
        let focus = item_focus_handles(&self.id, self.segments.len(), window, cx);
        // The bubble the items' tooltips share, kept under the control's id.
        let overlay = tooltip::overlay(ElementId::NamedChild(self.id.clone().into(), "tooltip".into()), window, cx);
        let theme = cx.theme();

        let enabled: Vec<FocusHandle> = self
            .segments
            .iter()
            .zip(&focus)
            .filter(|(segment, _)| !disabled && !segment.disabled)
            .map(|(_, focus)| focus.clone())
            .collect();

        let group = ToggleGroup::new(self.id.clone())
            // Only while the keyboard is on it: a control with a context keeps focus after a click, and the arrows are
            // the shell's then.
            .when(focus.iter().any(|focus| keyboard_focused(focus, window)), |group| group.key_context(CONTEXT))
            .on_action(rover::<SelectLeft>(-1, &enabled))
            .on_action(rover::<SelectRight>(1, &enabled))
            .on_action(rover::<SelectUp>(-1, &enabled))
            .on_action(rover::<SelectDown>(1, &enabled))
            .flex()
            .items_center()
            .map(|group| match labelled {
                true => group.w_full().gap(LABELLED_INSET).p(LABELLED_INSET).rounded(px(8.0)).bg(theme.background),
                false => group.flex_none().gap(INSET).h_8().p(INSET).rounded(RADIUS_LG).bg(theme.secondary),
            })
            .children(self.segments.into_iter().zip(focus).enumerate().map(|(index, (segment, focus))| {
                let chosen = self.selected == Some(segment.value);
                let ring = keyboard_focused(&focus, window);
                let value = segment.value;
                let item_disabled = disabled || segment.disabled;
                let text_only = segment.icon.is_none();
                let icon = segment.icon.map(|path| Icon::default().path(path));
                let id = self.id.clone();

                let item = Toggle::new(index)
                    .debug_selector(move || format!("{id}-{index}"))
                    .pressed(chosen)
                    .disabled(item_disabled)
                    .track_focus(&focus)
                    .accessibility_label(segment.label.clone())
                    .when_some(self.on_change.clone().filter(|_| !item_disabled), |this, handler| {
                        this.on_change(move |_, _, window, cx| handler(&value, window, cx))
                    })
                    .rounded(RADIUS_MD)
                    .text_color(theme.muted_foreground)
                    .styles(|styles| {
                        styles
                            .pressed(|style| style.bg(theme.input).text_color(theme.foreground))
                            .disabled(|style| style.opacity(DISABLED_OPACITY))
                    })
                    .when(!item_disabled, |this| this.hover(|style| style.text_color(theme.foreground)))
                    .map(|item| match labelled {
                        true => item
                            .flex()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .h(if text_only { TEXT_HEIGHT } else { LABELLED_HEIGHT })
                            .when(text_only, |item| item.px(TEXT_PADDING).whitespace_nowrap())
                            .text_size(TEXT_13)
                            .children(icon.map(|icon| icon.size(LABELLED_ICON)))
                            .child(segment.label.clone()),
                        false => item.w(ITEM_WIDTH).h(ITEM_HEIGHT).children(icon.map(|icon| icon.size(ICON))),
                    })
                    // A disabled item keeps its tooltip, which says why it is unavailable; a disabled control does not.
                    .when_some(segment.tooltip.filter(|_| !disabled), |this, text| {
                        tooltip::hover(this, text, &overlay)
                    });

                let item = focus_ring(item, ring, theme.transparent, window, cx);
                match labelled {
                    true => div().flex_1().when(!text_only, |this| this.min_w_0()).child(item).into_any_element(),
                    false => item.into_any_element(),
                }
            }));

        // A disabled item takes no hover, so a bubble still up when the control was disabled under the pointer goes.
        if disabled {
            overlay.update(cx, |overlay, cx| overlay.hide(cx));
        }

        div().when(labelled, |this| this.w_full()).flex_none().child(group).child(overlay)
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
            let segment = |value, icon| Segment::new(value, icon, "segment", None);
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
    fn a_text_only_control_is_28px_tall_items_and_reports_the_one_chosen(cx: &mut TestAppContext) {
        let (reported, cx) = crate::ui::test_harness(cx, move |reported: Reported<u8>| {
            SegmentedControl::new("words", vec![Segment::text(1, "Keep all"), Segment::text(2, "Remove all")])
                .labelled()
                .selected(Some(1))
                .on_change(move |value, _, _| reported.borrow_mut().push(*value))
        });
        let second = cx.debug_bounds("words-1").expect("the second item is not drawn");
        assert_eq!(second.size.height, px(28.0));

        cx.simulate_click(second.center(), Modifiers::default());
        assert_eq!(reported.take(), [2]);
    }

    #[gpui::test]
    fn a_disabled_control_reports_nothing(cx: &mut TestAppContext) {
        assert_eq!(click_second(true, cx), Vec::<u8>::new());
    }

    #[gpui::test]
    fn the_arrows_reach_each_item_in_turn_and_space_chooses_it(cx: &mut TestAppContext) {
        let (reported, cx) = harness(false, cx);
        crate::ui::test_tab(cx);
        cx.simulate_keystrokes("right");
        crate::ui::test_press("space", cx);
        assert_eq!(reported.take(), [2]);
    }

    #[gpui::test]
    fn the_arrows_skip_a_disabled_item(cx: &mut TestAppContext) {
        let (reported, cx) = crate::ui::test_harness(cx, move |reported: Reported<u8>| {
            let segments = vec![
                Segment::text(1, "One"),
                Segment { disabled: true, ..Segment::text(2, "Two") },
                Segment::text(3, "Three"),
            ];
            SegmentedControl::new("words", segments)
                .labelled()
                .selected(Some(1))
                .on_change(move |value, _, _| reported.borrow_mut().push(*value))
        });
        crate::ui::test_tab(cx);
        cx.simulate_keystrokes("right");
        crate::ui::test_press("space", cx);
        assert_eq!(reported.take(), [3]);
    }

    #[gpui::test]
    fn tab_skips_a_disabled_control(cx: &mut TestAppContext) {
        let (_, cx) = harness(true, cx);
        crate::ui::assert_tab_skips(cx);
    }
}
