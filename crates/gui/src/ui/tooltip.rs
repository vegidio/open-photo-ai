//! `gui_tauri`'s `components/ui/tooltip.tsx`: shadcn's `TooltipContent`, a `foreground` bubble with `background` text
//! and Radix's arrow below it, on its top side with `sideOffset` 0, under a `TooltipProvider` whose `delayDuration` is 0.
//!
//! A hover tooltip can also be placed on another side, with its own offset and a maximum width it wraps inside
//! ([`HoverOptions`]): the model tray's descriptions are shadcn's `TooltipContent side="left" sideOffset={16}
//! className="max-w-72"`. The arrow is then drawn on the bubble's edge that faces the trigger.
//!
//! Two things draw that bubble. A hover tooltip, [`hover`], shows it over a trigger while the pointer rests there. The
//! setup dialog's "Copied!" shows the same bubble on a click, which no hover tooltip can claim, and draws it itself with
//! [`arrow`] and [`bubble`] from here, so the two cannot drift apart.
//!
//! A hover tooltip can also be aligned to the trigger's end rather than centred on it ([`Align::End`]), at a fixed
//! width, with its arrow near the bubble's end pointing at the trigger's centre: the sidebar's skipped-enhancement
//! tooltip, below its warning icon. Kit's `TooltipRequest` only centres, so the bubble is placed by the bounds it is
//! requested against rather than by a positioner of this module's own.
//!
//! A hover tooltip can also be drawn in a danger tone at a fixed width, and kept up through a press of its trigger, with
//! its label changed under the pointer ([`show`]): the export queue's Failed pill, whose red tooltip a click copies and
//! then reads "Copied to the clipboard" until the pointer leaves.
//!
//! The hover tooltip is Kit's styled `Tooltip` view, restyled to `TooltipContent`, shown by Kit's base `TooltipOverlay`.
//! Kit's own managed hover wiring (the extension its styled components call to attach a tooltip, and the per-window
//! overlay its `Root` keeps) is private to Kit, so each trigger's host keeps an overlay of its own and this module wires
//! the hover to it. The overlay still reads the application's `TooltipDefaults`, which [`init`] sets to the reference's.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{Placement, TooltipDefaults, TooltipOverlay, TooltipRequest, TooltipTransition};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

use crate::theme::RADIUS_MD;

/// Half the width of the visible part of Radix's arrow, a 10px square turned 45° (`size-2.5 rotate-45`) and lifted by
/// `calc(-50% - 2px)`: its diagonal reaches 5px past the bubble, over a base about 10px wide.
const ARROW: Pixels = px(5.0);

/// The arrow's box: Radix offsets the content by the arrow element's own 10px height, so the tip stops 5px short of the
/// trigger.
const ARROW_BOX: Pixels = px(10.0);

/// The bubble's fade in: `animate-in fade-in-0`, at Tailwind's default 150ms. Radix's `zoom-in-95` is not reproduced:
/// GPUI cannot scale a div.
pub const FADE: Duration = Duration::from_millis(150);

/// The reference's `TooltipProvider delayDuration={0}`, for every hover tooltip in the application. Kit's 300ms grace
/// period is kept: it is Radix's own skip-delay behaviour, moving straight to the next trigger's tooltip.
pub fn init(cx: &mut App) {
    TooltipDefaults::new().with_show_delay(Duration::ZERO).install(cx);
}

/// The danger tone's surface: `bg-red-600`, which has no token. Tailwind 4's oklch value, `gui_tauri`'s palette, in
/// sRGB, not Tailwind 3's `#dc2626`.
const RED_600: u32 = 0xe7000b;

/// A bubble's surface and its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    /// The application's inverted tooltip: a `foreground` bubble and arrow with `background` text.
    #[default]
    Inverted,
    /// A red-600 bubble and arrow with white text: the export queue's Failed tooltip.
    Danger,
    /// A `warning` bubble and arrow with `background` text: the export queue's Warning tooltip (screen 16f).
    Warning,
}

impl Tone {
    /// The bubble's and the arrow's fill, and the text's colour.
    fn colours(self, cx: &App) -> (Hsla, Hsla) {
        match self {
            Self::Inverted => (cx.theme().foreground, cx.theme().background),
            Self::Danger => (rgb(RED_600).into(), gpui_kit::white()),
            Self::Warning => (cx.theme().warning, cx.theme().background),
        }
    }
}

