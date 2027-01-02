//! Where the window's images come from and how their pixels are made: the one seam between the views and the platform.
//!
//! The views ask a [`Backend`] to pick files, describe them and render a photograph at a bound. The application installs
//! [`Native`]: `rfd`'s picker, and describing and rendering on the tokio runtime this front end owns. GPUI tests install
//! a scripted one, since a test can neither click a system panel nor wait on threads GPUI's test executor does not see.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, Weak};

use gpui_kit::{App, Global, RenderImage, SharedString, Task};
use opai::export::{ExportFormat, MetadataChoice, WriteError, WriteOptions, Written};
use opai::{
    CancellationToken, ChainFaces, Detection, DetectionVariant, ExecuteOptions, ExecutionProvider, FaceSelection,
    Faces, Family, InferenceError, InferenceProgress, OnInference, Operation, OutputDepth, Picture, ProcessOptions,
    Silhouette, Suggestions, TileCount,
};
use tracing::Instrument;
use tracing::instrument::WithSubscriber;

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
use crate::removal::auto::PRECISION;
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

    /// The faces in the file at `path`, whose bytes are `identity`, with what `removal` covers removed and then framed
    /// as `crop` describes, found on `provider` by the detection a face recovery's run makes: the Select faces picker's
    /// own detection, asked for when its panel opens over an image whose faces are not known yet, and Autopilot's after
    /// a face-recovery suggestion. The faces' boxes are in the framed photograph. It reports no progress and cannot be
    /// stopped: the detector sees one fixed square whatever the photograph's size, and a removal it needs is the run's
    /// own, served from `opai`'s run store once either has made it. The error is its reason, for the log.
    fn detect(
        &self,
        path: PathBuf,
        identity: String,
        removal: Option<Operation>,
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

    /// Gets automatic selection ready for the file at `path`, whose bytes are `identity`: the whole, unframed
    /// photograph is read through the shared decoded cache, and `opai` installs Los Angeles, opens its sessions on
    /// `provider` and encodes the photograph, reporting into `reports`, until it is ready or `cancel` stops it. The
    /// error is its reason, for the log; a stop is one too, and nobody is left to read it.
    fn prepare_selection(
        &self,
        path: PathBuf,
        identity: String,
        provider: ExecutionProvider,
        reports: Mailbox,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Selector, String>>;

    /// The object under `point`, in the unframed photograph's pixels, selected against what [`Self::prepare_selection`]
    /// made ready, until it answers or `cancel` stops it. A click opens a span of its own; a hover, asked for at pointer
    /// rate, does not.
    fn select(
        &self,
        selector: &Selector,
        point: (f64, f64),
        purpose: SelectPurpose,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Silhouette, SelectError>>;
}

/// What automatic selection runs against once prepared, for one opening of the Object Removal dialog: the unframed
/// photograph, holding the same pixels the decoded cache holds so an eviction there costs no decode on the next hover,
/// and the processor it was prepared on. Opaque to the canvas.
#[derive(Clone)]
pub struct Selector {
    picture: Picture,
    provider: ExecutionProvider,
}

impl std::fmt::Debug for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Selector").field("provider", &self.provider).finish_non_exhaustive()
    }
}

/// Why a selection is asked for: a hover's outline, or a click that changes the mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectPurpose {
    Hover,
    Click,
}

/// Why a selection has no silhouette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectError {
    /// It was cancelled, or the runtime went down under it. Nothing to say.
    Cancelled,
    /// It failed, for the reason given, for the log.
    Failed(String),
}

impl Outcome for Result<Silhouette, SelectError> {
    fn ended(&self) -> Ended {
        match self {
            Ok(_) => Ended::Finished,
            Err(SelectError::Cancelled) => Ended::Stopped,
            Err(SelectError::Failed(_)) => Ended::Failed("the object could not be selected"),
        }
    }
}

/// A preparation's answer, and whether it was stopped, for its span.
struct Prepared(Result<Selector, String>, bool);

