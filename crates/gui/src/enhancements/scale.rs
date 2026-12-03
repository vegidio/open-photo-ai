//! An upscale's Scale control (screen 11): `gui_tauri`'s `features/enhancements/ScaleControl.tsx` and the scale half of
//! `UpscaleOptions.tsx`.
//!
//! A typed multiplier with an `x` unit, a Max shortcut, and the 1x / 2x / 4x shortcuts beside a Custom marker. Its
//! bounds are the selected model's own published `scale` range, read from the catalogue, so this crate holds no
//! numbers of its own.
//!
//! **The field holds text, the entry holds the value.** `1.` and an empty field are states of the field that no scale
//! corresponds to, so the text lives in a [`ScaleField`] the row keeps, beside its popover, while the value lives on the
//! list. What a keystroke does is `ScaleControl.onType`'s:
//!
//! - an empty field, a trailing `.`, or a value below the minimum is held, and nothing is written: each is a prefix of
//!   the value being typed, and rewriting the field under it would make `1.5` (or, in a range starting above 1, `12`)
//!   unreachable;
//! - text that is not a number is ignored;
//! - anything else is written, brought inside the range, and the field is rewritten only where bringing it inside
//!   changed it: `12` becomes `8` as it is typed, since nothing longer is back in range.
//!
//! **A typed value is written once typing pauses**, [`TYPING_PAUSE`] after the last keystroke, as the Intensity field's
//! is: every write re-runs the chain, so writing at each keystroke would start a 2x run on the way to `2.5` and throw it
//! away. The field still shows a clamped value at once; only the write waits. A keystroke that is held (an emptied
//! field, a trailing `.`) drops a waiting write, and leaving the field settles what it holds at once.
//!
//! Leaving the field (moving focus away, or Enter) settles a held value inside the range, or back to the entry's value
//! where the text is not a number. A value that did not change writes nothing, so tabbing through costs no run.
//!
//! When the entry changes from elsewhere (a shortcut, Max), the field is reseeded from it unless it has focus: the
//! [`ScaleField`] observes the list, which is the reference's `useEffect([value])`, so drawing the panel writes nothing.
//!
//! **Which GPUI-Kit layer.** The field is Kit's styled `Input`, with its suffix slot holding the unit; Max is the
//! application's secondary `Button`; the shortcuts are Kit's base `ToggleGroup` of base `Toggle`s, styled here as the
//! model tray's are, since Kit's styled group paints the chosen item in `accent`. The base group brings no roving focus,
//! so the shortcuts take the tray's: the chosen one is the group's only tab stop, the arrows move focus between them
//! (wrapping at either end), and Space or Enter chooses the focused one, as in the reference's Radix `ToggleGroup`.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::base::{Toggle, ToggleGroup};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::{Input as KitInput, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::{Family, Scale};
use rust_i18n::t;

use super::entry::{Amount, scale_text};
use super::intensity::TYPING_PAUSE;
use super::{Enhancement, enhancements};
use crate::theme::{RADIUS_LG, RADIUS_MD, TEXT_13};
use crate::ui::roving::rover;
use crate::ui::{Button, ButtonVariant, focus_handle, focus_ring, keyboard_focused};

/// The shortcuts' key context, where the arrows move between them.
pub const CONTEXT: &str = "ScaleShortcuts";

/// The multipliers offered as shortcuts, in the order the design draws them.
const SHORTCUTS: [f64; 3] = [1.0, 2.0, 4.0];

/// The field's and Max's `h-8.5`.
const FIELD_HEIGHT: Pixels = px(34.0);

/// A shortcut's `h-7.5`.
const SHORTCUT_HEIGHT: Pixels = px(30.0);

/// The field's `px-2.5`.
const FIELD_PADDING: Pixels = px(10.0);

/// Where the field and Max start before sharing the row's free space equally. Both are `flex-1`, and CSS takes that
/// zero basis from the content box, so each one starts from its own padding and border: the field's `px-2.5` and 1px
/// border, Max's `px-4`. GPUI takes the basis from the border box, so the starting widths are given here. The running
/// `gui_tauri` draws them 126 and 136 wide in its 296px panel, and these reproduce that.
const FIELD_BASIS: Pixels = px(22.0);
const MAX_BASIS: Pixels = px(32.0);

