//! Screen 02: the setup dialog while the application installs what this machine needs. `gui_tauri`'s
//! `features/setup/` - `SetupDialog`, `SetupProgress`, `regions.tsx`, `OverallProgress`, `ComponentRow` and
//! `surface.ts`.
//!
//! **An overlay drawn by the shell, not Kit's `Dialog`** (task 3.1). Kit's dialog is opened and closed imperatively
//! (`open_dialog`/`close_dialog`), which is an "is open" flag beside the status - the one thing this dialog must not
//! have, since it is derived from the status. Its surface also brings what the reference does not: an entrance that
//! slides or fades without the zoom, a body wrapped in its own scroll area with gaps between its slots, a shadow of
//! its own, and a backdrop that is a window drag region. So the shell draws the overlay: `black/50` over the whole
//! window, occluding the mouse - the navbar and the Autopilot switch included - and holding focus, so no key reaches
//! anything behind it.
//!
//! The regions are split as the reference splits them (header, overall, body, row, note, footer), so the failure state
//! (slice 2) swaps the header, the row outcomes and the footer and reuses the rest.

use std::time::Duration;

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::Setup;
use super::state::{self, RowState, SetupRow};
use crate::assets::icon;
use crate::i18n::t_plural_with;
use crate::theme::{ActiveAppTheme, RADIUS_LG, RADIUS_XL};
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
}

/// The overlay and the card on it, for the shell to draw last while the status shows the dialog.
pub fn overlay(setup: &Setup, focus: &FocusHandle, cx: &App) -> impl IntoElement {
    let rows = setup.rows();

    div()
        .id("setup-overlay")
        .debug_selector(|| "setup-overlay".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(black().opacity(0.5))
        .child(
            card(cx)
                .child(header(cx))
                .child(overall(rows, cx))
                .child(body(rows, cx))
                .child(note(cx))
                .child(footer(cx)),
        )
        .with_animation("setup-overlay-fade", Animation::new(FADE), |overlay, delta| overlay.opacity(delta))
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
fn header(cx: &App) -> impl IntoElement {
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
                .border_color(theme.primary.opacity(0.28))
                .bg(theme.primary.opacity(0.12))
                .child(Icon::default().path(icon::DOWNLOAD).size(px(20.0)).text_color(theme.primary)),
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
                        .child(t!("setup.title", app = crate::TITLE).to_string()),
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
                        .child(format!("{} {}", t!("setup.components"), t!("setup.cached"))),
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
        .child(Progress::new(percent / 100.0).height(px(6.0)).track(theme.secondary))
}

/// `SetupBody`'s list: one row per plan entry, in a bordered `rounded-lg` box. Nothing for an empty plan.
fn body(rows: &[SetupRow], cx: &App) -> impl IntoElement {
    div().when(!rows.is_empty(), |this| {
        this.mx_6()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(RADIUS_LG)
            .border_1()
            .border_color(cx.theme().border)
            .children((0..rows.len()).map(|index| row(rows, index, cx)))
    })
}

/// `ProgressRow` over `ComponentRow`: the row's live state, and a track only while it works.
fn row(rows: &[SetupRow], index: usize, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let app = cx.app_theme();
    let row = &rows[index];
    // Live, not reported: a finished component keeps its working label until the next one starts, and then both rows
    // change in the same frame.
    let live = state::live(rows, index);
    let presentation = Presentation::of(live, cx);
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
        // The fixed 14px slot, content at its bottom, so the failure state's reason line can take the track's place
        // without changing the row's height. Only while there is work in flight: a queued row with an empty track
        // would say a transfer had started.
        .when(state::is_working(live), |this| {
            this.child(
                div().flex().flex_col().justify_end().h(SLOT).pl(SLOT_INDENT).child(
                    Progress::new(row.fraction)
                        .height(px(4.0))
                        .track(theme.secondary)
                        .debug_selector(format!("setup-row-{index}-track")),
                ),
            )
        })
}

/// `SetupNote`: Info and the throttling text in a bordered box on `background`.
fn note(cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    div()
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
                .child(t!("setup.throttling").to_string()),
        )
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
