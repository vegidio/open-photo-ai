//! The export batch: where it is, the stage each queued file is at, what Abort would stop, and the request each file
//! is exported with. GPUI-free, so the counting rules the title and the bars draw from are tested on their own.
//!
//! The title, the bars, the rows and the footer are all drawn from the one
//! [`ExportDialog`](super::dialog::ExportDialog), which owns its [`Batch`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use opai::export::{MetadataChoice, Naming, destination_for};
use opai::{CancellationToken, ExecutionProvider, Operation};
use rust_i18n::t;

use crate::enhancements::Enhancement;
use crate::faces::FaceChoice;
use crate::images::backend::ExportRequest;
use crate::images::crop::Crop;
use crate::images::{ImageRecord, file_name_lossy};
use crate::settings::export::{ExportQualities, quality_for};

/// Where a batch is: before Save, while it runs, or once it finished, failed in part or was aborted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Nothing has been written by this batch yet.
    Idle,
    /// Files are being exported, one at a time.
    Running,
    /// The batch is over, whatever ended it.
    Ended,
}

/// Why a file was not exported: the causes [`describe`] tells apart and composes the Failed pill's text from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The photograph's bytes could not be read, it was closed, or it was rewritten since it was opened.
    Unreadable,
    /// Setup is not ready, so nothing can run.
    NotReady,
    /// The Autopilot analysis it waited on failed, with `opai`'s reason where one is known.
    Analysis(Option<String>),
    /// Its enhancements could not be run, for the reason given.
    Enhance(String),
    /// The result could not be written to `destination`: the filesystem's text, or the encoder's.
    Write { destination: PathBuf, message: String },
}

impl Failure {
    /// The failure as the `export` action's span carries it: a fixed, untranslated reason. Never the detail, which
    /// can name the photograph, the destination or a file the library read.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Unreadable => "the photograph could not be read",
            Self::NotReady => "the application is not ready to run models",
            Self::Analysis(_) => "the Autopilot analysis failed",
            Self::Enhance(_) => "the enhancements could not be run",
            Self::Write { .. } => "the result could not be written",
        }
    }
}

/// What a Failed row says: the tooltip draws it and a click copies it.
///
/// A translated sentence, then the untranslated detail where there is one: the operating system's or the library's own
/// text, a diagnostic to be copied into a bug report, which nobody could search for translated. A write names the file
/// and the folder of the destination asked for. [`Failure::NotReady`] is this window's own mistake rather than the
/// user's, and carries its kind, `notReady`, for the report.
///
/// Composed each time it is drawn rather than once when the row fails, so a language changed while the dialog is up
/// re-words it; the click composes it the same way, so what is copied is what the bubble shows.
pub fn describe(failure: &Failure) -> String {
    match failure {
        Failure::Unreadable => t!("export.queue.unreadable").to_string(),
        Failure::NotReady => followed_by(t!("export.queue.enhanceFailed").to_string(), Some("notReady")),
        Failure::Analysis(reason) => followed_by(t!("export.queue.analysisFailed").to_string(), reason.as_deref()),
        Failure::Enhance(message) => followed_by(t!("export.queue.enhanceFailed").to_string(), Some(message)),
        Failure::Write { destination, message } => {
            let name = file_name_lossy(destination);
            let folder = destination.parent().map(|folder| folder.display().to_string()).unwrap_or_default();
            let written = t!("export.queue.writeFailed", name = name, folder = folder).to_string();
            followed_by(written, Some(message))
        }
    }
}

/// `sentence`, followed by a space and `detail` where there is one. An empty detail is none.
fn followed_by(sentence: String, detail: Option<&str>) -> String {
    match detail {
        Some(detail) if !detail.is_empty() => format!("{sentence} {detail}"),
        _ => sentence,
    }
}