/// What the field holds: its text, which is not always a scale, and the image whose upscale it edits.
pub struct ScaleField {
    path: PathBuf,
    input: Entity<InputState>,
    /// The timer writing a typed scale once typing pauses. Dropping it cancels the write.
    pending: Option<Task<()>>,
    _input: Subscription,
    _list: Subscription,
}

impl ScaleField {
    /// The field of the upscale on the image at `path`, seeded from its entry, and following it from then on.
    pub fn new(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, |field, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => field.typed(window, cx),
            InputEvent::PressEnter { .. } | InputEvent::Blur => field.leave(window, cx),
            InputEvent::Focus => {}
        });
        let list = cx.observe_in(&enhancements(cx), window, |field, _, window, cx| field.follow(window, cx));
        let field = Self { path, input, pending: None, _input: subscription, _list: list };
        field.follow(window, cx);
        field
    }

    /// The entry changed from elsewhere (a shortcut, Max, or the list written from anywhere): the field shows its
    /// value again, unless the user is typing in it. The reference's `useEffect([value])`.
    fn follow(&self, window: &mut Window, cx: &mut App) {
        let Some(scale) = self.current(cx).and_then(scale_of) else { return };
        let shown = scale_text(scale);
        if !self.input.focus_handle(cx).is_focused(window) && self.input.read(cx).value().as_ref() != shown {
            self.reseed(shown, window, cx);
        }
    }

    /// The upscale on the list now, if it is still there.
    fn current(&self, cx: &App) -> Option<Enhancement> {
        enhancements(cx).read(cx).find(&self.path, Family::Upscale)
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }

    /// Rewrites the field to `text`. Kit's input reports no change for it, so this never reaches [`Self::typed`].
    fn reseed(&self, text: String, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// A keystroke: `ScaleControl.onType`, its write held until typing pauses.
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Whatever was waiting is no longer what the field holds.
        self.pending = None;
        let Some(entry) = self.current(cx) else { return };
        let text = self.text(cx);
        if text.is_empty() || text.ends_with('.') {
            return;
        }
        let Some(typed) = number(&text) else { return };
        let Some((min, max)) = entry.scale_range() else { return };
        if typed < min {
            return;
        }

        if typed > max
            && let Some(scale) = scale_of(entry.with_scale(typed))
        {
            self.reseed(scale_text(scale), window, cx);
        }
        self.pending = Some(cx.spawn(async move |field, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let _ = field.update(cx, |field, cx| field.write(typed, cx));
        }));
    }

    /// Writes `typed`, brought inside the range of the entry as it is now, unless that changes nothing.
    fn write(&mut self, typed: f64, cx: &mut Context<Self>) {
        self.pending = None;
        let Some(entry) = self.current(cx) else { return };
        let edited = entry.with_scale(typed);
        if edited != entry {
            super::replace(&self.path, edited, cx);
        }
    }

    /// Focus left the field, or Enter was pressed: a held value settles inside the range.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Settled below from the field's text, which is what was waiting.
        self.pending = None;
        let Some(entry) = self.current(cx) else { return };
        let Some(current) = scale_of(entry) else { return };
        let settled = match number(&self.text(cx)) {
            Some(typed) => entry.with_scale(typed),
            None => entry,
        };
        if settled != entry {
            super::replace(&self.path, settled, cx);
        }
        let shown = scale_of(settled).unwrap_or(current);
        self.reseed(scale_text(shown), window, cx);
    }
}

