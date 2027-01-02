//! Screen 02a: where to keep the files, asked before anything is downloaded, and again where they cannot be found.
//!
//! The setup dialog's own card, header and footer, with the location between them: the selected folder in a field beside
//! Browse…, and under it the free space, or what went wrong, and the way back to the default. "Use default location" is
//! Kit's base `Button`: the styled one has the height and the padding of a control, where this is a line of text.
//!
//! The design's note about changing the location later is left out until Settings can.

use std::path::{Component, Path, Prefix};

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::Setup;
use super::choosing::{Choosing, Why};
use super::dialog::{self, HeaderContent, NORMAL, SmallText};
use super::state::format_size;
use crate::assets::icon;
use crate::settings::storage::default_pill;
use crate::theme::{ActiveAppTheme, RADIUS_MD, RADIUS_SM, TEXT_13};
use crate::ui::DISABLED_OPACITY;
use crate::ui::{Button, ButtonVariant};

/// The ring round "Use default location" while it has keyboard focus.
const FOCUS_RING: Pixels = px(2.0);

/// The screen's title.
pub(super) fn title(choosing: &Choosing) -> String {
    match choosing.why {
        Why::New => t!("setup.location.title", app = crate::TITLE),
        Why::Missing(_) => t!("setup.location.missing.title", app = crate::TITLE),
    }
    .to_string()
}

/// What the screen explains. The figure is only in it once it is known.
fn description(choosing: &Choosing, size: Option<u64>) -> String {
    let size = size.map(format_size);
    match &choosing.why {
        Why::New => match size {
            Some(size) => t!("setup.location.descriptionSized", size = size),
            None => t!("setup.location.description"),
        }
        .to_string(),
        Why::Missing(path) => {
            let place = match path {
                Some(path) => t!("setup.location.missing.path", path = path.display()),
                None => t!("setup.location.missing.unknown"),
            };
            let advice = match size {
                Some(size) => t!("setup.location.missing.adviceSized", size = size),
                None => t!("setup.location.missing.advice"),
            };
            format!("{place} {advice}")
        }
    }
}

/// The card, for [`dialog::overlay`] to draw. `size` is what the components come to, and `handle` is what the controls
/// act on.
pub(super) fn card(choosing: &Choosing, size: Option<u64>, handle: &WeakEntity<Setup>, cx: &App) -> Div {
    let header = HeaderContent {
        icon: icon::FOLDER,
        accent: cx.theme().primary,
        title: title(choosing),
        description: description(choosing, size),
    };
    let proceed = div().debug_selector(|| "setup-location-continue".into()).child(
        Button::new("setup-location-continue")
            .label(t!("setup.location.continue").to_string())
            .disabled(choosing.busy)
            .on_click(act(handle, Setup::confirm)),
    );

    dialog::card(cx)
        .child(dialog::header(header, cx))
        .child(location(choosing, handle, cx))
        .child(dialog::footer(div().flex_1(), choosing.busy, Some(proceed), cx))
}