/// Where one queued file is.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    Queued,
    /// Being analysed before it is enhanced: by Autopilot, or to find the faces a face recovery needs.
    Analysing,
    /// Its enhancements are running, this far through the chain, in `0..=1`.
    Enhancing(f64),
    Writing,
    /// Written to `path`, the numbered name where one was taken, in `bytes`.
    Done {
        path: PathBuf,
        bytes: u64,
    },
    /// Written to `path` in `bytes`, as [`Done`](Self::Done) is, but one of its enhancements was skipped: `message` is
    /// what the enhancement list says about the first of them in apply order.
    Warning {
        path: PathBuf,
        bytes: u64,
        message: String,
    },
    Failed(Failure),
}

impl Stage {
    /// Where a written row's file is, and how large: Done or Warning.
    pub fn written(&self) -> Option<(&Path, u64)> {
        match self {
            Self::Done { path, bytes } | Self::Warning { path, bytes, .. } => Some((path, *bytes)),
            _ => None,
        }
    }
}

/// The file being worked on, and what an Abort has to stop for it.
#[derive(Debug)]
pub struct Current {
    pub path: PathBuf,
    /// Tells this file's progress reports from a trailing report of a file the batch has left.
    pub generation: u64,
    /// The export's token, once its export is asked for.
    pub cancel: Option<CancellationToken>,
    /// Whether the batch is waiting on an Autopilot analysis of it, which Abort stops. A face detection cannot be
    /// stopped, and is not marked.
    pub analysing: bool,
}

impl Drop for Current {
    /// A file the batch lets go of is stopped, whatever the reason: finished, aborted, or the dialog dropped with the
    /// batch running.
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
    }
}

/// What the title bar summarises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub total: usize,
    /// Every row written, those with a warning included.
    pub written: usize,
    pub failed: usize,
    /// The rows written with a warning.
    pub warned: usize,
    /// The rows still Queued, less the one being worked on.
    pub remaining: usize,
}

/// One export batch over a fixed queue.
#[derive(Debug)]
pub struct Batch {
    phase: Phase,
    queue: Vec<PathBuf>,
    /// One per queued path, in queue order.
    stages: Vec<Stage>,
    current: Option<Current>,
    /// Whether Abort was pressed during this batch. The loop reads it after every await.
    aborted: bool,
    /// The generation of the newest file begun.
    generation: u64,
}

