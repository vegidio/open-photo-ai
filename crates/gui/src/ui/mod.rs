//! App-styled controls: each one looks like its namesake in `gui_tauri`'s `components/ui/`, the vendored shadcn/ui
//! primitives, with the reference's variants and sizes.
//!
//! Each control is built on the first GPUI-Kit layer that can match the reference:
//!
//! - Kit's styled components, customised: the button (`component::Button`), the separator (`component::Separator`)
//!   and the text box (`component::input::Input`).
//! - Kit's unstyled base primitives, styled here, where the styled component's sizes are fixed and differ: the switch
//!   (`base::Switch`), the checkbox (`base::Checkbox`), the progress bar (`base::Progress`), the segmented control
//!   (`base::ToggleGroup` of `base::Toggle`), the slider (`base::Slider`), the select (`base::Select`) and the radio
//!   group (`base::RadioGroup` of `base::Radio`). The primitive owns the role, the state, focus and the keyboard; the
//!   sizes and colours are the reference's.
//! - Raw GPUI, where neither layer can draw it: the shine border (`ShineBorder`), a gradient travelling around a
//!   rounded ring. Kit's styled components and base primitives draw a border in one colour, and GPUI's `drag_over`
//!   can only swap that colour, so the ring is painted segment by segment. And the particle field (`Particles`), an
//!   animated decorative surface neither layer has a primitive for.
//!
//! Each input takes `disabled` and a change handler, so a later slice only wires it to state. The switch, the checkbox
//! and the segmented control are tab stops while enabled, and draw shadcn's focus ring when the focus came from the
//! keyboard.

mod button;
mod checkbox;
mod input;
pub mod modal;
pub mod particles;
pub mod popup;
mod progress;
mod radio_group;
pub mod rich;
pub mod roving;
mod segmented_control;
mod select;
mod shine_border;
mod slider;
mod switch;
pub mod tooltip;

pub use button::{Button, ButtonSize, ButtonVariant, DISABLED_OPACITY};
pub use checkbox::Checkbox;
pub use input::Input;
pub use particles::Particles;
pub use progress::Progress;
pub use radio_group::{RadioGroup, RadioOption};
pub use segmented_control::{Segment, SegmentedControl};
pub use select::{HEIGHT as SELECT_HEIGHT, Select, SelectItem, WIDTH as SELECT_WIDTH};
pub use shine_border::ShineBorder;
pub use slider::Slider;
pub use switch::Switch;

use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::{ActiveTheme, ThemeStyled};
use gpui_kit::{
    App, BoxShadow, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Styled,
    Window, div, px,
};

/// The reference's `<Separator orientation="vertical" className="data-[orientation=vertical]:h-<n>">`: a 1px `border`
/// rule of the given height.
pub fn vertical_separator(height: Pixels, cx: &App) -> Separator {
    Separator::vertical().color(cx.theme().border).h(height)
}

