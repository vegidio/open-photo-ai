## Context

See proposal.md (Why) and `specs/gui-object-removal`. Facts this design rests on:

- **The design (Claude Design artifact "Open Photo AI").** The served artifact names these screens 19b and 19c in its
  file list. Their titles read "20a · Object Removal" and "20b · Object Removal — detecting object", and this document
  uses the 20a/20b names.
  - **In 20b, with Auto chosen,** the brush-size slider is gone and the hint reads Auto's text. The pointer is a
    crosshair.
  - **The hover outline in 20b** is the object's path, filled in the mask colour at 0.15 opacity, with a dashed light
    (`#fafafa`) stroke.
  - **The hover label** sits above the object, centred on it and lifted by its own height: 12px text, padded 3×8px,
    6px radius, `rgba(9,9,11,.85)` background and a `#3f3f46` border. It reads "Click to add", or "Click to erase" in
    Erase mode.
  - **The progress chip** sits 16px from the canvas area's bottom-left corner. It is 148×28px with an 8px radius:
    a `#27272a` track, a `#009aff` fill at the fraction, and a 12px medium `#09090b` label centred on it
    ("Downloading 50%"), raised by a drop shadow.
- **`opai` (slice 2) already offers everything this slice calls:**
  - `Opai::prepare(&Picture, DetectionVariant, Option<ExecuteOptions>)`. It installs the graphs, opens the sessions
    and encodes the photograph. Its install progress is reported as `Stage::Installing`, then opening and encoding as
    `Stage::Running`, with a `chain_fraction` that never moves back. A cancellation keeps nothing.
  - `Opai::execute(&Picture, &Detection::losangeles(p, point), ..)`, which gives `Executed<Silhouette>`.
    - A cancellation before the decoder starts skips the decoder.
    - Every call opens a unit span and logs at info.
    - The encoding is kept in the backend's store, keyed by picture identity, encoder and provider, for 15 minutes
      after its last use.
  - `Silhouette`: `is_empty`, `bounds()` (a conservative box in photograph pixels), `render(w, h)`, `add_to` and
    `subtract_from`. The last two render at the mask's full size.
- **`gui` (slice 3):**
  - `RemovalCanvas` owns the dialog's copy of the `Mask`, its `History` (`begin`/`touch`/`end` tile patches) and the
    view. It also owns `Framing::{to_framed, to_photo}` and `Layout::{to_framed, plate}`.
  - The press handler already branches on `Tool::Brush`.
  - `RemovalDialog::set_tool` refuses anything but Brush. The Auto segment is disabled, with the `removal.autoSoon`
    tooltip. `RemovalPrefs::opened_tool()` always returns Brush.
  - The locale strings `hintPaintAuto` and `hintEraseAuto` already exist in all 14 locales.
- **The backend seam** (`images/backend.rs`): a `Backend` trait with `Native` and `Scripted` implementations.
  - `load_framed(pipeline, path, identity, None)` reads the unframed photograph through the shared decoded cache.
    `Picture` shares its pixels through an `Arc`.
  - Work is spawned on the tokio runtime through `command::spawn(Command::…)`, which opens the action's span.
  - Progress crosses into GPUI through `Mailbox`/`drain`, where the latest report wins, at most once per frame.
  - The processor is resolved by `performance::effective(settings.processor, providers)`, as `Run::provider` does.
- **GPUI 0.3.14** `PathBuilder` can fill and stroke, and supports `dash_array`. **GPUI-Kit 0.11.0** `Tag` implements
  `Styled`.

## Goals / Non-Goals

**Goals:**

- Auto that feels immediate once prepared:
  - the outline appears within a few frames of the pointer resting;
  - a click lands within about 200 ms on a 24 MP photograph on Apple Silicon.
- Clicks and the outline that are exact through any framing, because they reuse slice 3's maps.
- No new state in `opai`, and nothing pinned beyond what slice 2's lifetime rules already keep.

**Non-Goals:**

- Several points, boxes or negative points per selection. The graphs take one positive point.
- Picking the precision in Settings. It is fixed at FP32 (D1).
- Encoding the framed region instead of the whole photograph (slice 2, Trade-offs).
- Removing the object (inpainting), and any effect of the mask on runs.
- A retry control inside the dialog. A failed preparation is retried on the next opening.

