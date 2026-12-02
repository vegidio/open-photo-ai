//! `gui_tauri`'s `components/ui/tooltip.tsx`: shadcn's `TooltipContent`, a `foreground` bubble with `background` text
//! and Radix's arrow below it, on its top side with `sideOffset` 0, under a `TooltipProvider` whose `delayDuration` is 0.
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

/// Radix's arrow: a `foreground` triangle hanging from the top centre of a box as wide as it and [`ARROW_BOX`] tall.
pub fn arrow(cx: &App) -> impl IntoElement {
    let fill = cx.theme().foreground;

    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let centre = bounds.center().x;
            let top = bounds.top();
            let mut arrow = PathBuilder::fill();
            arrow.move_to(point(centre - ARROW, top));
            arrow.line_to(point(centre + ARROW, top));
            arrow.line_to(point(centre, top + ARROW));
            arrow.close();
            if let Ok(path) = arrow.build() {
                window.paint_path(path, fill);
            }
        },
    )
    .w(ARROW * 2.0)
    .h(ARROW_BOX)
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

/// How the overlay draws what a trigger asked for: the restyled bubble over the arrow, fading in each time it shows.
fn render(content: AnyView, transition: TooltipTransition, _: &mut Window, cx: &mut App) -> AnyElement {
    let epoch = match transition {
        TooltipTransition::Enter { epoch } | TooltipTransition::Switch { epoch, .. } => epoch,
    };

    div()
        .debug_selector(|| "tooltip".into())
        .flex()
        .flex_col()
        .items_center()
        .child(content)
        .child(arrow(cx))
        .with_animation(
            ElementId::NamedInteger("ui-tooltip-fade".into(), epoch as u64),
            Animation::new(FADE),
            |this, delta| this.opacity(delta),
        )
        .into_any_element()
}

/// Kit's styled `Tooltip` reading `label`, restyled to `TooltipContent`: its margin, border and shadow taken off, and
/// the bubble's own colours, radius, padding and text size put on.
fn content(label: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    let text = label.clone();
    bubble(
        Tooltip::element(move |_, _| {
            let label = text.clone();
            div().debug_selector(move || format!("tooltip:{label}")).child(text.clone())
        }),
        cx,
    )
    .m_0()
    .border_0()
    .shadow_none()
    .gap_0()
    .build(window, cx)
}

/// Shows `label` above `trigger` while the pointer rests on it, in `overlay`, and hides it when the pointer leaves or
/// presses. Attach it only to an enabled trigger: the reference's disabled items take no hover, so show no tooltip.
pub fn hover<E>(trigger: E, label: SharedString, overlay: &Entity<TooltipOverlay>) -> E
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
                    let request =
                        TooltipRequest::new(bounds.get(), move |window, cx| content(label.clone(), window, cx))
                            .with_placement(Placement::Top);
                    overlay.request_show(request, window, cx);
                } else {
                    overlay.request_hide(window, cx);
                }
            });
        })
        // Radix closes a tooltip on a press of its trigger.
        .on_mouse_down(MouseButton::Left, move |_, _, cx| pressed.update(cx, |overlay, cx| overlay.hide(cx)))
}
