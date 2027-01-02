## Why

The GPUI `gui` can open, pick, enhance and crop photographs, but it cannot write a single one to disk. The sidebar's
"Export image(s)" button is drawn and enabled while something is picked, and it opens nothing. Exporting is the last
step of the application's only workflow, and the `gui-export` requirements for the dialog are still met only by the
frozen `gui_tauri`.

This is slice 1 of the `gui-export` series. It ports the export dialog in its idle state: design screens **17a**
(queue and settings) and **17b** (overwrite enabled), files `Screen-16` and `Screen-16b` in the design artifact.
Running the batch (17c, 17d) and the per-file results (17e) are slices 2 and 3.

## What Changes

- **The export control opens the export dialog.** The sidebar's Export button, available while at least one image is
  picked, opens a modal over the window.
  - The dialog is 1120 by 672, capped by a smaller window.
  - It closes on Escape and on its close box.
  - A press on the backdrop never closes it.
- **The title bar.**
  - "Export", followed by the batch's summary. Before any batch, that is "N files ready · nothing written yet",
    pluralised.
  - Under it, the 3px overall bar, empty.
- **The queue (left column).**
  - "Queue (N)" with "in pipeline order".
  - One row for each image picked when the dialog opened, and no other. The queue is a snapshot: picking behind the
    dialog does not change it.
  - Ordering: images whose stacks run the same families in the same order are grouped. Groups keep the drawer order of
    their first image, and images inside a group keep drawer order. Images with no enhancements form one group.
  - The list scrolls where it is longer than the column.
- **Each row describes the file it will write:**
  - a 48px thumbnail of the image as framed;
  - the file name it will be written under;
  - the framed dimensions → the dimensions after its upscale;
  - the source type → the written type;
  - the stage pill, which in this slice is always Queued;
  - the source file's size.

  The name, the written type and the slider's visibility follow the settings live as they change.
- **The export settings (right column), remembered across launches:**
  - **Filename:** a prefix and a suffix box.
  - **Save to:** a select with "Original directory" and "Browse...". Browse opens the platform's folder picker. Once
    a folder is chosen, its path is the select's value, and dismissing the picker keeps the previous choice.
  - **Allow overwriting?:** a switch. Its footnote is the dim "new files get a number" note while off, and the
    warning-coloured "will be overwritten, cannot be undone" note while on (17b).
  - **Format:** Preserve, AVIF, BMP, GIF, HEIC, JPG, PNG, TIFF, WEBP.
  - **Quality:** a 1-100 slider with its value. It is shown only while every queued file will be written in the same
    lossy format. It starts at that format's quality from Settings and is a draft. Closing the dialog discards it.
  - Defaults for a user who never chose: no affixes, the original directory, overwriting off, PNG.
- **Cancel and Save buttons.** Cancel closes the dialog. Save is drawn as designed but does nothing in this slice:
  starting the batch, and committing the quality draft to Settings, are slice 2.
- **Control extensions.** `ui::Select` gains a shown value that is not one of its offered items, for the browsed
  folder. The backend seam gains a folder picker.
- **i18n.** The `export.*` strings this slice draws, copied from `gui_tauri`'s catalogue into all fourteen `gui`
  locales. Also `dialogs.native.selectDirectory`.
- **Not in this slice:**
  - running the batch, the stages beyond Queued, the bars moving, Abort, Close and Export again, and locking the
    settings while running (slice 2, `gui-export-2-run`);
  - the Failed pill's tooltip and copy, the written size, and the reveal button (slice 3, `gui-export-3-results`);
  - the `export_*` analytics events, left for the `gui-analytics` port.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-export` already requires everything this slice delivers. Its requirements describe behaviour, not the
toolkit, and `gui_tauri` still meets them. The change sets `skip_specs: true`. The requirements this slice meets in
`gui`, in full or for the idle dialog:

- "The export control opens the export dialog for the picked images", in full;
- "Every picked image is queued, in pipeline order", in full;
- "Each queued row describes the file it will write", except the size written, which needs a written file
  (slice 3);
- "The export settings decide each file's name, folder, format and quality": the settings, their defaults, the
  footnotes, the slider's visibility, the draft and remembering across launches. Saving commits the draft and writes
  at that quality in slice 2;
- "The dialog cannot be dismissed while the batch runs": only "At no time SHALL a click outside the dialog close it".
  The rest needs a running batch (slice 2).

The design's stage pills show only Queued, Writing, Done and Failed. The spec's six stages, which `gui_tauri` draws,
stay the contract, as decided while exploring this change. Only Queued is reachable in this slice.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched.

- `opai::export` already holds every rule the dialog shows: `name_for` and `destination_for` for the names and
  folders, `FormatChoice` and `ExportFormat` for the formats, and `capabilities()` for which formats take a quality
  and their ranges. `gui` calls them in-process. Nothing is restated.
- What `gui` adds is presentation and GUI-only state: the queue snapshot and its grouping (the CLI exports what it is
  given, in argument order), the dialog's remembered choices (the CLI takes them per invocation and stores nothing),
  and the views.

**`rust-sak`:** nothing needed. The remembered choices are written through the settings file, which already writes
through `rust-sak::fs`. `rust-sak` has no folder picker and no UI, and neither belongs there.

**Kit:** the dialog, the boxes, the selects, the switch, the slider, the bars and the buttons are the existing `ui`
controls, on Kit's styled `Button` and `Input` and its base `Dialog`, `Select`, `Switch`, `Slider` and `Progress`.
No raw GPUI.

**New dependencies:** none. The folder picker is `rfd`'s `pick_folder`; `rfd` is already the file picker.

**i18n:** `export.title`, `export.settings.*`, `export.queue.{title,pipelineOrder,queued}`,
`export.summary.ready_{one,other}` and `dialogs.native.selectDirectory`, in all fourteen locales.

**Estimated size:** 13 tasks.
