//! The amount control of a light adjustment, a colour balance, a denoise and a sharpen (screens 11b and 12):
//! `gui_tauri`'s `features/enhancements/IntensityControl.tsx` and the amount half of `IntensityOptions.tsx`.
//!
//! A typed whole percentage beside the label, over a slider on the same value, with the parameter's neutral value
//! marked beneath the track. **It knows nothing about any one family**: the label and the mark follow the kind of amount
//! the entry carries ([`Kind`]), and the bounds are the selected model's own published range, times a hundred, so this
//! crate holds no numbers of its own. The conversion between `opai`'s unit values and the control's percent happens
//! here, both ways, as `IntensityOptions` does it: shown through [`percent`], the info line's rounding, and written
//! through [`Enhancement::with_amount`].
//!
//! **The field holds text, the entry holds the value.** What a keystroke does is `IntensityControl.onType`'s:
//!
//! - an empty field or a bare `-` is held, and nothing is written: both are keystrokes on the way to a number, and the
//!   second is the only way to reach a negative one;
//! - text that starts as a whole number is read as `parseInt` reads it (`12abc` is 12, `1.5` is 1), brought inside the
//!   range, written, and shown: the field is rewritten to that number, which only drops what `parseInt` dropped;
//! - anything else is ignored.
//!
//! A value that did not change writes nothing, so re-typing the carried value starts no run. Leaving the field shows the
//! carried value again, which is how an emptied field is restored. Enter does nothing, as in the reference.
//!
//! **A typed value is written once typing pauses**, [`TYPING_PAUSE`] after the last keystroke, which is this crate's
//! departure from the reference: `gui_tauri` writes at every keystroke, so typing `25` runs the chain at 2% and then at
//! 25%, and the first run is thrown away. The field still shows each keystroke's value at once; only the write waits.
//! Leaving the field writes a waiting value at once, and a keystroke that leaves no number in the field (emptied, a
//! bare `-`) or a drag of the slider drops it. The slider is not delayed: it already writes once per gesture.
//!
//! **The slider writes when it is released**, not at each step of a drag: every write re-runs the chain, and a run
//! superseded mid-flight is a model call thrown away. The position it is dragged through is shown in the field. Kit
//! emits its `Release` after every arrow step, so each key press is a complete gesture and writes, as Radix's
//! `onValueCommit` does. An arrow step lands on the 5% grid counted from the minimum, as Radix's does: from a typed 23,
//! the right arrow gives 30, not 28.
//!
//! When the entry changes from elsewhere (the slider's write, a model change that re-clamped it), the field shows the
//! new value, the thumb moves to it, and any drag is forgotten: the [`IntensityField`] observes the list, which is the
//! reference's `useEffect([value])`, so drawing the panel writes nothing.
//!
//! **Which GPUI-Kit layer.** The field is Kit's styled `Input`, with its suffix slot holding the `%`, as the Scale
//! field's holds its `x`; the slider is [`crate::ui::Slider`], Kit's base `Slider` styled as the reference's, drawn on
//! the `input` track with no range fill.

use std::path::PathBuf;

use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::{Input as KitInput, InputEvent, InputState};
use gpui_kit::*;
use opai::{Bias, Family, Strength};
use rust_i18n::t;

use super::entry::{Amount, percent};
use super::{Enhancement, enhancements};
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::Slider;

/// How far one step of the slider moves, in percent: the reference's `STEP`.
const STEP: f32 = 5.0;

/// How long typing must pause before a typed value is written.
pub(crate) const TYPING_PAUSE: std::time::Duration = std::time::Duration::from_millis(300);

/// The field's `h-8`.
const FIELD_HEIGHT: Pixels = px(32.0);

/// The field's `px-2`.
const FIELD_PADDING: Pixels = px(8.0);

/// The slider's height, its thumb's `size-4`, and half of it, the thumb's travel is the track's width less the thumb.
const THUMB_HALF: Pixels = px(8.0);

/// The slider box's height: the track's `h-1.5`. Radix places its thumb absolutely, so the root is only as tall as the
/// track, and the 16px thumb overhangs it by 5px above and below. [`Slider`] lays out the thumb's full height, so it is
/// drawn that much above the box.
const SLIDER_BOX: Pixels = px(6.0);
const THUMB_OVERHANG: Pixels = px(5.0);

/// How far below the slider the mark stands: `top-[calc(100%+8px)]`.
const MARK_GAP: Pixels = px(8.0);

/// The slider box's `mb-[23px]`, which leaves the mark its room.
const MARK_ROOM: Pixels = px(23.0);

/// The mark's `text-[10px]`, at the 1.5 line height it inherits.
const MARK_TEXT: Pixels = px(10.0);
const MARK_LINE: Pixels = px(15.0);

/// The box the mark's text is centred in, wide enough for any mark: Taffy does not centre a child that overflows its
/// parent, so the text gets a box of its own, centred on the mark's position.
const MARK_BOX: Pixels = px(40.0);

