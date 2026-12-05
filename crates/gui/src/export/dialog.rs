//! The export dialog (screens 17a and 17b): `gui_tauri`'s `ExportDialog.tsx`, `ExportQueue.tsx`, `ExportRow.tsx` and
//! `ExportSettingsPanel.tsx`, re-derived for the idle batch.
//!
//! **Layout.** A 1120 × 672 card, capped 16px inside a smaller window: the title bar with the batch's summary and the
//! close box, the 3px overall bar, then the queue on the left and the 340px settings column on the right.
//!
//! **The queue is a snapshot** taken when the dialog opens ([`queue::snapshot`]); what each row shows is read live from
//! the open files, their lists and framings, and the remembered choices, so the names follow the settings as they are
//! typed. Every name is asked of `opai::export::name_for` on each render.
//!
//! **The settings column writes as it changes**, through [`settings::update_export`], except the quality: that is a
//! draft seeded from `Settings::quality` when the dialog opens, which closing discards. Saving it, and starting the
//! batch, are the next slice's (`gui-export-2-run`): Save is drawn and does nothing yet.
//!
//! **Dismissal.** Escape and the close box close it; a press on the backdrop never does.
//!
//! **Which GPUI-Kit layer.** The surface is [`ui::modal`](crate::ui::modal), Kit's base `Dialog` controlled by the
//! shell. The boxes are [`ui::Input`] (Kit's styled `Input`), the selects [`ui::Select`] (Kit's base `Select`), the
//! switch [`ui::Switch`], the slider [`ui::Slider`], the overall bar [`ui::Progress`] and the buttons [`ui::Button`]. No
//! raw GPUI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::Scrollbar;
use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::export::{ExportFormat, FormatChoice};
use rust_i18n::t;

use super::choices::ExportChoices;
use super::queue::{self, RowFacts};
use crate::enhancements;
use crate::i18n::t_plural;
use crate::images::backend::{self, Keep};
use crate::images::{Files, Rendition, files, framings};
use crate::settings::{self, export::ExportQualities};
use crate::theme::{ActiveAppTheme, RADIUS_LG, RADIUS_SM, TEXT_13};
use crate::ui::{Button, ButtonVariant, Input, Progress, Select, SelectItem, Slider, Switch, modal};

/// The card's `w-280`.
const WIDTH: Pixels = px(1120.0);
/// The card's `h-168`.
const HEIGHT: Pixels = px(672.0);
/// How far inside the window a smaller window caps the card, on each side: `calc(100vw-2rem)`.
const WINDOW_MARGIN: Pixels = px(16.0);
/// The settings column's `w-85`.
const COLUMN: Pixels = px(340.0);
/// The settings column's surface, the design's one between `background` and `card`, which has no token.
const COLUMN_SURFACE: u32 = 0x141417;
/// The upscaled dimensions' `text-zinc-200`, which has no token.
const ZINC_200: u32 = 0xe4e4e7;
/// The thumbnail's `size-12`.
const THUMBNAIL: Pixels = px(48.0);
/// What the thumbnail is rendered at: the reference's `ROW_THUMBNAIL_BOUND`, twice the 48px it is drawn at.
pub const THUMBNAIL_BOUND: u32 = 96;
/// The right column's `w-47.5`.
const RIGHT_COLUMN: Pixels = px(190.0);
/// The reveal control's `size-7`, drawn empty until a file is written.
const REVEAL: Pixels = px(28.0);
/// The selects' height: the panel's `h-8` loses to the shadcn trigger's own `data-[size=default]:h-9`, so they are drawn
/// 36px tall in the reference, while the boxes are 32px.
const SELECT_HEIGHT: Pixels = px(36.0);
/// The selects' `px-2.5`.
const FIELD_PADDING: Pixels = px(10.0);
/// The format select's and the quality's `w-35`.
const FORMAT_WIDTH: Pixels = px(140.0);
/// Inside a settings card: the column less its `p-4`, the card's border and its `p-3`.
const CARD_INNER: Pixels = px(340.0 - 32.0 - 2.0 - 24.0);
/// Tailwind's inherited `leading-normal` on 13px text.
const LINE_13: Pixels = px(19.5);
/// `text-xs`'s line.
const LINE_XS: Pixels = px(16.0);

/// Writes a typed affix into the remembered choices.
type Affix = fn(&mut ExportChoices, String);

fn write_prefix(choices: &mut ExportChoices, text: String) {
    choices.prefix = text;
}

