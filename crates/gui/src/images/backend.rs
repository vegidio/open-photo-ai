//! Where the window's images come from and how their pixels are made: the one seam between the views and the platform.
//!
//! The views ask a [`Backend`] to pick files, describe them and render a photograph at a bound. The application installs
//! [`Native`]: `rfd`'s picker, and describing and rendering on the tokio runtime this front end owns. GPUI tests install
//! a scripted one, since a test can neither click a system panel nor wait on threads GPUI's test executor does not see.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, Weak};

use gpui_kit::{App, Global, RenderImage, SharedString, Task};
use opai::export::{ExportFormat, WriteError, WriteOptions, Written};
use opai::{
    CancellationToken, ChainFaces, Detection, ExecuteOptions, ExecutionProvider, FaceSelection, Faces, Family,
    InferenceError, InferenceProgress, Operation, OutputDepth, Picture, ProcessOptions, Suggestions, TileCount,
};

use super::ImageRecord;
use super::crop::{Crop, cropped};
use super::decoded::Decoded;
use super::pixels::{reduce, reduce_framed, render_image};
use super::record::describe_all;
use super::renditions::{Claim, Rendition, Renditions};
use crate::command::{self, Command, Ended, Outcome};
use crate::enhancements::progress::Mailbox;
use crate::export::batch::Failure;
use crate::faces::FaceChoice;
use crate::runtime;
use crate::setup::Ready;

/// Everything the views need from outside the window.
pub trait Backend: 'static {
    /// Asks the user for image files with the platform's picker, titled `title`, filtered to every format the decoder
    /// opens under the name `filter`. A dismissal and a picker that failed to open are both an empty answer.
    fn pick(&self, title: SharedString, filter: SharedString, cx: &mut App) -> Task<Vec<PathBuf>>;

    /// Asks the user for a folder with the platform's picker, titled `title`: where the export dialog writes. A
    /// dismissal and a picker that failed to open are both `None`.
    fn pick_folder(&self, title: SharedString, cx: &mut App) -> Task<Option<PathBuf>>;

    /// Describes `paths` off the main thread, ordered by path, as the action `command` names: images picked or
    /// dropped.
    fn describe(&self, paths: Vec<PathBuf>, command: Command, cx: &mut App) -> Task<Vec<ImageRecord>>;

    /// The photograph at `path` reduced to `rendition`'s bound, or `None` where it could not be read or decoded. `keep`
    /// says whether a decode made for it is kept for the next request.
    fn render(&self, path: PathBuf, rendition: Rendition, keep: Keep, cx: &mut App) -> Task<Option<Arc<RenderImage>>>;

    /// Runs `request`'s chain over its photograph, reporting into `reports`, until it lands or `cancel` stops it.
    fn enhance(
        &self,
        request: RunRequest,
        reports: Mailbox,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<RunOutcome>;

    /// Exports one file: runs `request`'s chain over its framed photograph at the source's own depth and writes the
    /// result to its destination, reporting into `reports`, until it is written, fails, or `cancel` stops it. Beside
    /// [`Self::enhance`], never through it: its token, its reports and its result are its own, so an export cannot
    /// touch the canvas run, its held result or its progress chip.
    fn export(
        &self,
        request: ExportRequest,
        reports: Mailbox<ExportProgress>,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<ExportOutcome>;

    /// The faces in the file at `path`, whose bytes are `identity`, framed as `crop` describes, found on `provider` by
    /// the detection a face recovery's run makes: the Select faces picker's own detection, asked for when its panel
    /// opens over an image whose faces are not known yet, and Autopilot's after a face-recovery suggestion. The faces'
    /// boxes are in the framed photograph. It reports no progress and cannot be stopped: the detector sees one fixed
    /// square whatever the photograph's size. The error is its reason, for the log.
    fn detect(
        &self,
        path: PathBuf,
        identity: String,
        crop: Option<Crop>,
        provider: ExecutionProvider,
        cx: &mut App,
    ) -> Task<Result<Faces, String>>;

    /// What an Autopilot analysis of `request`'s photograph suggests, among its families, until it answers or `cancel`
    /// stops it. Holds no session of its own; its face detection, if face recovery is asked about, leases one for its
    /// length.
    fn suggest(
        &self,
        request: SuggestRequest,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Suggestions, SuggestError>>;

    /// An enhanced result held in memory, reduced to `rendition`'s bound through the same rendition cache a file's
    /// renditions are kept in, keyed by the picture's own identity. `None` where the reduction could not be kept.
    fn render_picture(&self, picture: Picture, rendition: Rendition, cx: &mut App) -> Task<Option<Arc<RenderImage>>>;

    /// Lets go of every rendition of the photograph `identity` names, and of their sprites in GPUI's atlas: what
    /// releasing an enhanced result does once nothing draws it.
    fn forget(&self, identity: &str, cx: &mut App);
}

/// One run of an image's enhancements, as the window asks for it. Built from the current record in
/// [`Files`](super::Files): no other route reaches [`Backend::enhance`].
#[derive(Debug, Clone)]
pub struct RunRequest {
    /// The photograph's file.
    pub path: PathBuf,
    /// The identity the window was told about when it opened the file. A file rewritten since is refused.
    pub identity: String,
    /// The image's framing, which the chain is run over: `None` runs over the whole file.
    pub crop: Option<Crop>,
    /// The chain, built from the image's list.
    pub operations: Vec<Operation>,
    /// The processor to run on: the saved one, resolved against what this machine offers.
    pub provider: ExecutionProvider,
    /// Which of the faces its face recovery finds it restores. Read only by a chain that carries one.
    pub choice: FaceChoice,
}

/// How a run ended.
#[derive(Debug, Clone)]
pub enum RunOutcome {
    /// It produced `picture`. `faces_failed` when its face recovery's detection failed: the rest of the chain still ran.
    /// `found` is every face its detection found, kept or not, for the window to record: empty for a detection that
    /// failed, and `None` for a chain that looked for none. `tiles` is what each step reported about its tiles, in apply
    /// order: whether one counts as skipped is [`skipped`](crate::enhancements::skipped)'s rule, not this.
    Enhanced { picture: Picture, faces_failed: bool, found: Option<Faces>, tiles: Vec<Option<TileCount>> },
    /// It was stopped, displaced, or the runtime went down under it. Nothing to show and nothing to say.
    Stopped,
    /// It failed, for the reason given: the error's `Display`, for the log.
    Failed(String),
}

/// One file's export, as the export dialog asks for it at the file's turn
/// ([`batch::request`](crate::export::batch::request)).
#[derive(Debug, Clone)]
pub struct ExportRequest {
    /// The photograph's file, and the identity the window was told about when it opened it.
    pub path: PathBuf,
    pub identity: String,
    /// The framing the chain runs over: `None` runs over the whole file.
    pub crop: Option<Crop>,
    /// The chain, built from the image's list.
    pub operations: Vec<Operation>,
    /// The processor to run on: the saved one, resolved against what this machine offers.
    pub provider: ExecutionProvider,
    /// Which of the faces its face recovery finds it restores.
    pub choice: FaceChoice,
    /// The path asked for, as `opai::export::destination_for` names it. Only claimed once the chain has run.
    pub destination: PathBuf,
    /// The format it is written in.
    pub format: ExportFormat,
    /// The encoder quality, or `None` for a lossless format.
    pub quality: Option<f64>,
    /// Replace a file already at the destination, rather than numbering the result beside it.
    pub overwrite: bool,
}

/// What an export reports while it runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExportProgress {
    /// The chain is this far through, in `0..=1`.
    Enhancing(f64),
    /// The chain is done, and the result is being written.
    Writing,
}

/// How an export ended.
#[derive(Debug, Clone, PartialEq)]
pub enum ExportOutcome {
    /// Written to `path`, which is the destination or the numbered name beside it, in `bytes`. `tiles` is what each
    /// step of its chain reported about its tiles, in apply order, which says whether one was skipped.
    Exported { path: PathBuf, bytes: u64, tiles: Vec<Option<TileCount>> },
    /// Stopped before it was written: nothing is left on disk.
    Stopped,
    /// Not written, for this cause: nothing is left on disk.
    Failed(Failure),
}

/// One Autopilot analysis, as the window asks for it. Built from a record in [`Files`](super::Files), as
/// [`RunRequest`] is: no other route reaches [`Backend::suggest`].
#[derive(Debug, Clone)]
pub struct SuggestRequest {
    /// The photograph's file.
    pub path: PathBuf,
    /// The identity the window was told about when it opened the file. A file rewritten since is refused.
    pub identity: String,
    /// The image's framing, which is what is analysed: `None` analyses the whole file.
    pub crop: Option<Crop>,
    /// The families the analysis may suggest: those the user allows Autopilot. Empty asks about nothing.
    pub families: Vec<Family>,
    /// The processor its face detection runs on: the saved one, resolved against what this machine offers.
    pub provider: ExecutionProvider,
}

/// Why an analysis gave no suggestions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestError {
    /// It was stopped, or the runtime went down under it. Nothing to say.
    Stopped,
    /// It failed, for the reason given: the photograph could not be read, or `opai` refused. For the log.
    Failed(String),
}

// The spans' reasons are fixed: `opai`'s error text names the files it failed on, and a span carries no path.

impl<T> Outcome for Result<T, SuggestError> {
    fn ended(&self) -> Ended {
        match self {
            Ok(_) => Ended::Finished,
            Err(SuggestError::Stopped) => Ended::Stopped,
            Err(SuggestError::Failed(_)) => Ended::Failed("the Autopilot analysis failed"),
        }
    }
}

impl Outcome for RunOutcome {
    fn ended(&self) -> Ended {
        match self {
            Self::Enhanced { .. } => Ended::Finished,
            Self::Stopped => Ended::Stopped,
            Self::Failed(_) => Ended::Failed("the enhancement failed"),
        }
    }
}

impl Outcome for ExportOutcome {
    fn ended(&self) -> Ended {
        match self {
            Self::Exported { .. } => Ended::Finished,
            Self::Stopped => Ended::Stopped,
            Self::Failed(failure) => Ended::Failed(failure.reason()),
        }
    }
}

/// A describe's records. Every file is described, read or not, so a describe always finishes.
struct Described(Vec<ImageRecord>);

impl Outcome for Described {
    fn ended(&self) -> Ended {
        Ended::Finished
    }
}

/// A face detection's answer, its failure being the detection's text.
struct Detected(Result<Faces, String>);

impl Outcome for Detected {
    fn ended(&self) -> Ended {
        match &self.0 {
            Ok(_) => Ended::Finished,
            Err(_) => Ended::Failed("the faces could not be detected"),
        }
    }
}

/// What `opai`'s answer to an analysis comes to, `cancelled` being whether its token was cancelled by the time it
/// answered: [`outcome`]'s rule for a run. `Cancelled` and `Shutdown`, or suggestions that landed after the stop, are
/// [`SuggestError::Stopped`]; any other error is a failure, even one that raced a stop.
pub fn suggestion(result: Result<Suggestions, InferenceError>, cancelled: bool) -> Result<Suggestions, SuggestError> {
    match result {
        Err(InferenceError::Cancelled | InferenceError::Shutdown) => Err(SuggestError::Stopped),
        Err(error) => Err(SuggestError::Failed(error.to_string())),
        Ok(_) if cancelled => Err(SuggestError::Stopped),
        Ok(suggestions) => Ok(suggestions),
    }
}

