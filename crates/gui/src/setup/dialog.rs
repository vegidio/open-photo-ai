//! Screen 02: the setup dialog while the application installs what this machine needs. `gui_tauri`'s
//! `features/setup/` - `SetupDialog`, `SetupProgress`, `regions.tsx`, `OverallProgress`, `ComponentRow` and
//! `surface.ts`.
//!
//! **On Kit's base `Dialog`, controlled by the status** (`gui-kit-base-primitives`, D5). It is opened by
//! `open(status.shows_dialog())`, so it has no "is open" flag beside the status, and it cannot be dismissed: Escape and
//! a press on the backdrop are both turned off. The backdrop is `black/50` over the whole window, occluding the mouse
//! (the navbar, so the window does not drag, as in `gui_tauri`, and the Autopilot switch included), and the dialog
//! traps focus, so neither a click nor a key, Tab included, reaches anything behind it. The backdrop and the card keep
//! Radix's 200ms fade in; the dialog adds no motion of its own. Kit's *styled* `Dialog` stays rejected: it is opened
//! and closed imperatively and brings a surface the reference does not have.
//!
//! The regions are split as the reference splits them (header, overall, body, row, note, footer), and each takes what
//! it draws. Screen 02b, the failure state (`SetupFailure.tsx`), swaps the header, the row outcomes and the footer, adds
//! the reason line, and reuses the rest - so the two states cannot drift apart on widths or row heights.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::SelectableText;

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::state::{self, Outcome, RowState, SetupRow, Shape, Status};
use super::{Failure, Setup, SetupError};
use crate::assets::icon;
use crate::i18n::t_plural_with;
use crate::theme::{ActiveAppTheme, RADIUS_LG, RADIUS_MD, RADIUS_XL};
use crate::ui::{Button, ButtonVariant, Progress};

/// `sm:max-w-[35rem]`.
pub const WIDTH: Pixels = px(560.0);

/// Radix's `duration-200` on the overlay's and the card's `fade-in-0`.
const FADE: Duration = Duration::from_millis(200);

/// What `leading-[normal]` comes to in Geist and Geist Mono, whose ascender and descender sum to 1.3em.
const NORMAL: f32 = 1.3;

/// Tailwind's preflight `line-height: 1.5`, which text with no `leading-*` of its own inherits.
const INHERITED: f32 = 1.5;

/// The icon tile's `size-10`.
const TILE: Pixels = px(40.0);
/// The tile's `rounded-[10px]`.
const TILE_RADIUS: Pixels = px(10.0);

/// A row icon's `size-3.75`.
const ROW_ICON: Pixels = px(15.0);
/// The state column's `w-26`.
const STATE_COLUMN: Pixels = px(104.0);
/// The second-line slot's `h-3.5`.
const SLOT: Pixels = px(14.0);
/// The slot's `pl-6.25`: the icon's 15px and the 10px gap after it, so its content lines up with the name.
const SLOT_INDENT: Pixels = px(25.0);

/// The reason line's `h-3 leading-3`: the natural 12px for 11px text, so nothing is trimmed off the descenders.
const REASON_LINE: Pixels = px(12.0);
/// How far a press may move and still be a click that copies rather than a drag that selects.
const CLICK_SLOP: Pixels = px(2.0);

/// The "Copied!" bubble's fade in. Radix's `zoom-in-95` is not reproduced: GPUI cannot scale a div.
const BUBBLE_FADE: Duration = Duration::from_millis(150);
/// Half the width of the visible part of Radix's arrow, a 10px square turned 45° (`size-2.5 rotate-45`) and lifted by
/// `calc(-50% - 2px)`: its diagonal reaches 5px past the bubble, over a base about 10px wide.
const ARROW: Pixels = px(5.0);
/// The arrow's box: Radix offsets the content by the arrow element's own 10px height, so the tip stops 5px short of the
/// line.
const ARROW_BOX: Pixels = px(10.0);

/// Copies the failure message it is given.
pub type OnCopy = Rc<dyn Fn(String, &mut Window, &mut App)>;
/// Begins a new attempt.
pub type OnRetry = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the failure state needs from the view that draws it: whether "Copied!" is up, and what Copy and Try again do.
pub struct FailureActions {
    /// Whether the "Copied!" bubble is up.
    pub copied: bool,
    /// Writes the whole message to the clipboard and starts the confirmation.
    pub on_copy: OnCopy,
    /// Begins a new attempt.
    pub on_retry: OnRetry,
}