## Decisions

### D1. The model is fixed at FP32 on the Settings processor

`removal::auto::PRECISION = FloatPrecision::Fp32`. The provider is the one `Run::provider` resolves to.

- **Why FP32:**
  - It is the build every provider runs.
  - On CoreML, FP16 saves only 11 ms on the encode and under 1 ms per click.
  - FP16 carries slice 1's accepted quality exception (IoU 0.818).
  - This is the same reasoning `Detection::for_face_recovery` records.
- **Alternative rejected:** following a precision preference. The GUI shows no Detection chooser (slice 2, D2), and
  adding one for a gain this small is not worth a setting.

### D2. The backend seam: prepare once, then select against a handle

`Backend` gains two methods:

- **`prepare_selection(path, identity, provider, reports: Mailbox, cancel) -> Task<Result<Selector, String>>`**
  - It loads the unframed `Picture` through `load_framed(.., None)` on the blocking pool.
  - It calls `Opai::prepare(&picture, DetectionVariant::LosAngeles(PRECISION), options)`, with `on_progress` set to
    the mailbox's callback.
  - It runs under a new `Command::PrepareSelection` span.
  - It returns a `Selector`: the loaded `Picture` and the provider, opaque to the canvas.
- **`select(selector: &Selector, point, purpose, cancel) -> Task<Result<Silhouette, SelectError>>`**
  - It calls `Opai::execute` with `Detection::losangeles(PRECISION, point)`.
  - `purpose` is `Hover` or `Click`.
    - A click runs under a new `Command::SelectObject` span.
    - A hover is spawned on the runtime with no command span of its own, because it happens at pointer rate
      (see D4 for its rate).
  - `SelectError` is `Cancelled | Failed(String)`.

**Why a handle.** If each hover re-read the picture through the decoded cache, an eviction would cost a 24 MP decode
on the next hover. The `Selector` holds the `Picture`'s `Arc`, the same pixels the cache holds, for one opening of the
dialog.

**`Scripted`** records each preparation and selection, and the test answers them, as it does for detections. It
builds its `Selector` from a small in-memory picture.

### D3. Ownership and lifetime

| What | Owned by | Lives until |
|---|---|---|
| Sessions (encoder, decoder) | `opai`'s session cache | 15 min after last use, or `release_sessions` (slice 2, D8) |
| The photograph's encoding | `opai`'s backend `Retained` store | the same rule, and at most 4 photographs (slice 2, D6) |
| `Selector` (the `Picture` `Arc`) | `RemovalCanvas` | the dialog closes |
| The preparation's `CancellationToken` | `RemovalCanvas` | cancelled in `on_release`, so every way of closing the dialog stops it |
| Hover and click tokens | `RemovalCanvas` | each one is cancelled when it is superseded, or when the dialog is released |

- **Nothing is pinned.** A dialog left open past 15 minutes of idleness loses its sessions and encoding to the sweep.
  The next hover or click then rebuilds and re-encodes them through `execute`, which is correct and only slower.
  No outline is shown until that finishes. Slice 2's D6 keeps an encoding that finished under a cancelled point, so
  superseded hovers during a rebuild waste nothing.
- **Readiness** is `AutoState::{Preparing(Preparation), Ready(Selector), Failed}` on the canvas. Hover and click act
  only in `Ready`. `Preparation` is what the chip draws (D7). `Failed` carries no reason: the reason goes to the log.
- **A failure** writes a warning to the log, sets `Failed` and tells the dialog. The dialog then disables the Auto
  segment with the `removal.autoFailed` tooltip and switches the tool to Brush without changing `prefs.tool`
  (spec: Auto remembered but not loadable).

### D4. Hover: rest for a moment, one request in flight, the latest point wins

- **When a hover is asked for.** A pointer move in Auto, in `Ready`, over the plate and with no pan in progress maps
  through `Layout::to_framed` and `Framing::to_photo` to a photograph point. The point is asked for once the pointer
  has rested for **40 ms** (a GPUI timer that each move restarts). Moving within the same whole photograph pixel as
  the last point asked for asks for nothing.
