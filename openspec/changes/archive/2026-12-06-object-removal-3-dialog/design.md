## Context

See proposal.md (Why) and `specs/gui-object-removal`. Facts this design rests on:

- **The design (Claude Design artifact "Open Photo AI").**
  - **10a, the add menu.** Object Removal comes first, with the Lucide `eraser` glyph and the note "it opens its own
    dialog and runs before the rest of the pipeline".
  - **20a, the dialog.** The card is inset 32 px, with a 48 px title bar and a close control. On the left is the
    photograph on the dotted surface. On the right is a 256 px column holding, from top to bottom:
    - Mode, a two-way segmented control (Paint / Erase);
    - Tool, the same (Brush / Auto), with the brush-size slider under it (4–200, "N px") and then a hint line;
    - a divider, then "Mask": a 34 px colour swatch opening a picker, the hex value in mono, and a 76 px opacity
      field with "%";
    - a divider, then Clear mask (outline, trash glyph), unavailable while the mask is empty;
    - two hints 8px apart: the undo and redo keys, then the zoom and "Hold Space and drag to move it";
    - Cancel and Apply, with Apply unavailable while the mask is empty.

    The brush cursor is a ring, solid while painting and dashed while erasing. The ring is drawn at 0.66 of the
    nominal size, which is a mock-up artefact: the spec makes the ring the true brush size.
  - **20b** is slice 4's progress chip and is not in this slice.
- **Slice 2 gave `opai::Mask`.** It is 8-bit coverage at the unframed photograph's size, and it offers `coverage()`,
  `coverage_mut()`, `is_empty()` (any pixel ≥ 128), `clear()` and `to_binary()`. It knows nothing of framing.
- **How `gui` holds per-image state.** `images/framings.rs` and `images/views.rs` are entities kept beside `Files`,
  keyed by path, pruned when a file closes, and never persisted. `enhancements::Enhancements` holds
  `Vec<Enhancement>`, where every entry has an `opai::Family` and builds an `Operation`. `Run` and `Autopilot` observe
  that entity.
- **Framing** (`images/crop.rs`). A `Crop` is the mirrors, a signed turn in millidegrees, and a rectangle in the turned
  extent. `frame()` applies it to pixels. `crop/geometry.rs` has `Model::to_turned`, a forward point map, but only
  inside the Crop dialog's model. No reusable photograph↔framed point map exists.
- **Zoom.** `images/views.rs` has pure, public geometry: `View`, `zoom_about`, `pan`, `clamp`, `offset`, with a scale
  from 1 to 8. It is what the preview canvas uses. The cropper's own `clamp_zoom` is tied to its rectangle.
- **Dialogs.** The shell (`app/mod.rs`) opens one modal at a time (`Opened::Crop`, `Opened::Faces`, ...) through
  `ui::modal`. Each closes on its own `Closed` event, and Crop also closes if its image closes behind it.
- **GPUI-Kit 0.11.0.**
  - `gpui_kit::component::ColorPicker` is a swatch trigger with a popover of palettes and an input. Its state is
    `ColorPickerState`, and it emits `ColorPickerEvent`. It accepts `featured_colors`.
  - `gpui_kit::base::UndoHistory<T>` is capped by count only.
- **Locales:** 14 files under `crates/gui/locales/` (de, el, en, es, fr, hi, id, it, ja, nl, pt, ru, sv, zh).

## Goals / Non-Goals

**Goals:**

- A mask editor that is exact in the photograph's own pixels, whatever the framing, and responsive at pointer rate on a
  24 MP photograph.
- A photograph↔framed point map in `images/crop.rs` that slice 4's clicks reuse unchanged.

**Non-Goals:**

- The Auto tool, `Opai::prepare`, the hover outline and the progress chip. These are slice 4.
- Removing the object (inpainting), and any effect of the mask on runs, export or Autopilot.
- A soft or feathered brush, pressure, or brush shapes other than round.
- Rendering the overlay above the rendition's resolution when zoomed in (see Risks).