impl Batch {
    /// An idle batch over `queue`, every row Queued.
    pub fn new(queue: Vec<PathBuf>) -> Self {
        let stages = vec![Stage::Queued; queue.len()];
        Self { phase: Phase::Idle, queue, stages, current: None, aborted: false, generation: 0 }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn queue(&self) -> &[PathBuf] {
        &self.queue
    }

    pub fn is_aborted(&self) -> bool {
        self.aborted
    }

    pub fn current(&self) -> Option<&Current> {
        self.current.as_ref()
    }

    /// The current file, if it is still the one of `generation`.
    pub fn current_at(&mut self, generation: u64) -> Option<&mut Current> {
        self.current.as_mut().filter(|current| current.generation == generation)
    }

    /// The stage of the queued `path`: Queued for a path not in the queue.
    pub fn stage(&self, path: &Path) -> &Stage {
        self.index(path).map_or(&Stage::Queued, |index| &self.stages[index])
    }

    /// The stage of the file at `index` in the queue, without searching for it: what a row drawn from the queue's
    /// own order reads, so drawing every row is linear in the queue.
    ///
    /// # Panics
    ///
    /// If `index` is not a place in the queue.
    pub fn stage_at(&self, index: usize) -> &Stage {
        &self.stages[index]
    }

    fn index(&self, path: &Path) -> Option<usize> {
        self.queue.iter().position(|queued| queued == path)
    }

    /// Moves the queued `path` to `stage`.
    pub fn set(&mut self, path: &Path, stage: Stage) {
        if let Some(index) = self.index(path) {
            self.stages[index] = stage;
        }
    }

    /// Starts the batch: running, and not aborted.
    pub fn start(&mut self) {
        self.phase = Phase::Running;
        self.aborted = false;
    }

    /// Makes `path` the file being worked on, under a new generation, which it answers.
    pub fn begin(&mut self, path: &Path) -> u64 {
        self.generation += 1;
        self.current =
            Some(Current { path: path.to_path_buf(), generation: self.generation, cancel: None, analysing: false });
        self.generation
    }

    /// Lets go of the file being worked on.
    pub fn end_current(&mut self) {
        self.current = None;
    }

    /// Ends the batch, whatever ended it.
    pub fn finish(&mut self) {
        self.current = None;
        self.phase = Phase::Ended;
    }

    /// Every row Queued again and nothing written, for Export again. Starts nothing.
    pub fn reset(&mut self) {
        self.current = None;
        self.stages.fill(Stage::Queued);
        self.phase = Phase::Idle;
        self.aborted = false;
    }

    /// Abort: a no-op unless the batch is running. Otherwise marks it aborted, cancels the current export's token, and
    /// answers the path whose Autopilot analysis the batch is waiting on, for the caller to stop. The loop does the
    /// rest after the await it is in.
    pub fn abort(&mut self) -> Option<PathBuf> {
        if self.phase != Phase::Running {
            return None;
        }
        self.aborted = true;
        let current = self.current.as_ref()?;
        if let Some(cancel) = &current.cancel {
            cancel.cancel();
        }
        current.analysing.then(|| current.path.clone())
    }

    /// The counts behind the title's summary.
    pub fn summary(&self) -> Summary {
        let mut summary = Summary { total: self.queue.len(), written: 0, failed: 0, warned: 0, remaining: 0 };
        let current = self.current.as_ref().map(|current| current.path.as_path());
        for (path, stage) in self.queue.iter().zip(&self.stages) {
            match stage {
                Stage::Done { .. } => summary.written += 1,
                Stage::Warning { .. } => {
                    summary.written += 1;
                    summary.warned += 1;
                }
                Stage::Failed(_) => summary.failed += 1,
                Stage::Queued if current != Some(path.as_path()) => summary.remaining += 1,
                _ => {}
            }
        }
        summary
    }

    /// How far the whole batch is, in `0..=1`: the finished rows, Done or Failed, plus the fraction of the row being
    /// worked on, over the number of rows.
    #[cfg(test)]
    pub fn overall_fraction(&self) -> f64 {
        self.fraction_of(&self.summary())
    }

    /// [`Self::overall_fraction`] from a `summary` of this batch already counted, so a frame that draws both the title
    /// and the bar counts the rows once.
    pub fn fraction_of(&self, summary: &Summary) -> f64 {
        let Summary { total, written, failed, .. } = *summary;
        if total == 0 {
            return 0.0;
        }
        let current = self.current.as_ref().map_or(0.0, |current| row_fraction(self.stage(&current.path)));
        (written + failed) as f64 / total as f64 + current / total as f64
    }
}

/// How far one row is: its chain's fraction while Enhancing, all of it once Writing, none otherwise.
pub fn row_fraction(stage: &Stage) -> f64 {
    match stage {
        Stage::Enhancing(fraction) => fraction.clamp(0.0, 1.0),
        Stage::Writing => 1.0,
        _ => 0.0,
    }
}

/// What Save was pressed with: what names each file, where it goes, whether it may replace a file, and the qualities
/// committed to the settings. The column cannot change while the batch runs, so these are the ones every file is
/// written with.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub naming: Naming,
    pub folder: Option<PathBuf>,
    pub overwrite: bool,
    pub qualities: ExportQualities,
    /// Whether each file keeps its source's metadata.
    pub metadata: MetadataChoice,
    /// Whether the metadata kept leaves out where the photograph was taken.
    pub remove_location: bool,
    /// The queued files written under a numbered name even with [`overwrite`](Self::overwrite) on: those whose
    /// destination clashes with something else in the same batch ([`colliding`]).
    pub numbered: HashSet<PathBuf>,
}