- **One in flight.** If a hover is running when a new point is due, the running hover's token is cancelled and the
  new point waits in a single `pending` slot, which a newer point replaces. When the running hover ends, the pending
  point starts. A result is used only if its generation is the latest asked for. Anything older is dropped, which
  satisfies the spec's "a point it has left is never outlined afterwards".
- **Why the rest delay:** every `execute` opens an `opai` span and writes info records. Asking at every pointer move
  would emit dozens per second while the pointer sweeps. A 40 ms rest keeps the outline prompt (about 45 ms after the
  pointer stops, with a 4 ms decode on CoreML) and reduces requests to about one per pause.
  - **Alternative rejected:** asking per move with one in flight. It is the reference's behaviour, but its telemetry
    volume is the problem above.
  - **Alternative rejected:** a longer debounce (≥100 ms). It reads as lag.
- **The outline is cleared** when the pointer leaves the plate, a pan starts, the tool changes to Brush, the result is
  empty, or the mask changes under it (a click lands). It reappears on the next rest.

### D5. The outline: traced off-thread, kept in framed space, stroked with `PathBuilder`

- **Tracing** (`removal/outline.rs`, GPUI-free, unit-tested) runs on the background executor when a hover result
  lands:
  1. Render the silhouette at a **trace size**: the photograph scaled so its longer side is 1024. The model's own grid
     is 256, so 1024 loses nothing, and rendering it costs about a megapixel.
  2. Run marching squares at the 128 level, which gives closed rings, holes included.
  3. Simplify each ring with Douglas–Peucker at 0.5 trace pixels.
  4. Scale the rings to photograph pixels and map them through `Framing::to_framed`.

  The rings are kept in **framed** coordinates, so zoom and pan move them at paint time without tracing again.
- **Painting:** the rings are mapped by the `Layout` into screen space and clipped to the pane.
  - The fill is the mask colour at alpha 0.15, with the nonzero rule. Marching squares gives holes the opposite
    winding, so they stay empty.
  - The stroke is 1.5px `#fafafa`, dashed `[4px, 3px]`, over a 1px dark halo, the same treatment as the ring. The
    mock-up's 0.4 viewBox stroke is a mock-up artefact, as slice 3 recorded for the ring's 0.66 scale.
- **The label** is a GPUI-Kit styled `Tag`, given 20b's colours, padding and radius through `Styled`. It is placed as
  an absolutely positioned child over the canvas, at the top-centre of the outline's screen bounding box, lifted by
  its height plus 6px, and kept inside the pane. It is not painted in the canvas element, because text belongs in an
  element.
- **Alternative rejected:** a raster outline, a second overlay image sampled like the mask. Dashing a raster edge
  cannot match 20b's stroke, and each hover would upload a full-rendition texture.
- **Alternative rejected:** tracing in `opai`, for example `Silhouette::contour()`. The CLI has no use for a screen
  outline, and the trace size is a display choice.

### D6. A click: its own request, applied in order, one undo step

- **A left press** in Auto, in `Ready`, over the plate, without Space held, starts a click:
  - If the hover on screen is for the same whole photograph pixel, its `Silhouette` is used and nothing is decoded.
  - Otherwise `select(.., Click, ..)` runs with its own token. Hover never cancels a click.
- **Order:** clicks are numbered and applied in the order they were made. A result that arrives early waits for the
  ones before it.
- **Applying a click:**
  1. Off the main thread, `Silhouette::render(photo.w, photo.h)` makes the full-size coverage.
  2. On the main thread, `history.begin()`, then `history.touch(mask, bounds)`.
  3. Combine with `max` (Paint) or `saturating_sub` (Erase) **inside `bounds()` only**, which matches what
     `add_to`/`subtract_from` do, and is equivalent because the coverage is zero outside the bounds.
  4. `history.end(mask)`, then mark `bounds` dirty for the overlay.

  An empty silhouette, or a point outside the photograph, does none of this, so it records no step.
  - **Why not call `add_to` on the main thread:** it renders 24 MP and walks every pixel, about 100 ms or more of UI
    stall per click. The render is the expensive half, and it does not need the mask.
- **While a click is pending:** undo, redo, Clear and Apply are refused, as they are mid-stroke today. The canvas
  gains `is_busy()` = stroking or a click pending. Apply already checks `is_stroking`, and that check becomes
  `is_busy`. A brush stroke cannot start while a click is pending. The interval is one decode plus one render, well
  under a second.