/// What the control says about the kind of amount an entry carries: the reference's choice of label ("the label
/// follows the type") and the neutral value marked beneath the track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    /// The label's string key.
    pub label: &'static str,
    /// The percentage at which the model's effect is its neutral one.
    pub mark: i64,
    /// The type's own bounds, in percent: the slider's when the model publishes no range.
    bounds: (f64, f64),
}

impl Kind {
    /// The kind of `amount`, or `None` for an amount this control does not set.
    pub fn of(amount: Amount) -> Option<Self> {
        match amount {
            Amount::Bias(_) => {
                Some(Self { label: "enhancements.bias", mark: 0, bounds: (Bias::MIN * 100.0, Bias::MAX * 100.0) })
            }
            Amount::Strength(_) => Some(Self {
                label: "enhancements.strength",
                mark: 100,
                bounds: (Strength::MIN * 100.0, Strength::MAX * 100.0),
            }),
            Amount::None | Amount::Scale(_) => None,
        }
    }
}

/// The bias or strength `enhancement` carries, in `opai`'s unit value.
fn unit_of(enhancement: Enhancement) -> Option<f64> {
    match enhancement.amount {
        Amount::Bias(bias) => Some(bias.get()),
        Amount::Strength(strength) => Some(strength.get()),
        Amount::None | Amount::Scale(_) => None,
    }
}

/// The amount `enhancement` carries, as the whole percent the control shows.
fn shown(enhancement: Enhancement) -> Option<i64> {
    unit_of(enhancement).map(percent)
}

/// The range its model publishes for its amount, in percent.
fn range_in_percent(enhancement: Enhancement) -> Option<(f64, f64)> {
    enhancement.amount_range().map(|(min, max)| (min * 100.0, max * 100.0))
}

/// The leading whole number of `text`, as JavaScript's `parseInt(text, 10)` reads it: an optional sign, then at least
/// one digit, and whatever follows them ignored. A number too long for an `i64` saturates, which any range clamps.
fn leading_integer(text: &str) -> Option<i64> {
    let (negative, rest) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let digits = &rest[..end];
    if digits.is_empty() {
        return None;
    }
    let magnitude = digits.parse::<i64>().unwrap_or(i64::MAX);
    Some(if negative { -magnitude } else { magnitude })
}