/// A click handler that calls `action` on the setup.
fn act(
    handle: &WeakEntity<Setup>,
    action: fn(&mut Setup, &mut Context<Setup>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let handle = handle.clone();
    move |_, _, cx| {
        let _ = handle.update(cx, action);
    }
}

/// The label, the field beside Browse…, and the line under them.
fn location(choosing: &Choosing, handle: &WeakEntity<Setup>, cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    let browse = div().flex_none().debug_selector(|| "setup-location-browse".into()).child(
        Button::new("setup-location-browse")
            .variant(ButtonVariant::Outline)
            .label(t!("setup.location.browse").to_string())
            .label_size(TEXT_13)
            .px(px(14.0))
            .bg(theme.transparent)
            .shadow_none()
            .hover_bg(theme.accent)
            .font_weight(FontWeight::NORMAL)
            .disabled(choosing.busy)
            .on_click(act(handle, Setup::browse)),
    );

    let status = match choosing.message {
        Some(message) => div()
            .debug_selector(|| "setup-location-message".into())
            .text_color(cx.app_theme().destructive_bright)
            .child(t!(message.key()).to_string()),
        None => div()
            .debug_selector(|| "setup-location-free".into())
            .children(choosing.free.map(|bytes| free_line(drive(&choosing.selected.path), bytes))),
    };

    div()
        .mx_6()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .small_text()
                .text_color(theme.muted_foreground)
                .child(t!("setup.location.label").to_string()),
        )
        .child(div().flex().items_center().gap_2().child(field(choosing, cx)).child(browse))
        .child(
            div()
                .flex()
                // Where a long message wraps, the way back stays on its first line.
                .items_start()
                .justify_between()
                .gap_3()
                // Held at one line, so the footer stays where it is until the free space is known.
                .min_h(rems(0.75 * NORMAL))
                .small_text()
                .text_color(theme.muted_foreground)
                .child(status.flex_1().min_w_0())
                .when(!choosing.selected.is_default, |line| line.child(use_default(choosing.busy, handle, cx))),
        )
}

/// The selected folder: one line, cut with an ellipsis, and marked where it is the default.
fn field(choosing: &Choosing, cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    div()
        .debug_selector(|| "setup-location-field".into())
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2p5()
        .h_9()
        .px(px(10.0))
        .rounded(RADIUS_MD)
        .border_1()
        .border_color(theme.input)
        .bg(theme.background)
        .child(Icon::default().path(icon::FOLDER).size(px(15.0)).flex_none().text_color(theme.muted_foreground))
        .child(
            div()
                .debug_selector(|| "setup-location-path".into())
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(theme.mono_font_family.clone())
                .small_text()
                .child(choosing.selected.path.display().to_string()),
        )
        .when(choosing.selected.is_default, |field| {
            field.child(default_pill(cx).debug_selector(|| "setup-location-default".into()))
        })
}

/// "Use default location": text that is pressed.
fn use_default(busy: bool, handle: &WeakEntity<Setup>, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let (hover, ring) = (theme.link_hover, theme.ring);

    gpui_kit::base::Button::new("setup-location-use-default")
        .debug_selector(|| "setup-location-use-default".into())
        .flex_none()
        .rounded(RADIUS_SM)
        .text_color(theme.link)
        .disabled(busy)
        .when(busy, |button| button.opacity(DISABLED_OPACITY))
        .when(!busy, |button| button.cursor_pointer())
        .hover(move |style| style.text_color(hover))
        .focus_visible(move |style| {
            style.shadow(vec![BoxShadow::new(px(0.0), px(0.0), ring).spread_radius(FOCUS_RING)])
        })
        .on_click(act(handle, Setup::use_default))
        .child(t!("setup.location.useDefault").to_string())
}

/// The letter of the drive `path` is on. Only Windows paths have one.
fn drive(path: &Path) -> Option<char> {
    match path.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(char::from(letter)),
            _ => None,
        },
        _ => None,
    }
}

/// "312 GB free", after the drive where there is one: "C: · 312 GB free".
fn free_line(drive: Option<char>, bytes: u64) -> String {
    let free = t!("setup.location.free", size = format_free(bytes));
    match drive {
        Some(letter) => format!("{letter}: · {free}"),
        None => free.to_string(),
    }
}

/// Free space as the design draws it: decimal units, whole GB from 10 GB, and one decimal below that and for TB.
/// Untranslated, as [`format_size`]. The unit follows what is drawn, so 999.6 GB is "1.0 TB" and never "1000 GB".
fn format_free(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb.round() >= 1000.0 {
        format!("{:.1} TB", gb / 1000.0)
    } else if (gb * 10.0).round() >= 100.0 {
        format!("{} GB", gb.round())
    } else {
        format!("{gb:.1} GB")
    }
}

#[cfg(test)]
mod tests;
