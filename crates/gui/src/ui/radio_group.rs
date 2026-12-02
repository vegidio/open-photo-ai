//! `gui_tauri`'s `components/ui/radio-group.tsx` as the settings pages draw it (`RADIO_FILL` in `rows.tsx`), on Kit's
//! base `RadioGroup` of base `Radio`s.
//!
//! Kit's styled `Radio` was tried first: its circle is filled with `input` and ringed in `border`, and its label sits
//! beside it at Kit's size, where the reference's is hollow, ringed in `foreground-faint` (`border` all but vanishes on
//! the card), `primary` once chosen, and may carry a tile above it that is a second hit target. The primitives bring
//! the roles, the checked state, focus and Space/Enter; the ring, the dot, the tile and the label are drawn here.
//!
//! The arrow keys move the choice between options, as Radix's group does; the base group leaves that to the
//! application.
//!
//! Two layouts: the options in columns, each with an optional tile above it (the General page's backgrounds), or
//! [`RadioGroup::cards`], each option a bordered card holding its radio, its name, an optional badge and a description
//! (the Performance page's processors, `PerformancePage.tsx`'s `<label data-slot="processor-card">`). The roles, the
//! focus and the keyboard are the same in both.

use std::rc::Rc;

use gpui_kit::base::{Radio, RadioGroup as BaseRadioGroup};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{focus_handle, focus_ring, keyboard_focused};
use crate::theme::{ActiveAppTheme, RADIUS_LG, TEXT_13};

/// The radio's `size-4`.
const RADIO: Pixels = px(16.0);
/// The indicator's `size-2`.
const DOT: Pixels = px(8.0);

/// One option: its value, its label, and what else is drawn with it.
pub struct RadioOption<T> {
    pub value: T,
    /// The option's name, and its radio's accessible name: the description and the badge are not part of it.
    pub label: SharedString,
    /// Drawn above the option in the column layout. Not drawn on a card.
    pub tile: Option<AnyElement>,
    /// The sentence under the name on a card: what choosing it means. Not drawn in the column layout.
    pub description: Option<SharedString>,
    /// Drawn after the name on a card. Not drawn in the column layout.
    pub badge: Option<AnyElement>,
}

impl<T> RadioOption<T> {
    /// An option named `label`, with nothing else drawn.
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self { value, label: label.into(), tile: None, description: None, badge: None }
    }
}

type OnChange<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// Chooses the option at an index.
type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A choice of one among several, laid out in `columns` equal columns.
#[derive(IntoElement)]
pub struct RadioGroup<T: Copy + PartialEq + 'static> {
    id: ElementId,
    options: Vec<RadioOption<T>>,
    selected: Option<T>,
    label: Option<SharedString>,
    columns: u16,
    cards: bool,
    on_change: Option<OnChange<T>>,
}

