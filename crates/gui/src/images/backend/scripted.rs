//! A [`Backend`] a GPUI test scripts: what the picker answers, what describing answers, and when each render lands.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{App, RenderImage, SharedString, Task};
use image::{DynamicImage, Rgb, RgbImage, RgbaImage};
use std::cell::Cell;

use opai::{
    CancellationToken, ExecutionProvider, Faces, InferenceProgress, Operation, Picture, Silhouette, Suggestion,
    Suggestions,
};

use super::{
    Backend, ExportOutcome, ExportProgress, ExportRequest, Keep, Rendition, RunOutcome, RunRequest, SelectError,
    SelectPurpose, Selector, SuggestError, SuggestRequest,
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
    /// The removal it was asked to make before the framing.
    pub removal: Option<Operation>,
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

/// One preparation of automatic selection asked for: what was asked, where its reports go, its token, and where its
/// answer goes.
pub struct AskedPreparation {
    pub path: PathBuf,
    pub identity: String,
    pub provider: ExecutionProvider,
    pub reports: Mailbox,
    pub cancel: CancellationToken,
    answer: async_channel::Sender<Result<Selector, String>>,
}

impl AskedPreparation {
    /// Answers this preparation: ready, with a selector over a small in-memory picture, or failed for the reason
    /// given. Nothing happens if its task was already dropped.
    pub fn answer(&self, answer: Result<(), String>) {
        let selector = answer.map(|()| {
            let pixels = DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 4, Rgb([90, 90, 90])));
            Selector { picture: Picture::new("/scripted", pixels, &self.identity), provider: self.provider }
        });
        let _ = self.answer.try_send(selector);
    }

    /// Reports `report` from this preparation.
    pub fn report(&self, report: &InferenceProgress) {
        self.reports.post(report);
    }
}

/// One selection asked for: the point, why, its token, and where its answer goes.
pub struct AskedSelection {
    pub point: (f64, f64),
    pub purpose: SelectPurpose,
    pub cancel: CancellationToken,
    answer: async_channel::Sender<Result<Silhouette, SelectError>>,
}

impl AskedSelection {
    /// Answers this selection with `answer`. Nothing happens if its task was already dropped.
    pub fn answer(&self, answer: Result<Silhouette, SelectError>) {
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
    /// Every preparation of automatic selection asked for, in order, answered or not.
    pub preparations: RefCell<Vec<AskedPreparation>>,
    /// Every selection asked for, in order, answered or not.
    pub selections: RefCell<Vec<AskedSelection>>,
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

    /// How many preparations of automatic selection were asked for.
    pub fn preparation_count(&self) -> usize {
        self.0.preparations.borrow().len()
    }

    /// Runs `inspect` on the preparation asked for last. Panics if none was.
    pub fn last_preparation<T>(&self, inspect: impl FnOnce(&AskedPreparation) -> T) -> T {
        inspect(self.0.preparations.borrow().last().expect("a preparation was asked for"))
    }

    /// Answers the preparation asked for last with `answer`.
    pub fn answer_preparation(&self, answer: Result<(), String>) {
        self.last_preparation(|asked| asked.answer(answer));
    }

    /// How many selections were asked for.
    pub fn selection_count(&self) -> usize {
        self.0.selections.borrow().len()
    }

    /// Runs `inspect` on the selection asked for at `index`. Panics if none was.
    pub fn selection<T>(&self, index: usize, inspect: impl FnOnce(&AskedSelection) -> T) -> T {
        inspect(self.0.selections.borrow().get(index).expect("that selection was asked for"))
    }

    /// Answers the selection asked for at `index` with `answer`.
    pub fn answer_selection(&self, index: usize, answer: Result<Silhouette, SelectError>) {
        self.selection(index, |asked| asked.answer(answer));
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
        removal: Option<Operation>,
        crop: Option<Crop>,
        provider: ExecutionProvider,
        cx: &mut App,
    ) -> Task<Result<Faces, String>> {
        let (answer, answered) = async_channel::bounded(1);
        self.0
            .detections
            .borrow_mut()
            .push(AskedDetection { path, identity, removal, crop, provider, answer });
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

    fn prepare_selection(
        &self,
        path: PathBuf,
        identity: String,
        provider: ExecutionProvider,
        reports: Mailbox,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Selector, String>> {
        let (answer, answered) = async_channel::bounded(1);
        self.0
            .preparations
            .borrow_mut()
            .push(AskedPreparation { path, identity, provider, reports, cancel, answer });
        // Dropped unanswered, it is a failure, as a runtime going down is.
        cx.foreground_executor()
            .spawn(async move { answered.recv().await.unwrap_or_else(|_| Err("the preparation was dropped".into())) })
    }

    fn select(
        &self,
        _: &Selector,
        point: (f64, f64),
        purpose: SelectPurpose,
        cancel: CancellationToken,
        cx: &mut App,
    ) -> Task<Result<Silhouette, SelectError>> {
        let (answer, answered) = async_channel::bounded(1);
        self.0.selections.borrow_mut().push(AskedSelection { point, purpose, cancel, answer });
        // Dropped unanswered, it is a cancellation, as a runtime going down is.
        cx.foreground_executor()
            .spawn(async move { answered.recv().await.unwrap_or(Err(SelectError::Cancelled)) })
    }
}
