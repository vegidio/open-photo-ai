//! Screen 17, the General page: the language and analytics, the preview background, and the logs - three cards.
//! `gui_tauri`'s `features/settings/GeneralPage.tsx`.
//!
//! Every control writes the dialog's draft and nothing else: the language is applied, and the canvas changes its
//! background, only on Save.

use std::path::{Path, PathBuf};

use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::component::{ActiveTheme, WindowExt};
use gpui_kit::*;
use rust_i18n::t;

use super::dialog::SettingsDialog;
use super::rows::{CONTROL, CONTROL_TEXT, card, heading, row};
use super::{Background, Settings};
use crate::i18n::Language;
use crate::surface;
use crate::theme::{ActiveAppTheme, RADIUS_MD};
use crate::ui::{Button, ButtonVariant, Particles, RadioGroup, RadioOption, Select, SelectItem, Switch};

/// A background tile's `h-13`.
const TILE_HEIGHT: Pixels = px(52.0);
/// The tile's `outline-2`, drawn at `-outline-offset-1`: from 1px outside its edge to 1px inside.
const OUTLINE: Pixels = px(2.0);

/// The Particles tile's sample: the real field at the design's sample density.
const SAMPLE_QUANTITY: usize = 40;
const SAMPLE_SIZE: f32 = 0.4;

/// The page's three cards, drawn from `draft` and writing to it through `dialog`.
pub fn body(draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(card([language_row(draft, dialog, cx), analytics_row(draft, dialog, cx)], cx))
        .child(background_card(draft, dialog, cx))
        .child(card([logs_row(cx)], cx))
}

/// Writes `edit` into the dialog's draft.
fn edit(dialog: &WeakEntity<SettingsDialog>, cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    let _ = dialog.update(cx, |dialog, cx| dialog.edit(edit, cx));
}

/// The language the select shows for `chosen`: the one chosen, or, while none is, the one the system would give now.
pub fn shown_language(chosen: Option<Language>) -> Language {
    chosen.unwrap_or_else(Language::detected)
}

/// The select's items: every shipped language, named in itself, sorted by that name.
fn language_items() -> Vec<SelectItem<Language>> {
    Language::by_endonym()
        .into_iter()
        .map(|language| SelectItem { value: language, label: language.endonym().into() })
        .collect()
}