#[cfg(test)]
thread_local! {
    /// Every field made on this thread, so a test can see a row's field come and go, and reach it.
    static MADE: std::cell::RefCell<Vec<WeakEntity<IntensityField>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What the control holds between frames: the typed text, the slider, and the drag in progress. A row keeps one for an
/// entry carrying a bias or a strength, beside its popover, and drops it with the row.
pub struct IntensityField {
    path: PathBuf,
    family: Family,
    input: Entity<InputState>,
    slider: Entity<SliderState>,
    /// The published range the slider was built over, in percent, or `None` where the model publishes none.
    range: Option<(f64, f64)>,
    /// The percent the field last saw the entry carry, so it follows only a change of it.
    seen: i64,
    /// A typed percent waiting for typing to pause, and the timer that writes it. Dropping the task cancels the write.
    pending: Option<(i64, Task<()>)>,
    /// The slider's focus, a tab stop.
    focus: FocusHandle,
    _input: Subscription,
    _slider: Subscription,
    _list: Subscription,
}

impl IntensityField {
    /// The field of the `family` enhancement on the image at `path`, seeded from its entry, and following it from then
    /// on.
    pub fn new(path: PathBuf, enhancement: Enhancement, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let range = range_in_percent(enhancement);
        let value = shown(enhancement).unwrap_or_default();

        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| input.set_value(value.to_string(), window, cx));
        let subscription = cx.subscribe_in(&input, window, |field, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => field.typed(window, cx),
            InputEvent::Blur => field.leave(window, cx),
            InputEvent::PressEnter { .. } | InputEvent::Focus => {}
        });
        let (slider, slider_subscription) = Self::slider(slider_bounds(enhancement, range), value, window, cx);
        let list = cx.observe_in(&enhancements(cx), window, |field, _, window, cx| field.follow(window, cx));

        #[cfg(test)]
        MADE.with(|made| made.borrow_mut().push(cx.weak_entity()));

        Self {
            path,
            family: enhancement.family,
            input,
            slider,
            range,
            seen: value,
            pending: None,
            focus: cx.focus_handle().tab_stop(true),
            _input: subscription,
            _slider: slider_subscription,
            _list: list,
        }
    }

    /// A slider over `min..=max` percent in steps of [`STEP`], at `value`, and its subscription. Kit fixes a slider's
    /// bounds when its state is made, so a different range is a new one.
    fn slider(
        (min, max): (f64, f64),
        value: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<SliderState>, Subscription) {
        let (min, max, value) = (min as f32, max as f32, value as f32);
        let slider = cx.new(|_| SliderState::new().min(min).max(max).step(STEP).default_value(value.clamp(min, max)));
        let subscription = cx.subscribe_in(&slider, window, |field, _, event: &SliderEvent, window, cx| match event {
            SliderEvent::Change(value) => field.drag(value.end(), window, cx),
            SliderEvent::Release(value) => field.release(value.end(), window, cx),
        });
        (slider, subscription)
    }

    /// The entry on the list now, if it is still there.
    fn current(&self, cx: &App) -> Option<Enhancement> {
        enhancements(cx).read(cx).find(&self.path, self.family)
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }

    /// Rewrites the field to `text` where it shows something else. Kit's input reports no change for it, so this never
    /// reaches [`Self::typed`].
    fn reseed(&self, text: String, window: &mut Window, cx: &mut App) {
        if self.input.read(cx).value().as_ref() != text {
            self.input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    /// Moves the thumb to `percent`, which tells no one.
    fn place_thumb(&self, percent: i64, window: &mut Window, cx: &mut App) {
        let value = percent as f32;
        if self.slider.read(cx).value().end() != value {
            self.slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }

    /// The entry changed on the list, from here or from elsewhere: the reference's `useEffect([value])`. A changed
    /// amount is shown in the field and on the thumb, and ends a drag; a model whose range differs from the one the
    /// slider was built over gets a slider over its own.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.current(cx) else { return };
        let Some(value) = shown(entry) else { return };

        let range = range_in_percent(entry);
        if range != self.range {
            self.rebuild(range, slider_bounds(entry, range), value, window, cx);
        }

        if self.seen != value {
            self.seen = value;
            self.reseed(value.to_string(), window, cx);
            self.place_thumb(value, window, cx);
            cx.notify();
        }
    }

    /// `typed` percent brought inside the range: the entry carrying it, the percent it shows, and the percent the
    /// entry carries now.
    fn bounded(&self, typed: i64, cx: &App) -> Option<(Enhancement, i64, i64)> {
        let entry = self.current(cx)?;
        let current = shown(entry)?;
        let bounded = self.range.map_or(typed as f64, |(min, max)| (typed as f64).clamp(min, max));
        let edited = entry.with_amount(bounded / 100.0);
        Some((edited, shown(edited).unwrap_or(current), current))
    }

    /// Writes `typed` percent, brought inside the range, and shows what was written. A value that did not change writes
    /// nothing. The reference's `write`.
    fn write(&mut self, typed: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        let Some((edited, written, current)) = self.bounded(typed, cx) else { return };

        self.reseed(written.to_string(), window, cx);
        self.place_thumb(written, window, cx);
        if written != current {
            super::replace(&self.path, edited, cx);
        }
    }

    /// A keystroke: `IntensityControl.onType`, its write held until typing pauses. The field shows the value brought
    /// inside the range at once, as the reference's does.
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = leading_integer(&self.text(cx));
        // An emptied field, a bare `-` or a non-number: the number that was waiting is no longer in the field.
        self.pending = None;
        let Some(typed) = typed else { return };
        let Some((_, written, _)) = self.bounded(typed, cx) else { return };
        self.reseed(written.to_string(), window, cx);

        let timer = cx.spawn_in(window, async move |field, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let _ = field.update_in(cx, |field, window, cx| field.write(typed, window, cx));
        });
        self.pending = Some((typed, timer));
    }

    /// Focus left the field: a value waiting for typing to pause is written now, and the field shows the carried
    /// value again.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((typed, _)) = self.pending.take() {
            self.write(typed, window, cx);
        }
        let Some(value) = self.current(cx).and_then(shown) else { return };
        self.reseed(value.to_string(), window, cx);
    }

    /// The thumb is dragged to `value`: the field shows it, a typed value still waiting is dropped, and nothing is
    /// written.
    fn drag(&mut self, value: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        self.reseed(format!("{}", value.round()), window, cx);
        cx.notify();
    }

    /// A drag ended, or a key moved the thumb: `value` is written.
    fn release(&mut self, value: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.write(value.round() as i64, window, cx);
        cx.notify();
    }

    /// Forces the range the slider was built over, as catalogue drift would leave it: a test's door to the rebuild.
    #[cfg(test)]
    pub(crate) fn drift(&mut self, range: Option<(f64, f64)>, window: &mut Window, cx: &mut Context<Self>) {
        self.rebuild(range, range.unwrap_or((-1000.0, 1000.0)), self.seen, window, cx);
    }

    /// Swaps in a slider over `bounds` at `value`, built for the published `range`.
    fn rebuild(
        &mut self,
        range: Option<(f64, f64)>,
        bounds: (f64, f64),
        value: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (slider, subscription) = Self::slider(bounds, value, window, cx);
        (self.slider, self._slider, self.range) = (slider, subscription, range);
        cx.notify();
    }
}

