//! Running the queue Save started: one file at a time, each read at its turn, and `export_finished` however the
//! batch ends.

use super::*;

/// `export_finished`, sent when it is dropped: however the batch ends. Run to the end, stopped by an Abort or a
/// failure, or dropped with its dialog's window, which cancels the batch's task where it waits and runs none of what
/// follows the wait.
pub(super) struct Finishing {
    file_count: usize,
    /// The written count last read from the batch: a file written after the dialog went away is not known here.
    exported: usize,
    /// Set only when the queue was worked through.
    completed: bool,
    began: std::time::Instant,
}

impl Finishing {
    pub(super) fn new(file_count: usize) -> Self {
        Self { file_count, exported: 0, completed: false, began: std::time::Instant::now() }
    }
}

impl Drop for Finishing {
    fn drop(&mut self) {
        crate::events::export_finished(self.file_count, self.exported, self.completed, self.began.elapsed());
    }
}

/// Runs the queue one file at a time, in queue order, until it ends: worked through, failed in part, or aborted.
/// Whatever ends it, the batch is Ended and nothing is current afterwards.
///
/// `finishing` sends `export_finished` as it ends, whatever ended it: whether people wait for a batch or abort it.
/// Failed files are not counted apart: each is already a record of its own.
pub(super) async fn run_batch(
    this: WeakEntity<ExportDialog>,
    snapshot: Snapshot,
    mut finishing: Finishing,
    cx: &mut AsyncApp,
) {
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
            Ok(ControlFlow::Continue(())) => {}
            Ok(ControlFlow::Break(())) => {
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
/// In this order:
///
/// 1. **The record.** None, or one whose bytes could not be read: Failed.
/// 2. **The processor**, the canvas run's rule: none before setup is ready, Failed.
/// 3. **Autopilot.** On, and the photograph never had a list: Analysing, joining an analysis in flight.
/// 4. **Faces.** Its list holds a face recovery whose faces are not known at its framing: Analysing while they are
///    found and recorded, rather than inside the chain.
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
) -> Result<ControlFlow<()>, Gone> {
    let record = cx.update(|cx| files::files(cx).read(cx).record(path).cloned());
    let Some(identity) = record.and_then(|record| record.identity) else {
        update(this, cx, |this, cx| this.fail(path, Failure::Unreadable, cx))?;
        return Ok(ControlFlow::Continue(()));
    };
    let generation = update(this, cx, |this, cx| this.begin(path, cx))?;

    let Some(provider) = cx.update(|cx| run::run(cx).read(cx).provider(cx)) else {
        update(this, cx, |this, cx| this.fail(path, Failure::NotReady, cx))?;
        return Ok(ControlFlow::Continue(()));
    };

    // 3. Autopilot, for a photograph that never had a list.
    if let Some(flow) = ensure_analysed(this, path, generation, cx).await? {
        return Ok(flow);
    }

    // 4. The faces a face recovery restores, where they are not known at the framing.
    if let Some(flow) = ensure_faces(this, path, &identity, provider, cx).await? {
        return Ok(flow);
    }

    // 5. The request, from what the photograph has now.
    let request = cx.update(|cx| {
        let record = files::files(cx).read(cx).record(path).cloned().ok_or(Failure::Unreadable)?;
        let stack = enhancements::enhancements(cx).read(cx).get(path).to_vec();
        let choice = faces::faces(cx).read(cx).choice(path);
        // The mask as it stands now, as the stack and the framing are: one applied while earlier files ran is used.
        let removal = crate::removal::store::removal(path, cx);
        batch::request(&record, &stack, removal, framings::get(path, cx), choice, provider, snapshot)
            .map(|request| (request, stack))
    });
    // The stack is kept for what a skipped step's warning says about it: the one the request was built from.
    let (request, stack) = match request {
        Ok(request) => request,
        Err(failure) => {
            update(this, cx, |this, cx| this.fail(path, failure, cx))?;
            return Ok(ControlFlow::Continue(()));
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
                let stage = match skipped {
                    Some(enhancement) => Stage::Warning { path, bytes, message: skipped::message(enhancement) },
                    None => Stage::Done { path, bytes },
                };
                (stage, ControlFlow::Continue(()))
            }
            // Only Abort stops an export, and the stopped file wrote nothing.
            ExportOutcome::Stopped => (Stage::Queued, ControlFlow::Break(())),
            ExportOutcome::Failed(failure) => {
                tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), ?failure, "a file was not exported");
                (Stage::Failed(failure), ControlFlow::Continue(()))
            }
        };
        this.set_stage(path, stage, cx);
        if aborted { ControlFlow::Break(()) } else { next }
    })
}

/// Step 3 of [`export_one`]: Autopilot, for a photograph that never had a list, waited for with the row Analysing.
///
/// `None` to go on with the export; otherwise what the batch does next, the row already set: halted by an Abort, or
/// failed for an analysis that did not finish.
async fn ensure_analysed(
    this: &WeakEntity<ExportDialog>,
    path: &Path,
    generation: u64,
    cx: &mut AsyncApp,
) -> Result<Option<ControlFlow<()>>, Gone> {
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
            return Ok(Some(ControlFlow::Break(())));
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
            return Ok(Some(ControlFlow::Continue(())));
        }
    }
    Ok(None)
}

/// Step 4 of [`export_one`]: the faces a face recovery restores, detected where they are not known at the framing and
/// recorded for the face picker too. A detection that fails is logged and the export goes on: the chain's own
/// detection decides, as on the canvas.
///
/// `None` to go on with the export; `Some(Break)` for an Abort that landed during the detection, the row halted.
async fn ensure_faces(
    this: &WeakEntity<ExportDialog>,
    path: &Path,
    identity: &str,
    provider: opai::ExecutionProvider,
    cx: &mut AsyncApp,
) -> Result<Option<ControlFlow<()>>, Gone> {
    let unknown_faces = cx.update(|cx| {
        let restores = enhancements::enhancements(cx)
            .read(cx)
            .get(path)
            .iter()
            .any(|enhancement| enhancement.family == Family::FaceRecovery);
        let crop = framings::get(path, cx);
        let removal = crate::removal::store::removal(path, cx);
        let framed = faces::key(identity, removal.as_ref(), crop);
        let known = faces::faces(cx)
            .read(cx)
            .get(path)
            .is_some_and(|image| image.identity == framed && image.found.is_some());
        (restores && !known).then_some((removal, crop, framed))
    });
    if let Some((removal, crop, framed)) = unknown_faces {
        let detecting = update(this, cx, |this, cx| {
            this.set_stage(path, Stage::Analysing, cx);
            backend::backend(cx).detect(path.to_path_buf(), identity.to_owned(), removal, crop, provider, cx)
        })?;
        match detecting.await {
            // Recorded for the face picker too; refused where the framing moved on meanwhile.
            Ok(found) => cx.update(|cx| faces::record(path, &framed, found.iter().copied().collect(), cx)),
            // The chain's own detection decides, as on the canvas: a file whose other enhancements apply is written.
            Err(reason) => {
                tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %reason, "the faces of an export could not be found first")
            }
        }
        // A detection cannot be stopped: an Abort during it lands here.
        if update(this, cx, |this, _| this.batch.is_aborted())? {
            update(this, cx, |this, cx| this.halt(path, cx))?;
            return Ok(Some(ControlFlow::Break(())));
        }
    }
    Ok(None)
}