/// What `opai`'s answer to a run comes to, `cancelled` being whether the run's token was cancelled by the time it
/// answered.
///
/// | `opai` answers | Outcome |
/// |---|---|
/// | `Cancelled` or `Shutdown` | stopped |
/// | any other error | failed |
/// | a result, after the token was cancelled | stopped: the run landed after it was displaced |
/// | a result | enhanced, with what its detection found |
///
/// What the detection found is [`ChainFaces::Found`]'s faces; no faces and `faces_failed` for [`ChainFaces::Failed`],
/// so a photograph whose detection failed offers nothing to choose among; and nothing for [`ChainFaces::NotAsked`].
pub fn outcome(
    result: Result<(Picture, ChainFaces, Vec<Option<TileCount>>), InferenceError>,
    cancelled: bool,
) -> RunOutcome {
    match result {
        Err(InferenceError::Cancelled | InferenceError::Shutdown) => RunOutcome::Stopped,
        Err(error) => RunOutcome::Failed(error.to_string()),
        Ok(_) if cancelled => RunOutcome::Stopped,
        Ok((picture, faces, tiles)) => {
            let (faces_failed, found) = match faces {
                ChainFaces::Failed(error) => {
                    tracing::warn!(%error, "the faces could not be detected; the chain ran without restoring any");
                    (true, Some(Faces::empty()))
                }
                ChainFaces::Found(found) => (false, Some(found)),
                ChainFaces::NotAsked => (false, None),
            };
            RunOutcome::Enhanced { picture, faces_failed, found, tiles }
        }
    }
}

/// Releases `images` from GPUI's sprite atlas, so GPU memory follows the rendition cache rather than every image ever
/// drawn. One still on screen is uploaded again on its next paint.
fn drop_from_atlas(images: Vec<Arc<RenderImage>>, cx: &mut App) {
    images.into_iter().for_each(|image| cx.drop_image(image, None));
}

/// Whether a render keeps the photograph it had to decode.
///
/// The decoded cache holds a few entries, sized for the canvas and the miniature sharing one decode. A strip of
/// thumbnails scrolled past would evict that decode many times over, so its reads are *passing*: served from a decode
/// that is already held, and otherwise decoded and let go. Said by the caller rather than inferred from the bound,
/// since the miniature's bound is small too and it must share the canvas's decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Keep the decode: the canvas and the miniature.
    Decoded,
    /// Keep nothing it decoded itself: the drawer's thumbnails.
    Passing,
}

/// The installed [`Backend`].
struct Installed(Rc<dyn Backend>);

impl Global for Installed {}

/// Installs `backend` as the one the views use.
pub fn install(backend: Rc<dyn Backend>, cx: &mut App) {
    cx.set_global(Installed(backend));
}

/// The installed [`Backend`]. Panics if none was installed.
pub fn backend(cx: &App) -> Rc<dyn Backend> {
    cx.global::<Installed>().0.clone()
}

/// The application's backend: the platform's picker, and describing and rendering on the tokio runtime.
#[derive(Default)]
pub struct Native {
    pipeline: Arc<Pipeline>,
}

impl Backend for Native {
    fn pick(&self, title: SharedString, filter: SharedString, cx: &mut App) -> Task<Vec<PathBuf>> {
        let extensions = picker_extensions(&opai::image::input_extensions(), cfg!(target_os = "linux"));
        // No parent window: the panel is a free-standing modal rather than a sheet.
        let dialog = rfd::AsyncFileDialog::new().set_title(title.as_ref()).add_filter(filter.as_ref(), &extensions);

        // Awaited on GPUI's foreground executor: the panel must be opened on the main thread, which is this one.
        cx.foreground_executor().spawn(async move {
            dialog
                .pick_files()
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        })
    }

    fn pick_folder(&self, title: SharedString, cx: &mut App) -> Task<Option<PathBuf>> {
        // As `pick`: free-standing, and opened from the main thread.
        let dialog = rfd::AsyncFileDialog::new().set_title(title.as_ref());
        cx.foreground_executor()
            .spawn(async move { dialog.pick_folder().await.map(|folder| folder.path().to_path_buf()) })
    }

    fn describe(&self, paths: Vec<PathBuf>, command: Command, cx: &mut App) -> Task<Vec<ImageRecord>> {
        let handle = match runtime::handle(cx) {
            Ok(handle) => handle,
            Err(reason) => {
                tracing::error!(%reason, "the chosen files could not be described: there is no async runtime");
                return Task::ready(Vec::new());
            }
        };
        let describing = command::spawn_blocking(command, &handle, move || Described(describe_all(paths)));

        cx.foreground_executor().spawn(async move {
            describing.await.map(|described| described.0).unwrap_or_else(|error| {
                tracing::error!(%error, "the chosen files could not be described");
                Vec::new()
            })
        })
    }

    fn render(&self, path: PathBuf, rendition: Rendition, keep: Keep, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
        let handle = match runtime::handle(cx) {
            Ok(handle) => handle,
            Err(reason) => {
                tracing::error!(%reason, "the photograph could not be drawn: there is no async runtime");
                return Task::ready(None);
            }
        };
        let pipeline = self.pipeline.clone();
        // Alive while the returned task is: a passing render still queued when its task is dropped is not decoded.
        let wanted = Arc::new(());
        let still_wanted = Arc::downgrade(&wanted);
        let rendering = handle.spawn_blocking(move || pipeline.render_blocking(&path, &rendition, keep, &still_wanted));
        land_rendition(rendering, wanted, "the photograph could not be drawn", cx)
    }

