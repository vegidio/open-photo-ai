//! What every settings page is built from: the cards, rows and controls the pages share.
//!
//! One frame rather than one per control, so a row's padding, label size and description cannot drift between pages.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::{ActiveTheme, WindowExt};
use gpui_kit::*;

use super::Settings;
use super::dialog::SettingsDialog;
use crate::theme::{ActiveAppTheme, RADIUS_LG, TEXT_13};
use crate::ui::{Button, ButtonVariant, Switch, tinted_notice};

/// The control column, `h-[34px] w-[180px]`: what the select draws at, and what an action in the column is sized to.
pub const CONTROL: Size<Pixels> = size(crate::ui::SELECT_WIDTH, crate::ui::SELECT_HEIGHT);

/// Writes `edit` into the draft of the dialog a page's control belongs to.
pub fn edit(dialog: &WeakEntity<SettingsDialog>, cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    let _ = dialog.update(cx, |dialog, cx| dialog.edit(edit, cx));
}

/// A bordered group of rows, at the large radius, with a `border` rule between each child, so a row never draws its
/// own.
pub fn card(children: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let border = cx.theme().border;
    let mut card = div().flex().flex_col().rounded(RADIUS_LG).border_1().border_color(border);

    for (index, child) in children.into_iter().enumerate() {
        card = card.child(if index == 0 {
            div().child(child)
        } else {
            div().border_t_1().border_color(border).child(child)
        });
    }
    card
}

/// A [`row`]'s label over its description: the 14px label and the 12px `foreground-dim` line saying what it means.
pub fn heading(label: impl IntoElement, description: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap_1()
        .child(div().text_sm().line_height(px(20.0)).child(label))
        .child(self::description(description, cx))
}

/// The 12px `foreground-dim` line under a label, saying what it means.
pub fn description(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .line_height(relative(1.5))
        .text_color(cx.app_theme().foreground_dim)
        .child(text.into())
}

/// `SettingsSwitch`: the switch the settings pages draw, its off track on `input` and its thumb on `foreground` in both
/// states, where `background` on the accent track would read as a hole rather than a knob.
pub fn switch(id: impl Into<ElementId>, cx: &App) -> Switch {
    Switch::new(id).thumb_color(cx.theme().foreground)
}

/// A row, padded 16px horizontally and 14px vertically with a 24px gap, the [`heading`] on the left and the control on
/// the right.
pub fn row(
    label: impl IntoElement,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .px_4()
        .py(px(14.0))
        .child(heading(label, description, cx))
        .child(control)
        .into_any_element()
}

/// An action in the control column: an outline button sized to the column, transparent with `accent` under the
/// pointer, as Show logs and Free cache draw.
pub fn action_button(id: impl Into<ElementId>, cx: &App) -> Button {
    let theme = cx.theme();
    Button::new(id)
        .variant(ButtonVariant::Outline)
        .w(CONTROL.width)
        .h(CONTROL.height)
        .text_size(TEXT_13)
        .bg(theme.transparent)
        .shadow_none()
        .hover_bg(theme.accent)
}

/// What a typed number commits as: rounded and brought inside `min..=max`, or `None` for text that is not a finite
/// number, which the box answers by going back to the value it held. The rule every typed box on the settings pages
/// shares: the Export page's qualities and the Storage page's days.
///
/// An empty box is `None` rather than the minimum: a user who cleared it has not finished, not asked for the minimum.
pub fn parse_clamped(text: &str, min: f64, max: f64) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let value = text.parse::<f64>().ok().filter(|value| value.is_finite())?;
    Some(value.round().clamp(min, max))
}

/// Raises an error notice in the error tint: the destructive colour at 12% over the popover for the card and 28%
/// for its border, with the text in `destructive-bright`. `selector` names the notice's text for tests.
pub fn notify_failure(selector: &'static str, message: String, window: &mut Window, cx: &mut App) {
    let (danger, text) = (cx.theme().danger, cx.app_theme().destructive_bright);
    let note = tinted_notice(NotificationType::Error, danger, text, selector, message, cx);
    window.push_notification(note, cx);
}

