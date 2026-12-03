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

/// Radix's arrow for a bubble on the `placement` side of its trigger: a `foreground` triangle on the bubble's edge
/// that faces the trigger, pointing at it. Its box is as long as the triangle's base along that edge and [`ARROW_BOX`]
/// deep: above the trigger it hangs from the top centre of its box, pointing down; to its left it stands out from the
/// box's left middle, pointing right.
pub fn arrow(placement: Placement, cx: &App) -> impl IntoElement {
    let fill = cx.theme().foreground;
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

/// Where a hover tooltip shows and how wide it may grow. The default is the reference's `TooltipContent`: above the
/// trigger, touching it, on one line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoverOptions {
    /// The side of the trigger the bubble shows on, which Kit flips when it does not fit.
    pub placement: Placement,
    /// Radix's `sideOffset`: the gap between the trigger and the bubble's arrow box.
    pub offset: Pixels,
    /// The widest the bubble grows before its text wraps. `None` keeps it on one line.
    pub max_width: Option<Pixels>,
}

impl Default for HoverOptions {
    fn default() -> Self {
        Self { placement: Placement::Top, offset: px(0.0), max_width: None }
    }
}

/// `TooltipContent`'s bubble, without its arrow: `rounded-md bg-foreground px-3 py-1.5 text-xs text-background`.
pub fn bubble<E: Styled>(element: E, cx: &App) -> E {
    let theme = cx.theme();

    element
        .rounded(RADIUS_MD)
        .bg(theme.foreground)
        .px_3()
        .py_1p5()
        .text_xs()
        .whitespace_nowrap()
        .font_family(theme.font_family.clone())
        .text_color(theme.background)
}

/// A host's tooltip overlay: the one bubble its triggers share, faded in over its arrow. Kept under `id` across frames,
/// and drawn by the host as one of its children, wherever it is laid out: the bubble itself is deferred and positioned
/// against the trigger.
pub fn overlay(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Entity<TooltipOverlay> {
    window.use_keyed_state(id.into(), cx, |_, _| TooltipOverlay::new().render_with(render))
}

/// How the overlay draws what a trigger asked for: the restyled bubble and its arrow, fading in each time it shows.
fn render(content: AnyView, transition: TooltipTransition, _: &mut Window, _: &mut App) -> AnyElement {
    let epoch = match transition {
        TooltipTransition::Enter { epoch } | TooltipTransition::Switch { epoch, .. } => epoch,
    };

    div()
        .debug_selector(|| "tooltip".into())
        .child(content)
        .with_animation(
            ElementId::NamedInteger("ui-tooltip-fade".into(), epoch as u64),
            Animation::new(FADE),
            |this, delta| this.opacity(delta),
        )
        .into_any_element()
}

/// A bubble beside its arrow, the arrow on the side facing the trigger. Its own view, since what the overlay shows is
/// a view, and the placement is the request's rather than the overlay's.
struct Placed {
    bubble: AnyView,
    placement: Placement,
}

impl Render for Placed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (bubble, arrow) = (self.bubble.clone(), arrow(self.placement, cx));
        let placed = div().flex().items_center();
        match self.placement {
            Placement::Top => placed.flex_col().child(bubble).child(arrow),
            Placement::Bottom => placed.flex_col().child(arrow).child(bubble),
            Placement::Left => placed.flex_row().child(bubble).child(arrow),
            Placement::Right => placed.flex_row().child(arrow).child(bubble),
        }
    }
}

/// Kit's styled `Tooltip` reading `label`, restyled to `TooltipContent`: its margin, border and shadow taken off, and
/// the bubble's own colours, radius, padding and text size put on. Wrapped within `max_width` where there is one, and
/// set beside its arrow on `placement`'s side.
fn content(label: SharedString, options: HoverOptions, window: &mut Window, cx: &mut App) -> AnyView {
    let text = label.clone();
    let tooltip = bubble(
        Tooltip::element(move |_, _| {
            let label = text.clone();
            div().debug_selector(move || format!("tooltip:{label}")).child(text.clone())
        }),
        cx,
    )
    .m_0()
    .border_0()
    .shadow_none()
    .gap_0();
    let tooltip = match options.max_width {
        // `text-xs`'s 16px line height, which wrapped lines are spaced by; GPUI's default is nearer 19px.
        Some(max_width) => tooltip.whitespace_normal().max_w(max_width).line_height(px(16.0)),
        None => tooltip,
    };
    let bubble = tooltip.build(window, cx);
    cx.new(|_| Placed { bubble, placement: options.placement }).into()
}

/// Shows `label` above `trigger` while the pointer rests on it, in `overlay`, and hides it when the pointer leaves or
/// presses. Attach it only to an enabled trigger: the reference's disabled items take no hover, so show no tooltip.
pub fn hover<E>(trigger: E, label: SharedString, overlay: &Entity<TooltipOverlay>) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    hover_with(trigger, label, overlay, HoverOptions::default())
}

/// [`hover`], placed and sized by `options`.
pub fn hover_with<E>(trigger: E, label: SharedString, overlay: &Entity<TooltipOverlay>, options: HoverOptions) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    // Where the trigger was laid out on the last frame, which the bubble is placed against.
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    let shown = overlay.clone();
    let pressed = overlay.clone();

    trigger
        .child(
            canvas(move |laid_out, _, _| measured.set(laid_out), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .on_hover(move |hovered, window, cx| {
            shown.update(cx, |overlay, cx| {
                if *hovered {
                    let label = label.clone();
                    let request = TooltipRequest::new(bounds.get(), move |window, cx| {
                        content(label.clone(), options, window, cx)
                    })
                    .with_placement(options.placement)
                    .with_offset(options.offset);
                    overlay.request_show(request, window, cx);
                } else {
                    overlay.request_hide(window, cx);
                }
            });
        })
        // Radix closes a tooltip on a press of its trigger.
        .on_mouse_down(MouseButton::Left, move |_, _, cx| pressed.update(cx, |overlay, cx| overlay.hide(cx)))
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::base::Placement;
    use gpui_kit::{
        Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext, Window,
        div, px, size,
    };

    use super::{HoverOptions, hover, hover_with, overlay};

    const LONG: &str =
        "Best for photographs with fine detail: it restores textures and edges while keeping noise down.";

    /// Two triggers, the first with a default tooltip, the second with a long one to its left.
    struct Harness;

    impl Render for Harness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let overlay = overlay("harness-tooltip", window, cx);
            let left = HoverOptions { placement: Placement::Left, offset: px(16.0), max_width: Some(px(288.0)) };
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
