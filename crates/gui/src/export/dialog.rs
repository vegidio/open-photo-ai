//! The export dialog (screens 17a to 17d): `gui_tauri`'s `ExportDialog.tsx`, `ExportQueue.tsx`, `ExportRow.tsx`,
//! `ExportSettingsPanel.tsx` and `features/export/batch.ts`, re-derived.
//!
//! **Layout.** A 1120 × 672 card, capped 16px inside a smaller window: the title bar with the batch's summary and the
//! close box, the 3px overall bar, then the queue on the left and the 340px settings column on the right.
//!
//! **The queue is a snapshot** taken when the dialog opens ([`queue::snapshot`]); what each row shows is read live from
//! the open files, their lists and framings, and the remembered choices, so the names follow the settings as they are
//! typed. Every name is asked of `opai::export::name_for` on each render.
//!
//! **The settings column writes as it changes**, through [`settings::update_export`], except the quality: that is a
//! draft seeded from `Settings::quality` when the dialog opens, which closing discards and Save commits.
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
/// The reveal control's folder: `size-4`.
const REVEAL_GLYPH: Pixels = px(16.0);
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

/// The red of the Failed pill's text: `text-red-400`, which has no token. Tailwind 4's oklch value, `gui_tauri`'s
/// palette, in sRGB.
const RED_400: u32 = 0xff6467;
/// The red of the Failed pill's fill, at 14%: `bg-red-500/14`, which has no token.
const RED_500: u32 = 0xfb2c36;
/// The Failed pill's tooltip: `side="left" sideOffset={8}`, `w-75 bg-red-600 px-2.5 py-2 text-left text-white
/// text-xs/[1.45]`, and controlled, so a press of the pill leaves it up.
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
/// How long the progress drain waits after drawing a report before it takes the next: one frame, as the canvas run's.
const FRAME: std::time::Duration = std::time::Duration::from_millis(16);

/// The dialog is done with.
pub struct Closed;