/// [`arrow_in`] in the inverted tone.
pub fn arrow(placement: Placement, cx: &App) -> impl IntoElement {
    arrow_in(placement, Tone::Inverted, cx)
}

/// Radix's arrow for a bubble on the `placement` side of its trigger: a triangle in `tone`'s fill on the bubble's edge
/// that faces the trigger, pointing at it. Its box is as long as the triangle's base along that edge and [`ARROW_BOX`]
/// deep: above the trigger it hangs from the top centre of its box, pointing down; to its left it stands out from the
/// box's left middle, pointing right.
pub fn arrow_in(placement: Placement, tone: Tone, cx: &App) -> impl IntoElement {
    let (fill, _) = tone.colours(cx);
    let vertical = matches!(placement, Placement::Top | Placement::Bottom);

    let arrow = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let centre = bounds.center();
            // The base, along the bubble's edge, and the tip, ARROW out towards the trigger.
            let (base, tip) = match placement {
                Placement::Top => {
                    let top = bounds.top();
                    ([point(centre.x - ARROW, top), point(centre.x + ARROW, top)], point(centre.x, top + ARROW))
                }
                Placement::Bottom => {
                    let bottom = bounds.bottom();
                    (
                        [point(centre.x - ARROW, bottom), point(centre.x + ARROW, bottom)],
                        point(centre.x, bottom - ARROW),
                    )
                }
                Placement::Left => {
                    let left = bounds.left();
                    ([point(left, centre.y - ARROW), point(left, centre.y + ARROW)], point(left + ARROW, centre.y))
                }
                Placement::Right => {
                    let right = bounds.right();
                    ([point(right, centre.y - ARROW), point(right, centre.y + ARROW)], point(right - ARROW, centre.y))
                }
            };
            let mut arrow = PathBuilder::fill();
            arrow.move_to(base[0]);
            arrow.line_to(base[1]);
            arrow.line_to(tip);
            arrow.close();
            if let Ok(path) = arrow.build() {
                window.paint_path(path, fill);
            }
        },
    );
    let arrow = div().debug_selector(|| "tooltip-arrow".into()).flex_none().child(arrow.size_full());
    if vertical { arrow.w(ARROW * 2.0).h(ARROW_BOX) } else { arrow.w(ARROW_BOX).h(ARROW * 2.0) }
}

/// Where a bubble sits along the trigger's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// Centred on the trigger, its arrow in the middle: Radix's default.
    #[default]
    Center,
    /// Ending [`END_INSET`] past the trigger's centre, its arrow that far in from the bubble's end so it points at the
    /// trigger's centre. Only for a bubble above or below its trigger, at a fixed [`HoverOptions::width`]; anything else
    /// is centred.
    End,
}

/// How far in from an end-aligned bubble's end its arrow's centre sits: screen 06b's arrow, an 8px square at `right:
/// 10px`.
pub const END_INSET: Pixels = px(14.0);

/// Where a hover tooltip shows, how it is sized and drawn, and whether a press keeps it. The default is the reference's
/// `TooltipContent`: above the trigger, touching it, inverted, on one line, and closed by a press.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoverOptions {
    /// The side of the trigger the bubble shows on, which Kit flips when it does not fit.
    pub placement: Placement,
    /// Radix's `sideOffset`: the gap between the trigger and the bubble's arrow box.
    pub offset: Pixels,
    /// The widest the bubble grows before its text wraps. `None` keeps it on one line.
    pub max_width: Option<Pixels>,
    /// The bubble's and the arrow's surface.
    pub tone: Tone,
    /// A width the bubble is drawn at whatever its text, which wraps inside it. Takes over from `max_width`.
    pub width: Option<Pixels>,
    /// The wrapped text's line height. `None` is `text-xs`'s 16px.
    pub line_height: Option<Pixels>,
    /// The bubble's horizontal and vertical padding in place of `px-3 py-1.5`.
    pub padding: Option<(Pixels, Pixels)>,
    /// Whether a press of the trigger leaves the bubble up, as the reference's controlled Failed tooltip does, rather
    /// than closing it as Radix's own tooltip does.
    pub keep_on_press: bool,
    /// Where the bubble sits along the trigger's side.
    pub align: Align,
}

impl HoverOptions {
    /// The reference's `TooltipContent`, usable where a constant is: `HoverOptions { .., ..HoverOptions::DEFAULT }`.
    pub const DEFAULT: Self = Self {
        placement: Placement::Top,
        offset: px(0.0),
        max_width: None,
        tone: Tone::Inverted,
        width: None,
        line_height: None,
        padding: None,
        keep_on_press: false,
        align: Align::Center,
    };