/// A box a number is typed into, committed only on Enter or on leaving it: typing "4" on the way to "42" moves nothing.
/// The Export page's qualities and the Storage page's days.
///
/// **The draft stays the only truth.** A commit writes the parsed text into the draft and then puts the draft's value
/// back into the box, so "500" reads back as the maximum and "abc" as what it held; [`Self::sync`] puts the draft's
/// value into a box not being edited, so Reset reaches it.
pub struct CommittedBox {
    pub input: Entity<InputState>,
    /// Whether the box holds text typed since its last commit that differs from the value it shows. Set by a keystroke
    /// that leaves such text, cleared by the commit and by [`Self::flush`].
    ///
    /// Not the same as the box having focus: moving focus out of it draws a frame, and syncs the controls, before the
    /// box reports `Blur`, so a sync that went by focus alone would put the draft's value back over the text the commit
    /// is about to read.
    ///
    /// Also what makes a commit happen at all: Enter or leaving the box with nothing typed records nothing, so a value
    /// the user never set keeps following its default.
    editing: Rc<Cell<bool>>,
    /// The text the box shows for a draft.
    shown: Rc<dyn Fn(&Settings) -> String>,
    apply: Rc<Apply>,
    /// Redraws the dialog as the box changes: the dialog is a cached view, which only what it observes redraws.
    _redraw: Subscription,
}

/// Writes typed text into a draft, where it parses; text that does not leaves the draft alone.
type Apply = dyn Fn(&str, &mut Settings);

impl CommittedBox {
    /// The box for `draft`, wired to the dialog `cx` belongs to, and the subscription that commits it, which the caller
    /// keeps.
    pub fn new(
        draft: &Settings,
        shown: impl Fn(&Settings) -> String + 'static,
        apply: impl Fn(&str, &mut Settings) + 'static,
        window: &mut Window,
        cx: &mut Context<SettingsDialog>,
    ) -> (Self, Subscription) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(shown(draft)));
        let redraw = cx.observe(&input, |_, _, cx| cx.notify());
        let this = Self {
            input,
            editing: Rc::new(Cell::new(false)),
            shown: Rc::new(shown),
            apply: Rc::new(apply),
            _redraw: redraw,
        };

        let subscription = cx.subscribe_in(&this.input, window, {
            let (editing, shown, apply) = (this.editing.clone(), this.shown.clone(), this.apply.clone());
            move |dialog, input, event: &InputEvent, window, cx| match event {
                // Kit also reports a change that leaves the text as it was (one follows Enter), so what counts is whether
                // the box now holds something other than the value it shows.
                InputEvent::Change => editing.set(input.read(cx).value() != shown(&dialog.draft())),
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    if editing.replace(false) {
                        let text = input.read(cx).value().to_string();
                        dialog.edit(|draft| apply(&text, draft), cx);
                        let shown = shown(&dialog.draft());
                        if input.read(cx).value() != shown {
                            input.update(cx, |input, cx| input.set_value(shown, window, cx));
                        }
                        cx.notify();
                    }
                }
                InputEvent::Focus => {}
            }
        });
        (this, subscription)
    }

    /// Commits into `draft` the box's text if typed since its last commit, as leaving the box would.
    ///
    /// For Save, Reset and a page change. GPUI reports the box's `Blur` only after the press has run, so without this
    /// Save would drop the typed value, and a `Blur` arriving after Reset would write it back over the reset.
    pub fn flush(&self, draft: &mut Settings, cx: &App) {
        if self.editing.replace(false) {
            (self.apply)(&self.input.read(cx).value(), draft);
        }
    }

    /// Puts the draft's value into the box unless text is being typed in it.
    pub fn sync(&self, draft: &Settings, window: &mut Window, cx: &mut App) {
        let shown = (self.shown)(draft);
        if !self.editing.get() && self.input.read(cx).value() != shown {
            self.input.update(cx, |input, cx| input.set_value(shown, window, cx));
        }
    }
}