- **A failed click** (an error other than a cancellation) writes a warning to the log and changes nothing. The models
  stay `Ready`, because one failed decode does not mean the session is gone.

### D7. The progress chip (`removal/chip.rs`)

- **Built on** `ui::Progress`, Kit's base `Progress`, the same primitive the preview chip uses. Kit's styled progress
  bar has a fixed height, and the chip needs 28px.
- **Sizes and colours are the preview chip's, not 20b's.** It is the same chip an enhancement's progress is drawn in
  (`ui::progress_chip`): 148×32, an 8px radius, the bevel, a 13px medium white label and the shadow stack. Only its
  place is 20b's: 16px from the bottom-left of the canvas area. 20b's 28px chip with a dark 12px label was built
  first. It was then changed, at the user's request, so the two progress chips match.
- **Fill and label:**
  - The fill is `chain_fraction`.
  - The label is `preview.progress.downloading` ("Downloading N%", existing) with the install's own percent during
    `Stage::Installing`, and the new `removal.preparing` ("Preparing") otherwise.
  - The chip is drawn only in `AutoState::Preparing`.
- **Reuse:** the existing `enhancements::progress::{mailbox, drain}` carry the reports, at most once a frame.
  `Indicator::of` is not reused, because it names an enhancement family, and the chip has its own two labels.
- **One chip, two places:** the preview's chip body was lifted into `ui::progress_chip`. Each caller only positions
  it: top right of the enhanced pane, or bottom left of the removal canvas.

### D8. Dialog and tool changes

- `RemovalPrefs::opened_tool()` returns the stored tool.
- `set_tool` accepts Auto unless the state is `Failed`.
- The Auto segment is enabled, except after a failure, when it is disabled with `removal.autoFailed`. The
  `removal.autoSoon` key is removed from all 14 locales.
- The brush-size block is rendered only while the tool is Brush (20b).
- The canvas cursor in Auto is a crosshair over the plate, with no ring.
- **New strings in 14 locales:**
  - `removal.preparing`;
  - `removal.clickToAdd` and `removal.clickToErase`;
  - `removal.autoFailed`: "Automatic selection couldn't be loaded. Close and reopen Object Removal to try again."