impl Outcome for Prepared {
    fn ended(&self) -> Ended {
        match &self.0 {
            Ok(_) => Ended::Finished,
            Err(_) if self.1 => Ended::Stopped,
            Err(_) => Ended::Failed("automatic selection could not be prepared"),
        }
    }
}

/// One run of an image's enhancements, as the window asks for it. Built from the current record in
/// [`Files`](super::Files): no other route reaches [`Backend::enhance`].
#[derive(Debug, Clone)]
pub struct RunRequest {
    /// The photograph's file.
    pub path: PathBuf,
    /// The identity the window was told about when it opened the file. A file rewritten since is refused.
    pub identity: String,
    /// The image's removal, run over the whole, unframed photograph before the framing: `None` for an image with no
    /// mask.
    pub removal: Option<Operation>,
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
    /// The image's removal, run over the whole, unframed photograph at the source's depth before the framing: `None`
    /// for an image with no mask.
    pub removal: Option<Operation>,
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
    /// Whether the file keeps the source's metadata.
    pub metadata: MetadataChoice,
    /// Whether the metadata kept leaves out where the photograph was taken.
    pub remove_location: bool,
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
        let Some(handle) = handle_or_log(cx, "the chosen files could not be described") else {
            return Task::ready(Vec::new());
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
        let Some(handle) = handle_or_log(cx, "the photograph could not be drawn") else {
            return Task::ready(None);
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
        removal: Option<Operation>,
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
            Detected(detect_faces(opai, pipeline, path, identity, removal, crop, options).await)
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
        let Some(handle) = handle_or_log(cx, "the enhanced image could not be drawn") else {
            return Task::ready(None);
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

    fn prepare_selection(
        &self,
        path: PathBuf,
        identity: String,
        provider: ExecutionProvider,
        reports: Mailbox,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Selector, String>> {
        let (opai, handle) = match opai_and_runtime(cx) {
            Ok(ready) => ready,
            Err(reason) => return Task::ready(Err(reason)),
        };
        let pipeline = self.pipeline.clone();
        let preparing = command::spawn(Command::PrepareSelection, &handle, async move {
            let prepared = prepare_selector(opai, pipeline, path, identity, provider, reports, cancel.clone()).await;
            Prepared(prepared, cancel.is_cancelled())
        });

        cx.foreground_executor()
            .spawn(async move { preparing.await.map_or_else(|error| Err(error.to_string()), |prepared| prepared.0) })
    }

    fn select(
        &self,
        selector: &Selector,
        point: (f64, f64),
        purpose: SelectPurpose,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Silhouette, SelectError>> {
        let (opai, handle) = match opai_and_runtime(cx) {
            Ok(ready) => ready,
            Err(reason) => return Task::ready(Err(SelectError::Failed(reason))),
        };
        let selecting = select_object(opai, selector.clone(), point, cancel);
        let selecting = match purpose {
            SelectPurpose::Click => command::spawn(Command::SelectObject, &handle, selecting),
            // At pointer rate: no span of its own, only `opai`'s unit span.
            SelectPurpose::Hover => handle.spawn(selecting.with_current_subscriber()),
        };

        cx.foreground_executor().spawn(async move {
            selecting.await.unwrap_or_else(|error| match error.is_cancelled() {
                true => Err(SelectError::Cancelled),
                false => Err(SelectError::Failed(error.to_string())),
            })
        })
    }
}

/// A preparation, on the tokio runtime: the whole, unframed photograph read through the shared decoded cache, then
/// `opai`'s preparation of Los Angeles at [`PRECISION`] on `provider`.
async fn prepare_selector(
    opai: opai::Opai,
    pipeline: Arc<Pipeline>,
    path: PathBuf,
    identity: String,
    provider: ExecutionProvider,
    reports: Mailbox,
    cancel: CancellationToken,
) -> Result<Selector, String> {
    // A selection in other pixels than the window was told about would mask the wrong photograph. The mask is drawn
    // over the photograph as it was opened, so nothing is removed from it first.
    let picture = load_source(pipeline, path, identity, None, None).await.map_err(SourceError::into_reason)?;
    let options = ExecuteOptions { provider, on_progress: Some(reports.callback()), cancel, ..Default::default() };
    let report = opai
        .prepare(&picture, DetectionVariant::LosAngeles(PRECISION), Some(options))
        .await
        .map_err(|error| error.to_string())?;
    tracing::debug!(providers = ?report, "automatic selection was prepared on these providers");
    Ok(Selector { picture, provider })
}

/// One selection, on the tokio runtime: Los Angeles at [`PRECISION`] under `point`, against the selector's photograph.
async fn select_object(
    opai: opai::Opai,
    selector: Selector,
    point: (f64, f64),
    cancel: CancellationToken,
) -> Result<Silhouette, SelectError> {
    let operation = Detection::losangeles(PRECISION, opai::Point::new(point.0 as f32, point.1 as f32));
    let options = ExecuteOptions { provider: selector.provider, cancel, ..Default::default() };
    match opai.execute(&selector.picture, &operation, Some(options)).await {
        Ok(executed) => Ok(executed.value),
        Err(InferenceError::Cancelled | InferenceError::Shutdown) => Err(SelectError::Cancelled),
        Err(error) => Err(SelectError::Failed(error.to_string())),
    }
}

/// One run, on the tokio runtime: the source read through the shared decoded cache, so the run reuses the decode the
/// canvas already made, its objects removed and framed ([`load_source`]), then `opai`'s chain at 8 bits, reporting
/// progress across both stages ([`Stages`]).
async fn run_chain(
    opai: opai::Opai,
    pipeline: Arc<Pipeline>,
    request: RunRequest,
    reports: Mailbox,
    cancel: CancellationToken,
) -> RunOutcome {
    let RunRequest { path, identity, removal, crop, operations, provider, choice } = request;
    let stages = Stages::new(removal.is_some(), operations.len());
    let progress = reports.callback();

    // Pixels other than the ones the window was told about are not enhanced under that name. The chain runs over the
    // framed photograph, under the identity its removal and its framing derive, so `opai`'s run store serves a removal
    // and a framing already run.
    let removing = removal.map(|operation| Removal {
        opai: opai.clone(),
        operation,
        options: ProcessOptions {
            provider,
            depth: OutputDepth::Eight,
            on_progress: Some(stages.removal(progress.clone())),
            cancel: cancel.clone(),
            ..Default::default()
        },
    });
    let source = match load_source(pipeline, path, identity, removing, crop).await {
        Ok(source) => source,
        Err(SourceError::Stopped) => return RunOutcome::Stopped,
        Err(error) => return RunOutcome::Failed(error.into_reason()),
    };
    if cancel.is_cancelled() {
        return RunOutcome::Stopped;
    }
    // A removal alone: the removed, framed photograph is the result, and the bar already reached its end.
    if stages.removal_alone() {
        return RunOutcome::Enhanced { picture: source, faces_failed: false, found: None, tiles: Vec::new() };
    }

    let options = ProcessOptions {
        provider,
        depth: OutputDepth::Eight,
        on_progress: Some(stages.chain(progress)),
        cancel: cancel.clone(),
        faces: keeping(choice),
        ..Default::default()
    };
    let result = process(&opai, source, &operations, options, "run").await;
    outcome(result.map(|enhanced| (enhanced.picture, enhanced.faces, enhanced.tiles)), cancel.is_cancelled())
}

/// How one indicator is shared between a removal and the chain after it: `opai`'s own rule, one equal share per
/// operation. With a removal and `k` enhancements there are `k + 1` shares; the removal's report `f` reads `f / (k+1)`
/// and the chain's `(1 + f·k) / (k+1)`, so the fraction never decreases and reaches 1 once, at the chain's end. With no
/// removal the chain's reports pass unchanged.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stages {
    removal: bool,
    operations: usize,
}

impl Stages {
    fn new(removal: bool, operations: usize) -> Self {
        Self { removal, operations }
    }

    /// Whether the removal is the whole run: no chain is run after it.
    fn removal_alone(self) -> bool {
        self.removal && self.operations == 0
    }

    /// How many equal shares the indicator is cut into.
    fn shares(self) -> f64 {
        (self.operations + usize::from(self.removal)) as f64
    }

    /// Where the removal's report `fraction` is on the shared indicator.
    fn removal_fraction(self, fraction: f64) -> f64 {
        fraction / self.shares()
    }

    /// Where the chain's report `fraction` is on the shared indicator.
    fn chain_fraction(self, fraction: f64) -> f64 {
        match self.removal {
            true => (1.0 + fraction * self.operations as f64) / self.shares(),
            false => fraction,
        }
    }

    /// `inner`, receiving the removal's reports mapped by [`Self::removal_fraction`].
    fn removal(self, inner: OnInference) -> OnInference {
        Arc::new(move |report: &InferenceProgress| {
            inner(&InferenceProgress { chain_fraction: self.removal_fraction(report.chain_fraction), ..report.clone() })
        })
    }

    /// `inner`, receiving the chain's reports mapped by [`Self::chain_fraction`].
    fn chain(self, inner: OnInference) -> OnInference {
        if !self.removal {
            return inner;
        }
        Arc::new(move |report: &InferenceProgress| {
            inner(&InferenceProgress { chain_fraction: self.chain_fraction(report.chain_fraction), ..report.clone() })
        })
    }
}

/// One export, on the tokio runtime, in this order:
///
/// 1. A stop asked already reads nothing.
/// 2. The source is read through the shared decoded cache, its objects removed at the source's own depth, and framed,
///    as [`run_chain`] reads it.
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
    let ExportRequest {
        path,
        identity,
        removal,
        crop,
        operations,
        provider,
        choice,
        destination,
        format,
        quality,
        overwrite,
        metadata,
        remove_location,
    } = request;
    let stages = Stages::new(removal.is_some(), operations.len());
    let progress = reports.clone();
    let enhancing: OnInference = Arc::new(move |report: &InferenceProgress| {
        progress.post(&ExportProgress::Enhancing(report.chain_fraction));
    });

    let removing = removal.map(|operation| Removal {
        opai: opai.clone(),
        operation,
        options: ProcessOptions {
            provider,
            // Removed at the depth the file is written at, so a 16-bit source keeps its 16 bits through the removal.
            depth: OutputDepth::Source,
            on_progress: Some(stages.removal(enhancing.clone())),
            cancel: cancel.clone(),
            ..Default::default()
        },
    });
    let source = match load_source(pipeline, path.clone(), identity, removing, crop).await {
        Ok(source) => source,
        Err(SourceError::Stopped) => return ExportOutcome::Stopped,
        Err(SourceError::Removal(error)) => return ExportOutcome::Failed(Failure::Enhance(error.to_string())),
        Err(error) => {
            let reason = error.into_reason();
            tracing::error!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %reason, "a file could not be exported");
            return ExportOutcome::Failed(Failure::Unreadable);
        }
    };

    let options = ProcessOptions {
        provider,
        // A file keeps its depth: a 16-bit source is written at 16 bits. The canvas draws at 8.
        depth: OutputDepth::Source,
        on_progress: Some(stages.chain(enhancing)),
        cancel: cancel.clone(),
        faces: keeping(choice),
        ..Default::default()
    };
    // A removal alone: the removed, framed photograph is what is written.
    let (enhanced, tiles) = if stages.removal_alone() {
        (Ok(source), Vec::new())
    } else {
        match process(&opai, source, &operations, options, "export").await {
            Ok(enhanced) => (Ok(enhanced.picture), enhanced.tiles),
            Err(error) => (Err(error), Vec::new()),
        }
    };
    let target = Target { destination, format, quality, overwrite, metadata, remove_location };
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
    metadata: MetadataChoice,
    remove_location: bool,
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
    let options = WriteOptions {
        quality: target.quality,
        overwrite: target.overwrite,
        create_parent: false,
        metadata: target.metadata,
        remove_location: target.remove_location,
    };
    match opai::export::write(&picture, &target.destination, target.format.into(), options).await {
        Ok(Written { path, bytes }) => ExportOutcome::Exported { path, bytes, tiles },
        // The filesystem's own text, which names no path: the destination is carried beside it.
        Err(WriteError::Unwritable { destination, source }) => {
            ExportOutcome::Failed(Failure::Write { destination, message: source.to_string() })
        }
        // The library's text, which names the file.
        Err(WriteError::Save(error)) => {
            tracing::error!(target: opai::logging::LOCAL_TARGET, path = %target.destination.display(), %error, "an export could not be saved");
            ExportOutcome::Failed(Failure::Write {
                destination: target.destination.clone(),
                message: error.to_string(),
            })
        }
    }
}

/// The picker's detection, on the tokio runtime: the source read, its objects removed and framed as [`run_chain`]
/// reads it, then `opai`'s detection for a face recovery under `options`: the window passes no progress and no
/// cancellation. The same removal and the same detection a run makes, so `opai`'s run store serves whichever asks
/// second.
async fn detect_faces(
    opai: opai::Opai,
    pipeline: Arc<Pipeline>,
    path: PathBuf,
    identity: String,
    removal: Option<Operation>,
    crop: Option<Crop>,
    options: ExecuteOptions,
) -> Result<Faces, String> {
    // Faces found in other pixels than the window was told about would be recorded under the wrong name. A face the
    // mask covers is removed before the detector sees the photograph, so it is never found.
    let removing = removal.map(|operation| Removal {
        opai: opai.clone(),
        operation,
        options: ProcessOptions { provider: options.provider, depth: OutputDepth::Eight, ..Default::default() },
    });
    let source = load_source(pipeline, path, identity, removing, crop).await.map_err(SourceError::into_reason)?;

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

    // Suggestions for other pixels than the window was told about would be applied under the wrong name. Autopilot
    // analyses the photograph as framed, without removing its masked objects: a mask never makes it analyse again.
    let source = load_source(pipeline, path, identity, None, crop)
        .await
        .map_err(|error| SuggestError::Failed(error.into_reason()))?;
    let options = ExecuteOptions { provider, cancel: cancel.clone(), ..Default::default() };
    let result = opai.suggest(&source, Some(&families), Some(options)).await;
    suggestion(result, cancel.is_cancelled())
}

/// A rendition, if one was made, and what the cache evicted to keep it.
type Rendered = (Option<Arc<RenderImage>>, Vec<Arc<RenderImage>>);

/// The tokio runtime's handle, or `None` with the failure logged as `what` could not be done for want of one.
fn handle_or_log(cx: &App, what: &str) -> Option<tokio::runtime::Handle> {
    runtime::handle(cx)
        .inspect_err(|reason| tracing::error!(%reason, "{what}: there is no async runtime"))
        .ok()
}

/// `opai` and the tokio runtime's handle, which a run and a detection both need. `opai` is asked for only once setup
/// is ready, which is when its global is set.
fn opai_and_runtime(cx: &App) -> Result<(opai::Opai, tokio::runtime::Handle), String> {
    let opai = cx.try_global::<Ready>().map(|ready| ready.opai.clone());
    let opai = opai.ok_or_else(|| "the application is not ready to run models".to_string())?;
    let handle = runtime::handle(cx).map_err(|reason| format!("there is no async runtime: {reason}"))?;
    Ok((opai, handle))
}

/// Why [`load_source`] has no picture.
enum LoadError {
    /// The file's bytes are no longer the ones it was opened with.
    Changed,
    /// The file could not be read or decoded.
    Unreadable(opai::image::ImageIoError),
}

/// Why [`load_source`] answered no picture.
#[derive(Debug)]
enum SourceError {
    /// The file could not be read, decoded or framed, or changed since it was opened: the reason, for the log.
    Load(String),
    /// The removal was stopped, or the runtime went down under it.
    Stopped,
    /// The removal failed.
    Removal(InferenceError),
}

impl SourceError {
    /// The reason, for a caller that tells no failure apart: the log's text.
    fn into_reason(self) -> String {
        match self {
            Self::Load(reason) => reason,
            Self::Stopped => "the removal was stopped".into(),
            Self::Removal(error) => error.to_string(),
        }
    }
}

/// The removal [`load_source`] runs before the framing: `operation` over the whole, unframed photograph, through
/// `opai`, under `options` (the reader's processor, depth, token and progress).
struct Removal {
    opai: opai::Opai,
    operation: Operation,
    options: ProcessOptions,
}

/// The photograph every reader starts from, in this order:
///
/// 1. The file at `path`, read through the shared decoded cache on the blocking pool, refused where its bytes are no
///    longer `identity`.
/// 2. With a `removal`, what its mask covers removed from the whole, unframed photograph by one `opai` process call,
///    inside a `remove_objects` span. The result's identity is the one `opai` composes from the file's and the
///    operation, so its run store serves the same removal to every later framing.
/// 3. Framed as `crop` describes: [`cropped`]'s picture, under the identity its framing derives from the photograph it
///    framed, so a removed photograph's framing is never mistaken for the unremoved one's.
///
/// Without a removal, steps 1 and 3 run on the same blocking thread, as they always have. The one loader a run, an
/// export, a detection, an analysis and a preparation reach their input through.
async fn load_source(
    pipeline: Arc<Pipeline>,
    path: PathBuf,
    identity: String,
    removal: Option<Removal>,
    crop: Option<Crop>,
) -> Result<Picture, SourceError> {
    let Some(Removal { opai, operation, options }) = removal else {
        return load_framed(pipeline, path, identity, crop).await.map_err(SourceError::Load);
    };

    let unframed = load_framed(pipeline, path, identity, None).await.map_err(SourceError::Load)?;
    let cancel = options.cancel.clone();
    let span = tracing::info_span!(target: command::TARGET, "remove_objects");
    let removed = match opai.process(&unframed, std::slice::from_ref(&operation), Some(options)).instrument(span).await
    {
        Err(InferenceError::Cancelled | InferenceError::Shutdown) => return Err(SourceError::Stopped),
        Err(error) => return Err(SourceError::Removal(error)),
        Ok(_) if cancel.is_cancelled() => return Err(SourceError::Stopped),
        Ok(removed) => removed.picture,
    };
    drop(unframed);

    let Some(crop) = crop else {
        return Ok(removed);
    };
    // As in `load_framed`: a framing is the expensive part, so it runs on the blocking pool.
    tokio::task::spawn_blocking(move || cropped(&removed, crop))
        .await
        .map_err(|error| SourceError::Load(error.to_string()))
}

/// The photograph at `path`, read through the shared decoded cache on the blocking pool, refused where its bytes are no
/// longer `identity`, then framed as `crop` describes on the same blocking thread: [`cropped`]'s picture, under the
/// identity its framing derives. [`load_source`]'s first step, and its whole work where there is no removal.
async fn load_framed(
    pipeline: Arc<Pipeline>,
    path: PathBuf,
    identity: String,
    crop: Option<Crop>,
) -> Result<Picture, String> {
    // A framing on an inference path is the expensive one (a sixty-megapixel turn is 240 million samples before the
    // first model runs), so it stays on the blocking thread that decoded the file rather than on a runtime worker.
    let loading = tokio::task::spawn_blocking(move || {
        let source = pipeline.decoded.load_blocking(&identity, &path).map_err(LoadError::Unreadable)?;
        if source.identity() != identity {
            return Err(LoadError::Changed);
        }
        Ok(match crop {
            Some(crop) => cropped(&source, crop),
            None => source,
        })
    });
    match loading.await {
        Ok(Ok(source)) => Ok(source),
        Ok(Err(LoadError::Changed)) => Err("the file changed after it was opened".into()),
        Ok(Err(LoadError::Unreadable(error))) => Err(format!("the photograph could not be read: {error}")),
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

mod pipeline;

use pipeline::Pipeline;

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
pub(crate) mod scripted;

#[cfg(test)]
mod tests;
