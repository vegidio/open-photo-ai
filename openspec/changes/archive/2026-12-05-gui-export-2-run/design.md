## Context

See proposal.md for why. The pieces this slice builds on:

- **Slice 1** (`gui-export-1-dialog`, archived) left:
  - `ExportDialog` with a fixed queue snapshot in pipeline order;
  - `Phase::Idle` and `Stage::Queued` as the only arms;
  - the views already match on phase and stage;
  - the quality draft as `ExportQualities`;
  - Save drawn with an empty handler marked `TODO(gui-export-2-run)`.

  The shell (`app.rs`) observes the dialog and draws its overlay: the title bar, the summary, the overall bar and the
  close box. So a notify from the dialog already redraws the title.
- **`opai`** already holds every rule a written file follows:
  - `Opai::process(&picture, &operations, ProcessOptions { depth, provider, cancel, faces, on_progress })`;
  - `export::destination_for(source, &Naming, folder) -> (PathBuf, Named)`;
  - `export::write(&picture, &destination, format, WriteOptions { quality, overwrite, create_parent })`. It claims the
    name, saves the file and commits the claim, and gives the name back on any failure or drop.
- **`gui`'s backend seam** (`images/backend.rs`):
  - `enhance`, `detect` and `suggest` each go through `load_framed`. It reads the shared decoded cache, refuses a
    rewritten file, and applies the framing on the blocking pool;
  - `Native` runs on the tokio runtime and lands on the foreground;
  - `Scripted` lets the GPUI tests answer each request by hand.
- **The canvas run** (`enhancements/run.rs`) builds its `RunRequest` from the live record, stack, framing, face choice
  and `Run::provider`. Its reports cross into GPUI through `progress::Mailbox`, latest wins, drained once a frame.
- **Autopilot** (`autopilot.rs`) analyses only the current photograph. It holds one `InFlight` per path with its
  `CancellationToken`. `land` writes the list, records a face recovery's faces, and on failure emits
  `AutopilotEvent::Failed` (a notice) and declines the current photograph.
- **Faces** (`faces/mod.rs`) keeps, per path, the faces found at a framed identity and the user's choice, and
  `faces::record` stores a detection's answer.
- **The reference**:
  - `gui_tauri/frontend/features/export/batch.ts`: the loop, `exportOne` and `routeProgress`;
  - `stores/exportBatch.ts`: phases, rows, `batchSummary`, `overallFraction` and `abort`;
  - `ExportRow.tsx` and `ExportQueue.tsx`: the pills, the bar, the current row, following;
  - `ExportSettingsPanel.tsx`: the footer and the disabled column;
  - `src/export/run.rs`: `export_with`, whose order of steps is the contract ported here;
  - `hooks/useAutopilot.ts`: `awaitAnalysis`.

## Goals / Non-Goals

**Goals:**

- Screens 17c and 17d match the running `gui_tauri` in the same state: the pills and their colours, the row bar and
  the current row, the overall bar, the title, and the footer in each phase.
- Exporting never disturbs the canvas. The canvas run, its held result and its progress chip are untouched by an
  export, and a canvas run cannot stop one.
- A file that fails or is stopped leaves nothing on disk. `opai::export::write` already guarantees this. The seam must
  not undo it, for example by claiming a name before the chain runs.
- Slice 3 can add the tooltip, the written size and the reveal control without reshaping the batch. Failed carries its
  cause, and Done carries the path written and its bytes.

**Non-Goals:**

- Composing the failure's text, the tooltip, the copy, the written size and the reveal (slice 3).
- Running files concurrently. The spec says one at a time.
- Analytics.
- Changing `opai`. If a step seems to need a new `opai` call, that is a sign the design is wrong.

## Slices