/// How a state is drawn: `ComponentRow.tsx`'s `PRESENTATION`.
struct Presentation {
    icon: &'static str,
    accent: Hsla,
    name: Hsla,
    tint: Option<Hsla>,
    label: &'static str,
}

impl Presentation {
    fn of(state: RowState, cx: &App) -> Self {
        let theme = cx.theme();
        let app = cx.app_theme();
        match state {
            RowState::Installed => Self {
                icon: icon::CHECK,
                accent: app.success_bright,
                name: theme.muted_foreground,
                tint: None,
                label: "setup.state.installed",
            },
            RowState::Downloading => Self {
                icon: icon::DOWNLOAD_ROW,
                accent: theme.primary,
                name: theme.foreground,
                tint: Some(theme.primary.opacity(0.06)),
                label: "setup.state.downloading",
            },
            RowState::Extracting => Self {
                icon: icon::PACKAGE_OPEN,
                accent: theme.primary,
                name: theme.foreground,
                tint: Some(theme.primary.opacity(0.06)),
                label: "setup.state.extracting",
            },
            RowState::Queued => Self {
                icon: icon::CLOCK,
                accent: app.foreground_dim,
                name: app.foreground_dim,
                tint: None,
                label: "setup.state.queued",
            },
        }
    }

    /// How a row is drawn once the attempt has failed: `SetupFailure.tsx`'s `OUTCOME`. Installed and never reached are
    /// the progress state's own entries, so the two states cannot drift apart; only the stopped row is this state's.
    fn of_outcome(outcome: Outcome, cx: &App) -> Self {
        match outcome {
            Outcome::Installed => Self::of(RowState::Installed, cx),
            Outcome::Skipped => Self::of(RowState::Queued, cx),
            Outcome::Stopped => {
                let theme = cx.theme();
                Self {
                    icon: icon::TRIANGLE_ALERT_ROW,
                    accent: theme.danger,
                    name: theme.foreground,
                    tint: Some(theme.danger.opacity(0.06)),
                    label: "setup.error.state.error",
                }
            }
        }
    }
}

/// What the header draws: `SetupHeader`'s props.
struct HeaderContent {
    icon: &'static str,
    /// The tile's accent: its border at 28%, its fill at 12% and its icon at full strength.
    accent: Hsla,
    title: String,
    description: String,
}

/// The overlay and the card on it, for the shell to draw last while the status shows the dialog.
///
/// A `Failed` status with a failure draws 02b, anything else 02: the state is read from the setup, with no flag of its
/// own.
pub fn overlay(setup: &Setup, focus: &FocusHandle, actions: FailureActions, cx: &mut App) -> AnyElement {
    let rows = setup.rows();
    let card = match (setup.status(), setup.failure()) {
        (Status::Failed, Some(error)) => failed(rows, error, actions, cx),
        _ => progress(rows, cx),
    };

    gpui_kit::base::Dialog::new(cx)
        .focus_handle(focus.clone())
        .open(setup.status().shows_dialog())
        .close_on_escape(false)
        .close_on_backdrop_press(false)
        .backdrop(
            div()
                .id("setup-overlay")
                .debug_selector(|| "setup-overlay".into())
                .size_full()
                .occlude()
                .bg(black().opacity(0.5))
                .with_animation("setup-overlay-fade", Animation::new(FADE), |overlay, delta| overlay.opacity(delta)),
        )
        .popup(card.with_animation("setup-card-fade", Animation::new(FADE), |card, delta| card.opacity(delta)))
        .into_any_element()
}

/// Screen 02: the card while the install runs.
fn progress(rows: &[SetupRow], cx: &App) -> Div {
    let header_content = HeaderContent {
        icon: icon::DOWNLOAD,
        accent: cx.theme().primary,
        title: t!("setup.title", app = crate::TITLE).to_string(),
        description: format!("{} {}", t!("setup.components"), t!("setup.cached")),
    };

    card(cx)
        .child(header(header_content, cx))
        .child(overall(rows, cx))
        .child(body(
            rows,
            |index| {
                let row_data = &rows[index];
                // Live, not reported: a finished component keeps its working label until the next one starts, and
                // then both rows change in the same frame.
                let live = state::live(rows, index);
                // A track only while there is work in flight: a queued row with an empty track would say a transfer
                // had started.
                let slot = state::is_working(live).then(|| {
                    Progress::new(("setup-row-progress", index), row_data.fraction)
                        .height(px(4.0))
                        .track(cx.theme().secondary)
                        .debug_selector(format!("setup-row-{index}-track"))
                        .into_any_element()
                });
                row(row_data, index, Presentation::of(live, cx), slot, cx)
            },
            cx,
        ))
        .child(note(t!("setup.throttling").to_string(), cx))
        .child(footer(cx))
}