fn write_suffix(choices: &mut ExportChoices, text: String) {
    choices.suffix = text;
}

/// The dialog is done with.
pub struct Closed;

/// Where the batch is. Only idle in this slice: running and ended are `gui-export-2-run`'s, which adds their arms where
/// this is matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Nothing has been written yet.
    Idle,
}

/// The stage a queued row is at. Only Queued is reachable in this slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Queued,
}

/// The Save to select's two items. A browsed folder is shown, not offered ([`Select::shown`]); Browse is never the
/// value, since choosing it opens the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Location {
    Original,
    Browse,
}

/// A row's thumbnail: asked for, landed, or not to be had.
enum Thumb {
    Pending(#[allow(dead_code, reason = "held so the render is not dropped")] Task<()>),
    Ready(Arc<RenderImage>),
    Failed,
}

/// One lossy format's slider, created with the dialog so a drag survives renders.
struct QualitySlider {
    state: Entity<SliderState>,
    focus: FocusHandle,
}

/// The open export dialog.
pub struct ExportDialog {
    /// The picked photographs when it opened, in pipeline order.
    queue: Vec<PathBuf>,
    phase: Phase,
    prefix: Entity<InputState>,
    suffix: Entity<InputState>,
    /// The quality draft, seeded from `Settings::quality` when the dialog opened, and dropped with it.
    draft: ExportQualities,
    /// A slider per lossy format; the one the queue's format names is drawn.
    sliders: HashMap<ExportFormat, QualitySlider>,
    thumbnails: HashMap<PathBuf, Thumb>,
    queue_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    files: Entity<Files>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for ExportDialog {}

impl ExportDialog {
    /// The dialog over the photographs picked now, in pipeline order.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let queue = queue::snapshot(files.read(cx), enhancements::enhancements(cx).read(cx));
        let choices = settings::export_choices(cx);
        let draft = settings::get(cx).quality;

        let affix = |value: &str, placeholder: String, window: &mut Window, cx: &mut Context<Self>| {
            let value = value.to_owned();
            cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(placeholder))
        };
        let prefix = affix(&choices.prefix, t!("export.settings.filename.prefix").to_string(), window, cx);
        let suffix = affix(&choices.suffix, t!("export.settings.filename.suffix").to_string(), window, cx);

