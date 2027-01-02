//! App-styled controls, with the design's variants and sizes.
//!
//! Each control is built on the first GPUI-Kit layer that can draw it as the design does:
//!
//! - Kit's styled components, customised: the button (`component::Button`), the separator (`component::Separator`)
//!   and the text box (`component::input::Input`).
//! - Kit's unstyled base primitives, styled here, where the styled component's sizes are fixed and differ: the switch
//!   (`base::Switch`), the checkbox (`base::Checkbox`), the progress bar (`base::Progress`), the segmented control
//!   (`base::ToggleGroup` of `base::Toggle`), the slider (`base::Slider`), the select (`base::Select`) and the radio
//!   group (`base::RadioGroup` of `base::Radio`). The primitive owns the role, the state, focus and the keyboard; the
//!   sizes and colours are set here.
//! - Raw GPUI, where neither layer can draw it: the shine border (`ShineBorder`), a gradient travelling around a
//!   rounded ring. Kit's styled components and base primitives draw a border in one colour, and GPUI's `drag_over`
//!   can only swap that colour, so the ring is painted segment by segment. And the particle field (`Particles`), an
//!   animated decorative surface neither layer has a primitive for.
//!
//! Each input takes `disabled` and a change handler, so a later slice only wires it to state. The switch, the checkbox
//! and the segmented control are tab stops while enabled, and draw a focus ring when the focus came from the keyboard.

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
pub mod segmented_control;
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

/// The raised chips' shadows, the preview's progress chip and Object Removal's: a hairline contact shadow and two
/// wider, softer casts, so a chip reads as raised over any photograph.
pub fn chip_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(1.0), gpui_kit::black().opacity(0.35)).blur_radius(px(2.0)),
        BoxShadow::new(px(0.0), px(4.0), gpui_kit::black().opacity(0.45))
            .blur_radius(px(10.0))
            .spread_radius(px(-2.0)),
        BoxShadow::new(px(0.0), px(12.0), gpui_kit::black().opacity(0.5))
            .blur_radius(px(28.0))
            .spread_radius(px(-8.0)),
    ]
}

/// A progress chip's box: 148×32px with an 8px radius.
pub const CHIP_SIZE: gpui_kit::Size<Pixels> = gpui_kit::size(px(148.0), px(32.0));
const CHIP_RADIUS: Pixels = px(8.0);

/// A progress chip, unplaced: the caller positions it. The preview's chip while an enhancement runs and Object
/// Removal's while automatic selection is prepared are this one chip, so they look alike.
///
/// - [`CHIP_SIZE`], raised by [`chip_shadow`].
/// - The track is the app's [`Progress`] (Kit's base primitive, which makes it a progress indicator to a screen reader)
///   filling the box at `fraction`. Kit's styled bar has a fixed height, so it cannot be 32px. Its track and fill are
///   `<id>-bar` and `<id>-bar-indicator` to a test.
/// - The bevel is drawn over the track and its fill: a 1px light top edge, a 1px dark bottom edge and an 8% white
///   hairline. GPUI has no inset shadow, so each is a bordered overlay.
/// - The label, `<id>-label` to a test, centred, 13px medium white, on one line.
pub fn progress_chip(id: &'static str, fraction: f64, text: String) -> gpui_kit::Div {
    let overlay = || div().absolute().top_0().left_0().size_full().rounded(CHIP_RADIUS);

    div()
        .w(CHIP_SIZE.width)
        .h(CHIP_SIZE.height)
        .rounded(CHIP_RADIUS)
        .overflow_hidden()
        .shadow(chip_shadow())
        .child(
            Progress::new(format!("{id}-bar"), fraction)
                .height(CHIP_SIZE.height)
                .radius(CHIP_RADIUS)
                .debug_selector(move || format!("{id}-bar")),
        )
        .child(overlay().border_t_1().border_color(gpui_kit::white().opacity(0.3)))
        .child(overlay().border_b_1().border_color(gpui_kit::black().opacity(0.35)))
        .child(overlay().border_1().border_color(gpui_kit::white().opacity(0.08)))
        .child(
            overlay()
                .debug_selector(move || format!("{id}-label"))
                .flex()
                .items_center()
                .justify_center()
                .px_1()
                .text_size(px(13.0))
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(gpui_kit::white())
                .whitespace_nowrap()
                .child(text),
        )
}

/// The width of `text` at `font_size` and `weight` in the theme's typeface, as it would be laid out on one line.
pub fn text_width(text: &str, font_size: Pixels, weight: gpui_kit::FontWeight, window: &Window, cx: &App) -> f32 {
    let mut font = gpui_kit::font(cx.theme().font_family.clone());
    font.weight = weight;
    let run = gpui_kit::TextRun {
        len: text.len(),
        font,
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(text.to_string().into(), font_size, &[run], None).width)
}

/// A vertical separator: a 1px `border` rule of the given height.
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

/// Whether `handle` has focus that came from the keyboard, so a click never shows the ring.
pub(crate) fn keyboard_focused(handle: &FocusHandle, window: &Window) -> bool {
    handle.is_focused(window) && window.last_input_was_keyboard()
}

/// The keyboard focus ring, drawn while `focused`: Kit's own focus ring, a 3px band in the `ring` colour at 50%. Kit
/// also tints the border `ring`, which the design does not, so the control's own border colour is put back. Call it
/// after the border and radius are set, which the ring is drawn from.
pub(crate) fn focus_ring<E: Styled + ParentElement>(
    element: E,
    focused: bool,
    border: Hsla,
    window: &Window,
    cx: &App,
) -> E {
    if focused { element.focus_ring_style(window, cx).border_color(border) } else { element }
}

/// A ring `width` wide in `color`, laid under the shadow `element` already has rather than replacing it. Call it after
/// the element's shadow is set.
fn ring_shadow<E: Styled>(mut element: E, width: Pixels, color: Hsla) -> E {
    let shadow = element.style().box_shadow.get_or_insert_default();
    shadow.insert(0, BoxShadow::new(px(0.0), px(0.0), color).spread_radius(width));
    element
}

/// A tinted notice: `tint` at 12% over the popover for the card and 28% for its border, with the text in `text`. The
/// message is drawn as content rather than `.message`, at the same 14px, under the debug selector `selector`, so a test
/// can find the notice.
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
    segmented_control::init(cx);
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
    // Kit's radio group picks its tab stop on the first frame and applies it on the next one.
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
    });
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