/// The files of `queue` whose destination clashes with something else in the same batch, and so must not overwrite.
///
/// A destination clashes when it is **another** queued file's source (overwriting it would destroy a photograph before,
/// or after, it is exported) or a destination an earlier queued file already takes (the second would replace the
/// first's export). A file whose destination is its own source does not clash: that is the in-place overwrite the
/// option exists for. Files on disk outside the batch are not considered here: overwriting them is the option's job.
pub fn colliding(queue: &[PathBuf], naming: &Naming, folder: Option<&Path>) -> HashSet<PathBuf> {
    let sources: HashSet<&Path> = queue.iter().map(PathBuf::as_path).collect();
    let mut taken = HashSet::new();
    let mut numbered = HashSet::new();

    for path in queue {
        let (destination, _) = destination_for(path, naming, folder);
        let clobbers_a_source = destination != *path && sources.contains(destination.as_path());
        if clobbers_a_source || !taken.insert(destination) {
            numbered.insert(path.clone());
        }
    }

    numbered
}

/// The request a file is exported with, built at its turn: its live `record`, `stack`, `removal` (its mask's, if it
/// carries one), framing (`crop`) and face `choice`, the `provider` read then, and what Save was pressed with.
///
/// The destination and the format are `opai::export::destination_for`'s. The quality is the committed one for a format
/// that takes a quality, and `None` for a lossless one.
///
/// # Errors
///
/// [`Failure::Unreadable`] for a record with no identity, whose pixels nothing can address, and
/// [`Failure::Enhance`] for a stack whose operation no longer builds.
pub fn request(
    record: &ImageRecord,
    stack: &[Enhancement],
    removal: Option<Operation>,
    crop: Option<Crop>,
    choice: FaceChoice,
    provider: ExecutionProvider,
    snapshot: &Snapshot,
) -> Result<ExportRequest, Failure> {
    let identity = record.identity.clone().ok_or(Failure::Unreadable)?;
    let operations = stack
        .iter()
        .map(Enhancement::operation)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| Failure::Enhance(error.to_string()))?;
    let (destination, named) = destination_for(&record.path, &snapshot.naming, snapshot.folder.as_deref());
    let quality = quality_for(&snapshot.qualities, named.format).map(f64::from);

    Ok(ExportRequest {
        path: record.path.clone(),
        identity,
        removal,
        crop,
        operations,
        provider,
        choice,
        destination,
        format: named.format,
        quality,
        overwrite: snapshot.overwrite && !snapshot.numbered.contains(&record.path),
        metadata: snapshot.metadata,
        remove_location: snapshot.remove_location,
    })
}

#[cfg(test)]
mod tests {
    use opai::export::{ExportFormat, FormatChoice};

    use super::*;
    use crate::images::test_record;
    use crate::settings::export::range;

    fn queue() -> Vec<PathBuf> {
        ["/p/a.jpg", "/p/b.jpg", "/p/c.jpg", "/p/d.jpg"].map(PathBuf::from).to_vec()
    }

    fn done() -> Stage {
        Stage::Done { path: "/out/x.png".into(), bytes: 10 }
    }

    /// A running batch over [`queue`] with the first `stages` set, in order, and the row after them current.
    fn running(stages: &[Stage]) -> Batch {
        let mut batch = Batch::new(queue());
        batch.start();
        let paths = queue();
        for (path, stage) in paths.iter().zip(stages) {
            batch.set(path, stage.clone());
        }
        if let Some(next) = paths.get(stages.len()) {
            batch.begin(next);
        }
        batch
    }

    #[test]
    fn the_second_of_four_enhancing_after_one_done_is_one_written_and_two_remaining() {
        let mut batch = running(&[done()]);
        batch.set(Path::new("/p/b.jpg"), Stage::Enhancing(0.2));

        assert_eq!(batch.summary(), Summary { total: 4, written: 1, failed: 0, warned: 0, remaining: 2 });
    }