        let mut subscriptions = vec![
            // The names, the footnote and the slider follow the remembered choices, whoever writes them.
            settings::observe(cx),
            cx.observe(&files, |_, _, cx| cx.notify()),
            cx.observe(&enhancements::enhancements(cx), |_, _, cx| cx.notify()),
            cx.observe(&framings::framings(cx), |_, _, cx| cx.notify()),
        ];
        for (input, write) in [(&prefix, write_prefix as Affix), (&suffix, write_suffix)] {
            subscriptions.push(cx.observe(input, |_, _, cx| cx.notify()));
            // Written as it is typed, so the rows' names follow.
            subscriptions.push(cx.subscribe(input, move |_, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().to_string();
                    settings::update_export(cx, |choices| write(choices, text));
                }
            }));
        }

        let mut sliders = HashMap::new();
        for (format, range) in settings::export::lossy() {
            let value = settings::export::quality_for(&draft, format).unwrap_or(range.default);
            let state = cx.new(|_| {
                SliderState::new()
                    .min(f32::from(range.min))
                    .max(f32::from(range.max))
                    .step(1.0)
                    .default_value(f32::from(value))
            });
            subscriptions.push(cx.observe(&state, |_, _, cx| cx.notify()));
            subscriptions.push(cx.subscribe(&state, move |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let quality = value.end().round().clamp(f32::from(range.min), f32::from(range.max)) as u8;
                    this.draft.set(format, Some(quality));
                    cx.notify();
                }
            }));
            sliders.insert(format, QualitySlider { state, focus: cx.focus_handle().tab_stop(true) });
        }

        let mut dialog = Self {
            queue,
            phase: Phase::Idle,
            prefix,
            suffix,
            draft,
            sliders,
            thumbnails: HashMap::new(),
            queue_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            files,
            _subscriptions: subscriptions,
        };
        dialog.request_thumbnails(cx);
        dialog
    }

    /// Asks for each row's thumbnail: the photograph as framed, at [`THUMBNAIL_BOUND`], a passing read as the drawer's
    /// thumbnails are, so a long queue does not evict the canvas's decode.
    fn request_thumbnails(&mut self, cx: &mut Context<Self>) {
        for path in self.queue.clone() {
            let Some(record) = self.files.read(cx).record(&path).cloned() else { continue };
            let Some(identity) = record.identity.clone() else {
                self.thumbnails.insert(path, Thumb::Failed);
                continue;
            };
            let crop = framings::get(&path, cx);
            let rendition = Rendition { identity, bound: THUMBNAIL_BOUND, crop };
            let rendering = backend::backend(cx).render(path.clone(), rendition, Keep::Passing, cx);
            let landing = path.clone();
            let pending = cx.spawn(async move |this, cx| {
                let image = rendering.await;
                let _ = this.update(cx, |this, cx| {
                    let thumb = image.map_or(Thumb::Failed, Thumb::Ready);
                    this.thumbnails.insert(landing, thumb);
                    cx.notify();
                });
            });
            self.thumbnails.insert(path, Thumb::Pending(pending));
        }
    }

    /// The queue, in the order it will be exported.
    #[cfg(test)]
    pub fn queue(&self) -> &[PathBuf] {
        &self.queue
    }

    /// What each row says now, in queue order. A path whose record has gone draws no row.
    fn rows(&self, cx: &App) -> Vec<(PathBuf, RowFacts)> {
        let naming = settings::export_choices(cx).naming();
        let files = self.files.read(cx);
        let lists = enhancements::enhancements(cx).read(cx);
        self.queue
            .iter()
            .filter_map(|path| {
                let record = files.record(path)?;
                let framed = framings::dimensions(record, cx);
                Some((path.clone(), queue::describe(record, framed, lists.get(path), &naming)))
            })
            .collect()
    }

    /// The title bar's summary of the batch.
    fn summary(&self) -> String {
        match self.phase {
            Phase::Idle => t_plural("export.summary.ready", self.queue.len()),
        }
    }

    /// The quality the slider shows for `format`: the draft's, or the format's published starting value.
    fn shown_quality(&self, format: ExportFormat) -> Option<u8> {
        settings::export::quality_for(&self.draft, format)
    }

    /// Escape, the close box or Cancel: the quality draft goes with the dialog.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }

    /// Save. Drawn as designed and inert until the batch exists.
    fn save(&mut self, _: &mut Context<Self>) {
        // TODO(gui-export-2-run): commit the shown format's quality from the draft to Settings, and start the batch.
    }

    /// The Save to select chose `location`: the original directory at once, or the platform's folder picker, whose
    /// dismissal keeps the previous choice.
    fn choose_location(&mut self, location: Location, cx: &mut Context<Self>) {
        match location {
            Location::Original => settings::update_export(cx, |choices| choices.folder = None),
            Location::Browse => {
                let picking = backend::backend(cx).pick_folder(t!("dialogs.native.selectDirectory").into(), cx);
                // Detached on purpose: a folder chosen after the dialog has closed is still remembered, since the
                // choices belong to the settings file, not to the dialog.
                cx.spawn(async move |_, cx| {
                    if let Some(folder) = picking.await {
                        cx.update(|cx| settings::update_export(cx, |choices| choices.folder = Some(folder)));
                    }
                })
                .detach();
            }
        }
    }
}

/// The dialog over the frame, for the shell to draw last while it is up.
pub fn overlay(dialog: &Entity<ExportDialog>, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("export.title").to_string());
    let dismiss: modal::OnDismiss = Rc::new({
        let dialog = dialog.downgrade();
        move |_, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.dismiss(cx));
        }
    });
    let viewport = window.viewport_size();
    let width = WIDTH.min(viewport.width - WINDOW_MARGIN * 2.0).max(px(0.0));
    let height = HEIGHT.min(viewport.height - WINDOW_MARGIN * 2.0).max(px(0.0));
    let summary = dialog.read(cx).summary();
    let app = cx.app_theme();

    let title_bar = modal::title_bar(title.clone(), cx)
        .child(
            div()
                .debug_selector(|| "export-summary".into())
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(TEXT_13)
                .line_height(LINE_13)
                .text_color(app.foreground_dim)
                .child(summary),
        )
        .child(
            modal::close_button(
                "export-close",
                {
                    let dismiss = dismiss.clone();
                    move |window, cx| dismiss(window, cx)
                },
                cx,
            )
            .flex()
            .items_center()
            .justify_center(),
        );

    let card = modal::surface("export", width, cx)
        .h(height)
        .child(title_bar)
        .child(
            div().flex_none().child(
                Progress::new("export-overall", 0.0)
                    .height(px(3.0))
                    .radius(px(0.0))
                    .debug_selector(|| "export-overall".into()),
            ),
        )
        // Not cached, for the reason the Settings dialog gives.
        .child(div().flex().flex_1().min_h_0().child(dialog.clone()));

    modal::overlay("export", focus, Some(title), card, modal::Dismiss::Escape(dismiss), cx)
}

