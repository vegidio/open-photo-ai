## Why

The GPUI `gui` now has the export dialog (slice 1), but its Save button does nothing, so the application still cannot
write a photograph to disk. The `gui-export` requirements for running a batch are met only by the frozen `gui_tauri`.

This is slice 2 of the `gui-export` series. It runs the batch: design screens **17c** (running) and **17d** (ended),
files `Screen-16c` and `Screen-16d` in the design artifact. The Failed pill's tooltip, the written size and the reveal
control are slice 3.

## What Changes

- **Save runs the queue.**
  - First, Save commits the shown format's quality from the draft to Settings.
  - Then it exports the queued files one at a time, in queue order.
  - Each file is read at its turn: its stack, framing, face choice and the processor from Settings. The naming,
    folder, overwriting, format and quality are the ones Save was pressed with.
- **A backend export seam** beside the canvas run. It runs the chain over the framed photograph at the source's own
  depth and writes the result through `opai::export::write`. It answers the path written and the bytes, a stop, or a
  failure with its cause.
  - It never touches the canvas run, its held result or its progress chip.
  - Its progress reaches only the dialog.
- **Each row moves through its stages:** Queued, Analysing, Enhancing, Writing, Done and Failed.
  - **Analysing** covers two cases. Autopilot is on and the image has never had a list: it is analysed first, joining
    an analysis already in flight. Or its stack holds a face recovery whose faces are not known at its framing: they
    are found and recorded first.
  - **Failed** is a stage only in this slice. The batch goes on to the next file.
- **The bars and the title.**
  - The row being worked on gets a 2px bar that follows its chain, and the thumbnail-surface background.
  - The 3px overall bar carries finished rows plus the current row's fraction.
  - While running, the title reads "N of M written · K remaining". Once ended, it reads "N of M written", or
    "N of M written, F failed" when any failed.
- **Locked while running.**
  - No close box, and Escape is refused. A backdrop press still never closes the dialog.
  - Every settings control is unavailable.
  - Save is unavailable, and Cancel reads **Abort**.
- **Abort.** It stops the file in progress and starts no further file. The stopped file writes nothing and goes back
  to Queued. A file already Writing finishes and reads Done. An analysis in flight for the export is stopped. A face
  detection cannot be stopped, so Abort waits for it.
- **Ended.** The buttons read **Close** and **Export again**, both secondary. Export again puts every row back to
  Queued with nothing written, and starts nothing.
- **The queue follows the row in progress** until the user scrolls it by hand. A new run follows again.
- **i18n.** The new keys, copied from `gui_tauri`'s catalogue into all fourteen `gui` locales:
  - the stage labels `export.queue.{analysing,enhancing,writing,done,failed}`;
  - `export.summary.{running,ended,endedFailed}_{one,other}`;
  - `export.settings.{abort,exportAgain}`.
- **Not in this slice:**
  - the Failed pill's red tooltip with its reason, and click-to-copy (slice 3, `gui-export-3-results`). The pill is
    drawn in its red colours, and the row keeps the cause for slice 3;
  - the written size beside the source size, and the reveal control (slice 3);
  - the `export_*` analytics events, left for the `gui-analytics` port.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-export` already requires everything this slice delivers. `gui_tauri` meets those requirements with one
exception, noted below. The change sets `skip_specs: true`. The requirements this slice meets in `gui`:

- "Saving runs the queue one file at a time and reports each file's stage", in full;
- "A file that fails does not stop the batch": the row and the title. The tooltip and the copy are slice 3;
- "The dialog cannot be dismissed while the batch runs", in full;
- "Abort ends the batch", in full;
- "An ended batch offers to close or to start again", in full;
- "The export settings decide each file's name, folder, format and quality": the remaining part, where Save commits
  the draft and every file is written at that quality;
- "Each queued row describes the file it will write": everything but the size written (slice 3);
- the export requirements on making one file: framing, depth, quality, overwriting, nothing left behind, no
  disturbance to the enhanced view, its own progress channel, and stopping. In `gui` these are met by the seam
  composing `opai`'s own calls.

**Where `gui` follows the spec rather than the reference:** the scenario "A face recovery at export" wants the row to
read Analysing while the faces are found. `gui_tauri` finds them inside the export's chain, under Enhancing. `gui`
finds them first, as this series' plan in slice 1 already said. The rule stays the one in the spec.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched.

- Every rule a written file follows is already in `opai`:
  - `Opai::process` with `OutputDepth::Source` runs the chain;
  - `export::destination_for` names the file;
  - `export::write` claims the name, saves the file and commits the claim, and leaves nothing behind when it fails;
  - `capabilities()` gives the quality ranges.

  The CLI composes the same calls (`cli/src/run.rs`, `cli/src/output.rs`).
- What `gui` adds is GUI-only:
  - the batch: one file at a time, stages, Abort and Export again. The CLI has no queue to report or abort;
  - an Autopilot analysis joined for a file that is not the current one;
  - the face detection recorded for the face picker;
  - the views.

**`rust-sak`:** nothing needed. Writing goes through `opai::export::write`, whose claim and atomic commit already
exist. Progress crosses into GPUI through `gui`'s existing `Mailbox`. Nothing here is infrastructure.

**Kit:** the existing `ui` controls only: `Progress` for both bars, `Button`, and the disabled states of `Input`,
`Select`, `Switch` and `Slider`. Following the row uses the queue's `ScrollHandle`. No raw GPUI.

**New dependencies:** none.

**Estimated size:** 12 tasks.