/// The focus handle a control keeps under its id across frames. It is handed to the control's primitive, which tracks
/// it, so the control can tell when to draw its focus ring.
pub(crate) fn focus_handle(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

/// One focus handle per item of a control with `count` items, each kept under the control's `id` and the item's
/// index.
pub(crate) fn item_focus_handles(id: &ElementId, count: usize, window: &mut Window, cx: &mut App) -> Vec<FocusHandle> {
    (0..count)
        .map(|index| focus_handle(&ElementId::NamedChild(id.clone().into(), index.to_string().into()), window, cx))
        .collect()
}

/// Whether `handle` has focus that came from the keyboard: CSS's `:focus-visible`, so a click never shows the ring.
pub(crate) fn keyboard_focused(handle: &FocusHandle, window: &Window) -> bool {
    handle.is_focused(window) && window.last_input_was_keyboard()
}

/// shadcn's `focus-visible:ring-[3px] focus-visible:ring-ring/50`, drawn while `focused`: Kit's own focus ring, which is
/// that 3px band at half the `ring` colour. Kit also tints the border `ring`, which shadcn does only for the toggle,
/// whose border is never drawn, so the control's own border colour is put back. Call it after the border and radius
/// are set, which the ring is drawn from.
pub(crate) fn focus_ring<E: Styled + ParentElement>(
    element: E,
    focused: bool,
    border: Hsla,
    window: &Window,
    cx: &App,
) -> E {
    if focused { element.focus_ring_style(window, cx).border_color(border) } else { element }
}

/// `ring-<width>` in `color` under the shadow `element` already has, as CSS lays a ring beneath `shadow-sm` rather than
/// replacing it. Call it after the element's shadow is set.
fn ring_shadow<E: Styled>(mut element: E, width: Pixels, color: Hsla) -> E {
    let shadow = element.style().box_shadow.get_or_insert_default();
    shadow.insert(0, BoxShadow::new(px(0.0), px(0.0), color).spread_radius(width));
    element
}

/// A notice tinted as `gui_tauri`'s toasts are: `tint` at 12% over the popover for the card and 28% for its border, with
/// the text in `text`. The message is drawn as content rather than `.message`, the same way (`text-sm`), under the
/// debug selector `selector`, so a test can find the notice.
pub fn tinted_notice(
    kind: NotificationType,
    tint: Hsla,
    text: Hsla,
    selector: &'static str,
    message: String,
    cx: &App,
) -> Notification {
    let popover = cx.theme().popover;
    Notification::new()
        .with_type(kind)
        .content(move |_, _, _| {
            div()
                .debug_selector(move || selector.into())
                .text_sm()
                .child(message.clone())
                .into_any_element()
        })
        .bg(popover.blend(tint.opacity(0.12)))
        .border_color(popover.blend(tint.opacity(0.28)))
        .text_color(text)
}

/// What a GPUI test of a control needs: Kit's globals and the application's theme.
#[cfg(test)]
pub fn test_init(cx: &mut App) {
    gpui_kit::init(cx);
    crate::theme::apply(cx);
    tooltip::init(cx);
    crate::file_menu::init(cx);
    crate::enhancements::menu::init(cx);
    crate::enhancements::options::init(cx);
}

/// What a control under test has reported, in order.
#[cfg(test)]
pub type Reported<T> = std::rc::Rc<std::cell::RefCell<Vec<T>>>;

/// A window drawing the control `build` makes, handed the list its change handler should push into.
#[cfg(test)]
pub fn test_harness<T: 'static, E: gpui_kit::IntoElement>(
    cx: &mut gpui_kit::TestAppContext,
    build: impl Fn(Reported<T>) -> E + 'static,
) -> (Reported<T>, &mut gpui_kit::VisualTestContext) {
    use gpui_kit::{AnyElement, Context, IntoElement, Render};

    struct Harness(Box<dyn Fn() -> AnyElement>);

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            gpui_kit::div().child((self.0)())
        }
    }

    cx.update(test_init);
    let reported = Reported::<T>::default();
    let (_, cx) = cx.add_window_view({
        let reported = reported.clone();
        move |_, _| Harness(Box::new(move || build(reported.clone()).into_any_element()))
    });
    cx.run_until_parked();
    (reported, cx)
}

/// Presses Tab and asserts nothing took focus: a disabled control is not a tab stop.
#[cfg(test)]
pub fn assert_tab_skips(cx: &mut gpui_kit::VisualTestContext) {
    test_tab(cx);
    assert!(cx.update(|window, cx| window.focused(cx).is_none()), "Tab reached a disabled control");
}

/// Moves focus as Tab does, and draws the frame, so the focused control is in the dispatch tree.
#[cfg(test)]
pub fn test_tab(cx: &mut gpui_kit::VisualTestContext) {
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.draw(cx).clear(cx);
    });
}

/// A whole key press, down and up: a control's keyboard activation fires on the release.
#[cfg(test)]
pub fn test_press(key: &str, cx: &mut gpui_kit::VisualTestContext) {
    use gpui_kit::{KeyDownEvent, KeyUpEvent, Keystroke};

    let keystroke = cx.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).expect("a valid key"));
    cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
    cx.simulate_event(KeyUpEvent { keystroke });
}