impl Render for ExportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows(cx);
        div()
            .flex()
            .size_full()
            .min_h_0()
            .child(self.queue_column(&rows, cx))
            .child(self.settings_column(&rows, window, cx))
    }
}

impl ExportDialog {
    /// The left column: the header and the scrolled list of rows.
    fn queue_column(&self, rows: &[(PathBuf, RowFacts)], cx: &mut Context<Self>) -> impl IntoElement {
        let app = cx.app_theme();
        let header = div()
            .flex()
            .flex_none()
            .items_baseline()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(TEXT_13)
                    .line_height(LINE_13)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("export.queue.title", count = self.queue.len()).to_string()),
            )
            .child(
                div()
                    .text_xs()
                    .line_height(LINE_XS)
                    .text_color(app.foreground_faint)
                    .child(t!("export.queue.pipelineOrder").to_string()),
            );

        let list = div()
            .id("export-queue")
            .debug_selector(|| "export-queue".into())
            .track_scroll(&self.queue_scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(6.0))
            .children(rows.iter().enumerate().map(|(index, (path, facts))| self.row(index, path, facts, cx)));

        div()
            .debug_selector(|| "export-queue-column".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_3()
            .p_4()
            .child(header)
            // Scrolled rather than clipped: a batch can be forty photographs.
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.queue_scroll))),
            )
    }

    /// One queued file: its thumbnail, the name it will be written under, its dimensions before and after, its types,
    /// its stage and its size, and the reveal control's place.
    fn row(&self, index: usize, path: &Path, facts: &RowFacts, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let app = cx.app_theme();
        let (dim, input) = (app.foreground_dim, theme.input);

        let image = match self.thumbnails.get(path) {
            Some(Thumb::Ready(image)) => Some(
                img(ImageSource::Render(image.clone()))
                    .debug_selector(move || format!("export-thumbnail-{index}"))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            ),
            _ => None,
        };
        let thumbnail = div()
            .flex_none()
            .size(THUMBNAIL)
            .overflow_hidden()
            .rounded(RADIUS_SM)
            .bg(app.surface_thumbnail)
            .children(image);

        let arrow = || Icon::default().path("icons/arrow-right.svg").size(px(12.0)).text_color(dim);
        let info = div()
            .flex()
            .items_center()
            .gap_2()
            .text_xs()
            .line_height(LINE_XS)
            .text_color(dim)
            .when_some(facts.dimensions.clone(), |info, (framed, output)| {
                info.child(framed)
                    .child(arrow())
                    .child(div().text_color(rgb(ZINC_200)).child(output))
                    .child(div().text_color(input).child("·"))
            })
            .child(facts.types.clone());

        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(3.0))
            .child(
                div()
                    .debug_selector(move || format!("export-row-name-{index}"))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(TEXT_13)
                    .line_height(LINE_13)
                    .child(facts.name.clone()),
            )
            .child(info);

        let right = div()
            .flex()
            .flex_none()
            .flex_col()
            .items_end()
            .w(RIGHT_COLUMN)
            .gap(px(3.0))
            .child(stage_pill(index, Stage::Queued, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .line_height(LINE_XS)
                    .text_color(dim)
                    .child(facts.size.clone()),
            );

        div()
            .debug_selector(move || format!("export-row-{index}"))
            .flex()
            .flex_none()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded(RADIUS_LG)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(thumbnail)
                    .child(text)
                    .child(right)
                    // The reveal control's place, empty until a file is written.
                    .child(div().flex_none().size(REVEAL)),
            )
            .into_any_element()
    }

    /// The right column: the filename, where to save, overwriting, the format and the quality, over the buttons.
    fn settings_column(
        &self,
        rows: &[(PathBuf, RowFacts)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let choices = settings::export_choices(cx);
        let this = cx.entity().downgrade();
        let theme = cx.theme();
        let app = cx.app_theme();
        let (border, dim, warning, muted, input) =
            (theme.border, app.foreground_dim, theme.warning, theme.muted_foreground, theme.input);
        let mono = theme.mono_font_family.clone();

        let caption = |text: String| div().text_xs().line_height(LINE_XS).text_color(dim).child(text);
        let card = || div().flex().flex_col().gap_2().p_3().rounded(RADIUS_LG).border_1().border_color(border);

        let filename = card().child(caption(t!("export.settings.filename.title").to_string())).child(
            div()
                .flex()
                .gap_2()
                .child(
                    div().flex_1().min_w_0().debug_selector(|| "export-prefix".into()).child(
                        Input::new("export-prefix", &self.prefix)
                            .field()
                            .label(t!("export.settings.filename.prefix").to_string()),
                    ),
                )
                .child(
                    div().flex_1().min_w_0().debug_selector(|| "export-suffix".into()).child(
                        Input::new("export-suffix", &self.suffix)
                            .field()
                            .label(t!("export.settings.filename.suffix").to_string()),
                    ),
                ),
        );

        let location_items = vec![
            SelectItem {
                value: Location::Original,
                label: t!("export.settings.location.original").to_string().into(),
                separator_before: false,
            },
            SelectItem {
                value: Location::Browse,
                label: t!("export.settings.location.browse").to_string().into(),
                separator_before: false,
            },
        ];
        let location = Select::new("export-location", location_items)
            .size(size(CARD_INNER, SELECT_HEIGHT))
            .padding_x(FIELD_PADDING)
            .popper()
            .selected(Some(Location::Original))
            .shown(choices.folder.as_ref().map(|folder| folder.to_string_lossy().into_owned()))
            .label(t!("export.settings.location.title").to_string())
            .on_change({
                let this = this.clone();
                move |location, _, cx| {
                    let _ = this.update(cx, |this, cx| this.choose_location(*location, cx));
                }
            });

        let overwrite = choices.overwrite;
        let (note, note_color, note_selector) = if overwrite {
            (t!("export.settings.filename.sameLocationOverwrite"), warning, "export-note-overwrite")
        } else {
            (t!("export.settings.filename.sameLocationRename"), dim, "export-note-rename")
        };
        let save_to = card()
            .child(caption(t!("export.settings.location.title").to_string()))
            .child(location)
            // A `<label>` in the reference: the words are part of the switch's hit area.
            .child(
                div()
                    .id("export-overwrite-row")
                    .mt(px(2.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .on_click(move |_, _, cx| settings::update_export(cx, |choices| choices.overwrite = !overwrite))
                    .child(
                        div()
                            .text_size(TEXT_13)
                            .line_height(LINE_13)
                            .child(t!("export.settings.filename.allowOverwrite").to_string()),
                    )
                    .child(
                        div().debug_selector(|| "export-overwrite".into()).child(
                            Switch::new("export-overwrite")
                                .checked(overwrite)
                                .on_color(theme.primary)
                                .label(t!("export.settings.filename.allowOverwrite").to_string())
                                .on_change(|on, _, cx| settings::update_export(cx, |choices| choices.overwrite = *on)),
                        ),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || note_selector.into())
                    .text_xs()
                    .line_height(px(18.0))
                    .text_color(note_color)
                    .child(note.to_string()),
            );

        let formats = std::iter::once(FormatChoice::Preserve)
            .chain(ExportFormat::ALL.into_iter().map(FormatChoice::Format))
            .map(|choice| SelectItem { value: choice, label: format_label(choice).into(), separator_before: false })
            .collect();
        let format = Select::new("export-format", formats)
            .size(size(FORMAT_WIDTH, SELECT_HEIGHT))
            .padding_x(FIELD_PADDING)
            .popper()
            .selected(Some(choices.format))
            .label(t!("export.settings.format.title").to_string())
            .on_change(|choice, _, cx| {
                let choice = *choice;
                settings::update_export(cx, |choices| choices.format = choice);
            });

        // Only where one lossy format stands for the whole queue.
        let quality = queue::queue_quality(rows.iter().map(|(_, facts)| facts.format)).and_then(|(format, _)| {
            let slider = self.sliders.get(&format)?;
            let value = self.shown_quality(format)?;
            // A slider seeded before the format was shown follows the draft, which may have moved through another.
            if slider.state.read(cx).value().end() != f32::from(value) {
                slider.state.update(cx, |state, cx| state.set_value(f32::from(value), window, cx));
            }
            Some(
                div()
                    .debug_selector(|| "export-quality".into())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(caption(t!("export.settings.quality.title").to_string()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(FORMAT_WIDTH)
                            .gap(px(10.0))
                            .child(
                                div().flex_1().child(
                                    Slider::new(&slider.state)
                                        .track(input)
                                        .focus(&slider.focus)
                                        .label(t!("export.settings.quality.title").to_string()),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(24.0))
                                    .text_right()
                                    .font_family(mono.clone())
                                    .text_size(TEXT_13)
                                    .line_height(LINE_13)
                                    .text_color(muted)
                                    .child(value.to_string()),
                            ),
                    ),
            )
        });

        let format_card = card()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(caption(t!("export.settings.format.title").to_string()))
                    .child(format),
            )
            .children(quality);

        let body = div()
            .id("export-settings-body")
            .track_scroll(&self.settings_scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(14.0))
            .child(filename)
            .child(save_to)
            .child(format_card);

        let footer = match self.phase {
            Phase::Idle => div()
                .flex()
                .flex_none()
                .gap(px(10.0))
                .child(
                    div().flex_1().debug_selector(|| "export-cancel".into()).child(
                        Button::new("export-cancel")
                            .variant(ButtonVariant::Secondary)
                            .h_9()
                            .w_full()
                            .label(t!("common.cancel").to_string())
                            .on_click({
                                let this = this.clone();
                                move |_, _, cx| {
                                    let _ = this.update(cx, |this, cx| this.dismiss(cx));
                                }
                            }),
                    ),
                )
                .child(div().flex_1().debug_selector(|| "export-save".into()).child(
                    Button::new("export-save").h_9().w_full().label(t!("common.save").to_string()).on_click({
                        let this = this.clone();
                        move |_, _, cx| {
                            let _ = this.update(cx, |this, cx| this.save(cx));
                        }
                    }),
                )),
        };

        div()
            .debug_selector(|| "export-settings".into())
            .flex()
            .flex_col()
            .flex_none()
            .w(COLUMN)
            .gap(px(14.0))
            .p_4()
            .border_l_1()
            .border_color(border)
            .bg(rgb(COLUMN_SURFACE))
            .child(
                div()
                    .text_size(TEXT_13)
                    .line_height(LINE_13)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("export.settings.title").to_string()),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.settings_scroll))),
            )
            .child(footer)
    }
}

