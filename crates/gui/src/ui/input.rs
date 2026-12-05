//! `gui_tauri`'s `components/ui/input.tsx` as the Settings dialog's Export page draws it: a single-line box, `h-8 px-1
//! rounded-md`, an `input` border over a `background` well, centred `text-[13px]` mono, and shadcn's `focus-visible:
//! border-ring ring-[3px] ring-ring/50`.
//!
//! **Kit's styled `Input` (`gpui_kit::component::input::Input`), customised.** It applies the caller's `Styled`
//! refinements after its own defaults, so the well, the border, the radius, the padding and the font are set here, and
//! it honours a refined text alignment, so the text centres. Its focus ring is shadcn's `ring-[3px] ring/50` with the
//! border tinted `ring`, which is the reference's. So the base `InputBase` was not needed.
//!
//! The text lives in an `InputState` the caller owns, so it survives renders, and the caller hears of it through the
//! state's `InputEvent`s: `Change` per keystroke, `PressEnter` and `Blur`. Anything can be typed, as in the reference's
//! `type="text"` box: no filter is set, so a caller that wants a number repairs the text when it commits.
//!
//! **Disabled** ([`Input::disabled`]) is Kit's own input's disabled state: the box takes no focus, a press on it is
//! stopped, and typing reaches nothing. The well and the text are drawn at shadcn's `disabled:opacity-50` here, since
//! the well set below replaces Kit's disabled fill. The Storage page's days box is disabled while auto-delete is off.
//!
//! **A text field** ([`Input::field`]) is the export dialog's affix boxes: the same well and height, with the text in the
//! interface's face, left-aligned at `px-2.5`, as the reference's `h-8 bg-background px-2.5 text-[13px]` boxes are.
//!
//! **Escape is left to an enclosing dialog**, as the reference leaves it: Kit's input clears its text on Escape only when
//! `clean_on_escape` is set, which it is not here, and otherwise lets the key go on to the dialog, which cancels.

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::{Input as KitInput, InputState};
use gpui_kit::*;

use crate::theme::{RADIUS_MD, TEXT_13};

/// `h-8`.
const HEIGHT: Pixels = px(32.0);

#[derive(IntoElement)]
pub struct Input {
    id: ElementId,
    state: Entity<InputState>,
    label: Option<SharedString>,
    disabled: bool,
    height: Pixels,
    /// Left-aligned text in the interface's face at `px-2.5`, rather than centred mono at `px-1`.
    field: bool,
}

impl Input {
    /// A box drawing, and editing, the text in `state`.
    pub fn new(id: impl Into<ElementId>, state: &Entity<InputState>) -> Self {
        Self { id: id.into(), state: state.clone(), label: None, disabled: false, height: HEIGHT, field: false }
    }

    /// Whether the box is disabled: it takes no focus and no input, and is drawn at half opacity.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The box's height, where it is not the Export boxes' `h-8`: the Storage page's days box is 30px.
    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    /// Draws the box as a text field: the text left-aligned in the interface's face, at `px-2.5`.
    pub fn field(mut self) -> Self {
        self.field = true;
        self
    }

    /// The name announced for the box: the reference's `aria-label`.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for Input {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let mut input = KitInput::new(&self.state).id(self.id).disabled(self.disabled);
        if let Some(label) = self.label {
            input = input.aria_label(label);
        }

        // `Styled::h` by name: Kit's own `h` sets only a multi-line input's height.
        let input = Styled::h(input, self.height)
            .w_full()
            .py_0()
            .rounded(RADIUS_MD)
            .border_1()
            .border_color(theme.input)
            .bg(theme.background)
            .text_size(TEXT_13);
        let input = if self.field {
            input.px(px(10.0))
        } else {
            input.px_1().font_family(theme.mono_font_family.clone()).text_center()
        };
        if self.disabled { input.opacity(super::DISABLED_OPACITY) } else { input }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::component::input::{InputEvent, InputState};
    use gpui_kit::{
        AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render, Styled,
        TestAppContext, VisualTestContext, Window, div, px, size,
    };

    use super::Input;
    use crate::ui::modal;