/// Screen 02b: the card once the attempt has stopped. The header, each row's outcome, the reason, the note only for a
/// transfer, and Quit beside Try again.
fn failed(rows: &[SetupRow], error: &SetupError, actions: FailureActions, cx: &App) -> Div {
    let failure = error.failure();
    let message = error.to_string();
    // One reading of the rows for the header, the marked row and the outcomes, so they cannot disagree.
    let stopped = state::stopped_row(rows);
    let needs = t!("setup.error.needs", app = crate::TITLE).to_string();
    let description = match state::stopped_shape(rows) {
        Some(shape) => {
            let finished = state::installed_count(rows);
            let summary = t!(summary_key(shape), finished = finished, total = rows.len());
            format!("{needs} {summary}")
        }
        None => needs,
    };
    let header_content = HeaderContent {
        icon: icon::TRIANGLE_ALERT,
        accent: cx.theme().danger,
        title: t!("setup.error.title").to_string(),
        description,
    };

    let reason = |actions: &FailureActions| reason(message.clone(), actions, cx);

    card(cx)
        .child(header(header_content, cx))
        .child(overall(rows, cx))
        .child(body(
            rows,
            |index| {
                let outcome = state::outcome(rows, index);
                // Against the component it belongs to; no row has a track once the attempt has stopped.
                let slot = (outcome == Outcome::Stopped).then(|| reason(&actions));
                row(&rows[index], index, Presentation::of_outcome(outcome, cx), slot, cx)
            },
            cx,
        ))
        // Where no component was working, on its own under the list rather than blamed on whichever row was last.
        .when(stopped.is_none(), |card| card.child(div().mx_6().mt_4().child(reason(&actions))))
        // Only where getting the files was the problem: the advice is false about anything else.
        .when(failure == Failure::Transfer, |card| {
            card.child(note(t!("setup.error.throttling").to_string(), cx))
        })
        .child(failure_footer(failure != Failure::Unrecoverable, actions.on_retry, cx))
}

/// The header's second sentence for each shape of attempt.
fn summary_key(shape: Shape) -> &'static str {
    match shape {
        Shape::Only => "setup.error.summary.only",
        Shape::First => "setup.error.summary.first",
        Shape::Last => "setup.error.summary.last",
        Shape::Rest => "setup.error.summary.rest",
    }
}

/// The reason the initialization gave: one line of it, ellipsised and selectable, and the whole of it on a click.
///
/// A click copies only when the pointer did not move between press and release, so a drag stays a selection.
fn reason(message: String, actions: &FailureActions, cx: &App) -> AnyElement {
    let on_copy = actions.on_copy.clone();
    let copied_message = message.clone();

    div()
        .id("setup-error-reason")
        .debug_selector(|| "setup-error-reason".into())
        .relative()
        .w_full()
        .h(REASON_LINE)
        .cursor_pointer()
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(11.0))
        .line_height(REASON_LINE)
        .text_color(cx.app_theme().destructive_bright)
        // `truncate` reaches the text through the inherited style, which `SelectableText` lays out with: one line,
        // ellipsised, and still selectable.
        .child(div().w_full().truncate().child(SelectableText::new("setup-error-reason-text", message)))
        .on_click(move |event, window, cx| {
            if let ClickEvent::Mouse(click) = event {
                let moved = click.up.position - click.down.position;
                if moved.x.abs() <= CLICK_SLOP && moved.y.abs() <= CLICK_SLOP {
                    on_copy(copied_message.clone(), window, cx);
                }
            }
        })
        .when(actions.copied, |this| this.child(bubble(cx)))
        .into_any_element()
}