    #[test]
    fn the_current_row_is_not_remaining_while_it_is_still_queued() {
        let batch = running(&[done()]);

        assert_eq!(batch.summary().remaining, 2);
    }

    #[test]
    fn four_done_is_a_full_bar_and_four_written() {
        let mut batch = running(&[done(), done(), done(), done()]);
        batch.finish();

        assert_eq!(batch.summary().written, 4);
        assert_eq!(batch.overall_fraction(), 1.0);
        assert_eq!(batch.phase(), Phase::Ended);
    }

    #[test]
    fn three_done_and_one_failed_is_three_written_and_one_failed() {
        let mut batch = running(&[done(), Stage::Failed(Failure::Unreadable), done(), done()]);
        batch.finish();

        assert_eq!(batch.summary(), Summary { total: 4, written: 3, failed: 1, warned: 0, remaining: 0 });
        assert_eq!(batch.overall_fraction(), 1.0, "a failed row is not finished on the bar");
    }

    #[test]
    fn enhancing_at_a_half_on_the_second_of_four_is_three_eighths_of_the_way() {
        let mut batch = running(&[done()]);
        batch.set(Path::new("/p/b.jpg"), Stage::Enhancing(0.5));

        assert_eq!(batch.overall_fraction(), 0.375);

        batch.set(Path::new("/p/b.jpg"), Stage::Writing);
        assert_eq!(batch.overall_fraction(), 0.5, "a row being written is not all of its share");
        batch.set(Path::new("/p/b.jpg"), Stage::Analysing);
        assert_eq!(batch.overall_fraction(), 0.25, "a row being analysed counts for something");
    }

    #[test]
    fn reset_puts_every_row_back_to_queued_and_idle() {
        let mut batch = running(&[done(), Stage::Failed(Failure::NotReady)]);
        batch.set(Path::new("/p/c.jpg"), Stage::Enhancing(0.3));
        let _ = batch.abort();
        batch.finish();

        batch.reset();

        assert_eq!(batch.phase(), Phase::Idle);
        assert!(!batch.is_aborted());
        assert!(batch.current().is_none());
        assert!(queue().iter().all(|path| *batch.stage(path) == Stage::Queued));
        assert_eq!(batch.summary(), Summary { total: 4, written: 0, failed: 0, warned: 0, remaining: 4 });
    }

    #[test]
    fn abort_cancels_the_current_token_and_names_an_analysis_to_stop_only_while_running() {
        let mut idle = Batch::new(queue());
        assert_eq!(idle.abort(), None);
        assert!(!idle.is_aborted(), "an idle batch was aborted");

        let mut batch = running(&[]);
        let token = CancellationToken::new();
        batch.current_at(1).expect("the first is current").cancel = Some(token.clone());
        assert_eq!(batch.abort(), None);
        assert!(batch.is_aborted() && token.is_cancelled());

        let mut waiting = running(&[]);
        waiting.current_at(1).unwrap().analysing = true;
        assert_eq!(waiting.abort(), Some(PathBuf::from("/p/a.jpg")));
    }

    #[test]
    fn letting_go_of_the_current_file_cancels_its_token() {
        let mut batch = running(&[]);
        let token = CancellationToken::new();
        batch.current_at(1).unwrap().cancel = Some(token.clone());

        drop(batch);

        assert!(token.is_cancelled(), "a batch dropped while running left its export going");
    }

    #[test]
    fn a_report_for_a_file_the_batch_has_left_finds_no_current() {
        let mut batch = running(&[]);
        let first = batch.current().unwrap().generation;
        batch.begin(Path::new("/p/b.jpg"));

        assert!(batch.current_at(first).is_none());
    }

    // gui-export-3 1.1

    #[test]
    fn a_write_names_the_file_and_the_folder_then_the_os_text() {
        let failure =
            Failure::Write { destination: "/exports/photo-opai.webp".into(), message: "Permission denied".into() };

        assert_eq!(describe(&failure), "Couldn't write photo-opai.webp to /exports. Permission denied");
    }