    /// The alignment that is actually drawn: [`Align::End`] only where it can be, above or below at a fixed width.
    fn drawn_align(&self) -> Align {
        match (self.align, self.placement, self.width) {
            (Align::End, Placement::Top | Placement::Bottom, Some(_)) => Align::End,
            _ => Align::Center,
        }
    }
}

impl Default for HoverOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// [`bubble_in`] in the inverted tone.
pub fn bubble<E: Styled>(element: E, cx: &App) -> E {
    bubble_in(element, Tone::Inverted, cx)
}

/// `TooltipContent`'s bubble, without its arrow: `rounded-md bg-foreground px-3 py-1.5 text-xs text-background`, its
/// surface and text in `tone`'s colours.
pub fn bubble_in<E: Styled>(element: E, tone: Tone, cx: &App) -> E {
    let theme = cx.theme();
    let (fill, text) = tone.colours(cx);

    element
        .rounded(RADIUS_MD)
        .bg(fill)
        .px_3()
        .py_1p5()
        .text_xs()
        .whitespace_nowrap()
        .font_family(theme.font_family.clone())
        .text_color(text)
}

/// A host's tooltip overlay: the one bubble its triggers share, faded in over its arrow. Kept under `id` across frames,
/// and drawn by the host as one of its children, wherever it is laid out: the bubble itself is deferred and positioned
/// against the trigger.
pub fn overlay(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Entity<TooltipOverlay> {
    window.use_keyed_state(id.into(), cx, |_, _| TooltipOverlay::new().render_with(render))
}

/// How the overlay draws what a trigger asked for: the restyled bubble and its arrow, fading in each time it shows.
/// A label changed over the same trigger ([`show`]) is swapped in place, as React re-renders the reference's text, and
/// does not fade in again.
fn render(content: AnyView, transition: TooltipTransition, _: &mut Window, _: &mut App) -> AnyElement {
    let shown = div().debug_selector(|| "tooltip".into()).child(content);
    match transition {
        TooltipTransition::Switch { previous, current, .. } if previous == current => shown.into_any_element(),
        TooltipTransition::Enter { epoch } | TooltipTransition::Switch { epoch, .. } => shown
            .with_animation(
                ElementId::NamedInteger("ui-tooltip-fade".into(), epoch as u64),
                Animation::new(FADE),
                |this, delta| this.opacity(delta),
            )
            .into_any_element(),
    }
}

/// A bubble beside its arrow, the arrow on the side facing the trigger. Its own view, since what the overlay shows is
/// a view, and the placement is the request's rather than the overlay's.
struct Placed {
    bubble: AnyView,
    placement: Placement,
    tone: Tone,
    align: Align,
}

impl Render for Placed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (bubble, arrow) = (self.bubble.clone(), arrow_in(self.placement, self.tone, cx));
        let placed = match self.align {
            Align::Center => div().flex().items_center(),
            // The arrow's box is as wide as its base, so its centre is END_INSET in when its box is END_INSET - ARROW in.
            Align::End => div().flex().items_end(),
        };
        let arrow = match self.align {
            Align::Center => arrow.into_any_element(),
            Align::End => div().mr(END_INSET - ARROW).child(arrow).into_any_element(),
        };
        match self.placement {
            Placement::Top => placed.flex_col().child(bubble).child(arrow),
            Placement::Bottom => placed.flex_col().child(arrow).child(bubble),
            Placement::Left => placed.flex_row().child(bubble).child(arrow),
            Placement::Right => placed.flex_row().child(arrow).child(bubble),
        }
    }
}