The `gui-export` series ports the export dialog (design screens 17a-17e, files `Screen-16*`) to the GPUI `gui`. It is
three slices, in order:

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-export-1-dialog` | The idle dialog, 17a and 17b. The sidebar button opens it. The queue snapshot in pipeline order. Rows with name, dimensions, types, size and a Queued pill. The settings column: affixes, Save to with the folder picker, overwrite with its footnote, format, and the quality draft. Remembered choices. Cancel. Save drawn but inert. i18n. | - | done |
| 2 | `gui-export-2-run` | 17c and 17d. A backend export seam that runs the chain at source depth and writes through `opai::export::write`, beside the canvas run without disturbing its held result. Faces found at the framing before a face recovery. Autopilot analysis for an unanalysed image. One file at a time with the stages Queued, Analysing, Enhancing, Writing, Done and Failed (failure as a stage only). Row and overall bars, and the running and ended title summaries. Locked while running: no close box, Escape refused, settings disabled. Abort. Close and Export again. Save commits the quality draft to Settings. The queue follows the row in progress. | 1 | **current** |
| 3 | `gui-export-3-results` | 17e and the rest of 17d. The Failed pill's red tooltip with the reason, and click-to-copy with its confirmation. The written size. The reveal control, with a record of the files this session's exports wrote, so that only those are revealed, and the notice when the file manager cannot open. Carried from slice 1 (found in slice 2's side-by-side check): the format list extends past the card's bottom edge and shows a checkmark on the chosen item, as the reference's does. | 1, 2 | pending |

## Decisions

### D1. The batch is GPUI-free state in `export/batch.rs`, owned by the dialog

`Batch` holds:

- `phase: Phase { Idle, Running, Ended }`;
- one `Stage` per queued path;
- `current: Option<Current>`;
- `aborted: bool`.

`Stage` gains its arms:

- `Queued`;
- `Analysing`;
- `Enhancing(f64)`, the chain's fraction;
- `Writing`;
- `Done { path, bytes }`;
- `Failed(Failure)`.

`Failure` is `Unreadable`, `NotReady`, `Analysis(Option<String>)`, `Enhance(String)` or
`Write { destination, message }`. These are the causes the reference's `describeExportError` tells apart. Slice 3
composes the text from them.

`Current` holds the path being worked on and its stop:

- the export's `CancellationToken`, once asked for;
- whether an analysis this batch is waiting on can be stopped.

Dropping `Current` cancels its token. So a dialog dropped with a batch running (the window closing) stops the file in
progress, as the reference's unmount does.

Pure functions port `batchSummary` and `overallFraction`:

- **`written`, `failed`, `remaining`.** `remaining` counts Queued rows other than the current one.
- **The overall fraction** is (Done + Failed + the current row's fraction) / total. The current row's fraction is its
  chain fraction while Enhancing, 1 while Writing, and 0 otherwise.

`reset` puts every row back to Queued and the phase to Idle.

- **Why a separate module and not fields on the dialog:** the counting rules are the spec's scenarios ("1 of 4 written
  · 2 remaining", "3 of 4 written, 1 failed"). They are unit-tested without a window, as slice 1's `queue.rs` is.
- **Why not a global store like the reference's:** the reference needed a zustand store because the title, the bar,
  the rows and the footer were separate components. In `gui` they are all drawn from the one `ExportDialog` entity,
  which the shell observes.

### D2. A backend seam of its own: `Backend::export`, beside `enhance`

```text
fn export(&self, request: ExportRequest, reports: Mailbox<ExportProgress>,
          cancel: CancellationToken, cx: &mut App) -> Task<ExportOutcome>