/// The bounds of `entry`'s slider, in percent: its published `range`, else its kind's, else `0..=100`.
fn slider_bounds(entry: Enhancement, range: Option<(f64, f64)>) -> (f64, f64) {
    range.or(Kind::of(entry.amount).map(|kind| kind.bounds)).unwrap_or((0.0, 100.0))
}

/// The [`IntensityField`]s alive on this thread.
#[cfg(test)]
pub(crate) fn live_fields() -> Vec<Entity<IntensityField>> {
    MADE.with(|made| made.borrow().iter().filter_map(WeakEntity::upgrade).collect())
}

/// The amount block of `enhancement`, editing it through `field`: the label row with the typed field, and the slider
/// with its mark beneath.
#[derive(IntoElement)]
pub struct IntensityControl {
    field: Entity<IntensityField>,
    enhancement: Enhancement,
}

impl IntensityControl {
    pub fn new(field: &Entity<IntensityField>, enhancement: Enhancement) -> Self {
        Self { field: field.clone(), enhancement }
    }
}

impl RenderOnce for IntensityControl {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(kind) = Kind::of(self.enhancement.amount) else { return div().into_any_element() };
        let (input, slider, focus, range) = {
            let field = self.field.read(cx);
            (field.input.clone(), field.slider.clone(), field.focus.clone(), field.range)
        };
        let label = t!(kind.label).to_string();
        let text = input.read(cx).value().to_string();
        let (min, max) = {
            let slider = slider.read(cx);
            (slider.min_value(), slider.max_value())
        };
        let bounded = range.is_some();
        let theme = cx.theme();
        let faint = cx.app_theme().foreground_faint;

        let field = super::amount_input(
            // No focus ring and no focused border: the reference's bare `outline-hidden` input, inside its bordered
            // label, draws neither.
            KitInput::new(&input)
                .id("enhancement-intensity-input")
                .aria_label(label.clone())
                .focus_bordered(false),
            "%".to_string(),
            FIELD_HEIGHT,
            FIELD_PADDING,
            cx,
        )
        .w_full();

        // Where the mark stands under the thumb at the mark's value: the thumb's centre travels the track less its own
        // width, so it is at `fraction × (W − 16) + 8`. The reference's `markLeft`, restated: a box inset by the thumb's
        // half at either end, and a zero-width anchor at `fraction` of it, with the text centred in a box on it.
        // A range the catalogue published as a single value has no position along it: the mark sits in the middle.
        let fraction = mark_fraction(kind.mark as f32, min, max);
        let mark = bounded.then(|| {
            let selector = format!("intensity-mark:{}", kind.mark);
            div().absolute().top(SLIDER_BOX + MARK_GAP).left(THUMB_HALF).right(THUMB_HALF).child(
                div().absolute().top_0().left(relative(fraction)).w(px(0.0)).child(
                    div()
                        .debug_selector(move || selector.clone())
                        .absolute()
                        .top_0()
                        .left(-MARK_BOX / 2.0)
                        .w(MARK_BOX)
                        .text_center()
                        .whitespace_nowrap()
                        .text_size(MARK_TEXT)
                        .line_height(MARK_LINE)
                        .text_color(faint)
                        .child(kind.mark.to_string()),
                ),
            )
        });

        div()
            .debug_selector(|| "intensity-control".into())
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .debug_selector(|| "intensity-label-row".into())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector({
                                let label = label.clone();
                                move || format!("intensity-label:{label}")
                            })
                            .text_size(TEXT_13)
                            .line_height(px(19.5))
                            .text_color(theme.foreground)
                            .child(label.clone()),
                    )
                    // Its text in its selector, so a test can read what the field shows.
                    .child(
                        div()
                            .debug_selector(move || format!("intensity-field:{text}"))
                            .flex()
                            .flex_none()
                            .w(relative(1.0 / 3.0))
                            .child(field),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("intensity-slider:{min}..{max}"))
                    .relative()
                    .h(SLIDER_BOX)
                    .mx_1()
                    .mb(MARK_ROOM)
                    .child(
                        div().absolute().top(-THUMB_OVERHANG).left_0().right_0().child(
                            Slider::new(&slider)
                                .track(theme.input)
                                .fill(false)
                                .label(label)
                                .focus(&focus)
                                .disabled(!bounded),
                        ),
                    )
                    .children(mark),
            )
            .into_any_element()
    }
}