- **The colour-picker overhang** from slice 3's Risks is rechecked with screenshots. If it is still there, it is
  recorded as a Kit issue, not patched here (slice 3's stance).
  - **Rechecked (task 4.1, macOS, debug build, a 640×640 JPEG):** it is still there. Kit's `ColorPicker` popover
    opens below the Mask swatch and reaches about 25pt past the card's right edge, over the window background. This is
    recorded as a Kit issue and not patched here.

### D9. What runs where

| Crate | This slice |
|---|---|
| `opai` | Nothing. It uses `prepare`, `execute`, `Detection::losangeles`, `Silhouette` and `Mask` as slice 2 delivered them. |
| `gui` | `removal/{auto,outline,chip}.rs`, the canvas and dialog changes, the `Backend` methods (`Native` and `Scripted`), `Command::{PrepareSelection, SelectObject}`, i18n in 14 locales, and GPUI tests |
| `cli` | Nothing |

- **`rust-sak` features used:** none directly. The install, its progress and the sessions go through `opai`, which
  uses `fetch` and `ai`.
- **What `rust-sak` lacks here:** contour tracing and polygon simplification. They stay local to `gui`, because they
  draw a screen outline and are not infrastructure.
- **New crates:** none. Marching squares and Douglas–Peucker take about 150 lines. A crate such as `contour` or
  `imageproc` would bring a dependency for one function.

## Risks / Trade-offs

- **[Risk] Hover still emits a span and info records for each request** (`opai`'s `execute`).
  → The 40 ms rest limits it to about one request per pause. If the log is still noisy in task 4.1's check, a
  follow-up `opai` change can lower a selection's per-run records to debug. That is out of scope here.
  - **Measured (task 4.1, Loki, `service_name = opai`, the two development sessions of the hand validation):** each
    selection writes two info records under `opai::inference::execute` ("analysis started" and "analysis finished").
    The busiest 10-second window while sweeping held 20 records, which is 10 selections, hovers and clicks together.
    Other sweep windows held 14 to 18. That is about one selection per second, against dozens per second without the
    rest, so no `opai` follow-up is needed.
- **[Risk] Rendering the full-size coverage per click (24 MP)** is too slow or too large on big photographs.
  → It runs off the main thread, and the main thread touches only `bounds()`. Task 2.3 measures it on a 24 MP
  photograph. If it exceeds about 150 ms, the fallback is a small `opai` addition that renders a sub-rectangle,
  recorded there and proposed separately.
  - **Measured (task 2.3, release build, Apple Silicon, `click_speed`):** a person-sized object on a 6000×4000
    photograph renders and is cut to its bounds in 50–66 ms off the main thread, and combines with its history
    capture in 5–7 ms on the main thread. That is well under the 150 ms threshold, so the fallback is not needed.
- **[Risk] GPUI's path fill mis-handles holes** in a traced ring set.
  → Marching squares emits holes with opposite winding, and a test shape with a hole is checked visually in
  task 2.2. The fallback is to fill only the outer rings and stroke every ring.
- **[Risk] Long outlines (hair, foliage) give paths with thousands of vertices.**
  → Douglas–Peucker at 0.5 trace pixels, and the trace size is capped at 1024. Task 2.2 records the vertex count on
  the fixture.
  - **Measured (task 2.2):** the object under `fixtures/test.dat`'s centre (Los Angeles on CPU, a 28×21 px object)
    outlines in one ring of 10 vertices. A synthetic person-sized silhouette on a 24 MP photograph outlines in 122.
- **[Trade-off] Preparing starts on every opening, even for Brush-only use.** It may download the two graphs once and
  encode once per photograph (65–700 ms in the background). This was decided in slices 2 and 3 so that Auto is ready
  when chosen.
- **[Trade-off] Undo, Clear and Apply are refused while a click is pending.** A keypress in that interval does nothing
  rather than queueing. It matches the mid-stroke rule.
- **[Trade-off] The encoding is of the unframed photograph** (slice 2). A tight crop of a very large photograph gives
  small objects less of SAM's resolution.

## Migration Plan

Nothing is persisted that was not already. A stored `object_removal.tool = "auto"`, which used to open as Brush, now
opens as Auto. `removal.autoSoon` is removed from the locales, and nothing else reads it. Rollback is reverting the
change.

## Platforms and providers

- **To be validated in this slice:** macOS on Apple Silicon, with the CPU and CoreML providers.
  - Hover and click are tried by hand on `fixtures/test.dat` under each provider, chosen in Settings.
  - The screenshots are compared with 20a and 20b.
  - Preparation is checked with the model deleted (the download chip) and with it installed ("Preparing" only).
- **Untested here:** Windows and Linux, and CUDA and TensorRT. The calls are provider-agnostic, and slice 2 states the
  same gap for the graphs.

## Slices

| # | Slice | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `object-removal-1-model` | SlimSAM-77 re-exported at opset 18 (FP32 and FP16), compared with the INT8 pair on CPU and CoreML. The re-exported builds were chosen and published. | nothing | **done** |
| 2 | `object-removal-2-engine` | `opai`: Los Angeles as a second `DetectionVariant`; a generic `Detection<O>` and `execute`; `prepare`; the ported pre- and post-processing; one kept encoding per photograph; `Silhouette`; `Mask` in the unframed photograph's pixels | 1 | **done** |
| 3 | `object-removal-3-dialog` | `gui`: Object Removal first in the add menu, opening the 20a dialog; a per-image mask store and row; Paint and Erase with a screen-sized brush; zoom and pan; colour and opacity; Clear; undo and redo; remembered tool settings; the photograph↔framed point map; i18n. Auto shown, unavailable. | 2 | **done** |
| 4 | `object-removal-4-auto` | `gui`: Auto enabled. `Opai::prepare` runs when the dialog opens, behind a bottom-left chip ("Downloading N%", then "Preparing") (20b). FP32 on the Settings processor. Auto is unavailable after a failure. Hovering outlines the object after a 40 ms rest, one request in flight, latest wins. A click adds the object, or in Erase mode subtracts it, as one undo step, mapped through `Framing::to_photo`. The colour-picker overhang is rechecked. | 2, 3 | **current (this change)** |