## Decisions

### D1. Object Removal is not an `Enhancement`

The mask lives in its own per-image store. The row is drawn by `row.rs` ahead of the list. It is not an entry in
`Enhancements`.

- **Why:**
  - `Enhancement` has a `Family` and must build an `opai::Operation`. `opai` has no removal family, and slice 2 did not
    add one.
  - Making the list an enum would touch `Run`, `Autopilot`, `skipped`, `options` and every reader of
    `Enhancements::get`, to carry a row that runs nothing.
  - Keeping the mask in a **separate entity** means a mask change wakes neither `Run` nor `Autopilot`. That is the
    spec's "changes no output", by construction.
- **Alternative rejected:** an `Entry::{Removal, Enhancement}` list. It may be the right shape once removal runs, and
  the change that adds the removal family can make it then.

### D2. The mask store: `removal::Masks`

`removal/store.rs` holds an entity of `HashMap<PathBuf, Kept>`, where `Kept { mask: Arc<Mask>, covered: f64 }`.

- **Lifetime:**
  - It is pruned on `Files` change, as `Framings` is.
  - It is never persisted.
  - It has `get`, `set` (Apply) and `remove` (the row's ✕).
- **`covered`:**
  - It is the fraction of pixels at 128 or above. It is computed once on Apply, so the row never scans 24 MB on render.
  - The row shows `Dubai, round(100·covered)% removed`, or `Dubai, < 1% removed` when that rounds to 0 but the mask is
    not empty. Dubai is the removal model, a placeholder name until it is delivered (`store::REMOVAL_MODEL`).
- **The dialog edits a private copy.** Opening clones the `Mask`, which is one `memcpy`, about 24 MB for 24 MP. Apply
  swaps it in, and Cancel drops it. So Cancel needs no undo replay, and a store reader never sees half a stroke.

### D3. The photograph↔framed point map lives with `frame`

`images/crop.rs` gains `Framing::of(photo: (u32, u32), crop: Option<Crop>)`, holding the forward and inverse affine
maps, with `to_framed(p)` and `to_photo(p)`.

- **What the map is:** mirror, then the signed turn about the photograph's centre into the turned extent, then the
  offset by the rectangle's origin. It is affine and has no scale, because framing never resamples.
- **Why here:** it is the same transform `frame()` applies to pixels, and it is named once next to it. `frame()`
  itself is not rewritten. Instead, a test checks that `to_framed` sends sampled photograph pixels to where `frame()`
  put them, at turns of 0, 90, 30 and −45 degrees with each mirror.
- **Slice 4 reuses it** to map a click into the photograph's pixels.
- **Why not `crop/geometry.rs`:** that file is the Crop dialog's model, with ratios, grips and minimums. A second
  caller is reaching for the transform alone, so the transform goes to the shared file. `Model::to_turned` is not
  touched.

### D4. Brush rasterisation, GPUI-free (`removal/brush.rs`)

- **A stroke is a polyline of photograph-space points.** Each segment is a capsule of radius
  `r = (size_px / 2) / s`, where `s` is the screen pixels per photograph pixel at the current fit and zoom. A press
  without movement is one disc. Because framing has no scale, the radius is the same wherever the photograph is turned.
- **Coverage:**
  - The edge has 1 photograph pixel of anti-aliasing, `a = clamp(r + 0.5 − d, 0, 1)·255`.
  - Paint writes `max(c, a)`, and Erase writes `min(c, 255 − a)`.
  - Only the capsule's bounding box is visited, clipped to the mask.
- **Brush size** is in logical pixels (GPUI `Pixels`), the unit the slider and every other size in the app use.
- **Tests:**
  - a segment drawn as N events leaves no gaps;
  - paint then erase along the same path clears it;
  - the covered width equals `2r ± 1`;
  - nothing outside the bounding box changes.

### D5. Undo: own tile-patch history with a byte budget (`removal/history.rs`)

- **A step** holds the touched 256×256 tiles' **before** and **after** bytes.
  - While a stroke runs, each tile's before bytes are copied on the first write into it. On release, the after bytes
    are copied and the step is pushed.
  - Clear is one step over every tile that held coverage.
  - Undo writes the before bytes back, and redo writes the after bytes.
- **Budget:** 256 MiB across the undo and redo stacks. The oldest steps are dropped first. A step larger than the
  budget on its own (a Clear of a huge mask) is still kept as the only step.
  - A new step empties the redo stack.
  - The history dies with the dialog.
- **Alternative rejected:** Kit's `UndoHistory<T>`, which is capped by count only. Fifty full-frame strokes on a
  24 MP photograph would hold over 2 GB. Its time-based grouping is also not wanted, because a stroke is grouped by
  press and release.
- **Alternative rejected:** a whole-mask snapshot per step. It costs 24 MB a stroke.

### D6. Display: a framed rendition and an overlay sampled through the inverse map

- **The photograph.** It is a bounded rendition (longest edge `CROPPER_BOUND`, 3072, as Crop uses), passed through
  `frame()` once on open, on a background task, and uploaded as one `RenderImage`. The canvas shows the dotted surface
  until it lands.
- **The overlay.**
  - It is a straight-alpha BGRA buffer the size of the framed rendition, as GPUI's `RenderImage` holds it. Each pixel
    samples the mask's coverage (nearest) at `to_photo(pixel / k)`, where `k` is the rendition-to-framed scale. It is
    the mask colour at the mask opacity where that coverage is 128 or more (what the mask counts, and exports, as
    covered) and clear elsewhere, so an erased stroke's sub-half anti-aliased rim is never drawn.
  - **Incremental:** a stroke reports its dirty box in photograph pixels. Its four corners are mapped with
    `to_framed`, and only that bounding box of the overlay is re-sampled. The new `RenderImage` replaces the old, and
    the old one is released with `cx.drop_image`, as `crop/turned.rs` does.
  - A colour or opacity change, an undo or redo, and Clear re-sample their own box, or the whole overlay for colour and
    opacity.
- **Coalescing:** pointer moves rasterise into the mask at once. The overlay is rebuilt at most once per frame, from
  the dirty box accumulated since the last one.
- **Zoom and pan** reuse `images/views.rs`'s `View`, `zoom_about`, `pan`, `clamp` and `offset` on a `View` the dialog
  holds. It is not written to `Views`, because the spec says zoom is not remembered. The range is 1 to 8, as on the
  canvas. The cropper's `clamp_zoom` is not used, because its ceiling is defined by the crop rectangle.

### D7. The canvas element is raw GPUI (`removal/canvas.rs`)

- **What it does:**
  - It paints the rendition, the overlay and the brush ring (solid or dashed, a 1 px dark halo, as in 20a), centred on
    the pointer, which is a crosshair over the photograph. GPUI 0.3.14, the version Kit pins, cannot hide the pointer
    (`CursorStyle` has no hidden variant, and the platform hides it only until the mouse moves), so the crosshair marks
    the ring's centre instead (decided during implementation).
  - It takes the wheel and pinch for zoom.
  - A left press starts a stroke, unless Space is held. A middle press, or a left press with Space held, starts a pan.
  - It holds Space as state, set by the dialog from key down and key up on its focused body: GPUI delivers a key only
    along the focused element's path, which the canvas is not on (a listener on the canvas never heard Space).
- **Kit layers tried:**
  - `gpui_kit::component` has no paint or canvas component.
  - `gpui_kit::base` has no primitive that takes pointer strokes over an image.
  - `img()` cannot draw a dashed ring or take strokes.

  This is the same finding `crop/mod.rs` records for the cropper.

### D8. The column's controls, by Kit layer

| Control | Built on |
|---|---|
| Mode, Tool | `ui::segmented_control` (Kit base `ToggleGroup`). Auto is an item disabled on its own, with a tooltip saying it arrives with automatic selection. |
| Brush size | `ui::Slider` (Kit base slider), 4–200, step 1, with "N px" in mono |
| Colour | Kit styled `ColorPicker`, sized to the 34 px swatch through `Styled`, with `featured_colors` set to the five 20-series swatches (red, magenta, blue, green, yellow). The hex label beside it is plain text. |
| Opacity | `ui::input` (Kit styled `Input`) with a `%` suffix. It is parsed on blur or Enter and clamped to 0–100. |
| Clear mask, Cancel, Apply | `ui::Button` |
| Surface, title bar, close | `ui::modal` |

### D9. Keyboard

- **The dialog's key context is `ObjectRemoval`.** Its actions are `Undo` and `Redo`, bound with `cmd-z` and
  `cmd-shift-z` on macOS, and `ctrl-z`, `ctrl-y` and `ctrl-shift-z` elsewhere, chosen with `cfg!(target_os)` at bind
  time.
- **Escape cancels,** through the existing modal handling.
- **Undo is ignored while a stroke is in progress.** It applies after release, so a step is never undone half-built.
- **Space is consumed only for panning.** When the opacity field has focus, typing goes to the field.

### D10. Remembered tool settings

- **`Settings` gains `object_removal: RemovalPrefs`** = `{ mode, tool, brush, colour, opacity }`.
  - `RemovalPrefs`, its lenient readers and its constants live in `removal/prefs.rs`, beside the dialog that uses
    them. `settings/mod.rs` only holds the field.
  - `colour` is stored as `"#RRGGBB"`.
  - Each field is read leniently, as the other preferences are, so a bad value reads as its default (Paint, Brush, 40,
    `#EF4444`, 50) without losing anything else.
  - `tool: Auto` is stored if present but opened as Brush in this slice (spec). Slice 4 starts honouring it.
- **When it is written:** once, when the dialog closes by any route, through `settings::update`, and only if a value
  changed. It is not written per slider tick.
- **Not on the Settings surface.** This is remembered state, not a setting, as `preview_mode` is.

### D11. Menu, row and shell wiring

- **`menu.rs`:**
  - A leading entry that is not from `ENHANCEMENTS` (eraser glyph, "Object Removal").
  - It is unavailable when `Masks` has the path.
  - Choosing it closes the menu and dispatches the existing command path to the shell's new `open_removal(path)`.
- **`row.rs`:**
  - When `Masks` has the current path, it draws the Object Removal row first.
  - The row is a Kit base `Button`, with the same hover, focus and ✕ reveal as other rows.
  - Activating it opens the dialog instead of an options popover.
  - Its ✕ calls `Masks::remove`.
- **`app/mod.rs`:**
  - A new `Opened::Removal` variant, built like `open_crop`.
  - It requires a record with dimensions and no other modal.
  - It subscribes to `removal::dialog::Closed`, and closes without writing if the image closes behind it.

### D12. What runs where

| Crate | This slice |
|---|---|
| `opai` | Nothing. It uses `Mask` as slice 2 delivered it. |
| `gui` | Everything: `removal/{mod,store,brush,history,prefs,canvas,dialog}.rs` and the dialog's GPUI tests in `removal/dialog/tests.rs`, `Framing` in `images/crop.rs`, the menu entry, the row, the shell wiring, `RemovalPrefs`, and i18n in 14 locales |
| `cli` | Nothing |

- **Nothing here is logic the CLI needs.** The brush is a screen gesture. The point map is framing, which is `gui`'s
  (slice 2, D-context). If a CLI later takes a mask, it takes a file.
- **`rust-sak` features used:** none newly. The settings file goes through the existing `settings` module. Nothing in
  `rust-sak` covers raster brushes or undo, and none of it is general infrastructure worth adding there.
- **New crates:** none. `image` (already a dependency through `opai`) supplies `GrayImage`.

## Risks / Trade-offs

- **[Risk] Re-sampling and re-uploading the overlay at pointer rate is too slow on large renditions.**
  → Only the dirty box is re-sampled, at most once per frame, and the rendition is capped at 3072 px. Task 2.3 measures
  a full-diagonal stroke on a 24 MP photograph and records the frame time. If uploading the whole `RenderImage` is the
  bottleneck, the fallback is overlay tiles (one `RenderImage` per 512² tile), recorded there.
- **[Trade-off] When zoomed in, the overlay is drawn at the rendition's resolution, not the photograph's.**
  → The photograph under it has the same limit, so they stay aligned. The mask itself is exact. Painting precision is
  set by the brush in photograph pixels, not by the display.
- **[Risk] The point map disagrees with `frame()` by a pixel at some turn**, so the mask drifts from the stroke.
  → The cross-check test in D3 runs at four turns with each mirror, against `frame()` itself.
- **[Trade-off] A mask costs one byte per photograph pixel per image that has one**, plus one copy while the dialog is
  open.
  → It is bounded by the open images, and released on close. The undo budget is separate and capped.
- **[Risk] Kit's `ColorPicker` cannot be sized down to the 34 px swatch.**
  → Step 2 of the layer rule: build the trigger on `gpui_kit::base::ColorPicker` with the 20a swatch, and keep the
  base popover. The task records which layer it landed on.
  - **Outcome:** the styled `ColorPicker` was sized to 34 px without falling back (task 2.2).
  - **Known issue, open:** Kit's popover opens below the swatch and sticks out past the card's right edge by about
    25 px. It stays inside the window, and `ColorPicker::anchor` did not move it. Slice 4 rechecks it, as does any
    GPUI-Kit upgrade; if it persists, the fix is a Kit change to the popover's placement rather than a local
    workaround.
- **[Trade-off] Auto is visible but unavailable.** The layout matches 20a now, and slice 4 only enables the item.

## Migration Plan

`gui-settings.json` gains one optional key, `object_removal`. An older file without it reads as the defaults, and an
older build ignores the key. Nothing else is persisted. Rollback is reverting the change.

## Platforms and providers

- **To be validated in this slice:** macOS on Apple Silicon. The screenshots are compared with 10a and 20a, and the
  keyboard shortcuts are tried by hand.
- **Untested here:** Windows and Linux, including the `ctrl-*` bindings and middle-button pan, which are covered by
  unit tests of the binding table only.
- **Execution providers:** none are involved. This slice runs no model.

## Slices

| # | Slice | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `object-removal-1-model` | SlimSAM-77 re-exported at opset 18 (FP32 and FP16), compared with the INT8 pair on CPU and CoreML. The re-exported builds were chosen and published. | nothing | **done** |
| 2 | `object-removal-2-engine` | `opai`: Los Angeles as a second `DetectionVariant`; a generic `Detection<O>` and `execute`; `prepare`; the ported pre- and post-processing; one kept encoding per photograph; `Silhouette`; `Mask` in the unframed photograph's pixels, with add, subtract, clear and a binary export | 1 | **done** |
| 3 | `object-removal-3-dialog` | `gui`: Object Removal first in the add menu, opening the 20a dialog; a per-image mask store; a row that appears on Apply, reports coverage, reopens the dialog and discards on ✕, and changes no output; Paint and Erase with a screen-sized brush (4–200, default 40); zoom (wheel, pinch) and pan (Space or middle drag); `ColorPicker` colour and opacity (red, 50%); Clear; undo and redo per opening; remembered mode, tool, size, colour and opacity; a photograph↔framed point map; i18n in 14 locales. Auto is shown, unavailable. | 2 (`Mask`) | **current (this change)** |
| 4 | `object-removal-4-auto` | `gui`: the Auto tool enabled. When the dialog opens, `Opai::prepare` downloads and loads the models behind a bottom-left progress chip (20b). Hovering previews an outline (`Silhouette::render`, cancelling superseded points). Clicking adds an object, or in Erase mode subtracts it. Clicks are mapped through slice 3's `Framing::to_photo`. Each Auto click is one undo step. Recheck slice 3's open colour-picker overhang (Risks). | 2, 3 | pending |
