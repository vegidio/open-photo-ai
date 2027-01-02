//! The export dialog (screens 17a to 17d): the queue, its rows, the settings column, and the batch Save runs.
//!
//! **Layout.** A 1120 × 672 card, capped 16px inside a smaller window: the title bar with the batch's summary and the
//! close box, the 3px overall bar, then the queue on the left and the 340px settings column on the right.
//!
//! **The queue is a snapshot** taken when the dialog opens ([`queue::snapshot`]); what each row shows is read live from
//! the open files, their lists and framings, and the remembered choices, so the names follow the settings as they are
//! typed. Every name is asked of `opai::export::name_for` on each render.
//!
//! **The settings column writes as it changes**, through [`settings::update_export`], except the quality: that is a
//! draft seeded from `Settings::quality` when the dialog opens, which closing discards and Save commits. The metadata
//! the files keep is not chosen here: it is the Settings dialog's, read when Save is pressed.
//!
//! **Save runs the queue** ([`run_batch`]): one file at a time, in queue order, each read at its turn (its record, its
//! list, its framing, its face choice and the processor), and written with what Save was pressed with
//! ([`Snapshot`]). Each row moves through [`Stage`]s; a failed file does not stop the batch, and Abort does. The batch's
//! state and counting rules are [`Batch`]'s.
//!
//! **Dismissal.** Escape and the close box close it while no batch runs; a press on the backdrop never does. While a
//! batch runs there is no close box, Escape is refused and the settings are unavailable: the one way out is Abort.
//!
//! **Which GPUI-Kit layer.** The surface is [`ui::modal`](crate::ui::modal), Kit's base `Dialog` controlled by the
//! shell. The boxes are [`ui::Input`] (Kit's styled `Input`), the selects [`ui::Select`] (Kit's base `Select`), the
//! switch [`ui::Switch`], the slider [`ui::Slider`], the overall bar [`ui::Progress`] and the buttons [`ui::Button`]. No
//! raw GPUI.

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::base::{Placement, Scrollbar, TooltipOverlay};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::export::{ExportFormat, FormatChoice};
use opai::{CancellationToken, Family};
use rust_i18n::t;

use super::batch::{self, Batch, Failure, Phase, Snapshot, Stage, row_fraction};
use super::choices::ExportChoices;
use super::queue::{self, RowFacts};
use super::written;
use crate::assets::icon;
use crate::autopilot::{self, Analysed};
use crate::enhancements::progress::{self, Inbox};
use crate::enhancements::{self, run, skipped};
use crate::faces;
use crate::i18n::{t_plural, t_plural_with};
use crate::images::backend::{self, ExportOutcome, ExportProgress, Keep};
use crate::images::{Files, Rendition, files, framings};
use crate::reveal::show_in_key;
use crate::settings::{self, export::ExportQualities};
use crate::theme::{ActiveAppTheme, RADIUS_LG, RADIUS_SM, TEXT_13};
use crate::ui::tooltip::{self, Align, HoverOptions, Tone};
use crate::ui::{Button, ButtonVariant, Input, Progress, Select, SelectItem, Slider, Switch, modal};

/// The card's width.
const WIDTH: Pixels = px(1120.0);
/// The card's height.
const HEIGHT: Pixels = px(672.0);
/// How far inside the window a smaller window caps the card, on each side.
const WINDOW_MARGIN: Pixels = px(16.0);
/// The settings column's width.
const COLUMN: Pixels = px(340.0);
/// The settings column's surface, the design's one between `background` and `card`, which has no token.
const COLUMN_SURFACE: u32 = 0x141417;
/// The upscaled dimensions' light grey, which has no token.
const ZINC_200: u32 = 0xe4e4e7;
/// The thumbnail's side.
const THUMBNAIL: Pixels = px(48.0);
/// What a framed thumbnail is rendered at: twice the 48px it is drawn at. An unframed one asks for the drawer's
/// rendition instead, which the drawer has usually made already.
pub const THUMBNAIL_BOUND: u32 = 96;
/// The right column's width.
const RIGHT_COLUMN: Pixels = px(190.0);
/// The reveal control's side, drawn empty until a file is written.
const REVEAL: Pixels = px(28.0);
/// The reveal control's folder.
const REVEAL_GLYPH: Pixels = px(16.0);
/// The selects' height: 36px, while the boxes are 32px.
const SELECT_HEIGHT: Pixels = px(36.0);
/// The selects' horizontal padding.
const FIELD_PADDING: Pixels = px(10.0);
/// The format select's and the quality's width.
const FORMAT_WIDTH: Pixels = px(140.0);
/// Inside a settings card: the column less its 16px padding, the card's border and its 12px padding.
const CARD_INNER: Pixels = px(340.0 - 32.0 - 2.0 - 24.0);
/// The line height of 13px text: 1.5 times it.
const LINE_13: Pixels = px(19.5);
/// The line height of 12px text.
const LINE_XS: Pixels = px(16.0);
/// The space around the arrow of every before → after pair in a row: dimensions, types and sizes.
const PAIR_GAP: Pixels = px(6.0);