/// A row's stage, as a pill.
fn stage_pill(index: usize, stage: Stage, cx: &App) -> impl IntoElement {
    let (label, background, color) = match stage {
        Stage::Queued => (t!("export.queue.queued"), cx.theme().secondary, cx.app_theme().foreground_dim),
    };
    div()
        .debug_selector(move || format!("export-stage-{index}"))
        .flex()
        .items_center()
        .h_5()
        .px_2()
        .rounded_full()
        .bg(background)
        .text_xs()
        .line_height(LINE_XS)
        .text_color(color)
        .child(label.to_string())
}

/// What a format choice reads as in the format select: JPEG is `JPG`, as the reference and the design spell it, every
/// other format its name in upper case, and Preserve its translation.
fn format_label(choice: FormatChoice) -> String {
    match choice {
        FormatChoice::Preserve => t!("export.settings.format.preserve").to_string(),
        FormatChoice::Format(ExportFormat::Jpeg) => "JPG".to_owned(),
        FormatChoice::Format(format) => format.name().to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use gpui_kit as gpui;
    use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
    use opai::export::{ExportFormat, FormatChoice};

    use super::{ExportDialog, THUMBNAIL_BOUND};
    use crate::images::backend::Keep;
    use crate::images::backend::scripted::Scripted;
    use crate::images::crop::tests::crop;
    use crate::images::{files, framings, test_admit, test_record};
    use crate::settings;

    /// The window, set up, with `paths` open (each 1000 x 800) and all of them picked.
    fn frame<'a>(paths: &[&str], cx: &'a mut TestAppContext) -> (Scripted, &'a mut VisualTestContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        cx.update(|window, _| window.activate_window());
        test_admit(paths.iter().map(|path| test_record(path, 1000, 800)).collect(), cx);
        pick_all(cx);
        (scripted, cx)
    }

    fn pick_all(cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.pick_all();
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    /// Presses the sidebar's Export button.
    fn open(cx: &mut VisualTestContext) {
        press("sidebar-export", cx);
    }

    fn dialog(cx: &mut VisualTestContext) -> Entity<ExportDialog> {
        crate::app::test_export_dialog(cx).expect("the export dialog is open")
    }

    fn up(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("export-overlay").is_some()
    }

    fn rows_drawn(cx: &mut VisualTestContext) -> usize {
        (0..10)
            .take_while(|index| cx.debug_bounds(Box::leak(format!("export-row-{index}").into_boxed_str())).is_some())
            .count()
    }

    fn names(cx: &mut VisualTestContext) -> Vec<String> {
        let dialog = dialog(cx);
        cx.update(|_, cx| dialog.read(cx).rows(cx).into_iter().map(|(_, facts)| facts.name).collect())
    }

    fn summary(cx: &mut VisualTestContext) -> String {
        let dialog = dialog(cx);
        cx.update(|_, cx| dialog.read(cx).summary())
    }

    fn choices(cx: &mut VisualTestContext) -> super::ExportChoices {
        cx.update(|_, cx| settings::export_choices(cx))
    }

    // 3.1

    #[gpui::test]
    fn the_export_button_opens_the_dialog_with_a_row_per_picked_image(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg"], cx);
        // Leave d out.
        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.toggle_picked(Path::new("/p/d.jpg"));
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(!up(cx));

        open(cx);
        assert!(up(cx), "the button did not open the dialog");
        assert_eq!(rows_drawn(cx), 3);
        let dialog = dialog(cx);
        let queue = cx.update(|_, cx| dialog.read(cx).queue().to_vec());
        assert_eq!(queue, ["/p/a.jpg", "/p/b.jpg", "/p/c.jpg"].map(PathBuf::from));

        // Picking behind it changes nothing: the queue is a snapshot.
        pick_all(cx);
        assert_eq!(rows_drawn(cx), 3, "picking behind the dialog changed the queue");
    }

    #[gpui::test]
    fn escape_closes_the_dialog_and_a_backdrop_press_leaves_it_up(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg"], cx);
        open(cx);

        // Left of the 1120px card in the 1280px window.
        cx.simulate_click(point(px(20.0), px(360.0)), Modifiers::default());
        cx.run_until_parked();
        assert!(up(cx), "a backdrop press closed the dialog");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!up(cx), "Escape left the dialog up");
        assert!(crate::app::test_export_dialog(cx).is_none(), "the dialog was kept after closing");
    }

    #[gpui::test]
    fn the_close_box_and_cancel_close_the_dialog(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg"], cx);
        for control in ["export-close", "export-cancel"] {
            open(cx);
            press(control, cx);
            assert!(!up(cx), "{control} left the dialog up");
        }
    }

    #[gpui::test]
    fn save_is_drawn_and_does_nothing_yet(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg"], cx);
        open(cx);
        press("export-save", cx);
        assert!(up(cx));
    }

    // 3.2

    #[gpui::test]
    fn the_summary_counts_the_files_ready_in_the_singular_and_the_plural(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg"], cx);
        open(cx);
        assert_eq!(summary(cx), "1 file ready · nothing written yet");
        assert!(cx.debug_bounds("export-overall").is_some(), "the overall bar is not drawn");
        assert_eq!(cx.debug_bounds("export-overall").unwrap().size.height, px(3.0));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();

        test_admit(["/p/b.jpg", "/p/c.jpg", "/p/d.jpg"].map(|path| test_record(path, 10, 10)).to_vec(), cx);
        pick_all(cx);
        open(cx);
        assert_eq!(summary(cx), "4 files ready · nothing written yet");
    }

    // 3.3

    #[gpui::test]
    fn a_rows_name_follows_the_suffix_as_it_is_typed(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/beach.jpg"], cx);
        open(cx);
        assert_eq!(names(cx), ["beach.png"]);

        press("export-suffix", cx);
        cx.simulate_input("-opai");
        cx.run_until_parked();

        assert_eq!(choices(cx).suffix, "-opai", "the suffix was not remembered as it was typed");
        assert_eq!(names(cx), ["beach-opai.png"]);
    }

    #[gpui::test]
    fn the_thumbnail_is_asked_for_framed_at_its_bound_as_a_passing_read(cx: &mut TestAppContext) {
        let (scripted, cx) = frame(&["/p/a.jpg"], cx);
        let framing = crop(10, 20, 300, 200, 0, false, false);
        cx.update(|_, cx| framings::set(Path::new("/p/a.jpg"), Some(framing), cx));
        cx.run_until_parked();
        open(cx);

        let asked = scripted.state().asked.borrow().clone();
        assert!(
            asked.iter().any(|(rendition, keep)| rendition.bound == THUMBNAIL_BOUND
                && rendition.crop == Some(framing)
                && *keep == Keep::Passing),
            "no framed thumbnail at {THUMBNAIL_BOUND} was asked for: {asked:?}"
        );

        let identity = test_record("/p/a.jpg", 1000, 800).identity.unwrap();
        scripted.land(&identity, Some((96, 64)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("export-thumbnail-0").is_some(), "the landed thumbnail is not drawn");
    }

    // 3.4

    #[gpui::test]
    fn browse_shows_and_remembers_the_folder_and_a_dismissal_keeps_it(cx: &mut TestAppContext) {
        let (scripted, cx) = frame(&["/p/a.jpg"], cx);
        open(cx);

        scripted.pick_folder_next(Some("/exports"));
        press("export-location-trigger", cx);
        press("export-location-item-1", cx);
        assert_eq!(choices(cx).folder, Some(PathBuf::from("/exports")));
        assert_eq!(scripted.state().folders_opened.borrow().as_slice(), ["Select Directory"]);

        scripted.pick_folder_next(None::<PathBuf>);
        press("export-location-trigger", cx);
        press("export-location-item-1", cx);
        assert_eq!(choices(cx).folder, Some(PathBuf::from("/exports")), "a dismissal dropped the folder");

        press("export-location-trigger", cx);
        press("export-location-item-0", cx);
        assert_eq!(choices(cx).folder, None, "Original directory did not clear the folder");
    }

    #[gpui::test]
    fn switching_overwriting_on_swaps_the_footnote_for_the_warning(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg"], cx);
        open(cx);
        assert!(cx.debug_bounds("export-note-rename").is_some());
        assert!(cx.debug_bounds("export-note-overwrite").is_none());

        press("export-overwrite", cx);
        assert!(choices(cx).overwrite);
        assert!(cx.debug_bounds("export-note-overwrite").is_some(), "the warning is not drawn");
        assert!(cx.debug_bounds("export-note-rename").is_none());
    }

    // 3.5

    #[gpui::test]
    fn webp_shows_the_slider_at_the_webp_quality_from_settings(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg", "/p/b.png"], cx);
        cx.update(|_, cx| {
            settings::update(cx, |settings| settings.quality.set(ExportFormat::Webp, Some(42)));
            settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into());
        });
        open(cx);

        assert!(cx.debug_bounds("export-quality").is_some(), "no slider for an all-WebP queue");
        let dialog = dialog(cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).shown_quality(ExportFormat::Webp)), Some(42));
        let slider = cx.update(|_, cx| dialog.read(cx).sliders[&ExportFormat::Webp].state.read(cx).value().end());
        assert_eq!(slider, 42.0);
    }

    #[gpui::test]
    fn preserve_over_mixed_formats_hides_the_slider(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg", "/p/b.png"], cx);
        cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = FormatChoice::Preserve));
        open(cx);
        assert!(cx.debug_bounds("export-quality").is_none(), "a slider stands for two formats");

        // And PNG, lossless, has none either.
        cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Png.into()));
        cx.run_until_parked();
        assert!(cx.debug_bounds("export-quality").is_none());
    }

    #[gpui::test]
    fn moving_the_slider_then_cancelling_leaves_the_settings_quality(cx: &mut TestAppContext) {
        let (_, cx) = frame(&["/p/a.jpg"], cx);
        cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Jpeg.into()));
        open(cx);
        let before = cx.update(|_, cx| settings::get(cx).quality);

        // A press near the track's start drags the thumb there.
        let quality = cx.debug_bounds("export-quality").expect("the slider is drawn");
        let at = point(quality.right() - px(24.0 + 10.0 + 100.0), quality.center().y);
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        let dialog = dialog(cx);
        let moved = cx.update(|_, cx| dialog.read(cx).shown_quality(ExportFormat::Jpeg));
        assert_ne!(
            moved,
            settings::export::quality_for(&before, ExportFormat::Jpeg),
            "the press did not move the draft"
        );

        press("export-cancel", cx);
        assert!(!up(cx));
        assert_eq!(cx.update(|_, cx| settings::get(cx).quality), before, "cancelling committed the draft");
    }
}