    /// A window drawing one box inside a dismissible overlay, counting the dismissals and recording the box's events.
    struct Harness {
        focus: FocusHandle,
        state: Entity<InputState>,
        dismissed: Rc<Cell<usize>>,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let dismissed = self.dismissed.clone();
            let dismiss = modal::Dismiss::Escape(Rc::new(move |_, _| dismissed.set(dismissed.get() + 1)));
            let card = modal::surface("test", px(200.0), cx)
                .h(px(100.0))
                .child(div().w(px(56.0)).child(Input::new("box", &self.state).label("JPEG quality")));
            let overlay: AnyElement = modal::overlay("test", &self.focus, None, card, dismiss, cx);
            div().size_full().child(overlay)
        }
    }

    type Events = Rc<RefCell<Vec<&'static str>>>;

    /// The box, focused, holding "90", with what reached the overlay's dismissal and the box's events since.
    fn harness(cx: &mut TestAppContext) -> (Entity<InputState>, Rc<Cell<usize>>, Events, &mut VisualTestContext) {
        cx.update(crate::ui::test_init);
        let dismissed = Rc::new(Cell::new(0));
        let events = Events::default();
        let (view, cx) = cx.add_window_view({
            let dismissed = dismissed.clone();
            move |window, cx| {
                let focus = cx.focus_handle();
                let state = cx.new(|cx| InputState::new(window, cx).default_value("90"));
                Harness { focus, state, dismissed }
            }
        });
        cx.simulate_resize(size(px(800.0), px(600.0)));
        // Focus and blur are reported only in an active window.
        cx.update(|window, _| window.activate_window());
        let state = cx.update(|_, cx| view.read(cx).state.clone());
        cx.update(|window, cx| {
            let events = events.clone();
            cx.subscribe(&state, move |_, event: &InputEvent, _| {
                events.borrow_mut().push(match event {
                    InputEvent::Change => "change",
                    InputEvent::PressEnter { .. } => "enter",
                    InputEvent::Focus => "focus",
                    InputEvent::Blur => "blur",
                })
            })
            .detach();
            state.focus_handle(cx).focus(window, cx);
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        (state, dismissed, events, cx)
    }

    fn text(state: &Entity<InputState>, cx: &mut VisualTestContext) -> String {
        cx.update(|_, cx| state.read(cx).value().to_string())
    }

    #[gpui::test]
    fn typing_changes_the_text(cx: &mut TestAppContext) {
        let (state, _, events, cx) = harness(cx);

        cx.update(|window, cx| state.update(cx, |state, cx| state.select_all(window, cx)));
        cx.simulate_input("42");
        cx.run_until_parked();

        assert_eq!(text(&state, cx), "42");
        assert!(events.borrow().contains(&"change"));
    }

    #[gpui::test]
    fn enter_and_moving_focus_away_each_emit_their_event(cx: &mut TestAppContext) {
        let (state, _, events, cx) = harness(cx);

        cx.simulate_keystrokes("enter");
        assert!(events.borrow().contains(&"enter"), "Enter emitted {:?}", events.borrow());

        // Focus listeners run when a frame is drawn, as they do after a click or Tab moves focus.
        cx.update(|window, cx| {
            window.blur(cx);
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        assert!(events.borrow().contains(&"blur"), "moving focus away emitted {:?}", events.borrow());
        assert_eq!(text(&state, cx), "90", "the box changed its own text");
    }

    /// A window drawing one box, disabled or not, holding "30", with nothing focused.
    struct Plain {
        state: Entity<InputState>,
        disabled: bool,
    }

    impl Render for Plain {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(56.0)).child(Input::new("box", &self.state).disabled(self.disabled))
        }
    }

    /// Clicks the box, types "9", and returns whether it took focus and the text it holds.
    fn click_and_type(disabled: bool, cx: &mut TestAppContext) -> (bool, String) {
        cx.update(crate::ui::test_init);
        let (view, cx) = cx.add_window_view(move |window, cx| {
            let state = cx.new(|cx| InputState::new(window, cx).default_value("30"));
            Plain { state, disabled }
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let state = cx.update(|_, cx| view.read(cx).state.clone());

        cx.simulate_click(gpui_kit::point(px(28.0), px(16.0)), gpui_kit::Modifiers::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
        let focused = cx.update(|window, cx| state.focus_handle(cx).is_focused(window));
        cx.simulate_input("9");
        cx.run_until_parked();
        (focused, text(&state, cx))
    }

    #[gpui::test]
    fn a_disabled_box_takes_no_focus_and_no_typing(cx: &mut TestAppContext) {
        assert_eq!(click_and_type(true, cx), (false, "30".into()));
    }

    #[gpui::test]
    fn an_enabled_box_takes_focus_and_typing(cx: &mut TestAppContext) {
        let (focused, text) = click_and_type(false, cx);
        assert!(focused, "a click did not focus the box");
        assert_ne!(text, "30", "typing did not reach the box");
    }

    #[gpui::test]
    fn escape_in_the_box_reaches_the_enclosing_dialog_and_leaves_the_text(cx: &mut TestAppContext) {
        let (state, dismissed, _, cx) = harness(cx);

        cx.simulate_keystrokes("escape");

        assert_eq!(dismissed.get(), 1, "Escape stopped at the box");
        assert_eq!(text(&state, cx), "90");
    }
}