    #[test]
    fn an_analysis_with_no_reason_is_the_sentence_alone() {
        assert_eq!(describe(&Failure::Analysis(None)), "Autopilot couldn't analyse this image.");
        assert_eq!(
            describe(&Failure::Analysis(Some(String::new()))),
            "Autopilot couldn't analyse this image.",
            "an empty reason left a trailing space"
        );
    }

    #[test]
    fn an_analysis_and_an_enhancement_end_with_their_detail() {
        assert_eq!(
            describe(&Failure::Analysis(Some("the model is missing".into()))),
            "Autopilot couldn't analyse this image. the model is missing"
        );
        assert_eq!(
            describe(&Failure::Enhance("the chain failed".into())),
            "Couldn't enhance this image. the chain failed"
        );
    }

    #[test]
    fn unreadable_reads_alone_and_not_ready_names_its_kind() {
        assert_eq!(describe(&Failure::Unreadable), "Couldn't read this image.");
        assert_eq!(describe(&Failure::NotReady), "Couldn't enhance this image. notReady");
    }

    // 1.2

    fn snapshot(format: FormatChoice, folder: Option<&str>, qualities: ExportQualities) -> Snapshot {
        Snapshot {
            naming: Naming { prefix: String::new(), suffix: String::new(), format },
            folder: folder.map(PathBuf::from),
            overwrite: false,
            qualities,
            metadata: MetadataChoice::Keep,
            remove_location: false,
            numbered: HashSet::new(),
        }
    }

    fn built(path: &str, snapshot: &Snapshot) -> ExportRequest {
        request(
            &test_record(path, 400, 300),
            &[],
            None,
            None,
            FaceChoice::default(),
            ExecutionProvider::Cpu,
            snapshot,
        )
        .expect("the request builds")
    }

    #[test]
    fn webp_at_a_committed_seventy_is_written_at_seventy() {
        let mut qualities = ExportQualities::default();
        qualities.set(ExportFormat::Webp, Some(70));

        let request = built("/p/a.jpg", &snapshot(ExportFormat::Webp.into(), None, qualities));

        assert_eq!(request.format, ExportFormat::Webp);
        assert_eq!(request.quality, Some(70.0));
        assert_eq!(request.destination, Path::new("/p/a.webp"));
    }

    #[test]
    fn a_lossy_format_never_chosen_is_written_at_its_published_default() {
        let request = built("/p/a.jpg", &snapshot(ExportFormat::Jpeg.into(), None, ExportQualities::default()));

        let default = range(ExportFormat::Jpeg).expect("JPEG takes a quality").default;
        assert_eq!(request.quality, Some(f64::from(default)));
    }

    #[test]
    fn png_is_written_without_a_quality() {
        let request = built("/p/a.jpg", &snapshot(ExportFormat::Png.into(), None, ExportQualities::default()));

        assert_eq!((request.format, request.quality), (ExportFormat::Png, None));
    }

    #[test]
    fn a_browsed_folder_holds_the_destination() {
        let request = built(
            "/p/beach.jpg",
            &snapshot(ExportFormat::Png.into(), Some("/exports"), ExportQualities::default()),
        );

        assert_eq!(request.destination, Path::new("/exports/beach.png"));
    }

    #[test]
    fn preserve_on_a_nef_writes_a_tiff() {
        let request = built("/p/shot.nef", &snapshot(FormatChoice::Preserve, None, ExportQualities::default()));

        assert_eq!(request.format, ExportFormat::Tiff);
        assert_eq!(request.destination, Path::new("/p/shot.tiff"));
        assert_eq!(request.quality, None);
    }