/// Where `mark` stands along `min..=max`, from 0 to 1. The middle for an empty or inverted range, which would
/// otherwise be NaN and lay the mark out nowhere.
fn mark_fraction(mark: f32, min: f32, max: f32) -> f32 {
    let span = max - min;
    if span > 0.0 { ((mark - min) / span).clamp(0.0, 1.0) } else { 0.5 }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext, point, px};
    use opai::Family;

    use super::{TYPING_PAUSE, leading_integer, live_fields, unit_of};
    use crate::enhancements::options::testing::{A, add, bounds, entry, open, shell};
    use crate::enhancements::{enhancements, replace};
    use crate::images::backend::scripted::Scripted;

    #[test]
    fn the_leading_integer_is_read_as_parse_int_reads_it() {
        assert_eq!(leading_integer("25"), Some(25));
        assert_eq!(leading_integer("-30"), Some(-30));
        assert_eq!(leading_integer("+5"), Some(5));
        assert_eq!(leading_integer("12abc"), Some(12));
        assert_eq!(leading_integer("1.5"), Some(1));
        assert_eq!(leading_integer("1."), Some(1));
        assert_eq!(leading_integer("007"), Some(7));
        assert_eq!(leading_integer("abc"), None);
        assert_eq!(leading_integer("-"), None);
        assert_eq!(leading_integer("--5"), None);
        assert_eq!(leading_integer(".5"), None);
        assert_eq!(leading_integer("99999999999999999999999"), Some(i64::MAX));
    }

    /// `family`'s panel open, in a window tall enough to hold it whole.
    fn opened(family: Family, cx: &mut TestAppContext) -> (Scripted, &mut VisualTestContext) {
        let (scripted, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        add(family, cx);
        open(family, cx);
        (scripted, cx)
    }

    /// The amount `family`'s entry carries, in unit value.
    fn amount(family: Family, cx: &mut VisualTestContext) -> f64 {
        unit_of(entry(family, cx)).unwrap()
    }

    /// What the field shows.
    fn text(cx: &mut VisualTestContext) -> String {
        let candidates = ["".to_string(), "-".to_string()].into_iter().chain((-400..=400).map(|n: i64| n.to_string()));
        for candidate in candidates {
            let selector: &'static str = Box::leak(format!("intensity-field:{candidate}").into_boxed_str());
            if cx.debug_bounds(selector).is_some() {
                return candidate;
            }
        }
        panic!("the field shows none of the expected texts")
    }

    fn field(cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let shown = text(cx);
        bounds(&format!("intensity-field:{shown}"), cx)
    }

    /// Draws a frame, which is what the selectors are read from.
    fn redraw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
    }

    /// Focuses the field with a click and selects all it shows, so the next keystroke replaces it whole.
    fn select_field(cx: &mut VisualTestContext) {
        let at = field(cx).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
        cx.run_until_parked();
    }

    /// Focuses the field and empties it in one keystroke. Backspacing would write each shorter number on the way, as
    /// the reference's field does.
    fn empty_field(cx: &mut VisualTestContext) {
        select_field(cx);
        cx.simulate_keystrokes("backspace");
        redraw(cx);
    }

    /// Types `input` and lets typing pause, so what it reads as is written.
    fn type_text(input: &str, cx: &mut VisualTestContext) {
        keys(input, cx);
        settle(cx);
    }

    /// Types `input` without pausing after it.
    fn keys(input: &str, cx: &mut VisualTestContext) {
        cx.simulate_input(input);
        redraw(cx);
    }

    /// Lets typing pause long enough for a waiting value to be written.
    fn settle(cx: &mut VisualTestContext) {
        cx.executor().advance_clock(TYPING_PAUSE);
        redraw(cx);
    }

    /// Counts the list's notifications from now on.
    fn writes(cx: &mut VisualTestContext) -> Rc<Cell<usize>> {
        let written = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let written = written.clone();
            cx.observe(&enhancements(cx), move |_, _| written.set(written.get() + 1)).detach();
        });
        written
    }

    /// Tabs from the panel to the slider: the close control, the tray's stop, the field, then the slider.
    fn tab_to_slider(cx: &mut VisualTestContext) {
        for _ in 0..4 {
            crate::ui::test_tab(cx);
            cx.run_until_parked();
        }
    }

    fn thumb(label: &str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        bounds(&format!("slider-thumb:{label}"), cx)
    }

    // ── The field ───────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn a_light_adjustment_starts_at_50_over_minus_100_to_100(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::LightAdjustment, cx);
        assert_eq!(text(cx), "50");
        assert!(cx.debug_bounds("intensity-slider:-100..100").is_some(), "the slider is not bounded -100..100");
        assert!(cx.debug_bounds("intensity-label:Bias").is_some());
        assert!(cx.debug_bounds("intensity-mark:0").is_some());
    }

    #[gpui::test]
    fn a_denoise_starts_at_100_over_0_to_300(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        assert_eq!(text(cx), "100");
        assert!(cx.debug_bounds("intensity-slider:0..300").is_some(), "the slider is not bounded 0..300");
        assert!(cx.debug_bounds("intensity-label:Strength").is_some());
        assert!(cx.debug_bounds("intensity-mark:100").is_some());
    }

    #[gpui::test]
    fn only_a_bias_or_a_strength_keeps_a_field_and_it_leaves_with_its_row(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        for family in [Family::Upscale, Family::Colorization, Family::FaceRecovery] {
            add(family, cx);
        }
        assert!(live_fields().is_empty(), "a row without a bias or a strength keeps a field");

        add(Family::Denoise, cx);
        assert_eq!(live_fields().len(), 1);

        cx.update(|_, cx| crate::enhancements::update(cx, |list| list.remove(Path::new(A), Family::Denoise)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
        assert!(live_fields().is_empty(), "the field outlived its row");
    }

    // ── The look ────────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn the_field_is_a_third_of_the_row_and_32px_high(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        let (row, field) = (bounds("intensity-label-row", cx), field(cx));
        assert_eq!(field.size.height, px(32.0));
        let third = row.size.width / 3.0;
        assert!((field.size.width - third).abs() <= px(0.5), "the field is {field:?} in {row:?}");
        assert!((field.right() - row.right()).abs() <= px(0.5), "the field is not at the row's end");
        // 20px from the label row down to the slider, which is inset 4px on either side.
        let slider = bounds("intensity-slider:0..300", cx);
        assert!((slider.top() - row.bottom() - px(20.0)).abs() <= px(0.5), "{slider:?} under {row:?}");
        assert!((slider.left() - row.left() - px(4.0)).abs() <= px(0.5));
    }

    #[gpui::test]
    fn the_mark_100_sits_under_the_thumb_at_a_strength_of_100(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        let (thumb, mark) = (thumb("Strength", cx), bounds("intensity-mark:100", cx));
        assert!((thumb.center().x - mark.center().x).abs() <= px(0.5), "{mark:?} under {thumb:?}");
        // 8px below the 6px slider box, which the 16px thumb overhangs by 5px either side.
        let slider = bounds("intensity-slider:0..300", cx);
        assert_eq!(slider.size.height, px(6.0));
        assert!((thumb.center().y - slider.center().y).abs() <= px(0.5), "{thumb:?} on {slider:?}");
        assert!((mark.top() - (slider.bottom() + px(8.0))).abs() <= px(0.5), "{mark:?} under {slider:?}");
    }

    #[gpui::test]
    fn the_mark_0_sits_under_the_thumb_at_a_bias_of_0(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::LightAdjustment, cx);
        empty_field(cx);
        type_text("0", cx);
        assert_eq!(amount(Family::LightAdjustment, cx), 0.0);

        let (thumb, mark) = (thumb("Bias", cx), bounds("intensity-mark:0", cx));
        assert!((thumb.center().x - mark.center().x).abs() <= px(0.5), "{mark:?} under {thumb:?}");
    }

    // ── Typing ──────────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn typing_25_into_a_bias_writes_it_and_moves_the_thumb(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::LightAdjustment, cx);
        let slider = bounds("intensity-slider:-100..100", cx);
        empty_field(cx);
        type_text("25", cx);

        assert_eq!(amount(Family::LightAdjustment, cx), 0.25);
        assert_eq!(text(cx), "25");
        // 25 is 62.5% of the way from -100 to 100, and the thumb's centre travels the slider less its own width.
        let expected = slider.left() + px(8.0) + (slider.size.width - px(16.0)) * 0.625;
        let thumb = thumb("Bias", cx);
        assert!((thumb.center().x - expected).abs() <= px(0.5), "{thumb:?} in {slider:?}");
    }

    #[gpui::test]
    fn a_bare_minus_is_held_and_a_negative_bias_follows(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::LightAdjustment, cx);
        let runs = scripted.run_count();
        empty_field(cx);
        type_text("-", cx);
        assert_eq!(text(cx), "-");
        assert_eq!(amount(Family::LightAdjustment, cx), 0.5, "a bare minus wrote");
        assert_eq!(scripted.run_count(), runs, "a bare minus started a run");

        type_text("30", cx);
        assert_eq!(amount(Family::LightAdjustment, cx), -0.3);
        assert_eq!(text(cx), "-30");
    }

    #[gpui::test]
    fn a_typed_value_is_brought_inside_the_range(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::LightAdjustment, cx);
        empty_field(cx);
        type_text("150", cx);
        assert_eq!(amount(Family::LightAdjustment, cx), 1.0);
        assert_eq!(text(cx), "100");
    }

    #[gpui::test]
    fn a_strength_is_brought_inside_0_to_300(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        empty_field(cx);
        type_text("400", cx);
        assert_eq!(amount(Family::Denoise, cx), 3.0);
        assert_eq!(text(cx), "300");

        empty_field(cx);
        type_text("-20", cx);
        assert_eq!(amount(Family::Denoise, cx), 0.0);
        assert_eq!(text(cx), "0");
    }

    #[gpui::test]
    fn a_separator_is_dropped_as_parse_int_drops_it(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        empty_field(cx);
        type_text("1.", cx);
        assert_eq!(text(cx), "1");
        assert_eq!(amount(Family::Denoise, cx), 0.01);
    }

    #[gpui::test]
    fn a_non_number_is_ignored(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        let written = writes(cx);
        empty_field(cx);
        type_text("x", cx);
        assert_eq!(written.get(), 0, "a non-number wrote");
        assert_eq!(amount(Family::Denoise, cx), 1.0);
    }

    #[gpui::test]
    fn an_emptied_field_writes_nothing_and_shows_the_value_once_left(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::Denoise, cx);
        let runs = scripted.run_count();
        empty_field(cx);
        assert_eq!(text(cx), "");

        crate::ui::test_tab(cx);
        redraw(cx);

        assert_eq!(text(cx), "100");
        assert_eq!(amount(Family::Denoise, cx), 1.0);
        assert_eq!(scripted.run_count(), runs, "an emptied field started a run");
    }

    #[gpui::test]
    fn retyping_the_carried_value_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::Denoise, cx);
        let runs = scripted.run_count();
        let written = writes(cx);

        // One edit to the value it already carries: typed key by key, `1` and `10` would be written on the way.
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("100".into()));
        select_field(cx);
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
        settle(cx);

        assert_eq!(text(cx), "100");
        assert_eq!(written.get(), 0, "re-typing the carried value wrote");
        assert_eq!(scripted.run_count(), runs, "re-typing the carried value started a run");

        // The same edit to another value writes it, once.
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("70".into()));
        select_field(cx);
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
        settle(cx);
        assert_eq!(amount(Family::Denoise, cx), 0.7);
        assert_eq!(written.get(), 1);
        assert_eq!(scripted.run_count(), runs + 1);
    }

    // ── The pause before a typed value is written ───────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn a_typed_value_is_written_once_typing_pauses(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::LightAdjustment, cx);
        let runs = scripted.run_count();
        let written = writes(cx);
        empty_field(cx);

        keys("2", cx);
        keys("5", cx);
        assert_eq!(text(cx), "25", "the field does not show what was typed");
        cx.executor().advance_clock(TYPING_PAUSE - std::time::Duration::from_millis(1));
        redraw(cx);
        assert_eq!(written.get(), 0, "a value was written before typing paused");
        assert_eq!(amount(Family::LightAdjustment, cx), 0.5);

        cx.executor().advance_clock(std::time::Duration::from_millis(1));
        redraw(cx);
        assert_eq!(amount(Family::LightAdjustment, cx), 0.25);
        assert_eq!(written.get(), 1, "2% was written on the way to 25%");
        assert_eq!(scripted.run_count(), runs + 1);
    }

    #[gpui::test]
    fn each_keystroke_restarts_the_pause(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        let written = writes(cx);
        empty_field(cx);

        keys("2", cx);
        cx.executor().advance_clock(TYPING_PAUSE / 2);
        keys("5", cx);
        cx.executor().advance_clock(TYPING_PAUSE / 2);
        keys("0", cx);
        cx.executor().advance_clock(TYPING_PAUSE / 2);
        redraw(cx);
        assert_eq!(written.get(), 0, "a value was written while typing went on");

        settle(cx);
        assert_eq!(amount(Family::Denoise, cx), 2.5);
        assert_eq!(written.get(), 1);
    }

    #[gpui::test]
    fn leaving_the_field_writes_a_waiting_value_at_once(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::LightAdjustment, cx);
        let runs = scripted.run_count();
        empty_field(cx);
        keys("25", cx);

        crate::ui::test_tab(cx);
        redraw(cx);

        assert_eq!(amount(Family::LightAdjustment, cx), 0.25, "leaving the field did not write the typed value");
        assert_eq!(text(cx), "25");
        settle(cx);
        assert_eq!(scripted.run_count(), runs + 1, "the waiting value was written twice");
    }

    #[gpui::test]
    fn emptying_the_field_drops_a_waiting_value(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::Denoise, cx);
        let runs = scripted.run_count();
        let written = writes(cx);
        empty_field(cx);
        keys("25", cx);

        empty_field(cx);
        settle(cx);

        assert_eq!(written.get(), 0, "a value no longer in the field was written");
        assert_eq!(amount(Family::Denoise, cx), 1.0);
        assert_eq!(scripted.run_count(), runs);
    }

    #[gpui::test]
    fn a_drag_drops_a_waiting_value(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        empty_field(cx);
        keys("25", cx);
        let slider = bounds("intensity-slider:0..300", cx);
        let at = |fraction: f32| point(slider.left() + slider.size.width * fraction, slider.center().y);

        cx.simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at(0.6), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at(0.7), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at(0.7), MouseButton::Left, Modifiers::default());
        redraw(cx);
        let released = amount(Family::Denoise, cx);
        settle(cx);

        assert_ne!(released, 0.25, "the drag did not write");
        assert_eq!(amount(Family::Denoise, cx), released, "the typed value overwrote the drag");
    }

    // ── The slider ──────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn a_drag_shows_each_step_in_the_field_and_writes_once_on_release(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::Denoise, cx);
        let runs = scripted.run_count();
        let written = writes(cx);
        let slider = bounds("intensity-slider:0..300", cx);
        let at = |fraction: f32| point(slider.left() + slider.size.width * fraction, slider.center().y);

        cx.simulate_mouse_down(at(0.2), MouseButton::Left, Modifiers::default());
        // Kit's drag begins on the first move.
        cx.simulate_mouse_move(at(0.3), MouseButton::Left, Modifiers::default());
        redraw(cx);
        let first = text(cx);
        cx.simulate_mouse_move(at(0.5), MouseButton::Left, Modifiers::default());
        redraw(cx);
        let second = text(cx);
        cx.simulate_mouse_move(at(0.8), MouseButton::Left, Modifiers::default());
        redraw(cx);
        let third = text(cx);
        assert!(
            first != second && second != third,
            "the field did not follow the drag: {first}, {second}, {third}"
        );
        assert_eq!(written.get(), 0, "the drag wrote before its release");
        assert_eq!(amount(Family::Denoise, cx), 1.0);

        cx.simulate_mouse_up(at(0.8), MouseButton::Left, Modifiers::default());
        redraw(cx);

        assert_eq!(written.get(), 1, "the release did not write once");
        assert_eq!(scripted.run_count(), runs + 1, "the drag did not start exactly one run");
        let released: f64 = third.parse().unwrap();
        assert_eq!(amount(Family::Denoise, cx), released / 100.0);
        assert_eq!(text(cx), third);
    }

    #[gpui::test]
    fn one_arrow_press_writes_one_step(cx: &mut TestAppContext) {
        let (scripted, cx) = opened(Family::LightAdjustment, cx);
        let runs = scripted.run_count();
        tab_to_slider(cx);

        crate::ui::test_press("right", cx);
        cx.run_until_parked();

        assert_eq!(amount(Family::LightAdjustment, cx), 0.55);
        assert_eq!(text(cx), "55");
        assert_eq!(scripted.run_count(), runs + 1);
    }

    #[gpui::test]
    fn an_arrow_from_an_off_grid_value_lands_on_the_grid(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::LightAdjustment, cx);
        empty_field(cx);
        type_text("23", cx);
        assert_eq!(amount(Family::LightAdjustment, cx), 0.23);
        // From the field, the next stop is the slider.
        crate::ui::test_tab(cx);
        cx.run_until_parked();

        crate::ui::test_press("right", cx);
        cx.run_until_parked();

        assert_eq!(amount(Family::LightAdjustment, cx), 0.3, "Radix snaps 23 + 5 to 30");
    }

    #[gpui::test]
    fn without_a_published_range_the_slider_is_disabled_and_unmarked(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::Denoise, cx);
        let field = live_fields().pop().unwrap();
        cx.update(|window, cx| field.update(cx, |field, cx| field.drift(None, window, cx)));
        redraw(cx);

        assert!(cx.debug_bounds("intensity-mark:100").is_none(), "an unbounded slider is marked");
        // Disabled: a drag moves nothing and writes nothing.
        let written = writes(cx);
        let slider = bounds("intensity-slider:-1000..1000", cx);
        let at = |fraction: f32| point(slider.left() + slider.size.width * fraction, slider.center().y);
        cx.simulate_mouse_down(at(0.2), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at(0.8), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at(0.8), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(written.get(), 0, "a disabled slider wrote");

        // A typed value is only bounded by the type's own range.
        empty_field(cx);
        type_text("250", cx);
        assert_eq!(amount(Family::Denoise, cx), 2.5);
    }

    #[gpui::test]
    fn a_model_whose_range_differs_rebuilds_the_slider(cx: &mut TestAppContext) {
        let (_, cx) = opened(Family::LightAdjustment, cx);
        let field = live_fields().pop().unwrap();
        // As if the slider had been built over another model's narrower range.
        cx.update(|window, cx| field.update(cx, |field, cx| field.drift(Some((-50.0, 50.0)), window, cx)));
        redraw(cx);
        assert!(cx.debug_bounds("intensity-slider:-50..50").is_some());

        let lyon = {
            let entry = entry(Family::LightAdjustment, cx);
            let codename = opai::VariantEntry::published(Family::LightAdjustment, "lyon").unwrap().codename;
            entry.with_model(crate::settings::enhancements::ModelChoice { codename, ..entry.model })
        };
        cx.update(|_, cx| replace(Path::new(A), lyon, cx));
        redraw(cx);

        assert!(
            cx.debug_bounds("intensity-slider:-100..100").is_some(),
            "the slider kept the range it was built over"
        );
        assert_eq!(text(cx), "50");
    }

    #[test]
    fn the_mark_of_a_single_value_range_sits_in_the_middle() {
        assert_eq!(super::mark_fraction(50.0, 50.0, 50.0), 0.5);
        assert_eq!(super::mark_fraction(50.0, 0.0, 100.0), 0.5);
        assert_eq!(super::mark_fraction(150.0, 0.0, 100.0), 1.0);
    }
}