/// Kit's styled `Tooltip` reading `label`, restyled to `TooltipContent`: its margin, border and shadow taken off, and
/// the bubble's own colours, radius, padding and text size put on. Drawn at `width`, or wrapped within `max_width`,
/// where there is one, and set beside its arrow on `placement`'s side.
fn content(label: SharedString, options: HoverOptions, window: &mut Window, cx: &mut App) -> AnyView {
    let text = label.clone();
    let tooltip = bubble_in(
        Tooltip::element(move |_, _| {
            let label = text.clone();
            div().debug_selector(move || format!("tooltip:{label}")).child(text.clone())
        }),
        options.tone,
        cx,
    )
    .m_0()
    .border_0()
    .shadow_none()
    .gap_0();
    let tooltip = match options.padding {
        Some((x, y)) => tooltip.px(x).py(y),
        None => tooltip,
    };
    // `text-xs`'s 16px line height, which wrapped lines are spaced by; GPUI's default is nearer 19px.
    let line_height = options.line_height.unwrap_or(px(16.0));
    let tooltip = match (options.width, options.max_width) {
        (Some(width), _) => tooltip.whitespace_normal().w(width).line_height(line_height),
        (None, Some(max_width)) => tooltip.whitespace_normal().max_w(max_width).line_height(line_height),
        (None, None) => tooltip,
    };
    let bubble = tooltip.build(window, cx);
    let align = options.drawn_align();
    cx.new(|_| Placed { bubble, placement: options.placement, tone: options.tone, align }).into()
}

/// The request that shows `label` against `bounds`, placed and drawn by `options`.
fn request(bounds: Bounds<Pixels>, label: SharedString, options: HoverOptions) -> TooltipRequest {
    // Kit centres a bubble on the bounds it is shown against, so an end-aligned one is shown against a box as wide as
    // the bubble whose end is END_INSET past the trigger's centre: centred on that, the bubble ends there.
    let bounds = match (options.drawn_align(), options.width) {
        (Align::End, Some(width)) => {
            Bounds::new(point(bounds.center().x + END_INSET - width, bounds.origin.y), size(width, bounds.size.height))
        }
        _ => bounds,
    };
    TooltipRequest::new(bounds, move |window, cx| content(label.clone(), options, window, cx))
        .with_placement(options.placement)
        .with_offset(options.offset)
}

/// Where a trigger was laid out on the last frame: what its bubble is placed against. Shared between the trigger's
/// hover ([`hover_anchored`]) and a host that changes the bubble's label under the pointer ([`show`]).
#[derive(Debug, Clone, Default)]
pub struct Anchor(Rc<Cell<Bounds<Pixels>>>);

/// Shows `label` in `overlay` against `anchor`'s trigger, at once, in place of what it shows: the label changed under
/// the pointer, as the Failed pill's "Copied to the clipboard" is. The trigger cannot move under a pointer that is
/// pressing it, so its last frame's bounds are current.
pub fn show(
    overlay: &Entity<TooltipOverlay>,
    anchor: &Anchor,
    label: SharedString,
    options: HoverOptions,
    window: &mut Window,
    cx: &mut App,
) {
    let bounds = anchor.0.get();
    overlay.update(cx, |overlay, cx| overlay.request_show(request(bounds, label, options), window, cx));
}

/// Shows `label` above `trigger` while the pointer rests on it, in `overlay`, and hides it when the pointer leaves or
/// presses. Attach it only to an enabled trigger: the reference's disabled items take no hover, so show no tooltip.
pub fn hover<E>(trigger: E, label: SharedString, overlay: &Entity<TooltipOverlay>) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    hover_with(trigger, label, overlay, HoverOptions::default())
}

/// [`hover`], placed, sized and drawn by `options`.
pub fn hover_with<E>(trigger: E, label: SharedString, overlay: &Entity<TooltipOverlay>, options: HoverOptions) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    hover_anchored(trigger, label, overlay, options, Anchor::default(), |_, _, _| {})
}