    fn enhance(
        &self,
        request: RunRequest,
        reports: Mailbox,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<RunOutcome> {
        let (opai, handle) = match opai_and_runtime(cx) {
            Ok(ready) => ready,
            Err(reason) => return Task::ready(RunOutcome::Failed(reason)),
        };
        let running =
            command::spawn(Command::Enhance, &handle, run_chain(opai, self.pipeline.clone(), request, reports, cancel));

        cx.foreground_executor()
            .spawn(async move { running.await.unwrap_or_else(|error| RunOutcome::Failed(error.to_string())) })
    }

    fn export(
        &self,
        request: ExportRequest,
        reports: Mailbox<ExportProgress>,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<ExportOutcome> {
        let (opai, handle) = match opai_and_runtime(cx) {
            Ok(ready) => ready,
            Err(reason) => {
                tracing::error!(%reason, "a file could not be exported");
                return Task::ready(ExportOutcome::Failed(Failure::NotReady));
            }
        };
        let exporting = command::spawn(
            Command::Export,
            &handle,
            export_file(opai, self.pipeline.clone(), request, reports, cancel),
        );

        cx.foreground_executor().spawn(async move {
            exporting
                .await
                .unwrap_or_else(|error| ExportOutcome::Failed(Failure::Enhance(error.to_string())))
        })
    }

    fn detect(
        &self,
        path: PathBuf,
        identity: String,
        crop: Option<Crop>,
        provider: ExecutionProvider,
        cx: &mut App,
    ) -> Task<Result<Faces, String>> {
        let (opai, handle) = match opai_and_runtime(cx) {
            Ok(ready) => ready,
            Err(reason) => return Task::ready(Err(reason)),
        };
        let options = ExecuteOptions { provider, ..Default::default() };
        let pipeline = self.pipeline.clone();
        let detecting = command::spawn(Command::DetectFaces, &handle, async move {
            Detected(detect_faces(opai, pipeline, path, identity, crop, options).await)
        });

        cx.foreground_executor()
            .spawn(async move { detecting.await.map_or_else(|error| Err(error.to_string()), |detected| detected.0) })
    }

    fn suggest(
        &self,
        request: SuggestRequest,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Suggestions, SuggestError>> {
        let (opai, handle) = match opai_and_runtime(cx) {
            Ok(ready) => ready,
            Err(reason) => return Task::ready(Err(SuggestError::Failed(reason))),
        };
        let analysing =
            command::spawn(Command::Suggest, &handle, analyse(opai, self.pipeline.clone(), request, cancel));

        cx.foreground_executor()
            .spawn(async move { analysing.await.unwrap_or_else(|error| Err(SuggestError::Failed(error.to_string()))) })
    }

    fn render_picture(&self, picture: Picture, rendition: Rendition, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
        let handle = match runtime::handle(cx) {
            Ok(handle) => handle,
            Err(reason) => {
                tracing::error!(%reason, "the enhanced image could not be drawn: there is no async runtime");
                return Task::ready(None);
            }
        };
        let pipeline = self.pipeline.clone();
        // Alive while the returned task is: a rendition no longer wanted when its turn comes is not reduced.
        let wanted = Arc::new(());
        let still_wanted = Arc::downgrade(&wanted);
        let rendering =
            handle.spawn_blocking(move || pipeline.render_picture_blocking(&picture, &rendition, &still_wanted));
        land_rendition(rendering, wanted, "the enhanced image could not be drawn", cx)
    }

    fn forget(&self, identity: &str, cx: &mut App) {
        drop_from_atlas(self.pipeline.renditions.forget(identity), cx);
    }
}

/// One run, on the tokio runtime: the source read through the shared decoded cache, so the run reuses the decode the
/// canvas already made, then `opai`'s chain at 8 bits, reporting progress.
async fn run_chain(
    opai: opai::Opai,
    pipeline: Arc<Pipeline>,
    request: RunRequest,
    reports: Mailbox,
    cancel: CancellationToken,
) -> RunOutcome {
    let RunRequest { path, identity, crop, operations, provider, choice } = request;

    // Pixels other than the ones the window was told about are not enhanced under that name. The chain runs over the
    // framed photograph, under the identity its framing derives, so `opai`'s run store serves a framing already run.
    let source = match load_framed(pipeline, path, identity, crop).await {
        Ok(source) => source,
        Err(reason) => return RunOutcome::Failed(reason),
    };

    let options = ProcessOptions {
        provider,
        depth: OutputDepth::Eight,
        on_progress: Some(reports.callback()),
        cancel: cancel.clone(),
        faces: keeping(choice),
        ..Default::default()
    };
    let result = process(&opai, source, &operations, options, "run").await;
    outcome(result.map(|enhanced| (enhanced.picture, enhanced.faces, enhanced.tiles)), cancel.is_cancelled())
}

/// One export, on the tokio runtime, in this order:
///
/// 1. A stop asked already reads nothing.
/// 2. The source is read and framed through the shared decoded cache, as [`run_chain`] reads it.
/// 3. The chain runs at the source's own depth, under the export's own token, reporting into its own mailbox.
/// 4. Then [`write_result`]: the last stop check, Writing, and the write.
async fn export_file(
    opai: opai::Opai,
    pipeline: Arc<Pipeline>,
    request: ExportRequest,
    reports: Mailbox<ExportProgress>,
    cancel: CancellationToken,
) -> ExportOutcome {
    if cancel.is_cancelled() {
        return ExportOutcome::Stopped;
    }
    let ExportRequest { path, identity, crop, operations, provider, choice, destination, format, quality, overwrite } =
        request;

    let source = match load_framed(pipeline, path.clone(), identity, crop).await {
        Ok(source) => source,
        Err(reason) => {
            tracing::error!(path = %path.display(), %reason, "a file could not be exported");
            return ExportOutcome::Failed(Failure::Unreadable);
        }
    };

    let progress = reports.clone();
    let options = ProcessOptions {
        provider,
        // A file keeps its depth: a 16-bit source is written at 16 bits. The canvas draws at 8.
        depth: OutputDepth::Source,
        on_progress: Some(Arc::new(move |report: &InferenceProgress| {
            progress.post(&ExportProgress::Enhancing(report.chain_fraction));
        })),
        cancel: cancel.clone(),
        faces: keeping(choice),
        ..Default::default()
    };
    let (enhanced, tiles) = match process(&opai, source, &operations, options, "export").await {
        Ok(enhanced) => (Ok(enhanced.picture), enhanced.tiles),
        Err(error) => (Err(error), Vec::new()),
    };
    let target = Target { destination, format, quality, overwrite };
    write_result(enhanced, tiles, &target, &reports, &cancel).await
}

/// The faces `choice` keeps, decided per face as the detection finds them.
fn keeping(choice: FaceChoice) -> FaceSelection {
    FaceSelection::Detect(Arc::new(move |_, face| choice.keeps(face)))
}

/// `operations` run over `source` under `options`, which is let go of once the chain has answered: the run's and the
/// export's one call into `opai`. The providers a `what` executed on go to the log at debug.
async fn process(
    opai: &opai::Opai,
    source: Picture,
    operations: &[Operation],
    options: ProcessOptions,
    what: &str,
) -> Result<opai::Enhanced, InferenceError> {
    let mut result = opai.process(&source, operations, Some(options)).await;
    drop(source);
    if let Ok(enhanced) = &mut result {
        tracing::debug!(providers = ?enhanced.providers, "the {what} executed on these providers");
        forced_skip(operations, &mut enhanced.tiles);
    }
    result
}

/// The environment variable a debug build reads to report steps as skipped: a comma-separated list of families, by
/// their `Debug` name in any case (`denoise,sharpen`).
#[cfg(debug_assertions)]
const FORCE_SKIP: &str = "OPAI_FORCE_SKIP";

/// Debug builds only: reports every step of a family [`FORCE_SKIP`] names as having kept every one of its tiles, so the
/// skipped state can be seen and checked without a photograph that trips a model's guard, which none known does. A
/// release build has no such switch.
fn forced_skip(operations: &[Operation], tiles: &mut [Option<TileCount>]) {
    #[cfg(debug_assertions)]
    if let Ok(families) = std::env::var(FORCE_SKIP) {
        let named = |operation: &Operation| {
            let family = format!("{:?}", operation.family()).to_lowercase();
            families.split(',').any(|name| name.trim().to_lowercase() == family)
        };
        for (operation, tiles) in operations.iter().zip(tiles.iter_mut()) {
            if named(operation) {
                *tiles = Some(TileCount { run: 1, kept: 1 });
            }
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = (operations, tiles);
}

/// Where and how an export's result is written.
struct Target {
    destination: PathBuf,
    format: ExportFormat,
    quality: Option<f64>,
    overwrite: bool,
}

/// What an export's chain answered becomes: steps 4 to 7 of `export_with`, apart from the chain so they are tested
/// without a runtime.
///
/// - A stop is checked one last time: a chain whose steps were all served from `opai`'s run store can answer without
///   noticing one. `Cancelled` and `Shutdown` are a stop; any other error is the enhancement's failure.
/// - Writing is reported, and the result written through `opai::export::write`, which claims the name only now, so a
///   stopped chain held no file. The parent is not created: a folder the user removed fails the file rather than
///   reappearing.
/// - The result is dropped once written: it is never drawn or kept as an enhanced image.
async fn write_result(
    enhanced: Result<Picture, InferenceError>,
    tiles: Vec<Option<TileCount>>,
    target: &Target,
    reports: &Mailbox<ExportProgress>,
    cancel: &CancellationToken,
) -> ExportOutcome {
    let picture = match enhanced {
        Err(InferenceError::Cancelled | InferenceError::Shutdown) => return ExportOutcome::Stopped,
        Err(error) => return ExportOutcome::Failed(Failure::Enhance(error.to_string())),
        Ok(_) if cancel.is_cancelled() => return ExportOutcome::Stopped,
        Ok(picture) => picture,
    };

    reports.post(&ExportProgress::Writing);
    let options = WriteOptions { quality: target.quality, overwrite: target.overwrite, create_parent: false };
    match opai::export::write(&picture, &target.destination, target.format.into(), options).await {
        Ok(Written { path, bytes }) => ExportOutcome::Exported { path, bytes, tiles },
        // The filesystem's own text, which names no path: the destination is carried beside it.
        Err(WriteError::Unwritable { destination, source }) => {
            ExportOutcome::Failed(Failure::Write { destination, message: source.to_string() })
        }
        // The library's text, which names the file.
        Err(WriteError::Save(error)) => {
            tracing::error!(path = %target.destination.display(), %error, "an export could not be saved");
            ExportOutcome::Failed(Failure::Write {
                destination: target.destination.clone(),
                message: error.to_string(),
            })
        }
    }
}

/// The picker's detection, on the tokio runtime: the source read and framed as [`run_chain`] reads it, then `opai`'s
/// detection for a face recovery under `options`: the window passes no progress and no cancellation. The same
/// detection a run makes, so `opai`'s run store serves whichever asks second.
async fn detect_faces(
    opai: opai::Opai,
    pipeline: Arc<Pipeline>,
    path: PathBuf,
    identity: String,
    crop: Option<Crop>,
    options: ExecuteOptions,
) -> Result<Faces, String> {
    // Faces found in other pixels than the window was told about would be recorded under the wrong name.
    let source = load_framed(pipeline, path, identity, crop).await?;

    let executed = opai.execute(&source, &Detection::for_face_recovery(), Some(options)).await;
    executed.map(|executed| executed.value).map_err(|error| error.to_string())
}

/// One analysis, on the tokio runtime: the source read through the shared decoded cache, as [`run_chain`] reads it, so
/// the decode the canvas made is reused, then `opai`'s analysis among the request's families.
async fn analyse(
    opai: opai::Opai,
    pipeline: Arc<Pipeline>,
    request: SuggestRequest,
    cancel: CancellationToken,
) -> Result<Suggestions, SuggestError> {
    let SuggestRequest { path, identity, crop, families, provider } = request;

    // Suggestions for other pixels than the window was told about would be applied under the wrong name.
    let source = load_framed(pipeline, path, identity, crop).await.map_err(SuggestError::Failed)?;
    let options = ExecuteOptions { provider, cancel: cancel.clone(), ..Default::default() };
    let result = opai.suggest(&source, Some(&families), Some(options)).await;
    suggestion(result, cancel.is_cancelled())
}

/// A rendition, if one was made, and what the cache evicted to keep it.
type Rendered = (Option<Arc<RenderImage>>, Vec<Arc<RenderImage>>);

/// `opai` and the tokio runtime's handle, which a run and a detection both need. `opai` is asked for only once setup
/// is ready, which is when its global is set.
fn opai_and_runtime(cx: &App) -> Result<(opai::Opai, tokio::runtime::Handle), String> {
    let opai = cx.try_global::<Ready>().map(|ready| ready.opai.clone());
    let opai = opai.ok_or_else(|| "the application is not ready to run models".to_string())?;
    let handle = runtime::handle(cx).map_err(|reason| format!("there is no async runtime: {reason}"))?;
    Ok((opai, handle))
}

/// The photograph at `path`, read through the shared decoded cache on the blocking pool, refused where its bytes are no
/// longer `identity`, then framed as `crop` describes on the same blocking thread: [`cropped`]'s picture, under the
/// identity its framing derives. The one loader a run, a detection and an analysis reach their input through.
async fn load_framed(
    pipeline: Arc<Pipeline>,
    path: PathBuf,
    identity: String,
    crop: Option<Crop>,
) -> Result<Picture, String> {
    // A framing on an inference path is the expensive one (a sixty-megapixel turn is 240 million samples before the
    // first model runs), so it stays on the blocking thread that decoded the file rather than on a runtime worker.
    let loading = tokio::task::spawn_blocking(move || {
        // `None` is a rewritten file, and `Some` a read that failed, for its reason.
        let source = pipeline.decoded.load_blocking(&identity, &path).map_err(|error| Some(error.to_string()))?;
        if source.identity() != identity {
            return Err(None::<String>);
        }
        Ok(match crop {
            Some(crop) => cropped(&source, crop),
            None => source,
        })
    });
    match loading.await {
        Ok(Ok(source)) => Ok(source),
        Ok(Err(None)) => Err("the file changed after it was opened".into()),
        Ok(Err(Some(error))) => Err(format!("the photograph could not be read: {error}")),
        Err(error) => Err(error.to_string()),
    }
}

/// The rendition `rendering` makes, on the foreground: a failure is logged as `failed`, and what the cache let go of
/// leaves GPUI's sprite atlas too. `wanted` stays alive as long as the returned task, which is what tells the blocking
/// render it is still wanted.
///
/// The atlas clean-up runs in a detached task of its own, and only the answer is cancellable. A blocking render cannot be
/// stopped once it started, so it may still evict from the cache after its caller dropped the returned task (a thumbnail
/// scrolled away, a newer zoom level replaced it); were the clean-up part of that task, what it evicted would never leave
/// the atlas and would stay there until the window closed.
fn land_rendition(
    rendering: tokio::task::JoinHandle<Rendered>,
    wanted: Arc<()>,
    failed: &'static str,
    cx: &mut App,
) -> Task<Option<Arc<RenderImage>>> {
    let (sender, receiver) = async_channel::bounded(1);
    cx.spawn(async move |cx| {
        let (image, evicted) = rendering.await.unwrap_or_else(|error| {
            tracing::error!(%error, "{failed}");
            (None, Vec::new())
        });
        if !evicted.is_empty() {
            cx.update(|cx| drop_from_atlas(evicted, cx));
        }
        // Nobody listening is the cancelled case, and the image is simply dropped.
        let _ = sender.try_send(image);
    })
    .detach();

    cx.spawn(async move |_| {
        let _wanted = wanted;
        receiver.recv().await.ok().flatten()
    })
}

/// How many passing decodes run at once. Each is a whole photograph in memory (a 45-megapixel RAW developed to 16 bits
/// is 270 MB) while it is reduced, and a strip lays out about ten thumbnails at a time, so without a bound a page of
/// RAWs is ten full decodes side by side.
const PASSING_DECODES: usize = 2;

/// How often a passing render queued for a slot looks whether it is still wanted.
const RECHECK: std::time::Duration = std::time::Duration::from_millis(50);

/// The decoded cache and the rendition cache, shared with the threads that fill them.
#[derive(Debug)]
struct Pipeline {
    decoded: Decoded,
    renditions: Renditions,
    /// The slots passing decodes take turns in.
    passing: Slots,
}

impl Default for Pipeline {
    fn default() -> Self {
        Self {
            decoded: Decoded::default(),
            renditions: Renditions::default(),
            passing: Slots::new(PASSING_DECODES),
        }
    }
}

/// A counting gate: at most `limit` holders at once, the rest blocked until one leaves.
#[derive(Debug)]
struct Slots {
    taken: Mutex<usize>,
    freed: Condvar,
    limit: usize,
}

/// One taken slot, given back when dropped.
struct Slot<'a>(&'a Slots);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.lock() -= 1;
        self.0.freed.notify_one();
    }
}

impl Slots {
    fn new(limit: usize) -> Self {
        Self { taken: Mutex::new(0), freed: Condvar::new(), limit: limit.max(1) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, usize> {
        self.taken.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes a slot, blocking until one is free, unless `wanted` is gone first: then `None`, without waiting any longer.
    ///
    /// A waiter cannot be woken by its token being dropped, so it looks again every [`RECHECK`]. A render that stopped
    /// being wanted while it queued therefore gives its thread back within that, rather than once a slot comes free.
    fn take_while_wanted(&self, wanted: &Weak<()>) -> Option<Slot<'_>> {
        let mut taken = self.lock();
        loop {
            if wanted.strong_count() == 0 {
                // A slot may have been freed for this waiter: pass the wake-up on to one that still wants it.
                self.freed.notify_one();
                return None;
            }
            if *taken < self.limit {
                *taken += 1;
                return Some(Slot(self));
            }
            taken = self.freed.wait_timeout(taken, RECHECK).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }
}

impl Pipeline {
    /// The rendition of the file at `path`, and what the cache evicted to keep it. Blocking.
    ///
    /// A passing render takes one of [`PASSING_DECODES`] slots for its decode and reduction, and gives it back once the
    /// photograph is let go. One whose `still_wanted` goes while it queues, because the thumbnail that asked scrolled
    /// away, leaves the queue and decodes nothing.
    fn render_blocking(&self, path: &Path, rendition: &Rendition, keep: Keep, still_wanted: &Weak<()>) -> Rendered {
        let job = match self.renditions.claim(rendition) {
            Claim::Ready(image) => return (Some(image), Vec::new()),
            Claim::Produce(job) => job,
        };

        // Declared before the photograph, so it is given back after the photograph is dropped.
        let _slot = match keep {
            Keep::Decoded => None,
            Keep::Passing => match self.passing.take_while_wanted(still_wanted) {
                Some(slot) => Some(slot),
                None => return (None, Vec::new()),
            },
        };

        // A failure is `opai`'s to record, which names the file and the reason. The job drops unsettled, so nothing is
        // kept and the next request tries again.
        let decoded = match keep {
            Keep::Decoded => self.decoded.load_blocking(&rendition.identity, path),
            Keep::Passing => self.decoded.load_passing_blocking(&rendition.identity, path),
        };
        let Ok(picture) = decoded else {
            return (None, Vec::new());
        };

        // The file was rewritten since it was described: these are not the pixels the window was told about, so they
        // are not drawn under that name.
        if picture.identity() != rendition.identity {
            tracing::warn!(path = %path.display(), "the file changed after it was opened; it is not drawn");
            return (None, Vec::new());
        }
        // A render no longer wanted, because a newer zoom level replaced it while it decoded, reduces nothing and
        // keeps nothing: the job drops unsettled, and a later request for the same rendition makes it.
        if still_wanted.strong_count() == 0 {
            return (None, Vec::new());
        }

        // A framed rendition reduces first and frames the small copy; the identity checked above stays the file's.
        let image = render_image(match rendition.crop {
            None => reduce(picture.pixels(), rendition.bound),
            Some(crop) => reduce_framed(picture.pixels(), crop, rendition.bound),
        });
        drop(picture);
        let evicted = job.keep(&image);
        (Some(image), evicted)
    }

    /// The rendition of an in-memory `picture`, and what the cache evicted to keep it. Blocking.
    ///
    /// Made once per bound: a second request for the same rendition is served from the cache, as a file's is. One whose
    /// `still_wanted` is gone by the time it is to be made makes nothing.
    fn render_picture_blocking(&self, picture: &Picture, rendition: &Rendition, still_wanted: &Weak<()>) -> Rendered {
        match self.renditions.claim(rendition) {
            Claim::Ready(image) => (Some(image), Vec::new()),
            Claim::Produce(_) if still_wanted.strong_count() == 0 => (None, Vec::new()),
            Claim::Produce(job) => {
                let image = render_image(reduce(picture.pixels(), rendition.bound));
                let evicted = job.keep(&image);
                (Some(image), evicted)
            }
        }
    }
}

/// The extensions the picker filters on, spelled so any casing matches when `any_case` is set.
///
/// GTK matches filter globs case-sensitively, so on Linux each letter becomes a bracket class (`dng` → `[dD][nN][gG]`)
/// and a camera's `L1041576.DNG` is offered too. macOS turns extensions into UTTypes and Windows has no bracket
/// classes; both already match any casing, so they get the list unchanged.
pub fn picker_extensions(extensions: &[&str], any_case: bool) -> Vec<String> {
    extensions
        .iter()
        .map(|extension| {
            if !any_case {
                return (*extension).to_string();
            }
            extension
                .chars()
                .map(|c| {
                    let (lower, upper) = (c.to_ascii_lowercase(), c.to_ascii_uppercase());
                    if lower == upper { c.to_string() } else { format!("[{lower}{upper}]") }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod scripted {
    //! A [`Backend`] a GPUI test scripts: what the picker answers, what describing answers, and when each render lands.

    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;

    use gpui_kit::{App, RenderImage, SharedString, Task};
    use image::{DynamicImage, Rgb, RgbImage, RgbaImage};
    use std::cell::Cell;

    use opai::{CancellationToken, ExecutionProvider, Faces, InferenceProgress, Picture, Suggestion, Suggestions};

    use super::{
        Backend, ExportOutcome, ExportProgress, ExportRequest, Keep, Rendition, RunOutcome, RunRequest, SuggestError,
        SuggestRequest,
    };
    use crate::enhancements::progress::Mailbox;
    use crate::images::ImageRecord;
    use crate::images::crop::Crop;
    use crate::images::pixels::render_image;

    /// Where a pending render's answer goes.
    type Answer = async_channel::Sender<Option<Arc<RenderImage>>>;

    /// One run asked for: what was asked, where its reports go, its token, and where its answer goes.
    pub struct AskedRun {
        pub request: RunRequest,
        pub reports: Mailbox,
        pub cancel: CancellationToken,
        answer: async_channel::Sender<RunOutcome>,
    }

    impl AskedRun {
        /// Answers this run with `outcome`. Nothing happens if the run's task was already dropped.
        pub fn answer(&self, outcome: RunOutcome) {
            let _ = self.answer.try_send(outcome);
        }
    }

    /// One export asked for: what was asked, where its reports go, its token, and where its answer goes.
    pub struct AskedExport {
        pub request: ExportRequest,
        pub reports: Mailbox<ExportProgress>,
        pub cancel: CancellationToken,
        answer: async_channel::Sender<ExportOutcome>,
    }

    impl AskedExport {
        /// Answers this export with `outcome`. Nothing happens if its task was already dropped.
        pub fn answer(&self, outcome: ExportOutcome) {
            let _ = self.answer.try_send(outcome);
        }

        /// Reports `report` from this export.
        pub fn report(&self, report: ExportProgress) {
            self.reports.post(&report);
        }
    }

    /// An enhanced result: a `width` x `height` picture of one colour, under `identity`.
    pub fn enhanced(identity: &str, (width, height): (u32, u32)) -> RunOutcome {
        let pixels = DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb([200, 120, 40])));
        RunOutcome::Enhanced {
            picture: Picture::new("/enhanced", pixels, identity),
            faces_failed: false,
            found: None,
            tiles: Vec::new(),
        }
    }

    /// One picker detection asked for: what was asked, and where its answer goes.
    pub struct AskedDetection {
        pub path: PathBuf,
        pub identity: String,
        pub crop: Option<Crop>,
        pub provider: ExecutionProvider,
        answer: async_channel::Sender<Result<Faces, String>>,
    }

    impl AskedDetection {
        /// Answers this detection with `answer`. Nothing happens if its task was already dropped.
        pub fn answer(&self, answer: Result<Vec<opai::Face>, String>) {
            let _ = self.answer.try_send(answer.map(Faces::from));
        }
    }

    /// One analysis asked for: what was asked, its token, and where its answer goes.
    pub struct AskedSuggest {
        pub request: SuggestRequest,
        pub cancel: CancellationToken,
        answer: async_channel::Sender<Result<Suggestions, SuggestError>>,
    }

    impl AskedSuggest {
        /// Answers this analysis with `answer`. Nothing happens if its task was already dropped.
        pub fn answer(&self, answer: Result<Suggestions, SuggestError>) {
            let _ = self.answer.try_send(answer);
        }
    }

    /// A complete answer suggesting `suggested`.
    pub fn suggests(suggested: impl IntoIterator<Item = Suggestion>) -> Result<Suggestions, SuggestError> {
        Ok(Suggestions { suggested: suggested.into_iter().collect(), incomplete: None })
    }

    /// [`enhanced`], from a chain whose detection found `found`.
    pub fn enhanced_with_faces(identity: &str, size: (u32, u32), found: Vec<opai::Face>) -> RunOutcome {
        let RunOutcome::Enhanced { picture, .. } = enhanced(identity, size) else { unreachable!() };
        RunOutcome::Enhanced { picture, faces_failed: false, found: Some(found.into()), tiles: Vec::new() }
    }

    /// [`enhanced`], from a chain whose steps reported `tiles`, in apply order.
    pub fn enhanced_with_tiles(identity: &str, size: (u32, u32), tiles: Vec<Option<opai::TileCount>>) -> RunOutcome {
        let RunOutcome::Enhanced { picture, .. } = enhanced(identity, size) else { unreachable!() };
        RunOutcome::Enhanced { picture, faces_failed: false, found: None, tiles }
    }

    /// The scripted backend. Clone it to keep a handle after installing it.
    #[derive(Clone, Default)]
    pub struct Scripted(Rc<State>);

    #[derive(Default)]
    pub struct State {
        /// What the next pick answers. Empty is a dismissal.
        pub picked: RefCell<Vec<PathBuf>>,
        /// The titles and filter names the picker was opened with.
        pub opened: RefCell<Vec<(SharedString, SharedString)>>,
        /// What the next folder pick answers. `None` is a dismissal.
        pub folder: RefCell<Option<PathBuf>>,
        /// The titles the folder picker was opened with.
        pub folders_opened: RefCell<Vec<SharedString>>,
        /// The record each path describes to. A path with none is described with nothing known.
        pub records: RefCell<HashMap<PathBuf, ImageRecord>>,
        /// Every batch described, in order.
        pub described: RefCell<Vec<Vec<PathBuf>>>,
        /// Renders asked for and not yet answered.
        pub pending: RefCell<Vec<(Rendition, Answer)>>,
        /// Every render asked for, in order, with whether it keeps its decode.
        pub asked: RefCell<Vec<(Rendition, Keep)>>,
        /// Every run asked for, in order, answered or not.
        pub runs: RefCell<Vec<AskedRun>>,
        /// The identities whose renditions were forgotten, in order.
        pub forgotten: RefCell<Vec<String>>,
        /// Every picker detection asked for, in order, answered or not.
        pub detections: RefCell<Vec<AskedDetection>>,
        /// Every analysis asked for, in order, answered or not.
        pub suggestions: RefCell<Vec<AskedSuggest>>,
        /// Every export asked for, in order, answered or not.
        pub exports: RefCell<Vec<AskedExport>>,
        /// Whether analyses wait for the test to answer them. Until [`Scripted::hold_suggestions`], each is answered at
        /// once with nothing suggested, so a test about something else sees a photograph that needs nothing.
        pub holding: Cell<bool>,
    }

    impl Scripted {
        /// Installs a fresh scripted backend and answers a handle to it.
        pub fn install(cx: &mut App) -> Self {
            let scripted = Self::default();
            super::install(Rc::new(scripted.clone()), cx);
            scripted
        }

        /// Makes `records` describable, by their paths.
        pub fn know(&self, records: impl IntoIterator<Item = ImageRecord>) {
            let mut known = self.0.records.borrow_mut();
            for record in records {
                known.insert(record.path.clone(), record);
            }
        }

        /// Makes the next pick answer `paths`.
        pub fn pick_next(&self, paths: impl IntoIterator<Item = impl Into<PathBuf>>) {
            *self.0.picked.borrow_mut() = paths.into_iter().map(Into::into).collect();
        }

        /// Makes the next folder pick answer `folder`, or a dismissal for `None`.
        pub fn pick_folder_next(&self, folder: Option<impl Into<PathBuf>>) {
            *self.0.folder.borrow_mut() = folder.map(Into::into);
        }

        pub fn state(&self) -> &State {
            &self.0
        }

        /// Answers every pending render of `identity` with a `width` x `height` image, or with a failure for `None`.
        pub fn land(&self, identity: &str, size: Option<(u32, u32)>) {
            let mut pending = self.0.pending.borrow_mut();
            pending.retain(|(rendition, answer)| {
                if rendition.identity != identity {
                    return true;
                }
                let image = size.map(|(width, height)| render_image(RgbaImage::new(width, height)));
                let _ = answer.try_send(image);
                false
            });
        }

        /// The identities with a render still pending.
        pub fn waiting(&self) -> Vec<String> {
            self.0.pending.borrow().iter().map(|(rendition, _)| rendition.identity.clone()).collect()
        }

        /// How many runs were asked for.
        pub fn run_count(&self) -> usize {
            self.0.runs.borrow().len()
        }

        /// Runs `inspect` on the run asked for last. Panics if none was.
        pub fn last_run<T>(&self, inspect: impl FnOnce(&AskedRun) -> T) -> T {
            inspect(self.0.runs.borrow().last().expect("a run was asked for"))
        }

        /// Answers the run asked for last with `outcome`.
        pub fn answer_last(&self, outcome: RunOutcome) {
            self.last_run(|run| run.answer(outcome));
        }

        /// How many picker detections were asked for.
        pub fn detection_count(&self) -> usize {
            self.0.detections.borrow().len()
        }

        /// Answers the picker detection asked for last with `answer`. Panics if none was.
        pub fn answer_detection(&self, answer: Result<Vec<opai::Face>, String>) {
            self.0.detections.borrow().last().expect("a detection was asked for").answer(answer);
        }

        /// Makes every analysis asked for from now on wait for [`Self::answer_suggest`].
        pub fn hold_suggestions(&self) {
            self.0.holding.set(true);
        }

        /// How many analyses were asked for.
        pub fn suggest_count(&self) -> usize {
            self.0.suggestions.borrow().len()
        }

        /// Runs `inspect` on the analysis asked for last. Panics if none was.
        pub fn last_suggest<T>(&self, inspect: impl FnOnce(&AskedSuggest) -> T) -> T {
            inspect(self.0.suggestions.borrow().last().expect("an analysis was asked for"))
        }

        /// Answers the analysis asked for last with `answer`.
        pub fn answer_suggest(&self, answer: Result<Suggestions, SuggestError>) {
            self.last_suggest(|asked| asked.answer(answer));
        }

        /// How many exports were asked for.
        pub fn export_count(&self) -> usize {
            self.0.exports.borrow().len()
        }

        /// Runs `inspect` on the export asked for last. Panics if none was.
        pub fn last_export<T>(&self, inspect: impl FnOnce(&AskedExport) -> T) -> T {
            inspect(self.0.exports.borrow().last().expect("an export was asked for"))
        }

        /// Answers the export asked for last with `outcome`.
        pub fn answer_export(&self, outcome: ExportOutcome) {
            self.last_export(|asked| asked.answer(outcome));
        }

        /// Reports `report` from the export asked for last.
        pub fn report_export(&self, report: ExportProgress) {
            self.last_export(|asked| asked.report(report));
        }

        /// Reports `report` from the run asked for last.
        pub fn report_last(&self, report: &InferenceProgress) {
            self.last_run(|run| run.reports.post(report));
        }
    }

    impl Backend for Scripted {
        fn pick(&self, title: SharedString, filter: SharedString, _: &mut App) -> Task<Vec<PathBuf>> {
            self.0.opened.borrow_mut().push((title, filter));
            Task::ready(std::mem::take(&mut *self.0.picked.borrow_mut()))
        }

        fn pick_folder(&self, title: SharedString, _: &mut App) -> Task<Option<PathBuf>> {
            self.0.folders_opened.borrow_mut().push(title);
            Task::ready(self.0.folder.borrow_mut().take())
        }

        fn describe(&self, paths: Vec<PathBuf>, _: crate::command::Command, _: &mut App) -> Task<Vec<ImageRecord>> {
            self.0.described.borrow_mut().push(paths.clone());
            let known = self.0.records.borrow();
            let mut records: Vec<_> = paths
                .into_iter()
                .map(|path| {
                    known.get(&path).cloned().unwrap_or_else(|| ImageRecord {
                        extension: crate::images::record::extension_of(&path),
                        path,
                        identity: None,
                        dimensions: None,
                        size: None,
                    })
                })
                .collect();
            records.sort_by(|left, right| left.path.cmp(&right.path));
            Task::ready(records)
        }

        fn render(&self, _: PathBuf, rendition: Rendition, keep: Keep, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
            let (answer, landed) = async_channel::bounded(1);
            self.0.asked.borrow_mut().push((rendition.clone(), keep));
            self.0.pending.borrow_mut().push((rendition, answer));
            cx.foreground_executor().spawn(async move { landed.recv().await.ok().flatten() })
        }

        fn enhance(
            &self,
            request: RunRequest,
            reports: Mailbox,
            cancel: CancellationToken,
            cx: &mut App,
        ) -> Task<RunOutcome> {
            let (answer, answered) = async_channel::bounded(1);
            self.0.runs.borrow_mut().push(AskedRun { request, reports, cancel, answer });
            // An answer channel dropped unanswered is a stop, as a runtime going down is.
            cx.foreground_executor()
                .spawn(async move { answered.recv().await.unwrap_or(RunOutcome::Stopped) })
        }

        fn export(
            &self,
            request: ExportRequest,
            reports: Mailbox<ExportProgress>,
            cancel: CancellationToken,
            cx: &mut App,
        ) -> Task<ExportOutcome> {
            let (answer, answered) = async_channel::bounded(1);
            self.0.exports.borrow_mut().push(AskedExport { request, reports, cancel, answer });
            // An answer channel dropped unanswered is a stop, as a runtime going down is.
            cx.foreground_executor()
                .spawn(async move { answered.recv().await.unwrap_or(ExportOutcome::Stopped) })
        }

        fn detect(
            &self,
            path: PathBuf,
            identity: String,
            crop: Option<Crop>,
            provider: ExecutionProvider,
            cx: &mut App,
        ) -> Task<Result<Faces, String>> {
            let (answer, answered) = async_channel::bounded(1);
            self.0.detections.borrow_mut().push(AskedDetection { path, identity, crop, provider, answer });
            // Dropped unanswered, it is a failure, as a runtime going down is.
            cx.foreground_executor()
                .spawn(async move { answered.recv().await.unwrap_or_else(|_| Err("the detection was dropped".into())) })
        }

        fn suggest(
            &self,
            request: SuggestRequest,
            cancel: CancellationToken,
            cx: &mut App,
        ) -> Task<Result<Suggestions, SuggestError>> {
            let (answer, answered) = async_channel::bounded(1);
            let asked = AskedSuggest { request, cancel, answer };
            if !self.0.holding.get() {
                asked.answer(suggests([]));
            }
            self.0.suggestions.borrow_mut().push(asked);
            // Dropped unanswered, it is a stop, as a runtime going down is.
            cx.foreground_executor()
                .spawn(async move { answered.recv().await.unwrap_or(Err(SuggestError::Stopped)) })
        }

        fn render_picture(&self, _: Picture, rendition: Rendition, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
            self.render(PathBuf::new(), rendition, Keep::Decoded, cx)
        }

        fn forget(&self, identity: &str, _: &mut App) {
            self.0.forgotten.borrow_mut().push(identity.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use image::{DynamicImage, RgbImage};
    use opai::{ChainFaces, Faces, InferenceError, Picture};

    use super::{Keep, Pipeline, RunOutcome, Slots, outcome, picker_extensions};

    /// `gui-analytics`: a failure whose text names a file still marks its action's span as failed, with a reason that
    /// names none. `opai`'s errors carry the path they failed on.
    #[test]
    fn a_failures_span_reason_never_names_the_file_its_text_does() {
        use std::path::PathBuf;

        use super::{Detected, ExportOutcome, SuggestError};
        use crate::command::{Ended, Outcome};
        use crate::export::batch::Failure;

        let text = || "failed to read /Users/me/Holiday Photos/a.jpg: No such file or directory".to_string();
        let failures: [Box<dyn Outcome>; 9] = [
            Box::new(RunOutcome::Failed(text())),
            Box::new(Err::<(), _>(SuggestError::Failed(text()))),
            Box::new(Detected(Err(text()))),
            Box::new(ExportOutcome::Failed(Failure::Unreadable)),
            Box::new(ExportOutcome::Failed(Failure::NotReady)),
            Box::new(ExportOutcome::Failed(Failure::Analysis(Some(text())))),
            Box::new(ExportOutcome::Failed(Failure::Analysis(None))),
            Box::new(ExportOutcome::Failed(Failure::Enhance(text()))),
            Box::new(ExportOutcome::Failed(Failure::Write {
                destination: PathBuf::from("/Users/me/out/a.png"),
                message: text(),
            })),
        ];

        for failure in &failures {
            let Ended::Failed(reason) = failure.ended() else { panic!("a failure did not end as failed") };
            assert!(!reason.is_empty());
            assert!(!reason.contains('/') && !reason.contains("Holiday"), "the span's reason names a file: {reason}");
        }
    }
    use crate::images::Rendition;

    fn picture(identity: &str, width: u32, height: u32) -> Picture {
        Picture::new("/enhanced", DynamicImage::ImageRgb8(RgbImage::new(width, height)), identity)
    }

    fn produced(faces: ChainFaces) -> Result<(Picture, ChainFaces, Vec<Option<opai::TileCount>>), InferenceError> {
        Ok((picture("result", 4, 3), faces, Vec::new()))
    }

    #[test]
    fn a_stop_and_a_shutdown_are_stopped_and_every_other_error_failed() {
        assert!(matches!(outcome(Err(InferenceError::Cancelled), true), RunOutcome::Stopped));
        assert!(matches!(outcome(Err(InferenceError::Shutdown), false), RunOutcome::Stopped));

        let failed = outcome(Err(InferenceError::Untileable { width: 0, height: 0 }), false);
        assert!(matches!(&failed, RunOutcome::Failed(reason) if reason.contains("0x0")), "{failed:?}");
        // A failure that raced a stop is still a failure: the stop did not cause it.
        assert!(matches!(
            outcome(Err(InferenceError::Untileable { width: 0, height: 0 }), true),
            RunOutcome::Failed(_)
        ));
    }

    #[test]
    fn an_analysis_stopped_or_shut_down_is_stopped_and_every_other_error_failed() {
        use super::{SuggestError, suggestion};

        assert_eq!(suggestion(Err(InferenceError::Cancelled), true).unwrap_err(), SuggestError::Stopped);
        assert_eq!(suggestion(Err(InferenceError::Shutdown), false).unwrap_err(), SuggestError::Stopped);
        let failed = suggestion(Err(InferenceError::Untileable { width: 0, height: 0 }), true).unwrap_err();
        assert!(matches!(&failed, SuggestError::Failed(reason) if reason.contains("0x0")), "{failed:?}");

        let answered = || Ok(opai::Suggestions { suggested: vec![opai::Suggestion::Denoise], incomplete: None });
        assert_eq!(suggestion(answered(), true).unwrap_err(), SuggestError::Stopped, "a late answer was applied");
        let applied = suggestion(answered(), false).expect("an answer in time is applied");
        assert_eq!(applied.suggested, [opai::Suggestion::Denoise]);
    }

    #[test]
    fn a_result_that_lands_after_its_token_was_cancelled_is_stopped() {
        assert!(matches!(outcome(produced(ChainFaces::NotAsked), true), RunOutcome::Stopped));
    }

    #[test]
    fn a_result_is_enhanced_and_a_failed_detection_is_carried_beside_it() {
        let RunOutcome::Enhanced { picture, faces_failed, found, .. } = outcome(produced(ChainFaces::NotAsked), false)
        else {
            panic!("a result was not enhanced");
        };
        assert_eq!(picture.identity(), "result");
        assert!(!faces_failed);
        assert_eq!(found, None, "a chain that looked for no faces reported some");

        let failed = outcome(produced(ChainFaces::Failed(InferenceError::Shutdown)), false);
        let RunOutcome::Enhanced { faces_failed, found, .. } = failed else {
            panic!("a result was not enhanced")
        };
        assert!(faces_failed);
        assert_eq!(found, Some(Faces::empty()), "a failed detection is not recorded as nobody");
    }

    #[test]
    fn the_faces_a_run_found_are_carried_out_of_it_in_detector_order() {
        use crate::faces::choice::tests::face;

        let faces = Faces::new([face(50.0, 0.0, 10.0), face(0.0, 0.0, 600.0)]);
        let RunOutcome::Enhanced { faces_failed, found, .. } =
            outcome(produced(ChainFaces::Found(faces.clone())), false)
        else {
            panic!("a result was not enhanced");
        };
        assert!(!faces_failed);
        assert_eq!(found, Some(faces), "the faces found were not carried, or were reordered");

        let nobody = outcome(produced(ChainFaces::Found(Faces::empty())), false);
        assert!(matches!(nobody, RunOutcome::Enhanced { found: Some(found), .. } if found.is_empty()));
    }

    #[test]
    fn a_pictures_rendition_is_made_once_per_bound_and_then_served_from_the_cache() {
        let pipeline = Pipeline::default();
        let result = picture("result", 800, 600);
        let small = Rendition { identity: "result".into(), bound: 100, crop: None };
        let wanted = Arc::new(());
        let wanted = Arc::downgrade(&wanted);

        let (first, _) = pipeline.render_picture_blocking(&result, &small, &wanted);
        let first = first.expect("the rendition is made");
        assert_eq!(first.size(0).width.0, 100, "the picture was not reduced to the bound");
        let (again, _) = pipeline.render_picture_blocking(&picture("result", 1, 1), &small, &wanted);
        assert_eq!(again.expect("served").id, first.id, "the same bound was made a second time");

        let (larger, _) = pipeline.render_picture_blocking(
            &result,
            &Rendition { identity: "result".into(), bound: 400, crop: None },
            &wanted,
        );
        assert_ne!(larger.expect("made").id, first.id, "another bound was served from the first");
        assert_eq!(pipeline.renditions.forget("result").len(), 2);
    }

    #[test]
    fn a_pictures_rendition_no_longer_wanted_is_not_made() {
        let pipeline = Pipeline::default();
        let rendition = Rendition { identity: "result".into(), bound: 100, crop: None };
        let gone = Arc::downgrade(&Arc::new(()));

        let (image, _) = pipeline.render_picture_blocking(&picture("result", 800, 600), &rendition, &gone);
        assert!(image.is_none(), "a rendition nobody wants was made");
        assert!(pipeline.renditions.forget("result").is_empty(), "a rendition nobody wants was kept");
    }

    /// The real run, on the CPU, of the default denoise over `fixtures/test.dat`, through the native backend's chain.
    ///
    /// Ignored because it needs this machine's installed ONNX Runtime and downloads the denoise model on its first run,
    /// which a CI runner has neither the time nor the network for. Run with `cargo test -p gui -- --ignored`.
    #[test]
    #[ignore = "runs a real model: needs the installed runtime and the denoise model (downloaded on first run)"]
    fn a_denoise_on_the_fixture_runs_on_the_cpu_and_keeps_the_sources_dimensions() {
        use opai::{CancellationToken, ExecutionProvider, Family};

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test.dat");
        let identity = opai::image::identity_blocking(&path).expect("the fixture is readable");
        let source = opai::image::load_blocking(&path).expect("the fixture decodes");
        let record = crate::images::ImageRecord {
            path: path.clone(),
            identity: Some(identity.clone()),
            dimensions: Some(source.dimensions()),
            extension: "jpg".into(),
            size: None,
        };
        let enhancement =
            crate::enhancements::new_enhancement(Family::Denoise, &record, &crate::settings::Settings::default())
                .expect("denoise is published");
        let request = super::RunRequest {
            path,
            identity,
            crop: None,
            operations: vec![enhancement.operation().expect("the default denoise builds")],
            provider: ExecutionProvider::Cpu,
            choice: crate::faces::FaceChoice::default(),
        };

        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        let landed = runtime.block_on(async {
            let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
            let (mailbox, _inbox) = crate::enhancements::progress::mailbox();
            super::run_chain(opai, Arc::default(), request, mailbox, CancellationToken::new()).await
        });

        let RunOutcome::Enhanced { picture, .. } = landed else {
            panic!("the denoise did not land: {landed:?}")
        };
        assert_eq!(picture.dimensions(), source.dimensions());
    }

    #[gpui_kit::test]
    fn the_scripted_folder_picker_answers_what_was_queued_and_then_a_dismissal(cx: &mut gpui_kit::TestAppContext) {
        let scripted = cx.update(super::scripted::Scripted::install);
        scripted.pick_folder_next(Some("/exports"));

        let picked = cx.update(|cx| super::backend(cx).pick_folder("Select Directory".into(), cx));
        assert_eq!(cx.foreground_executor().block_test(picked), Some(std::path::PathBuf::from("/exports")));
        let dismissed = cx.update(|cx| super::backend(cx).pick_folder("Select Directory".into(), cx));
        assert_eq!(cx.foreground_executor().block_test(dismissed), None);
        assert_eq!(scripted.state().folders_opened.borrow().len(), 2);
    }

    #[gpui_kit::test]
    fn the_scripted_backend_records_each_detection_and_answers_it_on_demand(cx: &mut gpui_kit::TestAppContext) {
        use opai::ExecutionProvider;

        use crate::faces::choice::tests::face;

        let scripted = cx.update(super::scripted::Scripted::install);
        let task = cx.update(|cx| {
            super::backend(cx).detect("/photos/a.jpg".into(), "abc".into(), None, ExecutionProvider::Cpu, cx)
        });

        assert_eq!(scripted.detection_count(), 1);
        {
            let asked = &scripted.state().detections.borrow()[0];
            assert_eq!(asked.path, std::path::Path::new("/photos/a.jpg"));
            assert_eq!((asked.identity.as_str(), asked.provider), ("abc", ExecutionProvider::Cpu));
        }
        scripted.answer_detection(Ok(vec![face(1.0, 2.0, 30.0)]));
        let answered = cx.foreground_executor().block_test(task).expect("answered");
        assert_eq!(answered.as_slice(), [face(1.0, 2.0, 30.0)]);
    }

    /// The picker's real detection over `fixtures/test.dat` on `provider`, through the native backend's path. Not
    /// served from the run store, so each provider really executes.
    fn detect_on_the_fixture(provider: opai::ExecutionProvider) -> Faces {
        let options = opai::ExecuteOptions { provider, cache: false, ..Default::default() };
        let (path, identity) = fixture();
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        runtime.block_on(async {
            let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
            super::detect_faces(opai, Arc::default(), path, identity, None, options)
                .await
                .expect("the detection ran")
        })
    }

    /// Ignored for the reason the denoise run above gives: it needs the installed runtime and the detector on disk
    /// (downloaded on first run). Run with `cargo test -p gui -- --ignored`.
    #[test]
    #[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
    fn the_picker_finds_a_face_in_the_fixture_on_the_cpu() {
        let faces = detect_on_the_fixture(opai::ExecutionProvider::Cpu);
        assert!(!faces.is_empty(), "no face was found in the fixture");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
    fn the_picker_finds_a_face_in_the_fixture_on_coreml() {
        let faces = detect_on_the_fixture(opai::ExecutionProvider::CoreMl);
        assert!(!faces.is_empty(), "no face was found in the fixture");
    }

    /// The fixture's path and identity.
    fn fixture() -> (std::path::PathBuf, String) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test.dat");
        let identity = opai::image::identity_blocking(&path).expect("the fixture is readable");
        (path, identity)
    }

    /// A framed chain over the fixture on `provider`: a 12-degree turn and a cut, through the default denoise, run
    /// through the native backend's chain. Then the same chain over the same framing a second time, which `opai`'s run
    /// store serves: no session is built for it and it answers the same picture.
    fn framed_run_on_the_fixture(provider: opai::ExecutionProvider) {
        use opai::{CancellationToken, Family, OutputDepth, ProcessOptions};

        let (path, identity) = fixture();
        let framing = crate::images::crop::Crop::new(80, 80, 480, 400, 12_000, false, false).expect("legal");
        let record = crate::images::ImageRecord {
            path: path.clone(),
            identity: Some(identity.clone()),
            dimensions: Some((640, 640)),
            extension: "jpg".into(),
            size: None,
        };
        let enhancement =
            crate::enhancements::new_enhancement(Family::Denoise, &record, &crate::settings::Settings::default())
                .expect("denoise is published");
        let operations = vec![enhancement.operation().expect("the default denoise builds")];
        let request = super::RunRequest {
            path: path.clone(),
            identity: identity.clone(),
            crop: Some(framing),
            operations: operations.clone(),
            provider,
            choice: crate::faces::FaceChoice::default(),
        };

        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        runtime.block_on(async {
            let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
            let pipeline: Arc<Pipeline> = Arc::default();
            let (mailbox, _inbox) = crate::enhancements::progress::mailbox();
            let landed =
                super::run_chain(opai.clone(), pipeline.clone(), request, mailbox, CancellationToken::new()).await;
            let RunOutcome::Enhanced { picture: first, .. } = landed else {
                panic!("the framed denoise did not land: {landed:?}")
            };
            assert_eq!(first.dimensions(), (480, 400), "the framed run did not land at the framing's dimensions");

            let source = super::load_framed(pipeline, path, identity, Some(framing)).await.expect("the framing loads");
            let options = ProcessOptions { provider, depth: OutputDepth::Eight, ..Default::default() };
            let again = opai.process(&source, &operations, Some(options)).await.expect("the second run lands");
            assert!(again.providers.actual.is_empty(), "the second run built a session: {:?}", again.providers);
            assert_eq!(again.picture.identity(), first.identity(), "the second run was not the first one's result");
        });
    }

    /// Ignored for the reason the denoise run above gives. Run with `cargo test -p gui -- --ignored framed`.
    #[test]
    #[ignore = "runs a real model: needs the installed runtime and the denoise model (downloaded on first run)"]
    fn a_framed_run_on_the_fixture_lands_at_the_framing_and_is_served_again_on_the_cpu() {
        framed_run_on_the_fixture(opai::ExecutionProvider::Cpu);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "runs a real model: needs the installed runtime and the denoise model (downloaded on first run)"]
    fn a_framed_run_on_the_fixture_lands_at_the_framing_and_is_served_again_on_coreml() {
        framed_run_on_the_fixture(opai::ExecutionProvider::CoreMl);
    }

    /// The picker's detection over the fixture framed by a cut that moves the photograph up and left, on `provider`:
    /// each face is found where the whole photograph's detection found it, less the cut's origin.
    fn framed_detection_on_the_fixture(provider: opai::ExecutionProvider) {
        let options = opai::ExecuteOptions { provider, cache: false, ..Default::default() };
        let whole = detect_on_the_fixture(provider);
        let largest = whole
            .iter()
            .max_by(|a, b| {
                let area = |face: &&opai::Face| {
                    let rect = face.bounding_box();
                    (rect.max.x - rect.min.x) * (rect.max.y - rect.min.y)
                };
                area(a).total_cmp(&area(b))
            })
            .expect("a face in the whole photograph");
        let face = largest.bounding_box();
        let (left, top) = ((face.min.x / 2.0) as u32, (face.min.y / 2.0) as u32);
        let framing = crate::images::crop::Crop::new(left, top, 640 - left, 640 - top, 0, false, false).expect("legal");

        let (path, identity) = fixture();
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        let framed = runtime.block_on(async {
            let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
            super::detect_faces(opai, Arc::default(), path, identity, Some(framing), options)
                .await
                .expect("the framed detection ran")
        });

        let (dx, dy) = (left as f32, top as f32);
        let tolerance = ((face.max.x - face.min.x) * 0.05).max(4.0);
        let moved = framed.iter().map(opai::Face::bounding_box).any(|rect| {
            (rect.min.x - (face.min.x - dx)).abs() <= tolerance
                && (rect.min.y - (face.min.y - dy)).abs() <= tolerance
                && (rect.max.x - (face.max.x - dx)).abs() <= tolerance
                && (rect.max.y - (face.max.y - dy)).abs() <= tolerance
        });
        assert!(
            moved,
            "the face at {face:?} was not found at the framing's coordinates, less ({dx}, {dy}): {framed:?}"
        );
    }

    #[test]
    #[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
    fn a_framed_detection_on_the_fixture_reports_framed_coordinates_on_the_cpu() {
        framed_detection_on_the_fixture(opai::ExecutionProvider::Cpu);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
    fn a_framed_detection_on_the_fixture_reports_framed_coordinates_on_coreml() {
        framed_detection_on_the_fixture(opai::ExecutionProvider::CoreMl);
    }

    #[test]
    fn no_more_than_the_limit_hold_a_slot_at_once() {
        let slots = Slots::new(2);
        let (running, most) = (AtomicUsize::new(0), AtomicUsize::new(0));

        let wanted = Arc::new(());
        let token = Arc::downgrade(&wanted);

        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let _slot = slots.take_while_wanted(&token).expect("still wanted");
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    running.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });

        assert_eq!(most.load(Ordering::SeqCst), 2, "the gate let more through, or never filled");
        assert_eq!(*slots.lock(), 0, "a slot outlived its holder");
    }

    #[test]
    fn a_waiter_no_longer_wanted_gives_up_without_a_slot_coming_free() {
        let slots = Slots::new(1);
        let holder = Arc::new(());
        let _held = slots.take_while_wanted(&Arc::downgrade(&holder)).expect("the gate is empty");

        let wanted = Arc::new(());
        let token = Arc::downgrade(&wanted);
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| slots.take_while_wanted(&token).is_some());
            std::thread::sleep(std::time::Duration::from_millis(20));
            drop(wanted);
            assert!(!waiter.join().expect("the waiter ran"), "a waiter no longer wanted took a slot");
        });
        assert_eq!(*slots.lock(), 1, "the waiter took the held slot");
    }

    #[test]
    fn a_passing_render_no_longer_wanted_decodes_nothing() {
        let dir = crate::images::record::tests::temp_dir();
        let path = crate::images::record::tests::write_image(dir.path(), "a.png", 8, 6, opai::ImageFormat::Png);
        let identity = opai::image::identity_blocking(&path).expect("readable");
        let rendition = Rendition { identity, bound: 384, crop: None };
        let pipeline = Pipeline::default();

        let gone = Arc::downgrade(&Arc::new(()));
        assert!(pipeline.render_blocking(&path, &rendition, Keep::Passing, &gone).0.is_none());

        let wanted = Arc::new(());
        let (image, _) = pipeline.render_blocking(&path, &rendition, Keep::Passing, &Arc::downgrade(&wanted));
        assert!(image.is_some(), "a wanted render was skipped");
        assert_eq!(*pipeline.passing.lock(), 0, "the render kept its slot");
    }

    /// A `width` x `height` PNG written to a fresh directory, its identity, and the directory that holds it.
    fn photograph(width: u32, height: u32) -> (rust_sak::fs::TempDir, std::path::PathBuf, String) {
        let dir = crate::images::record::tests::temp_dir();
        let path =
            crate::images::record::tests::write_image(dir.path(), "a.png", width, height, opai::ImageFormat::Png);
        let identity = opai::image::identity_blocking(&path).expect("readable");
        (dir, path, identity)
    }

    /// The rendition `rendition` of the file at `path`, made through a fresh pipeline or `pipeline`.
    fn rendered(pipeline: &Pipeline, path: &std::path::Path, rendition: &Rendition) -> Arc<gpui_kit::RenderImage> {
        let wanted = Arc::new(());
        let (image, _) = pipeline.render_blocking(path, rendition, Keep::Decoded, &Arc::downgrade(&wanted));
        image.expect("the rendition is made")
    }

    fn size_of(image: &gpui_kit::RenderImage) -> (u32, u32) {
        let size = image.size(0);
        (size.width.0 as u32, size.height.0 as u32)
    }

    #[test]
    fn a_framed_rendition_is_the_framings_shape_within_the_bound() {
        use crate::images::crop::tests::crop;

        let (_dir, path, identity) = photograph(400, 300);
        let pipeline = Pipeline::default();
        let framing = crop(10, 20, 200, 100, 0, true, false);

        let whole =
            rendered(&pipeline, &path, &Rendition { identity: identity.clone(), bound: 0, crop: Some(framing) });
        assert_eq!(size_of(&whole), (200, 100), "an unbounded framed rendition is not the rectangle's size");

        let bounded =
            rendered(&pipeline, &path, &Rendition { identity: identity.clone(), bound: 50, crop: Some(framing) });
        assert_eq!(
            size_of(&bounded),
            (50, 25),
            "a bounded framed rendition is not the framing's shape at the bound"
        );

        // A turn: the rectangle is in the turned photograph, and the result is still its shape within the bound.
        let turned = crop(30, 30, 300, 180, 12_000, false, false);
        let image = rendered(&pipeline, &path, &Rendition { identity, bound: 64, crop: Some(turned) });
        let (width, height) = size_of(&image);
        assert!(width <= 64 && height <= 64, "a framed rendition ran past its bound: {width}x{height}");
        assert!((f64::from(width) / f64::from(height) - 300.0 / 180.0).abs() < 0.05, "{width}x{height}");
    }

    #[test]
    fn framed_and_unframed_renditions_of_one_file_are_cached_apart() {
        use crate::images::crop::tests::crop;

        let (_dir, path, identity) = photograph(400, 300);
        let pipeline = Pipeline::default();
        let plain = Rendition { identity: identity.clone(), bound: 100, crop: None };
        let framed =
            Rendition { identity: identity.clone(), bound: 100, crop: Some(crop(0, 0, 100, 100, 0, false, false)) };

        let first = rendered(&pipeline, &path, &plain);
        let second = rendered(&pipeline, &path, &framed);

        assert_ne!(first.id, second.id, "a framing was served the unframed rendition");
        assert_eq!(size_of(&first), (100, 75));
        assert_eq!(size_of(&second), (100, 100));
        assert_eq!(rendered(&pipeline, &path, &framed).id, second.id, "a framed rendition was made twice");
        assert_eq!(pipeline.renditions.forget(&identity).len(), 2, "forgetting the file missed one of its framings");
    }

    #[test]
    fn a_bounded_framed_rendition_matches_the_unbounded_one_downscaled() {
        use crate::images::crop::tests::crop;
        use crate::images::pixels::reduce;

        // A smooth gradient, so a reduction taken in either order agrees closely away from the edges.
        let dir = crate::images::record::tests::temp_dir();
        let path = dir.path().join("smooth.png");
        let pixels = DynamicImage::ImageRgb8(RgbImage::from_fn(800, 600, |x, y| {
            image::Rgb([(x * 255 / 800) as u8, (y * 255 / 600) as u8, ((x + y) * 255 / 1400) as u8])
        }));
        opai::image::save_blocking(&pixels, &path, opai::ImageFormat::Png, None).expect("writable");
        let identity = opai::image::identity_blocking(&path).expect("readable");
        let pipeline = Pipeline::default();
        // Wholly inside the turned photograph, so no exposed corner's hard edge is compared across two resamplings.
        let framing = crop(183, 171, 500, 350, 7_000, false, true);

        let full = rendered(&pipeline, &path, &Rendition { identity: identity.clone(), bound: 0, crop: Some(framing) });
        let bounded = rendered(&pipeline, &path, &Rendition { identity, bound: 100, crop: Some(framing) });
        let full = image::RgbaImage::from_raw(500, 350, full.as_bytes(0).expect("one frame").to_vec()).expect("BGRA");
        // `reduce` swizzles, so the full-size rendition's BGRA comes back as RGBA order swapped twice: compare as is.
        let downscaled = reduce(&DynamicImage::ImageRgba8(full), 100);
        let bounded = bounded.as_bytes(0).expect("one frame");

        assert_eq!(bounded.len(), downscaled.as_raw().len(), "the two reductions are not one size");
        let (width, height) = (downscaled.width() as usize, downscaled.height() as usize);
        let mut worst = 0u8;
        for y in 2..height - 2 {
            for x in 2..width - 2 {
                for channel in 0..3 {
                    let at = (y * width + x) * 4;
                    // `downscaled` is the full rendition's BGRA swizzled once more, so its blue and red are swapped back.
                    let other = downscaled.as_raw()[at + [2, 1, 0][channel]];
                    worst = worst.max(bounded[at + channel].abs_diff(other));
                }
            }
        }
        assert!(worst <= 8, "the bounded framing strayed from the downscaled full one by {worst}");
    }

    #[test]
    fn a_framed_load_answers_the_framing_and_an_unframed_one_the_file() {
        use crate::images::crop::tests::crop;
        use crate::images::crop::{cropped, identity_of};

        let (_dir, path, identity) = photograph(400, 300);
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        let pipeline = Arc::new(Pipeline::default());
        let load = |crop| runtime.block_on(super::load_framed(pipeline.clone(), path.clone(), identity.clone(), crop));
        let framing = crop(10, 20, 120, 90, 12_000, false, true);

        let whole = load(None).expect("the file loads");
        assert_eq!((whole.dimensions(), whole.identity()), ((400, 300), identity.as_str()));

        let framed = load(Some(framing)).expect("the framing loads");
        assert_eq!(framed.dimensions(), (120, 90), "a framed load is not the framing's size");
        assert_eq!(framed.identity(), identity_of(&identity, framing), "a framed load is not named for its framing");
        assert_eq!(framed.pixels(), cropped(&whole, framing).pixels(), "a framed load is not the framed pixels");

        // A file rewritten since it was opened is refused, framed or not.
        let stale = runtime.block_on(super::load_framed(pipeline.clone(), path.clone(), "0".into(), Some(framing)));
        assert!(stale.is_err_and(|reason| reason.contains("changed")), "a rewritten file was framed");
    }

    #[test]
    fn an_unframed_rendition_is_the_plain_reduction() {
        use crate::images::pixels::reduce;

        let (_dir, path, identity) = photograph(400, 300);
        let pipeline = Pipeline::default();

        let image = rendered(&pipeline, &path, &Rendition { identity, bound: 128, crop: None });

        let expected = reduce(opai::image::load_blocking(&path).expect("decodes").pixels(), 128);
        assert_eq!(
            image.as_bytes(0).expect("one frame"),
            expected.as_raw().as_slice(),
            "an unframed rendition changed"
        );
    }

    // ── Exporting ───────────────────────────────────────────────────────────────────────────────────────────────────

    /// What a written file decoded to: its dimensions and colour type.
    fn written(path: &std::path::Path) -> ((u32, u32), image::ColorType) {
        let picture = opai::image::load_blocking(path).expect("the written file decodes");
        (picture.dimensions(), picture.pixels().color())
    }

    fn png_target(destination: std::path::PathBuf, overwrite: bool) -> super::Target {
        super::Target { destination, format: opai::export::ExportFormat::Png, quality: None, overwrite }
    }

    /// [`super::write_result`] over `enhanced`, on a fresh runtime, with what it reported.
    fn write_now(
        enhanced: Result<Picture, InferenceError>,
        target: &super::Target,
        cancel: &opai::CancellationToken,
    ) -> (super::ExportOutcome, Vec<super::ExportProgress>) {
        let (mailbox, inbox) = crate::enhancements::progress::mailbox_of();
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        let outcome = runtime.block_on(super::write_result(enhanced, Vec::new(), target, &mailbox, cancel));
        let reports = std::iter::from_fn(|| inbox.try_wait().then(|| inbox.take()).flatten()).collect();
        (outcome, reports)
    }

    fn names_in(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("listed")
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_result_is_written_at_its_dimensions_reporting_only_writing_and_numbered_the_second_time() {
        use super::{ExportOutcome, ExportProgress};

        let dir = crate::images::record::tests::temp_dir();
        let out = dir.path().join("a.png");
        let target = png_target(out.clone(), false);
        let token = opai::CancellationToken::new();

        let (first, reports) = write_now(Ok(picture("r", 40, 30)), &target, &token);
        let ExportOutcome::Exported { path, bytes, .. } = first else {
            panic!("not exported: {first:?}")
        };
        assert_eq!(path, out);
        assert_eq!(bytes, std::fs::metadata(&out).expect("on disk").len());
        assert_eq!(written(&out), ((40, 30), image::ColorType::Rgb8));
        assert_eq!(reports, [ExportProgress::Writing], "the write reported something else");

        let (second, _) = write_now(Ok(picture("r", 40, 30)), &target, &token);
        assert!(matches!(&second, ExportOutcome::Exported { path, .. } if *path == dir.path().join("a_1.png")));
    }

    #[test]
    fn a_sixteen_bit_result_is_written_at_sixteen_bits() {
        let dir = crate::images::record::tests::temp_dir();
        let out = dir.path().join("deep.png");
        let deep = Picture::new("/deep", DynamicImage::ImageRgb16(image::ImageBuffer::new(8, 6)), "deep");

        let (outcome, _) = write_now(Ok(deep), &png_target(out.clone(), false), &opai::CancellationToken::new());

        assert!(matches!(outcome, super::ExportOutcome::Exported { .. }), "{outcome:?}");
        assert_eq!(written(&out).1, image::ColorType::Rgb16);
    }

    #[test]
    fn a_stop_seen_after_the_chain_writes_nothing_and_reports_nothing() {
        let dir = crate::images::record::tests::temp_dir();
        let token = opai::CancellationToken::new();
        token.cancel();

        let target = png_target(dir.path().join("a.png"), false);
        let (outcome, reports) = write_now(Ok(picture("r", 4, 3)), &target, &token);
        assert_eq!(outcome, super::ExportOutcome::Stopped);
        assert!(reports.is_empty(), "a stopped export reported {reports:?}");

        let (cancelled, _) = write_now(Err(InferenceError::Cancelled), &target, &opai::CancellationToken::new());
        assert_eq!(cancelled, super::ExportOutcome::Stopped);
        assert!(names_in(dir.path()).is_empty(), "a stopped export left {:?}", names_in(dir.path()));
    }

    #[test]
    fn a_failed_chain_is_the_enhancements_failure_and_writes_nothing() {
        let dir = crate::images::record::tests::temp_dir();
        let target = png_target(dir.path().join("a.png"), false);

        let (outcome, reports) = write_now(
            Err(InferenceError::Untileable { width: 0, height: 0 }),
            &target,
            &opai::CancellationToken::new(),
        );

        let super::ExportOutcome::Failed(crate::export::batch::Failure::Enhance(reason)) = outcome else {
            panic!("not an enhancement failure: {outcome:?}");
        };
        assert!(reason.contains("0x0"), "{reason}");
        assert!(reports.is_empty() && names_in(dir.path()).is_empty());
    }

    #[test]
    fn a_missing_folder_fails_the_write_naming_the_destination_and_is_not_created() {
        use crate::export::batch::Failure;

        let dir = crate::images::record::tests::temp_dir();
        let out = dir.path().join("gone/a.png");

        let (outcome, _) =
            write_now(Ok(picture("r", 4, 3)), &png_target(out.clone(), false), &opai::CancellationToken::new());

        let super::ExportOutcome::Failed(Failure::Write { destination, message }) = outcome else {
            panic!("not a write failure: {outcome:?}");
        };
        assert_eq!(destination, out);
        assert!(!message.is_empty());
        assert!(!dir.path().join("gone").exists(), "the missing folder was created");
    }

    /// [`super::export_file`] with a real `Opai` and no operations, over the file at `path` framed as `crop`, into
    /// `destination` as PNG, under `cancel`.
    fn export_for_real(
        path: &std::path::Path,
        crop: Option<crate::images::crop::Crop>,
        destination: std::path::PathBuf,
        cancel: opai::CancellationToken,
    ) -> (super::ExportOutcome, Vec<super::ExportProgress>) {
        let identity = opai::image::identity_blocking(path).expect("readable");
        let request = super::ExportRequest {
            path: path.to_path_buf(),
            identity,
            crop,
            operations: Vec::new(),
            provider: opai::ExecutionProvider::Cpu,
            choice: crate::faces::FaceChoice::default(),
            destination,
            format: opai::export::ExportFormat::Png,
            quality: None,
            overwrite: false,
        };
        let (mailbox, inbox) = crate::enhancements::progress::mailbox_of();
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
        let outcome = runtime.block_on(async {
            let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
            super::export_file(opai, Arc::default(), request, mailbox, cancel).await
        });
        let reports = std::iter::from_fn(|| inbox.try_wait().then(|| inbox.take()).flatten()).collect();
        (outcome, reports)
    }

    /// Ignored because `Opai::initialize` needs this machine's installed ONNX Runtime (downloaded on first run) and the
    /// application's claim, which a running copy of the application holds. No model is needed. Run with
    /// `cargo test -p gui -- --ignored export`.
    #[test]
    #[ignore = "initializes a real Opai: needs the installed runtime, and no running copy of the application"]
    fn a_real_export_with_no_operations_writes_the_framed_source_and_numbers_the_second() {
        use crate::images::crop::tests::crop;

        let (dir, path, _) = photograph(400, 300);
        let out = dir.path().join("out.png");
        let framing = crop(10, 20, 120, 90, 0, false, false);

        let (first, reports) = export_for_real(&path, Some(framing), out.clone(), opai::CancellationToken::new());
        assert!(matches!(&first, super::ExportOutcome::Exported { path, .. } if *path == out), "{first:?}");
        assert_eq!(written(&out).0, (120, 90), "the framed source was not what was written");
        assert_eq!(reports, [super::ExportProgress::Writing], "an empty chain reported something besides Writing");

        let (second, _) = export_for_real(&path, Some(framing), out.clone(), opai::CancellationToken::new());
        assert!(
            matches!(&second, super::ExportOutcome::Exported { path, .. } if *path == dir.path().join("out_1.png")),
            "{second:?}"
        );
    }

    #[test]
    #[ignore = "initializes a real Opai: needs the installed runtime, and no running copy of the application"]
    fn a_real_export_of_a_sixteen_bit_png_writes_sixteen_bits() {
        let dir = crate::images::record::tests::temp_dir();
        let path = dir.path().join("deep.png");
        let deep = DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(64, 48, image::Rgb([60_000u16, 300, 9])));
        opai::image::save_blocking(&deep, &path, opai::ImageFormat::Png, None).expect("writable");
        let out = dir.path().join("out/deep.png");
        std::fs::create_dir(dir.path().join("out")).expect("a folder");

        let (outcome, _) = export_for_real(&path, None, out.clone(), opai::CancellationToken::new());

        assert!(matches!(outcome, super::ExportOutcome::Exported { .. }), "{outcome:?}");
        assert_eq!(written(&out), ((64, 48), image::ColorType::Rgb16));
    }

    #[test]
    #[ignore = "initializes a real Opai: needs the installed runtime, and no running copy of the application"]
    fn a_real_export_stopped_before_it_is_asked_writes_nothing() {
        let (dir, path, _) = photograph(40, 30);
        let out_dir = dir.path().join("out");
        std::fs::create_dir(&out_dir).expect("a folder");
        let cancel = opai::CancellationToken::new();
        cancel.cancel();

        let (outcome, reports) = export_for_real(&path, None, out_dir.join("a.png"), cancel);

        assert_eq!(outcome, super::ExportOutcome::Stopped);
        assert!(reports.is_empty());
        assert!(names_in(&out_dir).is_empty(), "a stopped export left {:?}", names_in(&out_dir));
    }

    #[gpui_kit::test]
    fn the_scripted_backend_records_each_export_passes_its_reports_and_answers_it(cx: &mut gpui_kit::TestAppContext) {
        use super::{ExportOutcome, ExportProgress};

        let scripted = cx.update(super::scripted::Scripted::install);
        let (mailbox, inbox) = crate::enhancements::progress::mailbox_of();
        let cancel = opai::CancellationToken::new();
        let request = super::ExportRequest {
            path: "/p/a.jpg".into(),
            identity: "abc".into(),
            crop: None,
            operations: Vec::new(),
            provider: opai::ExecutionProvider::Cpu,
            choice: crate::faces::FaceChoice::default(),
            destination: "/out/a.png".into(),
            format: opai::export::ExportFormat::Png,
            quality: None,
            overwrite: false,
        };
        let task = cx.update(|cx| super::backend(cx).export(request, mailbox, cancel.clone(), cx));

        assert_eq!(scripted.export_count(), 1);
        scripted.last_export(|asked| assert_eq!(asked.request.destination, std::path::Path::new("/out/a.png")));
        scripted.report_export(ExportProgress::Enhancing(0.3));
        assert_eq!(inbox.take(), Some(ExportProgress::Enhancing(0.3)), "the report did not reach the caller");

        cancel.cancel();
        assert!(scripted.last_export(|asked| asked.cancel.is_cancelled()), "the cancel is not visible");

        let landed = ExportOutcome::Exported { path: "/out/a_1.png".into(), bytes: 12, tiles: Vec::new() };
        scripted.answer_export(landed.clone());
        assert_eq!(cx.foreground_executor().block_test(task), landed);
    }

    #[test]
    fn the_linux_picker_matches_every_casing_of_an_extension() {
        assert_eq!(picker_extensions(&["jpg", "dng", "3fr"], true), ["[jJ][pP][gG]", "[dD][nN][gG]", "3[fF][rR]"]);
    }

    #[test]
    fn other_pickers_get_the_decoder_s_extensions_unchanged() {
        let extensions = opai::image::input_extensions();

        assert_eq!(picker_extensions(&extensions, false), extensions);
    }

    #[test]
    fn every_bracketed_extension_still_names_its_own_format() {
        let extensions = opai::image::input_extensions();

        for (pattern, extension) in picker_extensions(&extensions, true).iter().zip(&extensions) {
            let unbracketed: String =
                pattern.chars().filter(|c| !matches!(c, '[' | ']') && !c.is_uppercase()).collect();
            assert_eq!(&unbracketed, extension, "{pattern} no longer spells {extension}");
        }
    }

    #[test]
    fn the_picker_offers_camera_raw() {
        assert!(
            picker_extensions(&opai::image::input_extensions(), false)
                .iter()
                .any(|extension| extension == "dng")
        );
    }
}