/// "Copied!", centred above the reason line: `TooltipContent` on its top side with `sideOffset` 0.
///
/// Drawn by the dialog rather than as a GPUI tooltip, which shows on hover - a claim made before anything was copied.
/// Deferred, so the card's `overflow_hidden` does not clip it over the top row.
fn bubble(cx: &App) -> impl IntoElement {
    let fill = cx.theme().foreground;

    let content = div()
        .id("setup-error-copied")
        .debug_selector(|| "setup-error-copied".into())
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .rounded(RADIUS_MD)
                .bg(fill)
                .px_3()
                .py_1p5()
                .text_xs()
                .whitespace_nowrap()
                .font_family(cx.theme().font_family.clone())
                .text_color(cx.theme().background)
                .child(t!("setup.error.copied").to_string()),
        )
        .child(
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
            .h(ARROW_BOX),
        )
        .with_animation("setup-error-copied-fade", Animation::new(BUBBLE_FADE), |bubble, delta| bubble.opacity(delta));

    // A zero-sized point at the line's top centre, which the bubble's bottom centre is anchored to.
    div().absolute().top_0().left_0().w_full().flex().justify_center().child(
        div()
            .size_0()
            .child(deferred(anchored().anchor(Anchor::BottomCenter).child(content)).with_priority(1)),
    )
}

/// `SETUP_SURFACE`: 560px, `rounded-xl`, `border`, `bg-card`, no padding, `shadow-[0_24px_60px_rgb(0_0_0/0.7)]`.
fn card(cx: &App) -> Div {
    div()
        .debug_selector(|| "setup-card".into())
        .flex()
        .flex_col()
        .w(WIDTH)
        .overflow_hidden()
        .rounded(RADIUS_XL)
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.app_theme().card)
        .text_color(cx.theme().foreground)
        .shadow(vec![BoxShadow::new(px(0.0), px(24.0), black().opacity(0.7)).blur_radius(px(60.0))])
}

/// `SetupHeader`: the tinted tile, the title and the two sentences in a box held at two lines.
fn header(content: HeaderContent, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let description_size = px(13.0);
    let description_line = description_size * 1.6;

    div()
        .flex()
        .flex_row()
        .gap_4()
        .px_6()
        .pt_6()
        .pb_5()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(TILE)
                .rounded(TILE_RADIUS)
                .border_1()
                .border_color(content.accent.opacity(0.28))
                .bg(content.accent.opacity(0.12))
                .child(Icon::default().path(content.icon).size(px(20.0)).text_color(content.accent)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1p5()
                // `tracking-[-0.01em]` has no GPUI equivalent: 0.16px a glyph at this size.
                .child(
                    div()
                        .text_base()
                        .line_height(rems(NORMAL))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(content.title),
                )
                // Two sentences from two keys, free to reorder in translation, in a box two lines tall whatever they
                // fill, so the failure state's shorter header cannot move what is under it.
                .child(
                    div()
                        .debug_selector(|| "setup-description".into())
                        .min_h(description_line * 2.0)
                        .text_size(description_size)
                        .line_height(description_line)
                        .text_color(theme.muted_foreground)
                        .child(content.description),
                ),
        )
}

/// `OverallProgress`: the count and the percentage on one baseline, over a `h-1.5` bar.
fn overall(rows: &[SetupRow], cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    // `toPercent`: the bar is drawn at the rounded figure the label shows.
    let percent = (state::overall(rows) * 100.0).round();
    // `count` is every component, already-installed ones included, so the sentence pluralises on what the machine
    // needs and does not change between two launches.
    let installed = state::installed_count(rows).to_string();
    let count = t_plural_with("setup.installed", rows.len(), &[("installed", &installed)]);

    div()
        .mx_6()
        .mb_4()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .text_xs()
                .line_height(rems(0.75 * NORMAL))
                .child(div().text_color(theme.muted_foreground).child(count))
                .child(div().font_family(theme.mono_font_family.clone()).child(format!("{percent}%"))),
        )
        .child(Progress::new("setup-overall-progress", percent / 100.0).height(px(6.0)).track(theme.secondary))
}

/// `SetupBody`'s list: one row per plan entry, in a bordered `rounded-lg` box. Nothing for an empty plan. `row` draws
/// the row at an index, in whichever state the dialog is in.
fn body<R: IntoElement>(rows: &[SetupRow], row: impl FnMut(usize) -> R, cx: &App) -> impl IntoElement {
    div().when(!rows.is_empty(), |this| {
        this.mx_6()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(RADIUS_LG)
            .border_1()
            .border_color(cx.theme().border)
            .children((0..rows.len()).map(row))
    })
}