/// `text` as a finite number, or `None`. Rust also reads `inf` and `NaN`, which no one types as a scale.
fn number(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// The scale `enhancement` carries, if it carries one.
fn scale_of(enhancement: Enhancement) -> Option<Scale> {
    match enhancement.amount {
        Amount::Scale(scale) => Some(scale),
        _ => None,
    }
}

/// The Scale block of the upscale `enhancement`, editing it through `field`.
#[derive(IntoElement)]
pub struct ScaleControl {
    field: Entity<ScaleField>,
    enhancement: Enhancement,
}

impl ScaleControl {
    pub fn new(field: &Entity<ScaleField>, enhancement: Enhancement) -> Self {
        Self { field: field.clone(), enhancement }
    }
}

impl RenderOnce for ScaleControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(value) = scale_of(self.enhancement) else { return div().into_any_element() };
        let (input, path) = {
            let field = self.field.read(cx);
            (field.input.clone(), field.path.clone())
        };

        let write: Write = {
            let (path, enhancement) = (path.clone(), self.enhancement);
            Rc::new(move |scale: f64, cx: &mut App| super::replace(&path, enhancement.with_scale(scale), cx))
        };
        let text = input.read(cx).value().to_string();
        let max = self.enhancement.scale_range().map(|(_, max)| max);
        let chosen = SHORTCUTS.iter().position(|&shortcut| shortcut == value.get());
        let shortcut_ids: Vec<ElementId> = (0..=SHORTCUTS.len())
            .map(|index| ElementId::Name(format!("enhancement-scale-shortcut-{index}").into()))
            .collect();
        let shortcut_focus: Vec<FocusHandle> = shortcut_ids.iter().map(|id| focus_handle(id, window, cx)).collect();

        let field = super::amount_input(
            KitInput::new(&input)
                .id("enhancement-scale-input")
                .aria_label(t!("enhancements.scale.title").to_string()),
            t!("enhancements.scale.shortcut", scale = "").to_string(),
            FIELD_HEIGHT,
            FIELD_PADDING,
            cx,
        )
        .flex_1();

        let max_button = max_button(max, write.clone());

        // Custom names no value of its own: it reports that the value matches no shortcut. Pressing it, or the
        // shortcut already chosen, changes nothing.
        let labels = SHORTCUTS
            .iter()
            .map(|&shortcut| (Some(shortcut), t!("enhancements.scale.shortcut", scale = shortcut).to_string()))
            .chain(std::iter::once((None, t!("enhancements.scale.custom").to_string())));
        let shortcuts = labels.enumerate().map(|(index, (shortcut, label))| {
            let pressed = match shortcut {
                Some(_) => chosen == Some(index),
                None => chosen.is_none(),
            };
            let item = Shortcut { index, id: shortcut_ids[index].clone(), shortcut, label, pressed };
            shortcut_toggle(item, &shortcut_focus[index], &write, window, cx)
        });
        let shortcuts: Vec<AnyElement> = shortcuts.collect();
        let theme = cx.theme();

        div()
            .debug_selector(|| "scale-control".into())
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(TEXT_13)
                    .line_height(px(19.5))
                    .text_color(theme.foreground)
                    .child(t!("enhancements.scale.title").to_string()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    // Its text in its selector, so a test can read what the field shows.
                    .child(
                        div()
                            .debug_selector(move || format!("scale-field:{text}"))
                            .flex()
                            .flex_grow(1.0)
                            .flex_shrink(1.0)
                            .flex_basis(FIELD_BASIS)
                            .min_w_0()
                            .child(field),
                    )
                    .child(
                        div()
                            .debug_selector(|| "scale-max".into())
                            .flex()
                            .flex_grow(1.0)
                            .flex_shrink(1.0)
                            .flex_basis(MAX_BASIS)
                            .child(max_button),
                    ),
            )
            .child(
                ToggleGroup::new("enhancement-scale-shortcuts")
                    .debug_selector(|| "scale-shortcuts".into())
                    .key_context(CONTEXT)
                    .on_action(rover::<SelectLeft>(-1, &shortcut_focus))
                    .on_action(rover::<SelectRight>(1, &shortcut_focus))
                    .on_action(rover::<SelectUp>(-1, &shortcut_focus))
                    .on_action(rover::<SelectDown>(1, &shortcut_focus))
                    .flex()
                    .w_full()
                    .gap_1()
                    .p_1()
                    .rounded(RADIUS_LG)
                    .bg(theme.background)
                    .children(shortcuts),
            )
            .into_any_element()
    }
}

/// What scales an upscale's Scale control writes with.
type Write = Rc<dyn Fn(f64, &mut App)>;