/// Writes a typed affix into the remembered choices.
type Affix = fn(&mut ExportChoices, String);

fn write_prefix(choices: &mut ExportChoices, text: String) {
    choices.prefix = text;
}

fn write_suffix(choices: &mut ExportChoices, text: String) {
    choices.suffix = text;
}

/// The red of the Failed pill's text, which has no token, in sRGB.
const RED_400: u32 = 0xff6467;
/// The red of the Failed pill's fill, at 14%, which has no token.
const RED_500: u32 = 0xfb2c36;
/// The Failed pill's tooltip: 8px to the pill's left, 300px wide, white 12px text at a 1.45 line height on the danger
/// tone, left-aligned with 10px by 8px padding, and controlled, so a press of the pill leaves it up.
const FAILED_TOOLTIP: HoverOptions = HoverOptions {
    placement: Placement::Left,
    offset: px(8.0),
    max_width: None,
    tone: Tone::Danger,
    width: Some(px(300.0)),
    line_height: Some(px(12.0 * 1.45)),
    padding: Some((px(10.0), px(8.0))),
    keep_on_press: true,
    align: Align::Center,
};

/// The Warning pill's tooltip (screen 16f): the Failed tooltip's place, size and type, in the warning tone, and
/// uncontrolled, since a press of the pill copies nothing.
const WARNING_TOOLTIP: HoverOptions = HoverOptions { tone: Tone::Warning, keep_on_press: false, ..FAILED_TOOLTIP };

/// The dialog is done with.
pub struct Closed;