/// `ComponentRow`: an icon, the name, the size and the state, drawn as `presentation` says, and the fixed 14px slot
/// under them when there is a `slot` child - the track while working, or the failure's reason.
fn row(
    row: &SetupRow,
    index: usize,
    presentation: Presentation,
    slot: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let app = cx.app_theme();
    let mono = theme.mono_font_family.clone();
    let selector = format!("setup-row-{index}");

    div()
        .debug_selector(move || selector)
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(theme.border)
        .px_3()
        .py_2p5()
        .when_some(presentation.tint, |this, tint| this.bg(tint))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2p5()
                .child(
                    Icon::default()
                        .path(presentation.icon)
                        .size(ROW_ICON)
                        .flex_none()
                        .text_color(presentation.accent),
                )
                // An identifier, so untranslated and monospace.
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_family(mono.clone())
                        .text_size(px(13.0))
                        .line_height(relative(INHERITED))
                        .text_color(presentation.name)
                        .child(row.name.clone()),
                )
                .child(
                    div()
                        .font_family(mono)
                        .text_xs()
                        .line_height(rems(0.75 * NORMAL))
                        .text_color(app.foreground_dim)
                        .child(state::format_size(row.size)),
                )
                .child(
                    div()
                        .debug_selector(move || format!("setup-row-{index}-state"))
                        .flex_none()
                        .w(STATE_COLUMN)
                        .text_right()
                        .text_xs()
                        .line_height(rems(0.75 * NORMAL))
                        .text_color(presentation.accent)
                        .child(t!(presentation.label).to_string()),
                ),
        )
        // The fixed 14px slot, content at its bottom, so the track and the failure's 12px reason line come out the
        // same height. It owns the indent that lines its content up with the name.
        .when_some(slot, |this, slot| {
            this.child(div().flex().flex_col().justify_end().h(SLOT).pl(SLOT_INDENT).child(slot))
        })
}

/// `SetupNote`: Info and one paragraph in a bordered box on `background`.
fn note(text: String, cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    div()
        .debug_selector(|| "setup-note".into())
        .mx_6()
        .mt_4()
        .flex()
        .gap_2p5()
        .rounded(RADIUS_LG)
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .p_3()
        .child(
            Icon::default()
                .path(icon::INFO)
                .size(px(16.0))
                .flex_none()
                .mt(px(1.0))
                .text_color(theme.muted_foreground),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .line_height(rems(0.75 * 1.6))
                .text_color(theme.muted_foreground)
                .child(text),
        )
}

/// The failure footer: a spacer, Quit, and Try again unless a second attempt cannot succeed.
fn failure_footer(retry: bool, on_retry: OnRetry, cx: &App) -> impl IntoElement {
    div()
        .mt_5()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .border_t_1()
        .border_color(cx.theme().border)
        .px_4()
        .py_3()
        .child(div().flex_1())
        .child(
            Button::new("setup-quit")
                .variant(ButtonVariant::Secondary)
                .label(t!("setup.quit").to_string())
                .on_click(|_, _, cx| cx.quit()),
        )
        // Withheld where every press would reproduce the same error at once.
        .when(retry, |this| {
            this.child(
                div().debug_selector(|| "setup-retry".into()).child(
                    Button::new("setup-retry")
                        .icon(Icon::default().path(icon::ROTATE_CCW).size(px(16.0)))
                        .label(t!("setup.error.tryAgain").to_string())
                        .on_click(move |_, window, cx| on_retry(window, cx)),
                ),
            )
        })
}

/// The footer: the sentence, and Quit, which ends the application.
fn footer(cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    div()
        .mt_5()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .border_t_1()
        .border_color(theme.border)
        .px_4()
        .py_3()
        .child(
            div()
                .flex_1()
                .text_xs()
                .line_height(rems(0.75 * NORMAL))
                .text_color(cx.app_theme().foreground_dim)
                .child(t!("setup.footer").to_string()),
        )
        .child(
            Button::new("setup-quit")
                .variant(ButtonVariant::Secondary)
                .label(t!("setup.quit").to_string())
                .on_click(|_, _, cx| cx.quit()),
        )
}