/// Max: writes the selected model's published maximum, and is disabled where it publishes none.
fn max_button(max: Option<f64>, write: Write) -> Button {
    Button::new("enhancement-scale-max")
        .variant(ButtonVariant::Secondary)
        .label(t!("enhancements.scale.max").to_string())
        .disabled(max.is_none())
        .w_full()
        .h(FIELD_HEIGHT)
        .text_size(TEXT_13)
        .font_weight(FontWeight::NORMAL)
        .on_click(move |_, _, cx| {
            if let Some(max) = max {
                write(max, cx);
            }
        })
}

/// One item of the shortcuts' group: the `index`th, which writes `shortcut`, or is Custom where it is `None`.
struct Shortcut {
    index: usize,
    id: ElementId,
    shortcut: Option<f64>,
    label: String,
    pressed: bool,
}

/// A shortcut's toggle, holding `focus`, with its focus ring.
fn shortcut_toggle(
    item: Shortcut,
    focus: &FocusHandle,
    write: &Write,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Shortcut { index, id, shortcut, label, pressed } = item;
    let ring = keyboard_focused(focus, window);
    let theme = cx.theme();
    let item = Toggle::new(id)
        // The chosen shortcut says so in its selector, so a test can read which one is drawn as chosen.
        .debug_selector(move || {
            if pressed {
                format!("scale-shortcut-{index}-chosen")
            } else {
                format!("scale-shortcut-{index}")
            }
        })
        .pressed(pressed)
        .track_focus(focus)
        // One tab stop for the group: the shortcut drawn as chosen, which Custom is when none matches.
        .tab_stop(pressed)
        .accessibility_label(label.clone())
        .when_some(shortcut.filter(|_| !pressed), |this, shortcut| {
            let write = write.clone();
            this.on_change(move |_, _, _, cx| write(shortcut, cx))
        })
        // 1:1:1:2, `flex-1` and Custom's `flex-2`.
        .flex_1()
        .when(shortcut.is_none(), |mut this| {
            this.style().flex_grow = Some(2.0);
            this
        })
        .min_w_0()
        .h(SHORTCUT_HEIGHT)
        .rounded(RADIUS_MD)
        .text_size(TEXT_13)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted_foreground)
        .styles(|styles| styles.pressed(|style| style.bg(theme.input).text_color(theme.foreground)))
        .when(!pressed, |this| this.hover(|style| style.text_color(theme.foreground)))
        .child(label);
    focus_ring(item, ring, theme.transparent, window, cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, px};
    use opai::Family;

    use super::scale_of;
    use crate::enhancements::enhancements;
    use crate::enhancements::options::testing::{add, bounds, click, entry, open, shell};
    use crate::images::backend::scripted::Scripted;

    /// The upscale's panel open, the image starting it at 2x.
    fn opened(cx: &mut TestAppContext) -> (Scripted, &mut VisualTestContext) {
        let (scripted, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        add(Family::Upscale, cx);
        open(Family::Upscale, cx);
        (scripted, cx)
    }

    fn scale(cx: &mut VisualTestContext) -> f64 {
        scale_of(entry(Family::Upscale, cx)).unwrap().get()
    }

    /// What the field shows.
    fn text(cx: &mut VisualTestContext) -> String {
        for candidate in ["", "1", "1.", "1.5", "12", "2", "4", "8", "1.25"] {
            let selector: &'static str = Box::leak(format!("scale-field:{candidate}").into_boxed_str());
            if cx.debug_bounds(selector).is_some() {
                return candidate.to_string();
            }
        }
        panic!("the field shows none of the expected texts")
    }

    /// The shortcut drawn as chosen: 0, 1 and 2 for 1x, 2x and 4x, 3 for Custom.
    fn chosen(cx: &mut VisualTestContext) -> usize {
        let chosen: Vec<usize> = (0..4)
            .filter(|index| {
                let selector: &'static str = Box::leak(format!("scale-shortcut-{index}-chosen").into_boxed_str());
                cx.debug_bounds(selector).is_some()
            })
            .collect();
        assert_eq!(chosen.len(), 1, "chosen: {chosen:?}");
        chosen[0]
    }

    fn field(cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let shown = text(cx);
        bounds(&format!("scale-field:{shown}"), cx)
    }

    /// Shortcut `index`'s bounds, chosen or not.
    fn shortcut(index: usize, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let plain: &'static str = Box::leak(format!("scale-shortcut-{index}").into_boxed_str());
        cx.debug_bounds(plain).unwrap_or_else(|| bounds(&format!("scale-shortcut-{index}-chosen"), cx))
    }

    /// Focuses the field with a click and empties it, one backspace per character.
    fn empty_field(cx: &mut VisualTestContext) {
        let at = field(cx).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("end");
        for _ in 0..text(cx).len() {
            cx.simulate_keystrokes("backspace");
        }
        cx.run_until_parked();
    }

    /// Types `input` and lets typing pause, so what it reads as is written.
    fn type_text(input: &str, cx: &mut VisualTestContext) {
        keys(input, cx);
        cx.executor().advance_clock(super::TYPING_PAUSE);
        cx.run_until_parked();
    }

    /// Types `input` without pausing after it.
    fn keys(input: &str, cx: &mut VisualTestContext) {
        cx.simulate_input(input);
        cx.run_until_parked();
    }

    /// Moves focus out of the field, which settles it.
    fn leave(cx: &mut VisualTestContext) {
        crate::ui::test_tab(cx);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_control_starts_at_the_entrys_scale(cx: &mut TestAppContext) {
        let (_, cx) = opened(cx);
        assert_eq!(text(cx), "2");
        assert_eq!(chosen(cx), 1);
        let (field, max) = (field(cx), bounds("scale-max", cx));
        assert_eq!(field.size.height, px(34.0));
        // `gui_tauri`'s split of the row: 126 and 136 in the 296px panel.
        assert!((field.size.width - px(126.0)).abs() <= px(0.5), "the field is {field:?}");
        assert!((max.size.width - px(136.0)).abs() <= px(0.5), "Max is {max:?}");
        let shortcuts: Vec<_> = (0..4).map(|index| shortcut(index, cx)).collect();
        assert!(shortcuts.iter().all(|shortcut| shortcut.size.height == px(30.0)));
        let ratio = shortcuts[3].size.width / shortcuts[0].size.width;
        assert!((1.9..=2.1).contains(&ratio), "Custom is {ratio} times a shortcut's width");
    }

    #[gpui::test]
    fn typing_past_the_maximum_writes_the_maximum_and_chooses_custom(cx: &mut TestAppContext) {
        let (_, cx) = opened(cx);
        empty_field(cx);
        assert_eq!(scale(cx), 2.0, "emptying the field wrote");

        type_text("12", cx);

        assert_eq!(scale(cx), 8.0);
        assert_eq!(text(cx), "8");
        assert_eq!(chosen(cx), 3);
    }

    #[gpui::test]
    fn a_trailing_separator_is_held_until_the_next_digit(cx: &mut TestAppContext) {
        let (_, cx) = opened(cx);
        empty_field(cx);

        // The `1` is a scale of its own, but the `.` after it is held, and drops the waiting write: nothing is run on
        // the way to `1.5`.
        type_text("1.", cx);
        assert_eq!(text(cx), "1.", "the trailing separator was not held");
        assert_eq!(scale(cx), 2.0, "the prefix of the value being typed was written");
        type_text("5", cx);

        assert_eq!(scale(cx), 1.5);
        assert_eq!(text(cx), "1.5");
        assert_eq!(chosen(cx), 3);
        assert_eq!(entry(Family::Upscale, cx).info_in("en", None), "Tokyo, 1.5x, HD");
    }

    #[gpui::test]
    fn an_empty_field_writes_nothing_and_shows_the_value_again_once_left(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(cx);
        let runs = scripted.run_count();
        empty_field(cx);
        assert_eq!(text(cx), "");

        leave(cx);

        assert_eq!(text(cx), "2");
        assert_eq!(scale(cx), 2.0);
        assert_eq!(scripted.run_count(), runs, "an empty field started a run");
    }

    #[gpui::test]
    fn a_held_value_settles_once_the_field_is_left(cx: &mut TestAppContext) {
        let (_, cx) = opened(cx);
        empty_field(cx);
        type_text("1.", cx);
        assert_eq!(text(cx), "1.");

        leave(cx);

        assert_eq!(text(cx), "1", "the trailing separator was not settled");
        assert_eq!(scale(cx), 1.0);
    }

    #[gpui::test]
    fn a_typed_value_is_written_once_typing_pauses(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(cx);
        let runs = scripted.run_count();
        empty_field(cx);

        keys("3", cx);
        cx.executor().advance_clock(super::TYPING_PAUSE / 2);
        cx.run_until_parked();
        assert_eq!(scale(cx), 2.0, "the keystroke was written before typing paused");

        keys(".5", cx);
        cx.executor().advance_clock(super::TYPING_PAUSE);
        cx.run_until_parked();
        assert_eq!(scale(cx), 3.5);
        assert_eq!(scripted.run_count(), runs + 1, "a run started for a keystroke on the way");
    }

    #[gpui::test]
    fn typing_a_shortcuts_value_chooses_it(cx: &mut TestAppContext) {
        let (_, cx) = opened(cx);
        empty_field(cx);
        type_text("4", cx);
        assert_eq!(chosen(cx), 2);
        empty_field(cx);
        type_text("2", cx);
        assert_eq!(scale(cx), 2.0);
        assert_eq!(chosen(cx), 1);
    }

    #[gpui::test]
    fn max_writes_the_published_maximum(cx: &mut TestAppContext) {
        let (_, cx) = opened(cx);
        click("scale-max", cx);
        assert_eq!(scale(cx), 8.0);
        assert_eq!(text(cx), "8");
        assert_eq!(chosen(cx), 3);
    }

    #[gpui::test]
    fn custom_and_the_chosen_shortcut_write_nothing_and_a_shortcut_reseeds_the_field(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(cx);
        let runs = scripted.run_count();
        let written = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let written = written.clone();
            cx.observe(&enhancements(cx), move |_, _| written.set(written.get() + 1)).detach();
        });

        click("scale-shortcut-3", cx);
        click("scale-shortcut-1-chosen", cx);
        assert_eq!(written.get(), 0, "Custom or the chosen shortcut wrote the list");
        assert_eq!(scripted.run_count(), runs);

        click("scale-shortcut-2", cx);
        assert_eq!(scale(cx), 4.0);
        assert_eq!(text(cx), "4", "the shortcut did not reseed the field");
        assert_eq!(chosen(cx), 2);
        assert_eq!(scripted.run_count(), runs + 1);
    }

    #[gpui::test]
    fn the_shortcuts_are_one_tab_stop_and_the_arrows_move_between_them(cx: &mut TestAppContext) {
        let (_, cx) = opened(cx);
        // From the panel: the close control, the tray's stop, the field, Max, then the shortcuts' one stop, 2x.
        for _ in 0..5 {
            crate::ui::test_tab(cx);
            cx.run_until_parked();
        }

        // Right from 2x is 4x: had Tab landed on 1x, it would be 2x, and Space would write nothing.
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        crate::ui::test_press("space", cx);
        cx.run_until_parked();
        assert_eq!(scale(cx), 4.0, "Tab did not land on the chosen shortcut, or right then Space did not choose 4x");

        // Right again is Custom, which writes nothing; once more wraps to 1x.
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        crate::ui::test_press("enter", cx);
        cx.run_until_parked();
        assert_eq!(scale(cx), 4.0, "Custom wrote");
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        crate::ui::test_press("space", cx);
        cx.run_until_parked();
        assert_eq!(scale(cx), 1.0, "right did not wrap to 1x");
        assert_eq!(chosen(cx), 0);
    }

    #[gpui::test]
    fn tabbing_through_the_field_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(cx);
        let runs = scripted.run_count();
        let written = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let written = written.clone();
            cx.observe(&enhancements(cx), move |_, _| written.set(written.get() + 1)).detach();
        });

        // From the panel: the close control, the tray's stop, the field, then Max.
        for _ in 0..4 {
            crate::ui::test_tab(cx);
            cx.run_until_parked();
        }

        assert_eq!(written.get(), 0, "tabbing through the field wrote the list");
        assert_eq!(scripted.run_count(), runs);
        assert_eq!(text(cx), "2");
    }
}