impl<T: Copy + PartialEq + 'static> RadioGroup<T> {
    pub fn new(id: impl Into<ElementId>, options: Vec<RadioOption<T>>) -> Self {
        Self { id: id.into(), options, selected: None, label: None, columns: 1, cards: false, on_change: None }
    }

    pub fn selected(mut self, selected: Option<T>) -> Self {
        self.selected = selected;
        self
    }

    /// The group's accessible name: what the choice is about, which its options do not say.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// How many columns the options are laid out in, `grid-cols-<n>`. One unless set.
    pub fn columns(mut self, columns: u16) -> Self {
        self.columns = columns.max(1);
        self
    }

    /// Lays the options out as a column of cards, `flex flex-col gap-2.5`, rather than in columns. Each card is
    /// `items-start gap-3 rounded-lg border px-4 py-3.5`, in `primary` on a `primary/6` fill while chosen and in
    /// `border` otherwise, and the whole card is the hit target.
    pub fn cards(mut self) -> Self {
        self.cards = true;
        self
    }

    /// Called with an option's value when it is chosen: by a press on its radio, its tile, its label or its card, by
    /// Space or Enter on its radio, or by an arrow key moving the choice to it.
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Copy + PartialEq + 'static> RenderOnce for RadioGroup<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.options.len();
        let focus: Vec<FocusHandle> = (0..count)
            .map(|index| {
                focus_handle(&ElementId::NamedChild(self.id.clone().into(), index.to_string().into()), window, cx)
            })
            .collect();
        let values: Vec<T> = self.options.iter().map(|option| option.value).collect();
        let chosen = values.iter().position(|value| Some(*value) == self.selected);
        let theme = cx.theme();
        let (primary, transparent, border) = (theme.primary, theme.transparent, theme.border);
        let (faint, dim) = (cx.app_theme().foreground_faint, cx.app_theme().foreground_dim);
        let cards = self.cards;

        // Chooses `index` and gives its radio focus, so the keyboard carries on from there.
        let choose: Choose = Rc::new({
            let (focus, on_change, values) = (focus.clone(), self.on_change.clone(), values.clone());
            move |index, window, cx| {
                if let Some(handle) = focus.get(index) {
                    handle.focus(window, cx);
                }
                if let (Some(value), Some(handler)) = (values.get(index), on_change.as_ref()) {
                    handler(value, window, cx);
                }
            }
        });

        let options = self
            .options
            .into_iter()
            .zip(focus.iter().cloned())
            .enumerate()
            .map(|(index, (option, focus))| {
                let checked = chosen == Some(index);
                let ring = keyboard_focused(&focus, window);
                let pick = {
                    let choose = choose.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| choose(index, window, cx)
                };

                let radio = Radio::new((self.id.clone(), format!("radio-{index}")))
                    .checked(checked)
                    .track_focus(&focus)
                    .accessibility_label(option.label.clone())
                    .set_position(index + 1, count)
                    .on_change({
                        let pick = pick.clone();
                        move |_, event, window, cx| {
                            // The radio's own press, so the card it sits in does not choose it a second time.
                            cx.stop_propagation();
                            pick(event, window, cx)
                        }
                    })
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(RADIO)
                    .rounded_full()
                    .border_1()
                    .border_color(faint)
                    .shadow_xs()
                    .styles(|styles| styles.checked(|style| style.border_color(primary)))
                    .when(checked, |this| {
                        this.child(
                            div()
                                .debug_selector({
                                    let id = self.id.clone();
                                    move || format!("{id}-dot-{index}")
                                })
                                .size(DOT)
                                .rounded_full()
                                .bg(primary),
                        )
                    });
                let radio = focus_ring(radio, ring, if checked { primary } else { faint }, window, cx);

                if cards {
                    // `text-sm` beside the badge, and the description at `text-xs leading-[1.55]`.
                    let name = div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .line_height(px(20.0))
                        .child(div().child(option.label))
                        .children(option.badge);
                    let description = option.description.map(|description| {
                        div()
                            .debug_selector({
                                let id = self.id.clone();
                                move || format!("{id}-description-{index}")
                            })
                            .text_xs()
                            .line_height(relative(1.55))
                            .text_color(dim)
                            .child(description)
                    });

                    return div()
                        .id((self.id.clone(), format!("card-{index}")))
                        .debug_selector({
                            let id = self.id.clone();
                            move || format!("{id}-card-{index}")
                        })
                        .flex()
                        .items_start()
                        .gap_3()
                        .rounded(RADIUS_LG)
                        .border_1()
                        .border_color(if checked { primary } else { border })
                        .when(checked, |this| this.bg(primary.opacity(0.06)))
                        .px_4()
                        .py(px(14.0))
                        .cursor_pointer()
                        .when(!checked, |this| this.on_click(pick))
                        // `mt-0.5`: the radio's middle on the name's.
                        .child(div().flex_none().mt(px(2.0)).child(radio))
                        .child(div().flex().flex_col().min_w_0().gap_1().child(name).children(description))
                        .into_any_element();
                }

                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(10.0))
                    .when_some(option.tile, |this, tile| {
                        this.child(
                            div()
                                .id((self.id.clone(), format!("tile-{index}")))
                                .debug_selector({
                                    let id = self.id.clone();
                                    move || format!("{id}-tile-{index}")
                                })
                                .cursor_pointer()
                                .when(!checked, |this| this.on_click(pick.clone()))
                                .child(tile),
                        )
                    })
                    .child(
                        div().flex().min_w_0().items_center().gap_2().child(radio).child(
                            div()
                                .id((self.id.clone(), format!("label-{index}")))
                                .debug_selector({
                                    let id = self.id.clone();
                                    move || format!("{id}-label-{index}")
                                })
                                .cursor_pointer()
                                .truncate()
                                .text_size(TEXT_13)
                                .line_height(px(19.5))
                                .when(!checked, |this| this.on_click(pick))
                                .child(option.label),
                        ),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        // The arrow keys move the choice, wrapping at either end, from whichever radio has focus.
        let step = move |delta: isize, window: &mut Window, cx: &mut App| {
            let Some(from) = focus.iter().position(|handle| handle.is_focused(window)) else { return };
            let to = (from as isize + delta).rem_euclid(count as isize) as usize;
            choose(to, window, cx);
        };

        BaseRadioGroup::new(self.id)
            .axis(if self.columns > 1 && !cards { Axis::Horizontal } else { Axis::Vertical })
            .when_some(self.label, |this, label| this.aria_label(label))
            .on_key_down(move |event, window, cx| {
                let delta = match event.keystroke.key.as_str() {
                    "down" | "right" => 1,
                    "up" | "left" => -1,
                    _ => return,
                };
                cx.stop_propagation();
                step(delta, window, cx);
            })
            .map(|this| {
                if cards {
                    this.flex().flex_col().gap(px(10.0))
                } else {
                    this.grid().grid_cols(self.columns).gap_3()
                }
            })
            .bg(transparent)
            .children(options)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{IntoElement, Modifiers, ParentElement, Styled, TestAppContext, VisualTestContext, div, px};

    use super::{RadioGroup, RadioOption};
    use crate::ui::Reported;

    fn harness(cx: &mut TestAppContext) -> (Reported<u8>, &mut VisualTestContext) {
        crate::ui::test_harness(cx, move |reported: Reported<u8>| {
            let option = |value: u8, label: &'static str| RadioOption {
                tile: Some(div().h(px(52.0)).w_full().into_any_element()),
                ..RadioOption::new(value, label)
            };
            div().w(px(400.0)).child(
                RadioGroup::new("group", vec![option(1, "One"), option(2, "Two"), option(3, "Three")])
                    .selected(Some(1))
                    .label("Numbers")
                    .columns(3)
                    .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
            )
        })
    }

    #[gpui::test]
    fn a_press_on_a_tile_or_a_label_chooses_that_option(cx: &mut TestAppContext) {
        let (reported, cx) = harness(cx);

        let tile = cx.debug_bounds("group-tile-1").expect("the tile is drawn");
        cx.simulate_click(tile.center(), Modifiers::default());
        let label = cx.debug_bounds("group-label-2").expect("the label is drawn");
        cx.simulate_click(label.center(), Modifiers::default());

        assert_eq!(reported.take(), [2, 3]);
    }

    #[gpui::test]
    fn a_press_on_the_chosen_option_reports_nothing(cx: &mut TestAppContext) {
        let (reported, cx) = harness(cx);

        let tile = cx.debug_bounds("group-tile-0").unwrap();
        cx.simulate_click(tile.center(), Modifiers::default());

        assert!(reported.take().is_empty());
    }

    #[gpui::test]
    fn arrow_keys_move_the_choice(cx: &mut TestAppContext) {
        let (reported, cx) = harness(cx);
        crate::ui::test_tab(cx);
        assert!(cx.update(|window, cx| window.focused(cx).is_some()), "Tab did not reach a radio");

        cx.simulate_keystrokes("right");
        cx.simulate_keystrokes("left");
        cx.simulate_keystrokes("left");

        assert_eq!(reported.take(), [2, 1, 3]);
    }

    fn cards(cx: &mut TestAppContext) -> (Reported<u8>, &mut VisualTestContext) {
        crate::ui::test_harness(cx, move |reported: Reported<u8>| {
            let option = |value: u8, label: &'static str| RadioOption {
                description: Some(format!("What choosing {label} means.").into()),
                badge: (value == 1).then(|| div().child("Badge").into_any_element()),
                ..RadioOption::new(value, label)
            };
            div().w(px(400.0)).child(
                RadioGroup::new("cards", vec![option(1, "One"), option(2, "Two"), option(3, "Three")])
                    .selected(Some(1))
                    .label("Numbers")
                    .cards()
                    .on_change(move |value, _, _| reported.borrow_mut().push(*value)),
            )
        })
    }

    #[gpui::test]
    fn cards_are_stacked_and_only_the_chosen_one_shows_its_dot(cx: &mut TestAppContext) {
        let (_, cx) = cards(cx);

        let (first, second) = (cx.debug_bounds("cards-card-0").unwrap(), cx.debug_bounds("cards-card-1").unwrap());
        assert_eq!(second.top() - first.bottom(), px(10.0), "the cards are not a gap-2.5 column");
        assert_eq!(first.left(), second.left());
        assert!(cx.debug_bounds("cards-dot-0").is_some(), "the chosen card shows no dot");
        assert!(cx.debug_bounds("cards-dot-1").is_none());
    }

    #[gpui::test]
    fn a_press_on_a_cards_description_or_its_radio_chooses_it_once(cx: &mut TestAppContext) {
        let (reported, cx) = cards(cx);

        let description = cx.debug_bounds("cards-description-1").expect("the description is drawn");
        cx.simulate_click(description.center(), Modifiers::default());
        let card = cx.debug_bounds("cards-card-2").unwrap();
        // The radio: `px-4` in, `py-3.5` and `mt-0.5` down, 16px across.
        cx.simulate_click(card.origin + gpui_kit::point(px(17.0 + 8.0), px(15.0 + 2.0 + 8.0)), Modifiers::default());

        assert_eq!(reported.take(), [2, 3]);
    }

    #[gpui::test]
    fn arrow_keys_move_the_choice_between_cards(cx: &mut TestAppContext) {
        let (reported, cx) = cards(cx);
        crate::ui::test_tab(cx);

        cx.simulate_keystrokes("down");
        cx.simulate_keystrokes("up");
        cx.simulate_keystrokes("up");

        assert_eq!(reported.take(), [2, 1, 3]);
    }
}