/// [`hover_with`], measuring the trigger into `anchor` for a host that re-shows the bubble with [`show`], and telling
/// `hovered` each time the pointer enters or leaves, after the bubble is shown or hidden: GPUI keeps one hover listener
/// per element, so a host that has to know takes it from here.
pub fn hover_anchored<E>(
    trigger: E,
    label: SharedString,
    overlay: &Entity<TooltipOverlay>,
    options: HoverOptions,
    anchor: Anchor,
    hovered: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    let measured = anchor.0.clone();
    let shown = overlay.clone();
    let pressed = overlay.clone();

    let trigger = trigger
        .child(
            canvas(move |laid_out, _, _| measured.set(laid_out), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .on_hover(move |entered, window, cx| {
            shown.update(cx, |overlay, cx| {
                if *entered {
                    overlay.request_show(request(anchor.0.get(), label.clone(), options), window, cx);
                } else {
                    overlay.request_hide(window, cx);
                }
            });
            hovered(*entered, window, cx);
        });
    if options.keep_on_press {
        return trigger;
    }
    // Radix closes a tooltip on a press of its trigger.
    trigger.on_mouse_down(MouseButton::Left, move |_, _, cx| pressed.update(cx, |overlay, cx| overlay.hide(cx)))
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::base::Placement;
    use gpui_kit::component::ActiveTheme;
    use gpui_kit::{
        Context, Hsla, InteractiveElement, IntoElement, Modifiers, ParentElement, Render, StatefulInteractiveElement,
        Styled, TestAppContext, Window, div, px, rgb, size,
    };

    use super::{Anchor, HoverOptions, Tone, hover, hover_anchored, hover_with, overlay, show};

    const LONG: &str =
        "Best for photographs with fine detail: it restores textures and edges while keeping noise down.";

    /// Two triggers, the first with a default tooltip, the second with a long one to its left.
    struct Harness;

    impl Render for Harness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let overlay = overlay("harness-tooltip", window, cx);
            let left = HoverOptions {
                placement: Placement::Left,
                offset: px(16.0),
                max_width: Some(px(288.0)),
                ..HoverOptions::DEFAULT
            };
            div()
                .size_full()
                .flex()
                .justify_end()
                .items_center()
                .gap_8()
                .pr_8()
                .child(hover(div().id("top").debug_selector(|| "top".into()).size_4(), "Top".into(), &overlay))
                .child(hover_with(
                    div().id("left").debug_selector(|| "left".into()).size(px(13.0)),
                    LONG.into(),
                    &overlay,
                    left,
                ))
                .child(overlay)
        }
    }

    fn harness(cx: &mut TestAppContext) -> &mut gpui_kit::VisualTestContext {
        cx.update(crate::ui::test_init);
        let (_, cx) = cx.add_window_view(|_, _| Harness);
        cx.simulate_resize(size(px(1280.0), px(720.0)));
        cx.run_until_parked();
        cx
    }

    /// The Failed pill's options: red, 300px wide at a 1.45 line, padded `px-2.5 py-2`, kept up through a press.
    const DANGER: HoverOptions = HoverOptions {
        placement: Placement::Left,
        offset: px(8.0),
        max_width: None,
        tone: Tone::Danger,
        width: Some(px(300.0)),
        line_height: Some(px(17.4)),
        padding: Some((px(10.0), px(8.0))),
        keep_on_press: true,
        align: super::Align::Center,
    };

    /// One trigger with a danger tooltip, which a press re-shows reading "Copied".
    struct Pinned;

    impl Render for Pinned {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let overlay = overlay("pinned-tooltip", window, cx);
            let anchor = Anchor::default();
            let trigger = div().id("danger").debug_selector(|| "danger".into()).w(px(40.0)).h(px(20.0)).on_click({
                let (overlay, anchor) = (overlay.clone(), anchor.clone());
                move |_, window, cx| show(&overlay, &anchor, "Copied".into(), DANGER, window, cx)
            });
            div()
                .size_full()
                .flex()
                .justify_end()
                .items_center()
                .pr_8()
                .child(hover_anchored(trigger, LONG.into(), &overlay, DANGER, anchor, |_, _, _| {}))
                .child(overlay)
        }
    }

    fn pinned(cx: &mut TestAppContext) -> &mut gpui_kit::VisualTestContext {
        cx.update(crate::ui::test_init);
        let (_, cx) = cx.add_window_view(|_, _| Pinned);
        cx.simulate_resize(size(px(1280.0), px(720.0)));
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    fn the_danger_tone_paints_the_bubble_and_the_arrow_red_600_with_white_text(cx: &mut TestAppContext) {
        cx.update(crate::ui::test_init);
        let (fill, text) = cx.update(|cx| Tone::Danger.colours(cx));
        assert_eq!(fill, Hsla::from(rgb(0xe7000b)));
        assert_eq!(text, gpui_kit::white());

        // The warning tone: screen 16f's `#facc15` bubble with the dark background's text.
        let (fill, text) = cx.update(|cx| Tone::Warning.colours(cx));
        assert_eq!(fill, Hsla::from(rgb(0xfacc15)));
        assert_eq!(text, cx.update(|cx| cx.theme().background));

        // The inverted tone is the one every other tooltip keeps.
        let (fill, text) = cx.update(|cx| Tone::Inverted.colours(cx));
        let theme = cx.update(|cx| (cx.theme().foreground, cx.theme().background));
        assert_eq!((fill, text), theme);
    }

    #[gpui::test]
    fn a_fixed_width_label_wraps_inside_300px(cx: &mut TestAppContext) {
        let cx = pinned(cx);
        let trigger = cx.debug_bounds("danger").unwrap();
        cx.simulate_mouse_move(trigger.center(), None, Modifiers::default());
        cx.run_until_parked();

        let tooltip = cx.debug_bounds("tooltip").expect("hovering showed no tooltip");
        let arrow = cx.debug_bounds("tooltip-arrow").unwrap();
        let text = cx.debug_bounds(Box::leak(format!("tooltip:{LONG}").into_boxed_str())).unwrap();
        assert!(
            ((tooltip.size.width - arrow.size.width) - px(300.0)).abs() <= px(0.5),
            "the bubble is {tooltip:?}"
        );
        assert!(text.size.width <= px(280.0), "the text runs past the padding: {text:?}");
        assert!(text.size.height > px(30.0), "the label did not wrap: {text:?}");
        assert!(
            (tooltip.right() - (trigger.left() - px(8.0))).abs() <= px(0.5),
            "{tooltip:?} beside {trigger:?}"
        );
    }

    #[gpui::test]
    fn a_press_leaves_a_kept_bubble_up_and_the_re_show_swaps_its_text(cx: &mut TestAppContext) {
        let cx = pinned(cx);
        let trigger = cx.debug_bounds("danger").unwrap();
        cx.simulate_mouse_move(trigger.center(), None, Modifiers::default());
        cx.run_until_parked();
        let before = cx.debug_bounds("tooltip").expect("hovering showed no tooltip");

        cx.simulate_click(trigger.center(), Modifiers::default());
        cx.run_until_parked();

        assert!(cx.debug_bounds("tooltip").is_some(), "the press hid the bubble");
        assert!(cx.debug_bounds("tooltip:Copied").is_some(), "the re-show did not swap the text");
        assert!(
            cx.debug_bounds(Box::leak(format!("tooltip:{LONG}").into_boxed_str())).is_none(),
            "the old text is still shown"
        );
        let after = cx.debug_bounds("tooltip").unwrap();
        assert!((after.right() - before.right()).abs() <= px(0.5), "the bubble moved off its trigger");
    }

    #[gpui::test]
    fn a_left_placed_tooltip_ends_its_offset_left_of_the_trigger_and_wraps(cx: &mut TestAppContext) {
        let cx = harness(cx);
        let trigger = cx.debug_bounds("left").unwrap();
        cx.simulate_mouse_move(trigger.center(), None, Modifiers::default());
        cx.run_until_parked();

        let tooltip = cx.debug_bounds("tooltip").expect("hovering showed no tooltip");
        let arrow = cx.debug_bounds("tooltip-arrow").unwrap();
        let text = cx.debug_bounds(Box::leak(format!("tooltip:{LONG}").into_boxed_str())).unwrap();
        assert!(
            (tooltip.right() - (trigger.left() - px(16.0))).abs() <= px(0.5),
            "{tooltip:?} beside {trigger:?}"
        );
        assert!(tooltip.size.width - arrow.size.width <= px(288.0), "the bubble is {tooltip:?}");
        assert!(text.size.height > px(20.0), "the description did not wrap: {text:?}");
        assert!(
            (arrow.right() - tooltip.right()).abs() <= px(0.5),
            "the arrow is not on the right edge: {arrow:?}"
        );
        assert!(arrow.left() >= text.right(), "the arrow is not right of the bubble");
        assert!(
            (arrow.center().y - tooltip.center().y).abs() <= px(0.5),
            "the arrow is not centred on the edge: {arrow:?} on {tooltip:?}"
        );
    }

    #[gpui::test]
    fn a_default_tooltip_still_shows_above_its_trigger_on_one_line(cx: &mut TestAppContext) {
        let cx = harness(cx);
        let trigger = cx.debug_bounds("top").unwrap();
        cx.simulate_mouse_move(trigger.center(), None, Modifiers::default());
        cx.run_until_parked();

        let tooltip = cx.debug_bounds("tooltip").expect("hovering showed no tooltip");
        let arrow = cx.debug_bounds("tooltip-arrow").unwrap();
        assert!((tooltip.bottom() - trigger.top()).abs() <= px(0.5), "{tooltip:?} above {trigger:?}");
        assert!((arrow.bottom() - tooltip.bottom()).abs() <= px(0.5), "the arrow is not under the bubble");
        assert!((tooltip.center().x - trigger.center().x).abs() <= px(0.5), "the bubble is not centred");
    }
}