    #[test]
    fn the_request_carries_the_live_stack_framing_choice_and_provider() {
        use crate::images::crop::tests::crop;

        let record = test_record("/p/a.jpg", 400, 300);
        let stack = [crate::enhancements::new_enhancement(
            opai::Family::Denoise,
            &record,
            &crate::settings::Settings::default(),
        )
        .unwrap()];
        let framing = crop(10, 10, 100, 80, 0, false, false);
        let snapshot = Snapshot { overwrite: true, ..snapshot(ExportFormat::Png.into(), None, Default::default()) };

        let request =
            request(&record, &stack, None, Some(framing), FaceChoice::default(), ExecutionProvider::Auto, &snapshot)
                .unwrap();

        assert_eq!(request.operations, [stack[0].operation().unwrap()]);
        assert_eq!(request.crop, Some(framing));
        assert_eq!(request.provider, ExecutionProvider::Auto);
        assert_eq!(request.identity, record.identity.unwrap());
        assert!(request.overwrite);
    }

    #[test]
    fn a_record_with_no_identity_is_unreadable() {
        let mut record = test_record("/p/a.jpg", 400, 300);
        record.identity = None;
        let snapshot = snapshot(ExportFormat::Png.into(), None, ExportQualities::default());

        let refused = request(&record, &[], None, None, FaceChoice::default(), ExecutionProvider::Cpu, &snapshot);

        assert_eq!(refused.unwrap_err(), Failure::Unreadable);
    }

    // Clashes inside one batch.

    fn naming(format: FormatChoice) -> Naming {
        Naming { prefix: String::new(), suffix: String::new(), format }
    }

    fn paths(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_file_whose_export_would_replace_another_queued_source_is_numbered() {
        // a.jpg exported as PNG would replace a.png before a.png is exported.
        let numbered = colliding(&paths(&["/p/a.jpg", "/p/a.png"]), &naming(ExportFormat::Png.into()), None);

        assert_eq!(numbered, HashSet::from([PathBuf::from("/p/a.jpg")]));
    }

    #[test]
    fn a_later_file_never_replaces_an_earlier_queued_source_either() {
        let numbered = colliding(&paths(&["/p/a.png", "/p/a.jpg"]), &naming(ExportFormat::Png.into()), None);

        assert_eq!(numbered, HashSet::from([PathBuf::from("/p/a.jpg")]));
    }

    #[test]
    fn two_files_named_alike_in_one_folder_keep_both_exports() {
        let numbered = colliding(
            &paths(&["/x/IMG_1.jpg", "/y/IMG_1.jpg"]),
            &naming(ExportFormat::Png.into()),
            Some(Path::new("/out")),
        );

        assert_eq!(numbered, HashSet::from([PathBuf::from("/y/IMG_1.jpg")]));
    }

    #[test]
    fn a_file_replacing_its_own_original_is_not_a_clash() {
        let numbered = colliding(&paths(&["/p/a.jpg", "/p/b.png"]), &naming(FormatChoice::Preserve), None);

        assert!(numbered.is_empty());
    }

    #[test]
    fn every_file_is_written_with_the_snapshots_metadata_choices() {
        let base = snapshot(ExportFormat::Png.into(), None, Default::default());
        let request = built("/p/a.jpg", &base);
        assert_eq!((request.metadata, request.remove_location), (MetadataChoice::Keep, false));

        let snapshot = Snapshot { remove_location: true, ..base.clone() };
        assert!(built("/p/a.jpg", &snapshot).remove_location);
        let snapshot = Snapshot { metadata: MetadataChoice::None, ..base };
        assert_eq!(built("/p/a.jpg", &snapshot).metadata, MetadataChoice::None);
    }

    #[test]
    fn a_numbered_file_does_not_overwrite_even_when_overwriting_is_on() {
        let base = snapshot(ExportFormat::Png.into(), None, ExportQualities::default());
        let snapshot = Snapshot { overwrite: true, numbered: HashSet::from([PathBuf::from("/p/a.jpg")]), ..base };

        assert!(!built("/p/a.jpg", &snapshot).overwrite);
        assert!(built("/p/b.jpg", &snapshot).overwrite);
    }
}