/// The language, named in the languages themselves and sorted by those names.
fn language_row(draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> AnyElement {
    let title = t!("settings.app.language.title").to_string();
    let shown = shown_language(draft.language);
    let items = language_items();

    let select = Select::new("settings-language", items).selected(Some(shown)).label(title.clone()).on_change({
        let dialog = dialog.clone();
        // Choosing the language already shown changes nothing: while none is chosen, the draft keeps following the
        // system's, and Save writes nothing.
        move |language, _, cx| {
            if *language != shown {
                let language = *language;
                edit(&dialog, cx, |draft| draft.language = Some(language));
            }
        }
    });

    row(title, t!("settings.app.language.description").to_string(), select, cx)
}

/// Whether anonymous usage analytics may be sent. The switch's off track is on `input` and its thumb on `foreground`
/// in both states, as `SettingsSwitch` pins them.
fn analytics_row(draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> AnyElement {
    let title = t!("settings.app.analytics.title").to_string();
    let switch = div().debug_selector(|| "settings-analytics".into()).child(
        Switch::new("settings-analytics")
            .checked(draft.analytics)
            .thumb_color(cx.theme().foreground)
            .label(title.clone())
            .on_change({
                let dialog = dialog.clone();
                move |analytics, _, cx| {
                    let analytics = *analytics;
                    edit(&dialog, cx, |draft| draft.analytics = analytics);
                }
            }),
    );

    row(title, t!("settings.app.analytics.description").to_string(), switch, cx)
}

/// What a tile shows of its surface.
fn sample(background: Background, cx: &App) -> AnyElement {
    match background {
        Background::Particles => Particles::new("settings-sample-particles")
            .quantity(SAMPLE_QUANTITY)
            .color(white())
            .size(SAMPLE_SIZE)
            .into_any_element(),
        Background::Dotted => surface::dotted(surface::SAMPLE_PITCH, cx).into_any_element(),
    }
}

/// A tile: the sample on `background`, `rounded-md`, outlined in `primary` when chosen and `border` otherwise.
fn tile(background: Background, chosen: bool, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let outline = if chosen { theme.primary } else { theme.border };

    div()
        .debug_selector(move || format!("settings-background-{}", name(background)))
        .relative()
        .w_full()
        .h(TILE_HEIGHT)
        .child(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .rounded(RADIUS_MD)
                .bg(theme.background)
                .child(sample(background, cx)),
        )
        // The outline, laid over the tile 1px outside its edge, so the 2px band straddles it as CSS draws it.
        .child(
            div()
                .absolute()
                .top(-px(1.0))
                .left(-px(1.0))
                .right(-px(1.0))
                .bottom(-px(1.0))
                .rounded(RADIUS_MD + px(1.0))
                .border(OUTLINE)
                .border_color(outline),
        )
        .into_any_element()
}

/// The stored spelling, which the debug selectors use.
fn name(background: Background) -> &'static str {
    match background {
        Background::Particles => "particles",
        Background::Dotted => "dotted",
    }
}

/// Which surface the canvas draws behind the image, each shown as a live sample. Named by the card's own title.
fn background_card(draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> Div {
    let title = t!("settings.app.background.title").to_string();
    let options = Background::ALL
        .into_iter()
        .map(|background| RadioOption {
            value: background,
            label: t!(format!("settings.app.background.{}", name(background))).to_string().into(),
            tile: Some(tile(background, draft.background == background, cx)),
        })
        .collect();

    let group = RadioGroup::new("settings-background", options)
        .selected(Some(draft.background))
        .label(title.clone())
        .columns(2)
        .on_change({
            let dialog = dialog.clone();
            move |background, _, cx| {
                let background = *background;
                edit(&dialog, cx, |draft| draft.background = background);
            }
        });

    // One child, so the rule the card draws between its children has nothing to divide.
    card(
        [div()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pt(px(14.0))
            .pb_4()
            .child(heading(title, t!("settings.app.background.description").to_string(), cx))
            .child(group)
            .into_any_element()],
        cx,
    )
}

/// Show logs: an outline action in the control column, transparent with `accent` under the pointer.
fn logs_row(cx: &App) -> AnyElement {
    let button = div().debug_selector(|| "settings-show-logs".into()).child(
        Button::new("settings-show-logs")
            .variant(ButtonVariant::Outline)
            .w(CONTROL.width)
            .h(CONTROL.height)
            .text_size(CONTROL_TEXT)
            .bg(cx.theme().transparent)
            .shadow_none()
            .hover_bg(cx.theme().accent)
            .label(t!("settings.app.logs.button").to_string())
            .on_click(|_, window, cx| show_logs(window, cx)),
    );

    row(
        t!("settings.app.logs.title").to_string(),
        t!("settings.app.logs.description").to_string(),
        button,
        cx,
    )
}

/// Shows the user their log file, selected in the platform's file manager.
fn show_logs(window: &mut Window, cx: &mut App) {
    let resolved = opai::logging::log_path(opai::APP_NAME).map_err(|error| error.to_string());
    show_logs_at(resolved, window, cx, |path, cx| cx.reveal_path(path));
}

/// Reveals the log file at `resolved` with `reveal`, or says why it cannot.
///
/// Every failure the application can see beforehand is reported: a location that could not be resolved, and a file
/// that is not there to select. The reason in full goes to the log; the notice says where to look, in the current
/// language. GPUI's `reveal_path` reports nothing back, so the file manager failing to open cannot be: the parity gap
/// the proposal names. Called on the main thread, which is where `NSWorkspace` has to be called from on macOS.
pub fn show_logs_at(
    resolved: Result<PathBuf, String>,
    window: &mut Window,
    cx: &mut App,
    reveal: impl FnOnce(&Path, &mut App),
) {
    let failure = match resolved {
        Ok(path) if path.is_file() => {
            reveal(&path, cx);
            return;
        }
        Ok(path) => format!("the log file {} does not exist", path.display()),
        Err(reason) => format!("the log file's location could not be determined: {reason}"),
    };

    tracing::warn!(reason = failure, "showing the log file failed");
    notify_failure(t!("errors.showLogsFailed").to_string(), window, cx);
}

/// Raises an error notice: `gui_tauri`'s error tint, the destructive colour at 12% over the popover for the card and 28%
/// for its border, with the text in `destructive-bright`.
fn notify_failure(message: String, window: &mut Window, cx: &mut App) {
    let theme = cx.theme();
    let (popover, danger) = (theme.popover, theme.danger);
    let text = cx.app_theme().destructive_bright;

    let note = Notification::new()
        .with_type(NotificationType::Error)
        .content(move |_, _, _| {
            div()
                .debug_selector(|| "show-logs-failed-notice".into())
                .text_sm()
                .child(message.clone())
                .into_any_element()
        })
        .bg(popover.blend(danger.opacity(0.12)))
        .border_color(popover.blend(danger.opacity(0.28)))
        .text_color(text);

    window.push_notification(note, cx);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;

    use super::{language_items, show_logs_at, shown_language};
    use crate::i18n::{LANGUAGES, Language};

    #[test]
    fn the_select_shows_the_chosen_language_or_the_detected_one() {
        let german = Language::from_tag("de");
        assert_eq!(shown_language(german), german.unwrap());
        assert_eq!(shown_language(None), Language::detected());
    }

    #[test]
    fn the_select_lists_all_fourteen_named_in_themselves_in_endonym_order() {
        let items = language_items();
        assert_eq!(items.len(), LANGUAGES.len());

        let labels: Vec<&str> = items.iter().map(|item| item.label.as_ref()).collect();
        let mut sorted = labels.clone();
        sorted.sort_unstable();
        assert_eq!(labels, sorted);
        assert!(items.iter().all(|item| item.label.as_ref() == item.value.endonym()));
    }

    /// Runs [`show_logs_at`] in a window under Kit's `Root`, which draws notices, and returns what it revealed.
    fn show(resolved: Result<PathBuf, String>, cx: &mut TestAppContext) -> (Vec<PathBuf>, bool) {
        let (_, cx) = crate::app::test_frame(cx);
        let revealed = Rc::new(RefCell::new(Vec::new()));

        cx.update({
            let revealed = revealed.clone();
            move |window, cx| show_logs_at(resolved, window, cx, |path, _| revealed.borrow_mut().push(path.into()))
        });
        cx.run_until_parked();

        let notice = cx.debug_bounds("show-logs-failed-notice").is_some();
        (revealed.take(), notice)
    }

    #[gpui::test]
    fn a_missing_log_file_shows_the_notice_and_reveals_nothing(cx: &mut TestAppContext) {
        let missing = std::env::temp_dir().join("opai-no-such-dir").join("opai.log");

        assert_eq!(show(Ok(missing), cx), (vec![], true));
    }

    #[gpui::test]
    fn an_unresolvable_location_shows_the_notice_and_reveals_nothing(cx: &mut TestAppContext) {
        assert_eq!(show(Err("no home directory".into()), cx), (vec![], true));
    }

    #[gpui::test]
    fn a_log_file_that_exists_is_revealed_and_nothing_is_shown(cx: &mut TestAppContext) {
        let dir = rust_sak::fs::mk_temp_dir("gui-show-logs-test").unwrap();
        let log = dir.path().join("opai.log");
        std::fs::write(&log, b"a line\n").unwrap();

        assert_eq!(show(Ok(log.clone()), cx), (vec![log], false));
    }
}