/// Whether the loop goes on to the next file, or stops where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Next,
    Stop,
}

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
    /// The row whose Failed reason was copied: its tooltip reads "Copied to the clipboard" until the pointer leaves.
    copied: Option<usize>,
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
            copied: None,
            reveal_hovered: None,
            files,
            _subscriptions: subscriptions,
        };
        dialog.request_thumbnails(cx);
        dialog
    }

    /// Asks for each row's thumbnail: the photograph as framed, at [`THUMBNAIL_BOUND`], a passing read as the drawer's
    /// thumbnails are, so a long queue does not evict the canvas's decode.
    fn request_thumbnails(&mut self, cx: &mut Context<Self>) {
        for path in self.batch.queue().to_vec() {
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
        self.batch.queue()
    }

    /// The batch, for the tests.
    #[cfg(test)]
    pub fn batch(&self) -> &Batch {
        &self.batch
    }

    /// What each row says now, in queue order. A path whose record has gone draws no row.
    fn rows(&self, cx: &App) -> Vec<(PathBuf, RowFacts)> {
        let naming = settings::export_choices(cx).naming();
        let files = self.files.read(cx);
        let lists = enhancements::enhancements(cx).read(cx);
        self.batch
            .queue()
            .iter()
            .filter_map(|path| {
                let record = files.record(path)?;
                let framed = framings::dimensions(record, cx);
                Some((path.clone(), queue::describe(record, framed, lists.get(path), &naming)))
            })
            .collect()
    }

    /// The title bar's summary of the batch, in whichever phase it is.
    fn summary(&self) -> String {
        let summary = self.batch.summary();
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

    /// The quality the slider shows for `format`: the draft's, or the format's published starting value.
    fn shown_quality(&self, format: ExportFormat) -> Option<u8> {
        settings::export::quality_for(&self.draft, format)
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
        if let Some((format, _)) = queue::queue_quality(rows.iter().map(|(_, facts)| facts.format)) {
            let quality = self.draft.get(format);
            settings::update(cx, |settings| settings.quality.set(format, quality));
        }
        let choices = settings::export_choices(cx);
        let snapshot = Snapshot {
            naming: choices.naming(),
            folder: choices.folder.clone(),
            overwrite: choices.overwrite,
            qualities: settings::get(cx).quality,
        };

        let file_count = self.batch.queue().len();
        crate::events::export_started(file_count, choices.format, settings::get(cx).processor);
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
            self.copied = None;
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
        tracing::warn!(path = %path.display(), ?failure, "a file was not exported");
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
        cx.spawn(async move |this, cx| {
            while inbox.wait().await {
                let Some(report) = inbox.take() else { continue };
                if this.update(cx, |this, cx| this.report(generation, report, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(FRAME).await;
            }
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
        (dialog.summary(), dialog.batch.overall_fraction(), dialog.is_running())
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

/// `export_finished`, sent when it is dropped: however the batch ends, as `gui_tauri`'s `finally` sent it. Run to the
/// end, stopped by an Abort or a failure, or dropped with its dialog's window, which cancels the batch's task where it
/// waits and runs none of what follows the wait.
struct Finishing {
    file_count: usize,
    /// The written count last read from the batch: a file written after the dialog went away is not known here.
    exported: usize,
    /// Set only when the queue was worked through.
    completed: bool,
    began: std::time::Instant,
}

impl Finishing {
    fn new(file_count: usize) -> Self {
        Self { file_count, exported: 0, completed: false, began: std::time::Instant::now() }
    }
}

impl Drop for Finishing {
    fn drop(&mut self) {
        crate::events::export_finished(self.file_count, self.exported, self.completed, self.began.elapsed());
    }
}

/// Runs the queue one file at a time, in queue order, until it ends: worked through, failed in part, or aborted.
/// Whatever ends it, the batch is Ended and nothing is current afterwards. `gui_tauri`'s `runBatch`.
///
/// `finishing` sends `export_finished` as it ends, whatever ended it: whether people wait for a batch or abort it.
/// Failed files are not counted apart: each is already a record of its own.
async fn run_batch(this: WeakEntity<ExportDialog>, snapshot: Snapshot, mut finishing: Finishing, cx: &mut AsyncApp) {
    let Ok(queue) = this.update(cx, |this, _| this.batch.queue().to_vec()) else { return };
    let mut completed = true;
    for path in queue {
        match this.update(cx, |this, _| (this.batch.is_aborted(), this.batch.summary().written)) {
            Ok((aborted, written)) => {
                finishing.exported = written;
                if aborted {
                    completed = false;
                    break;
                }
            }
            Err(_) => return,
        }
        match export_one(&this, &path, &snapshot, cx).await {
            Ok(Next::Next) => {}
            Ok(Next::Stop) => {
                completed = false;
                break;
            }
            Err(Gone) => return,
        }
    }
    let _ = this.update(cx, |this, cx| {
        finishing.exported = this.batch.summary().written;
        finishing.completed = completed;
        drop(finishing);
        this.batch.finish();
        this.drain = None;
        // This task is the one ending: let it finish rather than drop it from inside itself.
        if let Some(running) = this.running.take() {
            running.detach();
        }
        cx.notify();
    });
}

/// `this.update`, with a dialog that went away read as [`Gone`].
fn update<R>(
    this: &WeakEntity<ExportDialog>,
    cx: &mut AsyncApp,
    update: impl FnOnce(&mut ExportDialog, &mut Context<ExportDialog>) -> R,
) -> Result<R, Gone> {
    this.update(cx, update).map_err(|_| Gone)
}

/// Exports the queued `path`, moving its row through its stages, and answers whether the batch goes on.
/// `gui_tauri`'s `exportOne`, in its order:
///
/// 1. **The record.** None, or one whose bytes could not be read: Failed.
/// 2. **The processor**, the canvas run's rule: none before setup is ready, Failed.
/// 3. **Autopilot.** On, and the photograph never had a list: Analysing, joining an analysis in flight.
/// 4. **Faces.** Its list holds a face recovery whose faces are not known at its framing: Analysing while they are
///    found and recorded. The spec's rule rather than the reference's, which found them inside the chain.
/// 5. **The request**, built now from the live list, framing and choice.
/// 6. **The export**, Enhancing from 0, its reports moving the row.
///
/// Every step reads what it needs at that moment: an analysis in step 3 writes the list step 5 reads. After each await,
/// an Abort puts the row back to Queued and stops the batch.
async fn export_one(
    this: &WeakEntity<ExportDialog>,
    path: &Path,
    snapshot: &Snapshot,
    cx: &mut AsyncApp,
) -> Result<Next, Gone> {
    let record = cx.update(|cx| files::files(cx).read(cx).record(path).cloned());
    let Some(identity) = record.and_then(|record| record.identity) else {
        update(this, cx, |this, cx| this.fail(path, Failure::Unreadable, cx))?;
        return Ok(Next::Next);
    };
    let generation = update(this, cx, |this, cx| this.begin(path, cx))?;

    let Some(provider) = cx.update(|cx| run::run(cx).read(cx).provider(cx)) else {
        update(this, cx, |this, cx| this.fail(path, Failure::NotReady, cx))?;
        return Ok(Next::Next);
    };

    // 3. Autopilot, for a photograph that never had a list.
    let unanalysed =
        cx.update(|cx| settings::get(cx).autopilot && !enhancements::enhancements(cx).read(cx).has_list(path));
    if unanalysed {
        let analysing = update(this, cx, |this, cx| {
            this.set_stage(path, Stage::Analysing, cx);
            if let Some(current) = this.batch.current_at(generation) {
                current.analysing = true;
            }
            autopilot::autopilot(cx).update(cx, |autopilot, cx| autopilot.analyse_for_export(path, cx))
        })?;
        let analysed = analysing.await;
        let aborted = update(this, cx, |this, _| {
            if let Some(current) = this.batch.current_at(generation) {
                current.analysing = false;
            }
            this.batch.is_aborted()
        })?;
        if aborted {
            update(this, cx, |this, cx| this.halt(path, cx))?;
            return Ok(Next::Stop);
        }
        // A stop nobody here asked for is reported as a failed analysis rather than exported with a list it never
        // finished.
        let failure = match analysed {
            Analysed::Added => None,
            Analysed::Stopped => Some(Failure::Analysis(None)),
            Analysed::Failed(reason) => Some(Failure::Analysis(reason)),
        };
        if let Some(failure) = failure {
            update(this, cx, |this, cx| this.fail(path, failure, cx))?;
            return Ok(Next::Next);
        }
    }

    // 4. The faces a face recovery restores, where they are not known at the framing.
    let unknown_faces = cx.update(|cx| {
        let restores = enhancements::enhancements(cx)
            .read(cx)
            .get(path)
            .iter()
            .any(|enhancement| enhancement.family == Family::FaceRecovery);
        let crop = framings::get(path, cx);
        let framed = framings::identity_under(&identity, crop);
        let known = faces::faces(cx)
            .read(cx)
            .get(path)
            .is_some_and(|image| image.identity == framed && image.found.is_some());
        (restores && !known).then_some((crop, framed))
    });
    if let Some((crop, framed)) = unknown_faces {
        let detecting = update(this, cx, |this, cx| {
            this.set_stage(path, Stage::Analysing, cx);
            backend::backend(cx).detect(path.to_path_buf(), identity.clone(), crop, provider, cx)
        })?;
        match detecting.await {
            // Recorded for the face picker too; refused where the framing moved on meanwhile.
            Ok(found) => cx.update(|cx| faces::record(path, &framed, found.iter().copied().collect(), cx)),
            // The chain's own detection decides, as on the canvas: a file whose other enhancements apply is written.
            Err(reason) => {
                tracing::warn!(path = %path.display(), %reason, "the faces of an export could not be found first")
            }
        }
        // A detection cannot be stopped: an Abort during it lands here.
        if update(this, cx, |this, _| this.batch.is_aborted())? {
            update(this, cx, |this, cx| this.halt(path, cx))?;
            return Ok(Next::Stop);
        }
    }

    // 5. The request, from what the photograph has now.
    let request = cx.update(|cx| {
        let record = files::files(cx).read(cx).record(path).cloned().ok_or(Failure::Unreadable)?;
        let stack = enhancements::enhancements(cx).read(cx).get(path).to_vec();
        let choice = faces::faces(cx).read(cx).choice(path);
        batch::request(&record, &stack, framings::get(path, cx), choice, provider, snapshot)
            .map(|request| (request, stack))
    });
    // The stack is kept for what a skipped step's warning says about it: the one the request was built from.
    let (request, stack) = match request {
        Ok(request) => request,
        Err(failure) => {
            update(this, cx, |this, cx| this.fail(path, failure, cx))?;
            return Ok(Next::Next);
        }
    };

    // 6. The export, beside the canvas run.
    let exporting = update(this, cx, |this, cx| {
        let (mailbox, inbox) = progress::mailbox_of();
        let cancel = CancellationToken::new();
        if let Some(current) = this.batch.current_at(generation) {
            current.cancel = Some(cancel.clone());
        }
        this.set_stage(path, Stage::Enhancing(0.0), cx);
        this.drain = Some(this.drain_reports(generation, inbox, cx));
        backend::backend(cx).export(request, mailbox, cancel, cx)
    })?;
    let outcome = exporting.await;

    update(this, cx, |this, cx| {
        // Before the row is written, so a report still on its way for this export cannot take a Done back.
        this.drain = None;
        this.batch.end_current();
        let aborted = this.batch.is_aborted();
        let (stage, next) = match outcome {
            // Done even after an Abort: a stop that arrived once the file was being written let the write finish.
            ExportOutcome::Exported { path, bytes, tiles } => {
                // Recorded under the path written, the numbered name where one was taken: the only files the row's
                // reveal control may show.
                written::keep(path.clone(), cx);
                // Written with a warning where a step was skipped, saying what the list says about the first of them.
                let skipped = skipped::first_skipped(&tiles).and_then(|index| stack.get(index));
                match skipped {
                    Some(enhancement) => {
                        let message = skipped::message(enhancement);
                        (Stage::Warning { path, bytes, message }, Next::Next)
                    }
                    None => (Stage::Done { path, bytes }, Next::Next),
                }
            }
            // Only Abort stops an export, and the stopped file wrote nothing.
            ExportOutcome::Stopped => (Stage::Queued, Next::Stop),
            ExportOutcome::Failed(failure) => {
                tracing::warn!(path = %path.display(), ?failure, "a file was not exported");
                (Stage::Failed(failure), Next::Next)
            }
        };
        this.set_stage(path, stage, cx);
        if aborted { Next::Stop } else { next }
    })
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
            .child(self.settings_column(&rows, window, cx))
            .child(overlay)
    }
}

impl ExportDialog {
    /// The left column: the header and the scrolled list of rows.
    fn queue_column(
        &self,
        rows: &[(PathBuf, RowFacts)],
        overlay: &Entity<TooltipOverlay>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                    .child(t!("export.queue.title", count = self.batch.queue().len()).to_string()),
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
            // A scroll by hand leaves the list where it was put until the next run. The wheel covers touchpads; the
            // list takes no keyboard focus, so the reference's scroll keys have nothing to port.
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, _| this.following = false))
            .flex()
            .flex_col()
            .size_full()
            .gap(px(6.0))
            .children(rows.iter().enumerate().map(|(index, (path, facts))| self.row(index, path, facts, overlay, cx)));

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
                div().relative().flex_1().min_h_0().child(list).child(
                    div()
                        .absolute()
                        .inset_0()
                        // A press on the scrollbar's strip, seen before the scrollbar takes it: a grab by hand.
                        .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                            if event.position.x >= this.queue_scroll.bounds().right() - Scrollbar::width() {
                                this.following = false;
                            }
                        }))
                        .child(Scrollbar::vertical(&self.queue_scroll)),
                ),
            )
    }

    /// One queued file: its thumbnail, the name it will be written under, its dimensions before and after, its types,
    /// its stage, its size and the size written, and the reveal control once it is written.
    fn row(
        &self,
        index: usize,
        path: &Path,
        facts: &RowFacts,
        overlay: &Entity<TooltipOverlay>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let theme = cx.theme();
        let app = cx.app_theme();
        let stage = self.batch.stage(path);
        let current = self.batch.current().is_some_and(|current| current.path == path);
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
            .gap(PAIR_GAP)
            .text_xs()
            .line_height(LINE_XS)
            .text_color(dim)
            .when_some(facts.dimensions.clone(), |info, (framed, output)| {
                info.child(framed)
                    .child(arrow())
                    .child(div().text_color(rgb(ZINC_200)).child(output))
                    .child(div().text_color(input).child("·"))
            })
            .child(facts.types.0.clone())
            .child(arrow())
            .child(div().text_color(rgb(ZINC_200)).child(facts.types.1.clone()));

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
            .child(stage_pill(index, stage, overlay, &this, cx))
            .child(
                div()
                    .debug_selector(move || format!("export-row-size-{index}"))
                    .flex()
                    .items_center()
                    .gap(PAIR_GAP)
                    .text_xs()
                    .line_height(LINE_XS)
                    .text_color(dim)
                    .child(facts.size.clone())
                    // The size written, after the source's: a Failed or stopped row shows the source's alone.
                    .when_some(written_bytes(stage), |line, bytes| {
                        line.child(arrow()).child(
                            div()
                                .debug_selector(move || format!("export-row-written-{index}"))
                                .text_color(rgb(ZINC_200))
                                .child(queue::format_size(bytes)),
                        )
                    }),
            );
        let reveal = match stage.written() {
            Some((path, _)) => reveal_button(index, path.to_path_buf(), self.reveal_hovered == Some(index), &this, cx)
                .into_any_element(),
            // The control's place, empty until a file is written.
            _ => div().flex_none().size(REVEAL).into_any_element(),
        };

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
            .when(current, |row| row.bg(app.surface_thumbnail))
            .child(div().flex().items_center().gap_3().child(thumbnail).child(text).child(right).child(reveal))
            // Only the row being worked on has a bar of its own.
            .when(current, |row| {
                row.child(
                    Progress::new(("export-row-bar", index), row_fraction(stage))
                        .height(px(2.0))
                        .radius(px(0.0))
                        .debug_selector(move || format!("export-row-bar-{index}")),
                )
            })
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
        let running = self.is_running();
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
                            .disabled(running)
                            .field()
                            .label(t!("export.settings.filename.prefix").to_string()),
                    ),
                )
                .child(
                    div().flex_1().min_w_0().debug_selector(|| "export-suffix".into()).child(
                        Input::new("export-suffix", &self.suffix)
                            .disabled(running)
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
            .disabled(running)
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
                    .debug_selector(|| "export-overwrite-row".into())
                    .mt(px(2.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .when(!running, |row| {
                        row.on_click(move |_, _, cx| {
                            settings::update_export(cx, |choices| choices.overwrite = !overwrite)
                        })
                    })
                    .child(
                        div()
                            .text_size(TEXT_13)
                            .line_height(LINE_13)
                            .child(t!("export.settings.filename.allowOverwrite").to_string()),
                    )
                    .child(
                        div().debug_selector(|| "export-overwrite".into()).child(
                            Switch::new("export-overwrite")
                                .disabled(running)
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
            .disabled(running)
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
                                        .disabled(running)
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
            .debug_selector(|| "export-format-card".into())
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

        // Each footer button: its id, its label, whether it is the secondary one, whether it is unavailable, and what
        // it does.
        let button = |id: &'static str,
                      label: String,
                      secondary: bool,
                      disabled: bool,
                      act: fn(&mut Self, &mut Context<Self>)| {
            let this = this.clone();
            div().flex_1().debug_selector(move || id.into()).child(
                Button::new(id)
                    .when(secondary, |button| button.variant(ButtonVariant::Secondary))
                    .disabled(disabled)
                    .h_9()
                    .w_full()
                    .label(label)
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, act);
                    }),
            )
        };
        let (left, right) = match self.batch.phase() {
            Phase::Idle => (
                button("export-cancel", t!("common.cancel").to_string(), true, false, Self::dismiss),
                button("export-save", t!("common.save").to_string(), false, false, Self::save),
            ),
            Phase::Running => (
                button("export-abort", t!("export.settings.abort").to_string(), true, false, Self::abort),
                button("export-save", t!("common.save").to_string(), false, true, Self::save),
            ),
            Phase::Ended => (
                button("export-close-button", t!("common.close").to_string(), true, false, Self::dismiss),
                button("export-again", t!("export.settings.exportAgain").to_string(), true, false, Self::export_again),
            ),
        };
        let footer = div().flex().flex_none().gap(px(10.0)).child(left).child(right);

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

/// The bytes a Done or Warning row wrote, which its size line shows after the source's.
fn written_bytes(stage: &Stage) -> Option<u64> {
    stage.written().map(|(_, bytes)| bytes)
}

/// A row's stage, as a pill: Queued on `secondary`, the three in progress on `primary` at 14%, Done on `success-bright`
/// at 12%, and Failed in red with its icon, which explains itself ([`failed_pill`]).
fn stage_pill(
    index: usize,
    stage: &Stage,
    overlay: &Entity<TooltipOverlay>,
    this: &WeakEntity<ExportDialog>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let app = cx.app_theme();
    let (key, background, color) = match stage {
        Stage::Queued => ("export.queue.queued", theme.secondary, app.foreground_dim),
        Stage::Analysing => ("export.queue.analysing", theme.primary.opacity(0.14), theme.primary),
        Stage::Enhancing(_) => ("export.queue.enhancing", theme.primary.opacity(0.14), theme.primary),
        Stage::Writing => ("export.queue.writing", theme.primary.opacity(0.14), theme.primary),
        Stage::Done { .. } => ("export.queue.done", app.success_bright.opacity(0.12), app.success_bright),
        Stage::Warning { message, .. } => return warning_pill(index, message, overlay, cx),
        Stage::Failed(failure) => return failed_pill(index, failure, overlay, this),
    };
    pill(index).bg(background).text_color(color).child(t!(key).to_string()).into_any_element()
}

/// What every stage's pill shares: `flex h-5 items-center rounded-full px-2 text-xs`.
fn pill(index: usize) -> Stateful<Div> {
    div()
        .id(("export-stage", index))
        .debug_selector(move || format!("export-stage-{index}"))
        .flex()
        .items_center()
        .gap(px(5.0))
        .h_5()
        .px_2()
        .rounded_full()
        .text_xs()
        .line_height(LINE_XS)
}

/// The Warning pill of screen 16f: `warning` text on `warning` at 14%, with Lucide's `triangle-alert`. Hovering it
/// shows `message`, what the enhancement list says about the first skipped enhancement, in a yellow tooltip to its
/// left. Unlike the Failed pill, a click copies nothing.
fn warning_pill(index: usize, message: &str, overlay: &Entity<TooltipOverlay>, cx: &App) -> AnyElement {
    let yellow = cx.theme().warning;
    let pill = pill(index)
        .cursor_default()
        .bg(yellow.opacity(0.14))
        .text_color(yellow)
        .child(Icon::default().path("icons/triangle-alert.svg").size(px(12.0)).text_color(yellow))
        .child(t!("export.queue.warning").to_string());
    tooltip::hover_with(pill, message.to_string().into(), overlay, WARNING_TOOLTIP).into_any_element()
}

/// The Failed pill, `gui_tauri`'s `FailedPill`: red-500 at 14%, 24% under the pointer, with red-400 text and its icon.
///
/// Hovering it shows [`batch::describe`]'s reason in a red tooltip to its left; clicking it copies that reason to the
/// clipboard, and the tooltip then reads "Copied to the clipboard" until the pointer leaves. A second hover reads the
/// reason again. The reference also opens it on keyboard focus, which the queue does not take here, so hover and click
/// are the only routes.
fn failed_pill(
    index: usize,
    failure: &Failure,
    overlay: &Entity<TooltipOverlay>,
    this: &WeakEntity<ExportDialog>,
) -> AnyElement {
    let (red, text) = (Hsla::from(rgb(RED_500)), Hsla::from(rgb(RED_400)));
    let anchor = tooltip::Anchor::default();
    let pill = pill(index)
        .cursor_pointer()
        .bg(red.opacity(0.14))
        .hover(move |pill| pill.bg(red.opacity(0.24)))
        .text_color(text)
        .child(Icon::default().path("icons/circle-alert.svg").size(px(12.0)).text_color(text))
        .child(t!("export.queue.failed").to_string())
        .on_click({
            let (failure, overlay, anchor, this) = (failure.clone(), overlay.clone(), anchor.clone(), this.clone());
            move |_, window, cx| {
                // Composed as the bubble's is, so what is copied is what was read.
                cx.write_to_clipboard(ClipboardItem::new_string(batch::describe(&failure)));
                let _ = this.update(cx, |dialog, cx| {
                    dialog.copied = Some(index);
                    cx.notify();
                });
                let copied = t!("export.queue.copied").to_string().into();
                tooltip::show(&overlay, &anchor, copied, FAILED_TOOLTIP, window, cx);
            }
        });

    let this = this.clone();
    tooltip::hover_anchored(
        pill,
        batch::describe(failure).into(),
        overlay,
        FAILED_TOOLTIP,
        anchor,
        move |entered, _, cx| {
            if !entered {
                let _ = this.update(cx, |dialog, cx| {
                    if dialog.copied == Some(index) {
                        dialog.copied = None;
                        cx.notify();
                    }
                });
            }
        },
    )
    .into_any_element()
}

/// A Done row's reveal control, `gui_tauri`'s `RevealButton`: `size-7 rounded-md` on `secondary` with a
/// `muted-foreground` folder, `input` and `foreground` under the pointer, named as the drawer's menu names the same
/// act. Shows `path`, the file written, selected in the file manager, or the notice where it cannot.
fn reveal_button(
    index: usize,
    path: PathBuf,
    hovered: bool,
    this: &WeakEntity<ExportDialog>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let glyph = if hovered { theme.foreground } else { theme.muted_foreground };
    let this = this.clone();

    div()
        .id(("export-reveal-slot", index))
        .debug_selector(move || format!("export-reveal-{index}"))
        .flex_none()
        .size(REVEAL)
        // The folder lights with the fill, which the button changes on its own.
        .on_hover(move |hovered, _, cx| {
            let _ = this.update(cx, |dialog, cx| {
                let hovered = hovered.then_some(index);
                if dialog.reveal_hovered != hovered {
                    dialog.reveal_hovered = hovered;
                    cx.notify();
                }
            });
        })
        .child(
            Button::new(("export-reveal", index))
                .variant(ButtonVariant::Secondary)
                .hover_bg(theme.input)
                .w(REVEAL)
                .h(REVEAL)
                .px_0()
                .accessibility_label(t!(show_in_key()).to_string())
                .icon(Icon::default().path(icon::FOLDER).size(REVEAL_GLYPH).text_color(glyph))
                .on_click(move |_, window, cx| written::reveal(&path, window, cx)),
        )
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
    use gpui_kit::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
    use opai::export::{ExportFormat, FormatChoice};

    use super::{ExportDialog, THUMBNAIL_BOUND};
    use crate::export::batch::{Failure, Phase, Stage};
    use crate::images::backend::scripted::Scripted;
    use crate::images::backend::{ExportOutcome, ExportProgress, Keep};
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

    // ── The batch ───────────────────────────────────────────────────────────────────────────────────────────────────

    /// [`frame`] with Autopilot off, so a file is exported with the list it has.
    fn manual<'a>(paths: &[&str], cx: &'a mut TestAppContext) -> (Scripted, &'a mut VisualTestContext) {
        let (scripted, cx) = frame(paths, cx);
        cx.update(|_, cx| settings::update(cx, |settings| settings.autopilot = false));
        cx.run_until_parked();
        (scripted, cx)
    }

    fn stages(cx: &mut VisualTestContext) -> Vec<Stage> {
        let dialog = dialog(cx);
        cx.update(|_, cx| {
            let batch = dialog.read(cx).batch();
            batch.queue().iter().map(|path| batch.stage(path).clone()).collect()
        })
    }

    fn phase(cx: &mut VisualTestContext) -> Phase {
        let dialog = dialog(cx);
        cx.update(|_, cx| dialog.read(cx).batch().phase())
    }

    fn exported(name: &str) -> ExportOutcome {
        ExportOutcome::Exported { path: PathBuf::from(format!("/out/{name}")), bytes: 2048, tiles: Vec::new() }
    }

    fn done(name: &str) -> Stage {
        Stage::Done { path: PathBuf::from(format!("/out/{name}")), bytes: 2048 }
    }

    /// Answers the export asked for last with `outcome`, and lets the loop move on.
    fn answer(scripted: &Scripted, outcome: ExportOutcome, cx: &mut VisualTestContext) {
        scripted.answer_export(outcome);
        cx.run_until_parked();
    }

    /// Reports `report` from the export asked for last and draws it, a frame later.
    fn report(scripted: &Scripted, report: ExportProgress, cx: &mut VisualTestContext) {
        scripted.report_export(report);
        cx.executor().advance_clock(super::FRAME);
        cx.run_until_parked();
    }

    fn asked_paths(scripted: &Scripted) -> Vec<PathBuf> {
        scripted.state().exports.borrow().iter().map(|asked| asked.request.path.clone()).collect()
    }

    fn add(path: &str, family: opai::Family, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            let entry = crate::enhancements::new_enhancement(
                family,
                &crate::images::test_record(path, 1000, 800),
                &settings::Settings::default(),
            )
            .unwrap();
            crate::enhancements::update(cx, |list| list.add(Path::new(path), entry).unwrap());
        });
        cx.run_until_parked();
    }

    const FOUR: [&str; 4] = ["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg"];

    // 3.1

    #[gpui::test]
    fn save_at_a_webp_draft_of_seventy_commits_it_and_writes_at_seventy(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into()));
        open(cx);
        let dialog = dialog(cx);
        cx.update(|_, cx| dialog.update(cx, |dialog, _| dialog.draft.set(ExportFormat::Webp, Some(70))));

        press("export-save", cx);

        assert_eq!(cx.update(|_, cx| settings::get(cx).quality.get(ExportFormat::Webp)), Some(70));
        scripted.last_export(|asked| {
            assert_eq!(asked.request.quality, Some(70.0));
            assert_eq!(asked.request.format, ExportFormat::Webp);
            assert_eq!(asked.request.destination, Path::new("/p/a.webp"));
        });
    }

    #[gpui::test]
    fn four_files_are_exported_one_at_a_time_in_queue_order(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR, cx);
        open(cx);
        press("export-save", cx);

        assert_eq!(phase(cx), Phase::Running);
        assert_eq!(asked_paths(&scripted), [PathBuf::from(FOUR[0])], "more than one file was asked for at once");
        assert_eq!(stages(cx), [Stage::Enhancing(0.0), Stage::Queued, Stage::Queued, Stage::Queued]);

        for (index, name) in ["a.png", "b.png", "c.png", "d.png"].into_iter().enumerate() {
            assert_eq!(scripted.export_count(), index + 1);
            answer(&scripted, exported(name), cx);
        }

        assert_eq!(asked_paths(&scripted), FOUR.map(PathBuf::from));
        assert_eq!(stages(cx), [done("a.png"), done("b.png"), done("c.png"), done("d.png")]);
        assert_eq!(phase(cx), Phase::Ended);
        let dialog = dialog(cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).batch().overall_fraction()), 1.0);
    }

    #[gpui::test]
    fn a_failed_second_file_reads_failed_and_the_third_still_runs(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..3], cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);

        let failure = Failure::Write { destination: "/p/b.png".into(), message: "denied".into() };
        answer(&scripted, ExportOutcome::Failed(failure.clone()), cx);

        assert_eq!(stages(cx)[1], Stage::Failed(failure));
        assert_eq!(scripted.export_count(), 3, "the third file did not run after a failure");
        assert_eq!(stages(cx)[2], Stage::Enhancing(0.0));
    }

    #[gpui::test]
    fn reports_move_the_current_row_and_a_trailing_one_moves_nothing(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..2], cx);
        open(cx);
        press("export-save", cx);

        report(&scripted, ExportProgress::Enhancing(0.4), cx);
        assert_eq!(stages(cx)[0], Stage::Enhancing(0.4));
        report(&scripted, ExportProgress::Writing, cx);
        assert_eq!(stages(cx)[0], Stage::Writing);

        let first = scripted.state().exports.borrow()[0].reports.clone();
        answer(&scripted, exported("a.png"), cx);
        first.post(&ExportProgress::Enhancing(0.9));
        cx.executor().advance_clock(super::FRAME);
        cx.run_until_parked();

        assert_eq!(stages(cx), [done("a.png"), Stage::Enhancing(0.0)], "a trailing report moved a row");
    }

    #[gpui::test]
    fn an_unknown_face_recovery_reads_analysing_until_its_faces_are_found_and_recorded(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;

        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        add("/p/a.jpg", opai::Family::FaceRecovery, cx);
        open(cx);
        press("export-save", cx);

        assert_eq!(stages(cx), [Stage::Analysing]);
        assert_eq!(scripted.export_count(), 0, "the export started before its faces were found");
        assert_eq!(scripted.detection_count(), 1);

        let found = vec![face(10.0, 10.0, 50.0)];
        scripted.answer_detection(Ok(found.clone()));
        cx.run_until_parked();

        assert_eq!(stages(cx), [Stage::Enhancing(0.0)]);
        assert_eq!(scripted.export_count(), 1);
        let recorded = cx.update(|_, cx| {
            crate::faces::faces(cx)
                .read(cx)
                .get(Path::new("/p/a.jpg"))
                .and_then(|image| image.found.clone())
        });
        assert_eq!(recorded, Some(found), "the faces found were not recorded for the picker");
    }

    #[gpui::test]
    fn autopilot_on_with_no_list_reads_analysing_then_exports_the_list_it_wrote(cx: &mut TestAppContext) {
        let (scripted, cx) = frame(&["/p/a.jpg", "/p/b.jpg"], cx);
        // The trigger's own analysis of the current photograph answered nothing; B was never analysed.
        scripted.hold_suggestions();
        open(cx);
        let before = scripted.suggest_count();
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);

        assert_eq!(stages(cx)[1], Stage::Analysing);
        assert_eq!(scripted.suggest_count(), before + 1, "B's analysis was not asked for");
        assert_eq!(scripted.export_count(), 1, "B was exported before it was analysed");

        scripted.answer_suggest(crate::images::backend::scripted::suggests([opai::Suggestion::Denoise]));
        cx.run_until_parked();

        assert_eq!(stages(cx)[1], Stage::Enhancing(0.0));
        scripted.last_export(|asked| {
            assert_eq!(asked.request.path, Path::new("/p/b.jpg"));
            assert_eq!(asked.request.operations.len(), 1, "the list the analysis wrote was not exported");
        });
    }

    #[gpui::test]
    fn an_export_never_stops_the_canvas_run(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        add("/p/a.jpg", opai::Family::Upscale, cx);
        assert_eq!(scripted.run_count(), 1);
        open(cx);

        press("export-save", cx);
        report(&scripted, ExportProgress::Enhancing(0.5), cx);
        answer(&scripted, exported("a.png"), cx);

        assert_eq!(scripted.run_count(), 1, "the export asked for a canvas run");
        assert!(!scripted.state().runs.borrow()[0].cancel.is_cancelled(), "the export stopped the canvas run");
        let chip = cx.update(|_, cx| crate::enhancements::run::run(cx).read(cx).indicator());
        assert_eq!(chip, Some(crate::enhancements::progress::Indicator::WAITING), "the export moved the chip");
    }

    // 3.2

    #[gpui::test]
    fn the_title_counts_written_and_remaining_mid_batch_and_failures_once_ended(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR, cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);

        assert_eq!(summary(cx), "1 of 4 written · 2 remaining");

        answer(&scripted, ExportOutcome::Failed(Failure::Enhance("boom".into())), cx);
        answer(&scripted, exported("c.png"), cx);
        answer(&scripted, exported("d.png"), cx);

        assert_eq!(summary(cx), "3 of 4 written, 1 failed");
    }

    // ── A file written with a skipped enhancement (screen 16f) ──────────────────────────────────────────────────────

    const ALL_KEPT: Option<opai::TileCount> = Some(opai::TileCount { run: 6, kept: 6 });

    fn exported_with(name: &str, tiles: Vec<Option<opai::TileCount>>) -> ExportOutcome {
        ExportOutcome::Exported { path: PathBuf::from(format!("/out/{name}")), bytes: 2048, tiles }
    }

    fn list(path: &str, cx: &mut VisualTestContext) -> Vec<crate::enhancements::Enhancement> {
        cx.update(|_, cx| crate::enhancements::enhancements(cx).read(cx).get(Path::new(path)).to_vec())
    }

    #[gpui::test]
    fn a_file_whose_step_was_skipped_ends_on_warning_and_counts_as_written(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR, cx);
        // Every file runs the same chain, so the queue keeps the drawer's order.
        for path in FOUR {
            add(path, opai::Family::Denoise, cx);
        }
        open(cx);
        press("export-save", cx);

        answer(&scripted, exported("a.png"), cx);
        answer(&scripted, exported_with("b.png", vec![ALL_KEPT]), cx);
        answer(&scripted, exported("c.png"), cx);
        answer(&scripted, exported("d.png"), cx);

        let stages = stages(cx);
        assert!(
            matches!(&stages[1], Stage::Warning { path, bytes: 2048, .. } if path == Path::new("/out/b.png")),
            "{stages:?}"
        );
        assert_eq!([&stages[0], &stages[2], &stages[3]], [&done("a.png"), &done("c.png"), &done("d.png")]);
        assert_eq!(summary(cx), "4 of 4 written, 1 with a warning");
        let dialog = dialog(cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).batch().overall_fraction()), 1.0);
    }

    #[gpui::test]
    fn the_title_counts_a_failure_and_a_warning_together(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR, cx);
        // Every file runs the same chain, so the queue keeps the drawer's order.
        for path in FOUR {
            add(path, opai::Family::Denoise, cx);
        }
        open(cx);
        press("export-save", cx);

        answer(&scripted, exported("a.png"), cx);
        answer(&scripted, ExportOutcome::Failed(Failure::Enhance("boom".into())), cx);
        answer(&scripted, exported_with("c.png", vec![ALL_KEPT]), cx);
        answer(&scripted, exported("d.png"), cx);

        assert_eq!(summary(cx), "3 of 4 written, 1 failed, 1 with a warning");
    }

    #[gpui::test]
    fn a_step_that_kept_only_some_tiles_ends_on_done(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        add("/p/a.jpg", opai::Family::Denoise, cx);
        open(cx);
        press("export-save", cx);

        answer(&scripted, exported_with("a.png", vec![Some(opai::TileCount { run: 6, kept: 5 })]), cx);

        assert_eq!(stages(cx), [done("a.png")]);
        assert_eq!(summary(cx), "1 of 1 written");
    }

    #[gpui::test]
    fn hovering_a_warning_shows_the_lists_message_to_the_left_and_a_click_copies_nothing(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        add("/p/a.jpg", opai::Family::Denoise, cx);
        add("/p/a.jpg", opai::Family::Upscale, cx);
        let stack = list("/p/a.jpg", cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported_with("a.png", vec![ALL_KEPT, None]), cx);

        // The sidebar's message for the same enhancement.
        let message = crate::enhancements::skipped::message(&stack[0]);
        assert!(!bubble(&message, cx), "the message shows before a hover");
        hover("export-stage-0", cx);
        assert!(bubble(&message, cx), "the hover did not show the list's message");
        let (tooltip, pill) = (cx.debug_bounds("tooltip").unwrap(), cx.debug_bounds("export-stage-0").unwrap());
        assert!((tooltip.right() - (pill.left() - px(8.0))).abs() <= px(0.5), "{tooltip:?} beside {pill:?}");

        let before = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        press("export-stage-0", cx);
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
            before,
            "a click copied"
        );
        let dialog = dialog(cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).copied), None);
    }

    #[test]
    fn the_warning_tooltip_is_the_failed_ones_size_in_the_warning_tone_and_uncontrolled() {
        assert_eq!(super::WARNING_TOOLTIP.tone, crate::ui::tooltip::Tone::Warning);
        assert_eq!(super::WARNING_TOOLTIP.width, Some(px(300.0)));
        assert_eq!(super::WARNING_TOOLTIP.placement, super::FAILED_TOOLTIP.placement);
        const { assert!(!super::WARNING_TOOLTIP.keep_on_press, "a press of the Warning pill keeps its bubble up") };
    }

    #[gpui::test]
    fn with_two_steps_skipped_the_tooltip_shows_the_first_ones_message_only(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        add("/p/a.jpg", opai::Family::Denoise, cx);
        add("/p/a.jpg", opai::Family::Sharpen, cx);
        let stack = list("/p/a.jpg", cx);
        assert_eq!(
            stack.iter().map(|e| e.family).collect::<Vec<_>>(),
            [opai::Family::Denoise, opai::Family::Sharpen]
        );
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported_with("a.png", vec![ALL_KEPT, ALL_KEPT]), cx);

        hover("export-stage-0", cx);

        let (first, second) = (
            crate::enhancements::skipped::message(&stack[0]),
            crate::enhancements::skipped::message(&stack[1]),
        );
        assert!(bubble(&first, cx), "the first skipped step's message is not shown");
        assert!(!bubble(&second, cx), "the second skipped step's message is shown");
    }

    #[gpui::test]
    fn the_title_reads_written_alone_when_nothing_failed(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);

        assert_eq!(summary(cx), "1 of 1 written");
    }

    #[gpui::test]
    fn only_the_current_row_draws_a_bar(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR, cx);
        open(cx);
        assert!(cx.debug_bounds("export-row-bar-0").is_none(), "an idle row draws a bar");
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        report(&scripted, ExportProgress::Enhancing(0.5), cx);

        let bars: Vec<bool> = (0..4)
            .map(|index| cx.debug_bounds(Box::leak(format!("export-row-bar-{index}").into_boxed_str())).is_some())
            .collect();
        assert_eq!(bars, [false, true, false, false]);
        assert_eq!(cx.debug_bounds("export-row-bar-1").unwrap().size.height, px(2.0));
        let indicator = cx.debug_bounds("export-row-bar-1-indicator").expect("the bar's fill is drawn");
        let track = cx.debug_bounds("export-row-bar-1").unwrap();
        assert!(
            (indicator.size.width / track.size.width - 0.5).abs() < 0.01,
            "the bar is not at the chain's half"
        );
        let overall = cx.debug_bounds("export-overall-indicator").expect("the overall fill is drawn");
        let whole = cx.debug_bounds("export-overall").unwrap();
        assert!((overall.size.width / whole.size.width - 0.375).abs() < 0.01, "the overall bar is not at 3/8");
    }

    fn row_bounds(index: usize, cx: &mut VisualTestContext) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        cx.debug_bounds(Box::leak(format!("export-row-{index}").into_boxed_str()))
            .expect("the row is drawn")
    }

    #[gpui::test]
    fn the_queue_follows_the_current_row_until_it_is_scrolled_by_hand(cx: &mut TestAppContext) {
        let paths: Vec<String> = (0..14).map(|index| format!("/p/f{index:02}.jpg")).collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let (scripted, cx) = manual(&paths, cx);
        open(cx);
        let list = cx.debug_bounds("export-queue").expect("the queue is drawn");
        assert!(row_bounds(12, cx).bottom() > list.bottom(), "the queue is not long enough to scroll");

        press("export-save", cx);
        for index in 0..12 {
            answer(&scripted, exported(&format!("f{index:02}.png")), cx);
        }
        // Drawn once more, so the scroll asked for lands.
        cx.run_until_parked();
        let current = row_bounds(12, cx);
        assert!(
            current.bottom() <= list.bottom() + px(1.0) && current.top() >= list.top() - px(1.0),
            "the current row below the fold was not brought into view: {current:?} in {list:?}"
        );

        // A wheel over the list stops the following.
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: list.center(),
            delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(400.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        let dialog = dialog(cx);
        assert!(!cx.update(|_, cx| dialog.read(cx).following), "a wheel did not stop the following");
        let after_wheel = row_bounds(0, cx).top();
        answer(&scripted, exported("f12.png"), cx);
        cx.run_until_parked();
        assert_eq!(row_bounds(0, cx).top(), after_wheel, "the queue followed after a wheel");
    }

    // 3.3

    #[gpui::test]
    fn escape_and_the_close_box_are_refused_while_running(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..2], cx);
        open(cx);
        press("export-save", cx);
        assert!(cx.debug_bounds("export-close").is_none(), "the close box is drawn while running");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(up(cx), "Escape closed a running batch");
        let dialog = dialog(cx);
        cx.update(|_, cx| dialog.update(cx, |dialog, cx| dialog.dismiss(cx)));
        cx.run_until_parked();
        assert!(up(cx), "dismiss closed a running batch");
        assert_eq!(phase(cx), Phase::Running);

        answer(&scripted, exported("a.png"), cx);
        assert_eq!(scripted.export_count(), 2, "the batch stopped going");
    }

    #[gpui::test]
    fn the_settings_are_unavailable_while_running(cx: &mut TestAppContext) {
        let (_, cx) = manual(&FOUR[..1], cx);
        cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into()));
        open(cx);
        press("export-save", cx);
        let before = choices(cx);
        let dialog = dialog(cx);
        let quality = cx.update(|_, cx| dialog.read(cx).shown_quality(ExportFormat::Webp));

        press("export-overwrite", cx);
        press("export-overwrite-row", cx);
        press("export-suffix", cx);
        cx.simulate_input("-x");
        press("export-format-trigger", cx);
        assert!(cx.debug_bounds("export-format-item-0").is_none(), "the format select opened");
        press("export-location-trigger", cx);
        assert!(cx.debug_bounds("export-location-item-0").is_none(), "the location select opened");
        let slider = cx.debug_bounds("export-quality").expect("the slider is drawn");
        cx.simulate_click(point(slider.right() - px(24.0 + 10.0 + 100.0), slider.center().y), Modifiers::default());
        cx.run_until_parked();

        assert_eq!(choices(cx), before, "a setting changed while running");
        assert_eq!(
            cx.update(|_, cx| dialog.read(cx).shown_quality(ExportFormat::Webp)),
            quality,
            "the slider moved"
        );
    }

    #[gpui::test]
    fn the_footer_reads_abort_and_a_disabled_save_while_running_and_close_and_export_again_once_ended(
        cx: &mut TestAppContext,
    ) {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        open(cx);
        press("export-save", cx);
        assert!(cx.debug_bounds("export-abort").is_some() && cx.debug_bounds("export-cancel").is_none());

        // The disabled Save does nothing: no second batch.
        press("export-save", cx);
        assert_eq!(scripted.export_count(), 1);

        answer(&scripted, exported("a.png"), cx);
        assert!(cx.debug_bounds("export-close-button").is_some() && cx.debug_bounds("export-again").is_some());
        assert!(cx.debug_bounds("export-save").is_none() && cx.debug_bounds("export-abort").is_none());
        assert!(cx.debug_bounds("export-close").is_some(), "the close box is not back once ended");

        press("export-close-button", cx);
        assert!(!up(cx), "Close left the dialog up");
    }

    #[gpui::test]
    fn abort_while_the_third_of_five_is_enhancing_leaves_two_done_and_three_queued(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg", "/p/e.jpg"], cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        answer(&scripted, exported("b.png"), cx);
        report(&scripted, ExportProgress::Enhancing(0.3), cx);

        press("export-abort", cx);
        assert!(scripted.last_export(|asked| asked.cancel.is_cancelled()), "Abort did not stop the third");
        // The native export answers a stop once its token is cancelled.
        answer(&scripted, ExportOutcome::Stopped, cx);

        assert_eq!(stages(cx), [done("a.png"), done("b.png"), Stage::Queued, Stage::Queued, Stage::Queued]);
        assert_eq!(scripted.export_count(), 3, "a file after the aborted one was asked for");
        assert_eq!(phase(cx), Phase::Ended);
        assert_eq!(summary(cx), "2 of 5 written");
    }

    #[gpui::test]
    fn an_aborted_export_sends_five_files_two_exported_and_not_run_to_the_end(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg", "/p/e.jpg"], cx);
        open(cx);
        let recording = crate::test_log::Recording::start();
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        answer(&scripted, exported("b.png"), cx);
        press("export-abort", cx);
        answer(&scripted, ExportOutcome::Stopped, cx);

        let seen = recording.recorded();
        assert_eq!(seen.sent_names(), ["export_started", "export_finished"]);
        let started = &seen.sent("export_started")[0];
        assert_eq!((started.field("file_count"), started.field("processor")), (Some("5"), Some("auto")));
        let expected = cx.update(|_, cx| settings::export_choices(cx).format);
        assert_eq!(started.field("format"), Some(expected.to_string().as_str()));
        let finished = &seen.sent("export_finished")[0];
        assert_eq!(
            (finished.field("file_count"), finished.field("exported"), finished.field("completed")),
            (Some("5"), Some("2"), Some("false"))
        );
        assert!(finished.field("duration_ms").is_some());
    }

    #[gpui::test]
    fn a_batch_whose_dialog_goes_away_still_says_how_it_ended(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..3], cx);
        open(cx);
        let recording = crate::test_log::Recording::start();
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);

        // What the dialog's window closing does to the batch: its task is dropped where it waits on the second file.
        let dialog = dialog(cx);
        cx.update(|_, cx| dialog.update(cx, |dialog, _| dialog.running = None));
        cx.run_until_parked();

        let sent = recording.recorded().sent("export_finished");
        let [finished] = sent.as_slice() else { panic!("{sent:#?}") };
        assert_eq!(
            (finished.field("file_count"), finished.field("exported"), finished.field("completed")),
            (Some("3"), Some("1"), Some("false"))
        );
    }

    #[gpui::test]
    fn an_export_run_to_the_end_says_so(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..2], cx);
        open(cx);
        let recording = crate::test_log::Recording::start();
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        answer(&scripted, exported("b.png"), cx);

        let sent = recording.recorded().sent("export_finished");
        let [finished] = sent.as_slice() else { panic!("{sent:#?}") };
        assert_eq!(
            (finished.field("file_count"), finished.field("exported"), finished.field("completed")),
            (Some("2"), Some("2"), Some("true"))
        );
    }

    #[gpui::test]
    fn abort_while_the_second_of_three_is_writing_lets_it_finish_and_starts_no_third(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..3], cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        report(&scripted, ExportProgress::Writing, cx);

        press("export-abort", cx);
        answer(&scripted, exported("b.png"), cx);

        assert_eq!(stages(cx), [done("a.png"), done("b.png"), Stage::Queued]);
        assert_eq!(scripted.export_count(), 2);
        assert_eq!(phase(cx), Phase::Ended);
    }

    #[gpui::test]
    fn abort_while_autopilot_analyses_stops_the_analysis_and_requeues_the_row(cx: &mut TestAppContext) {
        let (scripted, cx) = frame(&["/p/a.jpg", "/p/b.jpg"], cx);
        scripted.hold_suggestions();
        open(cx);
        let before = scripted.suggest_count();
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        assert_eq!(stages(cx)[1], Stage::Analysing);

        press("export-abort", cx);

        assert!(scripted.last_suggest(|asked| asked.cancel.is_cancelled()), "the analysis was not stopped");
        assert_eq!(scripted.suggest_count(), before + 1);
        assert_eq!(stages(cx), [done("a.png"), Stage::Queued]);
        assert_eq!(phase(cx), Phase::Ended);
    }

    #[gpui::test]
    fn export_again_puts_every_row_back_and_starts_nothing(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..2], cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        answer(&scripted, ExportOutcome::Failed(Failure::Unreadable), cx);

        press("export-again", cx);

        assert_eq!(stages(cx), [Stage::Queued, Stage::Queued]);
        assert_eq!(phase(cx), Phase::Idle);
        assert_eq!(summary(cx), "2 files ready · nothing written yet");
        assert!(cx.debug_bounds("export-cancel").is_some() && cx.debug_bounds("export-save").is_some());
        assert_eq!(scripted.export_count(), 2, "Export again started something");
    }

    #[gpui::test]
    fn dropping_the_dialog_while_running_stops_the_file_in_progress(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..2], cx);
        let dialog = cx.update(|window, cx| cx.new(|cx| ExportDialog::new(window, cx)));
        cx.update(|_, cx| dialog.update(cx, |dialog, cx| dialog.save(cx)));
        cx.run_until_parked();
        assert_eq!(scripted.export_count(), 1);

        let weak = dialog.downgrade();
        drop(dialog);
        cx.run_until_parked();
        assert!(weak.upgrade().is_none(), "the dialog is still held");
        // A released entity's value is dropped at the next flush of effects.
        cx.update(|_, _| {});
        cx.run_until_parked();

        assert!(scripted.last_export(|asked| asked.cancel.is_cancelled()), "the file in progress was left going");
        assert_eq!(scripted.export_count(), 1);
    }

    // gui-export-3 1.2

    fn recorded(path: &str, cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| {
            cx.try_global::<crate::export::written::Written>()
                .is_some_and(|written| written.holds(Path::new(path)))
        })
    }

    #[gpui::test]
    fn a_file_written_under_a_numbered_name_is_recorded_under_that_name(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&["/p/beach.jpg"], cx);
        open(cx);
        press("export-save", cx);

        answer(
            &scripted,
            ExportOutcome::Exported { path: "/out/beach_1.png".into(), bytes: 2048, tiles: Vec::new() },
            cx,
        );

        assert!(recorded("/out/beach_1.png", cx), "the path written was not recorded");
        assert!(!recorded("/out/beach.png", cx), "the name asked for was recorded");
    }

    #[gpui::test]
    fn a_stopped_or_failed_file_records_nothing(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&FOUR[..2], cx);
        open(cx);
        press("export-save", cx);
        let failure = Failure::Write { destination: "/out/a.png".into(), message: "denied".into() };
        answer(&scripted, ExportOutcome::Failed(failure), cx);
        press("export-abort", cx);
        answer(&scripted, ExportOutcome::Stopped, cx);

        assert!(
            !recorded("/out/a.png", cx) && !recorded("/out/b.png", cx),
            "a file that wrote nothing was recorded"
        );
    }

    // gui-export-3 3.1

    const DENIED: &str = "Permission denied";

    /// A batch of one whose write to `/exports` is refused, ended, with the pointer away from the queue.
    fn failed_write(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (scripted, cx) = manual(&["/p/a.jpg"], cx);
        open(cx);
        press("export-save", cx);
        let failure = Failure::Write { destination: "/exports/photo-opai.webp".into(), message: DENIED.into() };
        answer(&scripted, ExportOutcome::Failed(failure), cx);
        cx
    }

    const REASON: &str = "Couldn't write photo-opai.webp to /exports. Permission denied";

    fn bubble(text: &str, cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds(Box::leak(format!("tooltip:{text}").into_boxed_str())).is_some()
    }

    fn hover(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
    }

    fn away(cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(point(px(4.0), px(4.0)), None, Modifiers::default());
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn hovering_a_failed_write_shows_its_composed_reason_to_the_left(cx: &mut TestAppContext) {
        let cx = failed_write(cx);
        assert!(!bubble(REASON, cx), "the reason shows before a hover");

        hover("export-stage-0", cx);

        assert!(bubble(REASON, cx), "the hover did not show the reason");
        let (tooltip, pill) = (cx.debug_bounds("tooltip").unwrap(), cx.debug_bounds("export-stage-0").unwrap());
        assert!((tooltip.right() - (pill.left() - px(8.0))).abs() <= px(0.5), "{tooltip:?} beside {pill:?}");
    }

    #[gpui::test]
    fn a_click_copies_exactly_the_reason_and_the_bubble_confirms_it(cx: &mut TestAppContext) {
        let cx = failed_write(cx);
        hover("export-stage-0", cx);

        press("export-stage-0", cx);

        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
            Some(REASON.to_owned())
        );
        assert!(bubble("Copied to the clipboard", cx), "the bubble does not confirm the copy");
        assert!(!bubble(REASON, cx), "the reason is still shown beside the confirmation");
        let dialog = dialog(cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).copied), Some(0));
    }

    #[gpui::test]
    fn leaving_the_pill_and_hovering_again_shows_the_reason(cx: &mut TestAppContext) {
        let cx = failed_write(cx);
        hover("export-stage-0", cx);
        press("export-stage-0", cx);

        away(cx);
        let dialog = dialog(cx);
        assert_eq!(cx.update(|_, cx| dialog.read(cx).copied), None, "leaving did not clear the copy");
        assert!(cx.debug_bounds("tooltip").is_none(), "leaving left the bubble up");

        hover("export-stage-0", cx);
        assert!(bubble(REASON, cx), "a second hover does not read the reason");
    }

    // gui-export-3 3.2

    #[gpui::test]
    fn a_done_row_draws_its_written_size_and_the_reveal_control(cx: &mut TestAppContext) {
        let (scripted, cx) = manual(&[], cx);
        let mut record = test_record("/p/a.jpg", 1000, 800);
        record.size = Some(1024 * 1024 * 3 / 2);
        test_admit(vec![record, test_record("/p/b.jpg", 1000, 800), test_record("/p/c.jpg", 1000, 800)], cx);
        pick_all(cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, exported("a.png"), cx);
        answer(&scripted, ExportOutcome::Failed(Failure::Unreadable), cx);

        let line = cx.debug_bounds("export-row-size-0").expect("the size line is drawn");
        let written = cx.debug_bounds("export-row-written-0").expect("the written size is not drawn");
        assert!(written.left() > line.left(), "the written size is not after the source's");
        let dialog = dialog(cx);
        let texts: Vec<String> = cx.update(|_, cx| {
            let dialog = dialog.read(cx);
            let path = PathBuf::from("/p/a.jpg");
            let bytes = super::written_bytes(dialog.batch().stage(&path));
            let facts = dialog.rows(cx).into_iter().find(|(row, _)| *row == path).unwrap().1;
            vec![facts.size, bytes.map(crate::export::queue::format_size).unwrap_or_default()]
        });
        assert_eq!(texts, ["1.50 MB", "2.00 KB"]);
        assert!(cx.debug_bounds("export-reveal-0").is_some(), "the Done row has no reveal control");
        assert_eq!(cx.debug_bounds("export-reveal-0").unwrap().size, gpui_kit::size(px(28.0), px(28.0)));

        // Failed, and one not yet written, draw neither.
        for index in [1, 2] {
            assert!(cx.debug_bounds(Box::leak(format!("export-row-written-{index}").into_boxed_str())).is_none());
            assert!(cx.debug_bounds(Box::leak(format!("export-reveal-{index}").into_boxed_str())).is_none());
        }
    }

    fn revealed(cx: &mut VisualTestContext) -> Vec<PathBuf> {
        cx.update(|_, cx| {
            cx.try_global::<crate::export::written::TestRevealed>().map(|r| r.0.clone()).unwrap_or_default()
        })
    }

    /// A batch of one written as `beach_1.png` in a real folder, ended: the folder's handle and the path written.
    fn written_on_disk(cx: &mut TestAppContext) -> (rust_sak::fs::TempDir, PathBuf, &mut VisualTestContext) {
        let dir = rust_sak::fs::mk_temp_dir("gui-export-reveal").unwrap();
        let path = dir.path().join("beach_1.png");
        std::fs::write(&path, b"written").unwrap();
        let (scripted, cx) = manual(&["/p/beach.jpg"], cx);
        open(cx);
        press("export-save", cx);
        answer(&scripted, ExportOutcome::Exported { path: path.clone(), bytes: 7, tiles: Vec::new() }, cx);
        (dir, path, cx)
    }

    #[gpui::test]
    fn the_reveal_control_shows_the_numbered_file_written(cx: &mut TestAppContext) {
        let (_dir, path, cx) = written_on_disk(cx);

        press("export-reveal-0", cx);

        assert_eq!(revealed(cx), [path]);
        assert!(cx.debug_bounds("reveal-export-failed-notice").is_none());
    }

    #[gpui::test]
    fn a_written_file_deleted_since_raises_the_notice_and_reveals_nothing(cx: &mut TestAppContext) {
        let (_dir, path, cx) = written_on_disk(cx);
        std::fs::remove_file(&path).unwrap();

        press("export-reveal-0", cx);

        assert!(revealed(cx).is_empty(), "a deleted file was revealed");
        assert!(cx.debug_bounds("reveal-export-failed-notice").is_some(), "no notice was raised");
    }

    // gui-export-3 2.3

    #[gpui::test]
    fn the_format_menu_flips_above_past_the_card_and_shows_the_checked_format(cx: &mut TestAppContext) {
        // In the 720px window the nine formats do not fit below the trigger; the reference's Radix popper flips them
        // above it, where they all fit, and the chosen WebP, the last, is in view with its check.
        let (_, cx) = frame(&["/p/a.jpg"], cx);
        cx.update(|_, cx| settings::update_export(cx, |choices| choices.format = ExportFormat::Webp.into()));
        open(cx);
        press("export-format-trigger", cx);

        let menu = cx.debug_bounds("export-format-menu").expect("the format menu did not open");
        let trigger = cx.debug_bounds("export-format-trigger").unwrap();
        let card = cx.debug_bounds("export-format-card").expect("the format card is drawn");
        assert!(
            menu.bottom() <= trigger.top(),
            "the menu did not flip above the trigger: {menu:?} over {trigger:?}"
        );
        assert!(menu.top() < card.top(), "the menu stops at the card: {menu:?} in {card:?}");
        let check = cx.debug_bounds("export-format-check").expect("the chosen format is not checked");
        let webp = 1 + ExportFormat::ALL.iter().position(|format| *format == ExportFormat::Webp).unwrap();
        let item = cx.debug_bounds(Box::leak(format!("export-format-item-{webp}").into_boxed_str())).unwrap();
        assert!(item.contains(&check.center()), "the check is not on WebP: {check:?} on {item:?}");
        assert!(
            item.top() >= menu.top() && item.bottom() <= menu.bottom(),
            "the checked WebP is cut off: {item:?} in {menu:?}"
        );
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