/// The dialog went away while its batch ran: the loop ends there.
struct Gone;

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
    /// The batch over the photographs picked when it opened, in pipeline order.
    batch: Batch,
    /// Runs the batch Save started. Dropped with the dialog, which stops the file in progress through its token.
    running: Option<Task<()>>,
    /// Draws the current export's reports at most once a frame.
    drain: Option<Task<()>>,
    /// Whether the queue keeps the row being worked on in view: set as a batch starts, and cleared by a scroll by hand.
    following: bool,
    prefix: Entity<InputState>,
    suffix: Entity<InputState>,
    /// The quality draft, seeded from `Settings::quality` when the dialog opened, and dropped with it.
    draft: ExportQualities,
    /// A slider per lossy format; the one the queue's format names is drawn.
    sliders: HashMap<ExportFormat, QualitySlider>,
    thumbnails: HashMap<PathBuf, Thumb>,
    queue_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    /// The row whose reveal control the pointer is on, which lights its folder.
    reveal_hovered: Option<usize>,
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
            // The names, the footnote and the slider follow the remembered choices and qualities, whoever writes them.
            settings::observe(cx),
            settings::observe_export(cx),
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
            let value = draft.get(format).unwrap_or(range.default);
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
            batch: Batch::new(queue),
            running: None,
            drain: None,
            following: false,
            prefix,
            suffix,
            draft,
            sliders,
            thumbnails: HashMap::new(),
            queue_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            reveal_hovered: None,
            files,
            _subscriptions: subscriptions,
        };
        dialog.request_thumbnails(cx);
        dialog
    }

    /// Asks for each row's thumbnail, a passing read as the drawer's thumbnails are, so a long queue does not evict the
    /// canvas's decode: the photograph as framed at [`THUMBNAIL_BOUND`], or, unframed, the drawer's own rendition, so
    /// the file is not decoded again for it.
    fn request_thumbnails(&mut self, cx: &mut Context<Self>) {
        for path in self.batch.queue().to_vec() {
            let Some(record) = self.files.read(cx).record(&path).cloned() else { continue };
            let Some(identity) = record.identity.clone() else {
                self.thumbnails.insert(path, Thumb::Failed);
                continue;
            };
            let crop = framings::get(&path, cx);
            let bound = if crop.is_some() { THUMBNAIL_BOUND } else { crate::drawer::THUMBNAIL_BOUND };
            let rendition = Rendition { identity, bound, crop };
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
        self.batch.queue()
    }

    /// The batch, for the tests.
    #[cfg(test)]
    pub fn batch(&self) -> &Batch {
        &self.batch
    }

    /// What each row says now, in queue order, with its place in the queue. A path whose record has gone draws no row.
    fn rows(&self, cx: &App) -> Vec<(usize, PathBuf, RowFacts)> {
        let naming = settings::export_choices(cx).naming();
        let files = self.files.read(cx);
        let lists = enhancements::enhancements(cx).read(cx);
        self.batch
            .queue()
            .iter()
            .enumerate()
            .filter_map(|(queued, path)| {
                let record = files.record(path)?;
                let framed = framings::dimensions(record, cx);
                Some((queued, path.clone(), queue::describe(record, framed, lists.get(path), &naming)))
            })
            .collect()
    }

    /// The title bar's summary of the batch, in whichever phase it is.
    #[cfg(test)]
    fn summary(&self) -> String {
        self.summary_of(&self.batch.summary())
    }

    /// [`Self::summary`] from the batch's counts already taken.
    fn summary_of(&self, summary: &batch::Summary) -> String {
        let (written, failed, remaining, warned) = (
            summary.written.to_string(),
            summary.failed.to_string(),
            summary.remaining.to_string(),
            summary.warned.to_string(),
        );
        match self.batch.phase() {
            Phase::Idle => t_plural("export.summary.ready", summary.total),
            Phase::Running => t_plural_with(
                "export.summary.running",
                summary.total,
                &[("written", &written), ("remaining", &remaining)],
            ),
            Phase::Ended if summary.failed > 0 && summary.warned > 0 => t_plural_with(
                "export.summary.endedFailedWarned",
                summary.total,
                &[("written", &written), ("failed", &failed), ("warned", &warned)],
            ),
            Phase::Ended if summary.warned > 0 => t_plural_with(
                "export.summary.endedWarned",
                summary.total,
                &[("written", &written), ("warned", &warned)],
            ),
            Phase::Ended if summary.failed > 0 => t_plural_with(
                "export.summary.endedFailed",
                summary.total,
                &[("written", &written), ("failed", &failed)],
            ),
            Phase::Ended => t_plural_with("export.summary.ended", summary.total, &[("written", &written)]),
        }
    }

    /// Whether a batch is running: the dialog is locked.
    fn is_running(&self) -> bool {
        self.batch.phase() == Phase::Running
    }

    /// Escape, the close box, Cancel or Close: the quality draft goes with the dialog. Refused while a batch runs,
    /// whatever route asks: the one way out of a running batch is Abort.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.is_running() {
            return;
        }
        cx.emit(Closed);
    }

    /// Save: commits the shown format's draft quality to the settings, snapshots what the batch is written with, and
    /// runs the queue.
    ///
    /// Only the shown format's draft is committed: a draft left on a format the user moved off was never shown as what
    /// this batch writes.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.batch.phase() != Phase::Idle {
            return;
        }
        let rows = self.rows(cx);
        if let Some(format) = queue::queue_quality(rows.iter().map(|(_, _, facts)| facts.format)) {
            let quality = self.draft.get(format);
            settings::update(cx, |settings| settings.quality.set(format, quality));
        }
        let choices = settings::export_choices(cx);
        let naming = choices.naming();
        let numbered = batch::colliding(self.batch.queue(), &naming, choices.folder.as_deref());
        let preferences = settings::get(cx);
        let snapshot = Snapshot {
            naming,
            folder: choices.folder.clone(),
            overwrite: choices.overwrite,
            qualities: preferences.quality,
            metadata: preferences.metadata,
            remove_location: preferences.remove_location,
            numbered,
        };

        let file_count = self.batch.queue().len();
        crate::events::export_started(file_count, choices.format, preferences.processor);
        // From here, `export_finished` is sent however the batch ends, even if its task is dropped before it runs.
        let finishing = Finishing::new(file_count);
        self.batch.start();
        self.following = true;
        self.running = Some(cx.spawn(async move |this, cx| run_batch(this, snapshot, finishing, cx).await));
        cx.notify();
    }

    /// Abort: stops the file in progress, or the analysis the batch waits on, and lets no further file start. The loop
    /// puts the row back to Queued after the await it is in. A face detection cannot be stopped, and is waited for.
    fn abort(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.batch.abort() {
            autopilot::autopilot(cx).update(cx, |autopilot, cx| autopilot.stop(&path, cx));
        }
        cx.notify();
    }

    /// Export again: every row Queued, nothing written, and nothing started.
    fn export_again(&mut self, cx: &mut Context<Self>) {
        if self.batch.phase() == Phase::Ended {
            self.batch.reset();
            self.reveal_hovered = None;
            cx.notify();
        }
    }

    /// Makes `path` the file being worked on, keeping it in view while the queue follows, and answers its generation.
    fn begin(&mut self, path: &Path, cx: &mut Context<Self>) -> u64 {
        let generation = self.batch.begin(path);
        if self.following {
            // Its place among the rows drawn: a path whose record has gone draws none.
            let files = self.files.read(cx);
            let index = self
                .batch
                .queue()
                .iter()
                .take_while(|queued| *queued != path)
                .filter(|queued| files.record(queued).is_some())
                .count();
            self.queue_scroll.scroll_to_item(index);
        }
        cx.notify();
        generation
    }

    /// Moves the queued `path` to `stage`.
    fn set_stage(&mut self, path: &Path, stage: Stage, cx: &mut Context<Self>) {
        self.batch.set(path, stage);
        cx.notify();
    }

    /// Fails `path` for `failure` and lets go of it.
    fn fail(&mut self, path: &Path, failure: Failure, cx: &mut Context<Self>) {
        tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), ?failure, "a file was not exported");
        self.batch.set(path, Stage::Failed(failure));
        self.batch.end_current();
        cx.notify();
    }

    /// Puts `path` back to Queued, nothing written for it, and lets go of it: what an Abort leaves.
    fn halt(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.batch.set(path, Stage::Queued);
        self.batch.end_current();
        cx.notify();
    }

    /// Draws the reports in `inbox` on the row of `generation`, at most once a frame, for as long as it is current.
    fn drain_reports(&self, generation: u64, inbox: Inbox<ExportProgress>, cx: &mut Context<Self>) -> Task<()> {
        crate::enhancements::progress::drain(inbox, cx, move |this: &mut Self, report, cx| {
            this.report(generation, report, cx);
        })
    }

    /// Moves the row of `generation` on by `report`, if it is still the one being worked on: a report that trails its
    /// own export never moves a row the batch has left.
    fn report(&mut self, generation: u64, report: ExportProgress, cx: &mut Context<Self>) {
        let Some(current) = self.batch.current_at(generation) else { return };
        let path = current.path.clone();
        let stage = match report {
            ExportProgress::Enhancing(fraction) => Stage::Enhancing(fraction),
            ExportProgress::Writing => Stage::Writing,
        };
        if *self.batch.stage(&path) != stage {
            self.set_stage(&path, stage, cx);
        }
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
    let (summary, overall, running) = {
        let dialog = dialog.read(cx);
        let counts = dialog.batch.summary();
        (dialog.summary_of(&counts), dialog.batch.fraction_of(&counts), dialog.is_running())
    };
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
        // No close box while a batch runs.
        .when(!running, |bar| {
            bar.child(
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
            )
        });

    let card = modal::surface("export", width, cx)
        .h(height)
        .child(title_bar)
        .child(
            div().flex_none().child(
                Progress::new("export-overall", overall)
                    .height(px(3.0))
                    .radius(px(0.0))
                    .debug_selector(|| "export-overall".into()),
            ),
        )
        // Not cached, for the reason the Settings dialog gives.
        .child(div().flex().flex_1().min_h_0().child(dialog.clone()));

    // Escape is refused while a batch runs; `dismiss` refuses it too, whatever route asks.
    let dismissal = if running { modal::Dismiss::None } else { modal::Dismiss::Escape(dismiss) };
    modal::overlay("export", focus, Some(title), card, dismissal, cx)
}

impl Render for ExportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows(cx);
        // The Failed pills' tooltip: one bubble the rows share, positioned against the pill it is shown for.
        let overlay = tooltip::overlay("export-tooltip", window, cx);
        div()
            .flex()
            .size_full()
            .min_h_0()
            .child(self.queue_column(&rows, &overlay, cx))
            .child(self.settings_column(&rows, cx))
            .child(overlay)
    }
}

mod exporting;
mod rows;
mod settings_column;

use exporting::{Finishing, run_batch};
#[cfg(test)]
use rows::written_bytes;

#[cfg(test)]
mod tests;