```

- **`ExportRequest`** holds:
  - `path`, `identity`, `crop`, `operations`, `provider` and `choice`, as `RunRequest` has them;
  - `destination`, the `PathBuf` from `destination_for`;
  - `format: ExportFormat`, from `Named::format`;
  - `quality: Option<f64>`;
  - `overwrite`.
- **`ExportProgress`** is `Enhancing(f64)` (the chain's fraction) or `Writing`.
- **`ExportOutcome`** is `Exported { path, bytes }`, `Stopped`, or `Failed(Failure)`.

`Native`'s steps are the reference's `export_with`, in order:

1. Cancelled already → `Stopped`, nothing read.
2. `load_framed` → `Failed(Unreadable)` on a read failure or a rewritten file.
3. `opai.process` with these options:
   - `depth: OutputDepth::Source`. The canvas uses `Eight`; a file keeps its depth;
   - the provider and the export's own `cancel`;
   - `faces: FaceSelection::Detect(choice.keeps)`;
   - `on_progress` posting `Enhancing(chain_fraction)` into the export's mailbox.
4. Cancelled now → `Stopped`. This is the last point a stop takes effect.
   - A cooperative chain whose steps were all served from `opai`'s run store can answer `Ok` without noticing a stop.
   - `Cancelled` or `Shutdown` → `Stopped`. Any other error → `Failed(Enhance(message))`.
5. Post `Writing`.
6. `export::write` with `create_parent: false`. A folder the user removed fails the file rather than reappearing.
   - Failures give `Failed(Write { destination, message })`.
   - `message` is the OS's text for `Unwritable`, and the library's text for `Save`, as the reference splits them.
7. `Exported { path, bytes }`.

Why each choice:

- **Why not reuse `enhance`:** `enhance` answers an 8-bit `Picture` for drawing, and it belongs to the canvas `Run`,
  whose generation, cancel and held result the spec says an export must not touch. A second method, with its own token
  and mailbox, cannot disturb the canvas by construction.
- **Why the destination is computed in `gui` and passed in:** `destination_for` is pure, and the dialog already asks it
  for each row's name. Passing the result lets the scripted backend assert the exact path and format. The CLI does the
  same: it names first, then calls `write`. The name is still *claimed* after the chain, inside `write`, so a stopped
  chain holds no file.
- **`Mailbox` becomes generic**, as `Mailbox<T = InferenceProgress>`. The canvas run's callers are unchanged. The
  export posts `ExportProgress` through the same latest-wins slot and wake. A late `Enhancing` cannot overtake
  `Writing`, because `process` has returned before `Writing` is posted.
- **`Scripted`** records each `AskedExport` with its reports handle. Tests answer it, post reports into it, and observe
  its token. A test can then drive Writing, Abort and failures without models.

### D3. The loop: one file at a time, each read at its turn

Save does three things:

1. It commits the shown format's draft quality through `settings::update`. Only the shown one: a draft left on a format
   the user moved off was never shown as what this batch writes (slice 1 D4).
2. It snapshots what Save was pressed with: the `Naming` (prefix, suffix, format), the folder, overwriting, and the now
   committed `ExportQualities`.
3. It sets `Running` and spawns the loop on the dialog.

For each queued path, in order, the loop runs these steps. It stops at once if `aborted`.

1. **The record.** No record, or one with no identity → `Failed(Unreadable)`, next file. The dialog's queue keeps
   paths, so a photograph closed by some route behind the modal fails here rather than panicking.
2. **The provider:** `Run::provider`, the saved processor resolved against what this machine offers. `None` before
   setup is ready → `Failed(NotReady)`.
3. **Analysing, Autopilot** (D4). Autopilot is on and the path has never had a list.
4. **Analysing, faces** (D5). The stack holds a face recovery, and no faces are known at the framed identity.
5. **The request.** It is built now from the live stack, framing and choice:
   - the destination and format from `destination_for` with the snapshot;
   - the quality is `quality_for(committed, format)` where `settings::export::range(format)` is `Some`, and `None` for
     a lossless format.
6. **Enhancing(0)**, then the call:
   - reports move the row;
   - `Exported` → `Done`;
   - `Stopped` → `Queued` and stop the batch;
   - `Failed` → `Failed(cause)` and go on, unless `aborted`.

When the loop ends, for whatever reason, the phase becomes `Ended` and `current` is cleared.

- **Read at the turn, not at Save**, as the reference does. An analysis in step 3 writes the stack that step 5 reads,
  and earlier files take time, so a choice made in between still counts. Nothing behind the modal can be edited, so in
  practice only the analysis changes anything.
- **The drain** is a second task. It takes the mailbox's latest report at most once a frame, as the canvas run's does.
  It applies the report only while that report's `Current` is still current, matched by a generation number. A
  trailing report then cannot move a row the batch has left, which is `routeProgress`'s rule.

### D4. Autopilot is joined, not re-asked, for a file that is not current

`Autopilot::analyse_for_export(path, cx) -> Task<Analysed>`, where `Analysed` is `Added`, `Stopped` or
`Failed(Option<String>)`. It ports `awaitAnalysis`:

- **An analysis already in flight for the path** (usually the canvas trigger's, for the current photograph) is waited
  for, not asked again. It answers `Added` if the path has a list once the entry has gone, and `Failed(None)`
  otherwise.
- **Otherwise it starts one** through the existing `analyse`, marked `quiet` on its `InFlight`. A quiet analysis that
  fails emits no `AutopilotEvent::Failed` notice and declines nothing. The batch reports it as the row's Failed. This
  is the reference's `notify: false`.
- **Abort** calls a new `Autopilot::stop(path)`. It drops the entry, which cancels its token. The waiting export then sees
  `Stopped` and puts the row back to Queued. Stopping the canvas trigger's own analysis of the current photograph is
  what the reference does too. The trigger asks again on its next pass, since the photograph still has no list.
- **A stop nobody in the batch asked for** (the analysis ended without Abort, for example because the runtime shut
  down) is not a stop of the batch. The row reads `Failed(Analysis(None))` and the batch goes on to the next file,
  rather than exporting a list the analysis never finished.

Why a method on `Autopilot` rather than calling `backend.suggest` from the dialog: the list is written in one place
(`Autopilot::apply`, the add menu's entries at the user's defaults). The trigger also must see the entry, so it does
not ask a second time for the current photograph.

### D5. Faces for a face recovery are found before the run, under Analysing

Here `gui` follows the spec's scenario "A face recovery at export" and slice 1's plan rather than the reference.

- **The reference** finds the faces inside the export's chain, under Enhancing.
- **`gui`'s rule.** Where the stack holds a face recovery and `faces` has no `found` for the path at its framed
  identity, the row reads Analysing.
  - `backend.detect(path, identity, crop, provider)` is awaited.
  - The answer is recorded through `faces::record`, so the face picker sees it too.
  - Then the run starts.
- **The run** still carries `FaceSelection::Detect(choice.keeps)`. `opai`'s run store serves the detection just made,
  so it is not computed twice.
- **A failed detection** is logged, and the file goes on to Enhancing. The chain's own detection decides, as the
  canvas does, and a file whose other enhancements apply is still written.
- **A detection cannot be stopped.** This is the existing seam's contract, and the reference's. Abort sets `aborted`,
  and the loop puts the row back to Queued when the detection answers.

### D6. Locked while running, and the footer per phase

- **The overlay** (`dialog::overlay`) reads the phase.
  - While running, the close box is not drawn and the dismissal is `Dismiss::None`, so Escape does nothing.
  - Otherwise it stays `Dismiss::Escape`. A backdrop press never closes the dialog in any phase.
  - `dismiss` itself also refuses while running, so no other route can close a running batch.
- **The settings column** passes `.disabled(running)` to both boxes, both selects, the switch and the slider. Slice 1
  built every one of them on a `ui` control that already has a disabled state. The rows then show the names being
  written.
- **The footer:**

  | Phase | Left (secondary) | Right |
  |---|---|---|
  | Idle | Cancel → close | Save (default) → D3 |
  | Running | Abort → D7 | Save (default), disabled |
  | Ended | Close → close | Export again (secondary) → `reset` |

  The 50% opacity of the disabled Save is `ui::Button`'s own disabled look, which matches `disabled:opacity-50`.

### D7. Abort

`abort` does nothing unless the batch is running. Otherwise it:

1. sets `aborted`;
2. cancels the current export's token, if one was asked for;
3. stops the current Autopilot analysis, if the batch is waiting on one (D4).

The loop does the rest after the await it is in:

- the row goes back to Queued;
- nothing more starts;
- the phase becomes Ended.

A file already Writing is past step 4 of D2, so it lands `Exported` and reads Done, which is the spec's "Aborting while
a file is written".

### D8. The rows while running, and following the current row

These measurements come from `ExportRow.tsx`:

- **The pill colours by stage:**
  - Queued: `secondary` on `foreground-dim`;
  - Analysing, Enhancing and Writing: `primary` at 14% under `primary` text;
  - Done: `success-bright` at 12% under `success-bright`;
  - Failed: red-500 at 14% under red-400, with the 12px `CircleAlert` before the label, `gap-1.25`. It has no tooltip
    and no click yet: slice 3.
- **The current row** is drawn on `surface-thumbnail`. Under its contents it gets a 2px square `ui::Progress` on
  `secondary`. Its value is the stage's fraction: the chain's while Enhancing, full while Writing, and empty while
  Analysing.
- **The overall bar** in the overlay takes D1's overall fraction.
- **Following.** `following` is set when Save starts.
  - While it holds, a change of the current row calls `queue_scroll.scroll_to_item(index)`.
  - A scroll-wheel event on the list, or a press on its scrollbar, clears it.
  - The reference also stops following on touch and on scroll keys. The `gui` list takes no keyboard focus, and the
    wheel covers touchpads.

### D9. Model sessions, providers and lifetimes

- **An export is an ordinary `Opai::process` call.** `opai`'s model registry leases its sessions under the same
  per-pool memory budgets as the canvas run's. Each lease lasts as long as that call.
- **The export's own state is its own.** It holds its own `CancellationToken`, mailbox and `Picture`. Nothing in
  `Run`, the canvas slot or the renditions cache refers to it.
- **The result is dropped** once `write` returns. It is never drawn or cached as an enhanced image, which the spec
  requires.
- **The provider** is the canvas run's rule (`Run::provider`), read at the file's turn. With Auto, `opai` falls back to
  CPU where a provider fails to build a session, as for every run.
- **Concurrency.** A canvas run and an export can be in flight at once. Which goes first depends on `opai`'s budget
  arbitration, not on `gui`. The budget sets that, not the GUI.

### D10. i18n

These keys are copied from `gui_tauri`'s `en.json` and each other locale, converted from `{{x}}` to `%{x}`, into all
fourteen `gui` locales:

- `export.queue.{analysing,enhancing,writing,done,failed}`;
- `export.summary.{running,ended,endedFailed}_{one,other}`;
- `export.settings.{abort,exportAgain}`.

`common.close` already exists. `export.queue.{writeFailed,enhanceFailed,unreadable,analysisFailed,copied}` arrive with
slice 3, which draws them.

## Crates and dependencies

- **`opai`:** untouched. The chain, the naming, the claim, the write and the quality ranges are all its existing
  public API.
- **`gui`:**
  - the batch state;
  - the `export` seam on `Native` and `Scripted`;
  - the generic `Mailbox`;
  - Autopilot's joined analysis;
  - the dialog's loop, rows, footer and locking;
  - i18n.

  The CLI composes the same `opai` calls itself and has no queue, stages, Abort, Autopilot join or face picker to
  record into. None of this is logic it would need.
- **`cli`:** untouched.
- **`rust-sak`:** none directly. Writing goes through `opai::export::write`, which already uses the filesystem helpers
  it needs. No gap was found.
- **New crates:** none. `async-channel`, used by the generic `Mailbox`, is already a `gui` dependency.

## Risks / Trade-offs

- **Two detections of one photograph at once.** Autopilot's `record_faces`, after a face-recovery suggestion, and the
  export's Analysing step (D5) can each ask for the same framing. The run store makes the second cheap once the first
  lands, but both may compute when they start together. Accepted: `faces::record` stores the same answer twice, which
  is harmless.
- **Stopping the canvas trigger's analysis on Abort** (D4) makes the current photograph be analysed again. This is the
  reference's behaviour, and the photograph had no list yet, so nothing is lost.
- **`scroll_to_item` is instant.** The reference scrolls smoothly (`behavior: "smooth"`). GPUI's `ScrollHandle` has
  no animated scroll. If the side-by-side comparison shows it, it is recorded as a gap rather than hand-animated.
- **Abort cannot interrupt a face detection** (D5) or a decode, so on a very large photograph Abort can take a moment
  to land. The button stays pressed, the batch ends as soon as the step returns, and nothing is written.
- **The spec over the reference** (D5): `gui` shows Analysing for a face detection where `gui_tauri` shows Enhancing.
  The 17c/17d comparison uses photographs whose faces are already known, or none with a face recovery, so this does
  not count as a visual gap there.

## Validation

- **Unit tests:**
  - the batch's summary and overall fraction, on the spec's scenarios;
  - `reset`;
  - the request built at a file's turn: destination, format, and quality or none;
  - `ExportProgress` ordering in the generic mailbox.
- **A `Native` test with no operations:** a real `Opai` writes a PNG of the framed source at its own depth, and a
  second run without overwriting is numbered `_1`. A test with a stop asked before the call answers `Stopped` and
  writes nothing. Models are not needed for either. A test with a 16-bit PNG source checks the written file is 16-bit.
- **GPUI tests on the scripted backend:**
  - Save commits the quality;
  - the stages and the title through a four-file batch;
  - a failure goes on to the next file;
  - Escape and the close box are refused while running;
  - the settings are disabled;
  - Abort while Enhancing, and while Writing;
  - Export again;
  - Autopilot joined;
  - faces found under Analysing;
  - the canvas run is not stopped by an export.
- **Side by side** with the running `gui_tauri` on macOS, in 17c (running) and 17d (ended with one failure), one
  application at a time.
- **Platforms:** validated on macOS only, with Auto (CoreML, falling back to CPU) and CPU. Windows and Linux, and
  CUDA and TensorRT, are untested in this slice. The seam has no platform-specific code, so it relies on `opai`'s
  existing coverage there.
