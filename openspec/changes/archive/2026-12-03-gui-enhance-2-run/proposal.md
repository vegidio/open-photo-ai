## Why

Slice 1 gave each open image an enhancement list, but nothing runs it. The enhanced pane still draws the original and is
labelled Original. Until the list drives `opai::process`, the GPUI window can describe what it would do to a photograph
but never shows the result. That is the whole point of the application, and slices 3–5 (options, intensity, faces)
can't be checked by eye without it.

This is slice 2 of the `gui-enhance` series (see design.md - Slices). It is the run: list in, enhanced pixels and
progress out.

## What Changes

- **The current image's list is run.** A run starts whenever any of these change:
  - the current image's list (add or remove);
  - the current image;
  - the processor saved in Settings.

  Each new run stops the one it replaces. Removing the last enhancement, or moving to an image with none, stops the
  run in flight and starts nothing.
- **One run at a time.** The window holds the run's cancellation token, not a string name. Starting a run cancels
  the previous one, and a displaced run's outcome is dropped whatever it returns. A stopped run never replaces what
  the pane shows.
- **The enhanced pane draws the result.** When a run lands:
  - the right-hand pane (Side by Side), the whole canvas (Full), or the area right of the divider (Split) draws the
    result, fitted at the result's own dimensions;
  - its label reads *Enhanced*;
  - the original pane and its *Original* label are unchanged.

  An image with no enhancements draws the source in both panes, as today. A result stays on screen until a newer
  one lands, so editing the list never flashes the source in between. It is dropped when its image stops being the
  current one.
- **Only the latest result is held, and closing releases it.** The window keeps the decoded result of the most recent
  completed run (`opai::Picture`, shared pixels) and nothing else:
  - a later result replaces it;
  - closing its image (or *Close all*) releases it, along with its reduced renditions and their GPU sprites;
  - a run that finishes after its image was closed is not kept.
- **A progress chip on the canvas** (`gui_tauri`'s `ProgressBar`): 148×32px at the canvas's top-right, 16px in.
  - **When it shows:** from the moment a run is asked for, empty and labelled *Enhancing* until the first report.
    After that it is labelled with the enhancement's short name (*Upscale*, *Colorize*, *Light Adjust*…) and fills
    to the chain's fraction. While a model is fetched it reads *Downloading N%*, the fetch's own figure.
  - **When it goes:** absent when nothing is running.
  - **Rate:** reports are coalesced to the latest one per frame, so a tiled run's thousands of reports cost at most
    one redraw per frame.
- **Failures are reported, stops are not.**
  - A run that fails raises an error notice (*Something went wrong. Failed to enhance image.*), and the pane keeps
    what it showed.
  - A face detection that failed inside a run raises *…Failed to detect faces.* The rest of the chain still ran.
  - A run that was stopped or displaced says nothing.
- **Face recovery runs**, with its faces detected inside the run (`opai::FaceSelection::restorable()`, every face the
  library's default selection keeps). This is how the reference resolves "not run until the faces are known".
  Choosing faces, and counting them in the row, are slice 5.
- **Strings:** the following go into all fourteen locales, copied from `gui_tauri`'s catalogues:
  - `preview.progress.*`: `downloading`, the seven short names, and `enhancing`;
  - `errors.enhanceFailed` and `errors.faceDetectFailed`.
- **Not in this slice:**
  - **Opening a row's options** (slices 3–5).
  - **Choosing faces, and the face count** (slice 5).
  - **Crop.** It is not ported yet, so every run is over the whole photograph. The crop requirements in `gui-enhance`
    are met when crop is ported.
  - **Autopilot** (its own series).
  - **Analytics events** (`gui-analytics` is not ported).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-enhance` already requires what this slice delivers, and it remains the parity contract:

- "The enhancements decide what the enhanced view shows";
- "A run in progress is reported on the canvas";
- "A run that fails is reported, and a run that was stopped is not";
- "The application runs one enhancement at a time";
- "A run in flight can be stopped from the window";
- "A run reports what it is doing while it works";
- "Only the most recent enhanced result is held";
- "An enhanced result is released when its image is closed";
- "A face-recovery enhancement carries the faces it will restore", with faces found inside the run.

Several requirements are phrased for the webview boundary: results addressed by identity, a stale address refused as
"no longer held" rather than "unknown", and a bounded record of produced identities. `gui` has no such address, and
design.md D6 shows how each is met by construction. The crop requirements wait for the crop port. The change sets
`skip_specs: true`.

## Impact

**Task estimate:** 13 tasks, within the 15-task limit.

**Crates:** `gui` only. `opai` and `cli` are untouched. `opai` already publishes everything a run needs:

- `Opai::process` with `ProcessOptions` (provider, depth, `on_progress`, a `CancellationToken`, `faces`);
- `InferenceProgress` (subject, stage, chain and install fractions);
- `Enhanced` (picture, provider report, `ChainFaces`);
- `FaceSelection::restorable()`.

Everything added is window state:
- which run the window is drawing;
- which result is on screen;
- when to stop a run nobody waits for;
- how a report becomes a chip.

The CLI runs one chain per file to completion and has no current image, no displacement and no pane, so none of this
belongs in `opai`.

**rust-sak:** nothing applies. The run, its cache and its model downloads are already `opai`'s, built on rust-sak's
`ai`, `fetch` and `memo`. What this slice adds is GUI state, a progress mailbox and a reduction of in-memory pixels.
None of that is infrastructure rust-sak covers.

**Code:**
- A new `enhancements/run.rs` holds the run controller and the held result.
- `images/backend.rs` grows two seam methods: `enhance` (the native backend calls `Opai::process` on the tokio
  runtime) and `render_picture` (reduce an in-memory result). The scripted test backend implements both.
- `images/showing.rs` learns to show a held result as well as a file.
- `preview.rs` draws the result in the enhanced pane, labels it, and draws the chip from a new `progress_chip` view.
- The fourteen `crates/gui/locales/*.yml` get the new strings.

**Dependencies:** no new crate. The cancellation token is `opai`'s re-exported `CancellationToken`. `async-channel`
(already a dependency) carries outcomes back to GPUI's thread.
