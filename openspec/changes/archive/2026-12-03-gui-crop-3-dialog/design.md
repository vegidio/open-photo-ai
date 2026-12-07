## Context

See proposal.md - Why. `gui-crop` specifies the behaviour. This document covers how the GPUI `gui` mounts slice 2's
cropper in a dialog and connects it to slice 1's framing.

What slices 1 and 2 left in place (`crates/gui/src/`):

- **`images/crop.rs`:**
  - `Crop` holds two flips, a signed turn in millidegrees and a rectangle in the turned photograph's full-resolution
    pixels.
  - `Crop::new` refuses a rectangle with no area, and carries `expect(dead_code)`.
- **`images/framings.rs`:**
  - `Framings::set` and `framings::set(path, crop, cx)` record a framing per open path, and record none for one that
    changes nothing. Both carry `expect(dead_code)`.
  - They emit `Reframed` only on a real change.
  - The readers re-render, re-run and refit on `Reframed` (slice 1). So "refit only when the framing changed", which
    the reference gates by hand in `onApply`, already holds.
- **`crop/geometry.rs`:** `Model` holds the photograph's dimensions, the turn as `quarters` plus `fine_millidegrees`,
  the flips, a float `rect` in the turned extent, an optional `ratio` and `min_edge`. It already offers:
  - `set_fine_rotation`, `quarter_turn`, `flip_horizontal`, `flip_vertical`, `set_ratio`, `drag` and `drag_within`;
  - `whole`, `extent`, `millidegrees` and `crop`.
- **`crop/cropper.rs`:** the `Cropper` entity emits `CropperChanged` after any change to the model, and never for a
  zoom or a pan.
  - `Cropper::new(record, cx)` requests the unframed rendition at `CROPPER_BOUND` = 3072. The pane paints nothing
    under the photograph until it arrives.
  - It forwards slice 2's operations and offers the readers `rectangle() -> (u32, u32)`, `fine_rotation()` and
    `crop()`.
  - `mod crop;` in `lib.rs` carries `expect(dead_code)`.
- **The shell (`app.rs`):** at most one `Modal` is up, derived and never held: `Setup`, `TensorRt`, `Settings`, then
  `Faces`.
  - The Select faces dialog is the closest precedent. A module-level `open(path, cx)` emits an event, the shell
    subscribes, creates the dialog entity, and draws it through `modal_overlay`.
  - The dialog emits `Closed` when it is done.
- **`ui/`:**
  - `modal` (`overlay`, `surface`, `closable_title_bar`, `Dismiss::Escape`, which routes Escape and the close control
    and ignores a press on the backdrop);
  - `Button` (variants, icon, accessible label);
  - `Slider` over a caller-owned `SliderState`, with `fill(false)`, `value_label` and `focus`;
  - `Input` over a caller-owned `InputState` (`Change`, `PressEnter` and `Blur`; Escape passes through to the dialog).
- **`surface::dotted(pitch, cx)`** is the one definition of the dotted surface.

What the reference does (`gui_tauri/frontend/features/crop/`: `CropRotate.tsx`, `RotateControls.tsx`,
`AspectRatios.tsx`, `CropDimensions.tsx`, `ratios.ts` and `useCropController.ts`):

- **Layout** (`CropRotate.tsx`):
  - `fixed inset-8`, `rounded-xl border bg-card`, with `DialogTitleBar` and its close control;
  - the body is a row on `DOTTED_SURFACE`;
  - the left pane is `flex-1 flex-col gap-4 p-8`, with the cropper (`flex-1`, centred) above `RotateControls`;
  - the right column is `w-64 flex-col gap-2 border-l bg-card p-4`, holding in order:
    - "Aspect Ratio" (13px), the grid, a 1px rule (`my-2`), then "Dimensions" (13px, `navbar.dimensions.title`);
    - the fields, then the zoom hint (`mt-6`, centred, 13px, `muted-foreground`, `leading-relaxed`);
    - a spacer, then Cancel (`secondary`) and Apply, each `h-9 flex-1`, 12px apart.
  - The pane stays empty until the rendition arrives, with no caption.
- **`RotateControls`:**
  - a row, `max-w-180 gap-4 px-4 py-2`, centred;
  - three `outline icon-sm` buttons (rotate-cw, flip-horizontal, flip-vertical) with accessible names;
  - a slider (`min-w-50 flex-1`, -90..90, step 1, `track={false}`, value bubble `N°`, no thumb label);
  - 13 marks at 15° (`h-1.5 w-px bg-background/60`) behind the thumb, with only a `0°` label under the centre
    (11px mono, `foreground-faint`);
  - an `outline h-9 min-w-28` Reset.
- **`AspectRatios`:**
  - a two-column grid, `gap-x-2.5 gap-y-2`;
  - each option is a `<button aria-pressed>` with a 45px round well (`36 × RATIO_BOX_SCALE 1.25`, 2px ring) holding a
    rectangle drawn in that ratio's proportions (`box × 1.25`, rounded, 1.5px `currentColor` stroke, dashed for Free),
    then the label (12px, truncated);
  - the marked option has a `border-primary bg-secondary` well and `foreground` text;
  - the others have a `border-input` well that turns `border-ring` on hover, with `muted-foreground` text.
- **`CropDimensions`:**
  - two fields (`h-8.5 rounded-md border-input bg-background px-2`), each a `w`/`h` prefix in 12px `foreground-dim`
    and a 13px mono value;
  - between them, a `secondary icon-sm` swap button with arrow-left-right.
  - A field is authoritative while focused:
    - it mirrors the rectangle only while unfocused;
    - each keystroke that parses as an integer commits;
    - Enter blurs;
    - an empty field commits the minimum on blur.
- **The controller:**
  - It opens at the defaults and seeds from a recorded framing: the turn is split with `splitAngle`, truncating toward
    zero so -45 stays -45, and the fields show the recorded width and height.
  - A swap keeps left and top, transposes, and moves the ratio to its declared inverse.
  - A typed dimension is clamped to [minimum, extent], and the other edge follows under a lock.
  - Reset returns to defaults.
  - Apply compares against the identity framing, writes or forgets, refits only on a change, and tracks
    `crop_applied` only on a change.
- **The miniature** (`SidebarMiniature.tsx`): an `outline icon-sm` crop button with `bg-secondary`, `absolute right-3
  bottom-3` of the panel's area, drawn only with the miniature and labelled `crop.open`.

The design's screen 19 agrees with the reference's layout. Where it differs, `gui_tauri` outranks it:
- it dims outside the rectangle (slice 2 kept no dimming);
- its ratio wells are 36px with a 1px ring;
- its slider prints -90/0/90;
- its flip glyphs are drawn rather than Lucide's.

## Goals / Non-Goals

**Goals:**

- A dialog that matches the running `gui_tauri` side by side, including the four checks slice 2 deferred.
- Every rule about the rectangle stays in `Model`. The dialog only translates controls into model calls and model state
  into control state.
- Opening, looking and applying records nothing. Opening, changing and cancelling leaves the recorded framing alone.

**Non-Goals:**

- Analytics. The GPUI `gui` has none. The `crop_applied` call site gets a comment, as `tensorrt.rs`,
  `settings/dialog` and `drawer` did, and the `gui-analytics` port sends it.
- Any change to the cropper's drawing, hit-testing, zoom or turn speed. If the side-by-side finds a difference in
  those, the fix goes in `crop/cropper.rs` within this slice (task 5.1). The design of those parts stays slice 2's.
- Editing `gui_tauri` or its locale files.

## Slices

The `gui-crop` series ports Crop/Rotate (design screen 19) to the GPUI `gui`. It is three slices, in order:

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-crop-1-seam` | The `Crop` value and its composition, each image's framing, and every reader following it. | - | done (archived 2026-12-03) |
| 2 | `gui-crop-2-cropper` | The cropper element, in raw GPUI: the turned preview, the stencil, dragging under a ratio, and zoom and pan. | 1 | done (archived 2026-12-03) |
| 3 | `gui-crop-3-dialog` | The Crop/Rotate dialog and the miniature's button. Seed, swap, typed dimensions and reset in the model. The ratio grid, the fields, the rotate row, Reset, Cancel and Apply. i18n in every locale and the icons. Removes the slice 1 and 2 dead-code markers. The side-by-side with `gui_tauri`, including slice 2's deferred items (a)-(d). `crop_applied` is deferred to the `gui-analytics` port. | 1, 2 | **current** |

## Decisions

### D1. The model's four new operations

Each operation answers whether it changed anything, as slice 2's do, so `Cropper` emits `CropperChanged` once per real
change.

- **`seed(crop: Crop)`.** It runs once, right after `Model::new`, when the image has a recorded framing.
  1. Set the flips.
  2. Split `crop.millidegrees` into quarter turns and a fine rotation, truncating toward zero (`splitAngle`): -45 000
     gives 0 quarters and -45°, and 135 000 gives 1 quarter and +45°. Quarters are normalised into 0..=3.
  3. Set `rect` to the crop's rectangle as floats, then clamp it inside the extent.

  The ratio stays free, as the reference resets it on open. `millidegrees()` then answers the seeded value exactly. So
  a seeded model that is applied without a change gives back the same `Crop`, `Framings::set` sees an equal value, and
  nothing is emitted.
- **`swap(ratio: Option<f64>)`.**
  1. Transpose `rect`'s size, keeping `x` and `y`.
  2. Set the ratio to the one given: the inverse the dialog looked up, or `None`.
  3. Shrink the rectangle, keeping its new proportions and its top-left, until it fits the extent and stays above the
     minimum.
  4. Move it inside the extent.

  It never reshapes the rectangle to the largest of the new ratio. That is what keeps a swap distinct from choosing a
  ratio, which the reference's two separate deferrals exist to protect.
- **`set_width(px: u32)` and `set_height(px: u32)`.**
  1. Clamp the typed edge to `[min_edge, extent edge]`.
  2. Without a lock, the other edge is unchanged.
  3. Under a lock, the other edge is derived from the ratio. Where the derived edge would pass the extent, both edges
     shrink together so the ratio holds. Here the model deliberately departs from the reference, which clamps each
     edge independently and leaves the widget to reconcile them. `gui-crop` says a locked ratio is kept by every
     change, typing included.
  4. Keep `x` and `y`, then move the rectangle inside the extent.
- **`reset()`.** No turn, no flips, a free ratio, and `rect = whole()`. It answers `false` when the model already
  stands at the defaults.

`Cropper` forwards all four. `Cropper::seed` and `reset` also request a new turned image when the turn or a flip
changed, as the existing operations do. It gains `ratio()` and `flips()` readers for the dialog. A `Cropper::reset` also
returns the zoom to fitted. A rectangle covering the whole photograph already pins the ceiling at scale 1, so this only
makes it explicit.

### D2. The ratio table is data in `crop/ratios.rs`

`RATIOS: [RatioOption; 10]` holds, for each option:
- `key`;
- `label`, which is either a catalogue key (`crop.ratio.free` and `crop.ratio.square`) or a literal (`16:9`);
- `value: Option<f64>`;
- `inverse`, the key of its inverse;
- `boxed: (f32, f32)`, the reference's `box` proportions.

The order is the design's: Free, Square, 5:4, 4:5, 4:3, 3:4, 3:2, 2:3, 16:9, 9:16.

The inverse is declared rather than computed, for the reference's reason: `16/9` and `9/16` do not multiply back to
exactly 1 in floating point.

The dialog holds the selected key. The model holds the numeric ratio. They change together and only through the
dialog's three ratio-touching paths:
- choosing a ratio: `set_ratio(value)`;
- swapping: `swap(inverse.value)`;
- reset.

### D3. The dialog entity and the shell

`CropDialog` is an entity in `crop/dialog.rs`. It owns:
- the path it was opened for;
- the `Entity<Cropper>`;
- the selected ratio key;
- a `SliderState` for the fine rotation;
- two `InputState`s and focus handles for the fields;
- focus handles for the buttons.

It emits `Closed`.

**Opening:**
- `crop::open(path, cx)` emits `OpenCrop(path)` from a small global, the shape `faces::open` uses.
- The shell's `open_crop` refuses when any modal is already up, or when the record has no dimensions, since there is
  nothing to frame against and `Framings::set` would refuse the result anyway.
- Otherwise it creates the dialog:
  1. `Cropper::new(record)`;
  2. `seed(framings::get(path))` when a framing is recorded;
  3. the slider and the fields filled from the cropper.
- `Modal::of` gains `crop_open`, ordered last, after `Faces`. Setup and TensorRT always outrank it, and Settings and
  Faces cannot be open at the same time as it, because each refuses to open over another modal.

**Keeping the controls in step:** the dialog subscribes to `CropperChanged` and writes back:
- the slider's value, from `fine_rotation()`, since a quarter turn, a reset and a seed all move it;
- each field's text, from `rectangle()`, but only while that field is not focused (D4).

The slider's own `Change` calls `set_fine_rotation`. The write-back is a no-op when the value is equal, so the two do
not echo each other.

**Ways out** (`modal::Dismiss::Escape`, as the Settings dialog uses):
- Escape and the close control emit `Closed` and write nothing.
- Cancel does the same.
- A press on the backdrop does nothing.
- Apply calls `framings::set(path, cropper.crop(), cx)`, then emits `Closed`. Slice 1 handles everything after that:
  normalising an unchanged framing to none, emitting `Reframed` only on a change, and refitting.
- The `crop_applied` comment sits on Apply. It records that the reference sends the event only when the framing
  changed, with `rotated`, `flipped` and `has_ratio`. Until the `gui-analytics` port sends the event, the same
  properties are written as a `tracing::debug!` line on the same condition, so the call site already computes what the
  port will send.

**If the image goes away while the dialog is up**, for example closed from the macOS menu bar, which a modal does not
block: the shell observes `files` and closes the dialog without writing. `framings::set` would refuse a closed path in
any case. This keeps a dialog from staying up over a photograph that no longer exists.

The dialog's own focus scope is the shell's `dialog_focus`, as for the other modals. Tab cycles inside the dialog.

### D4. The dimension fields

These follow `DimensionField`, re-derived over `ui::Input`:

| Event | Effect |
|-------|--------|
| `Change` | When the text trims and parses as a `u32`, call `set_width` / `set_height`. Otherwise do nothing, so the field can be emptied on the way to another number. |
| `PressEnter` | Blur the field. |
| `Blur` | If the text does not parse, commit `min_edge` rounded up. Then rewrite the text from `rectangle()`. |
| `CropperChanged` | Rewrite the text only while the field is not focused. Typing `25` on the way to `2560` resizes the rectangle without the text being overwritten under the caret. |

Each field is drawn as a well holding a `w` or `h` prefix (12px `foreground-dim`) and a borderless mono 13px input. The
well is `h-8.5`, `border-input` and `bg-background`. Kit's `Input` accepts the prefix as a child when it supports
one; otherwise the well is a `div` around a bare `Input`. Task 3.2 picks whichever renders closer to the reference.

### D5. The rotate row and the ratio grid in GPUI

- **The slider:**
  - `ui::Slider` with `fill(false)`, a `value_label` of `"{n}°"`, and a focus handle;
  - range -90..=90, step 1.
- **The marks:** an absolutely positioned overlay of 13 `w-px h-1.5` lines at `i/12` of the track, coloured
  `background` at 60% opacity. They take no mouse events, so they never catch a drag.
- **The `0°` label:** absolute, under the centre, so the track stays on the buttons' centreline.
- **The overlay's alignment.** The overlay has to share the track's horizontal extent. If `ui::Slider` insets its track
  for the thumb, the overlay uses the same inset. Task 3.3 checks this with a GPUI bounds test (mark 0 and mark 12 at
  the thumb's centre at -90 and +90).
- **The ratio options:**
  - each option is a Kit base `Button` with `aria_toggled`, as the Select faces boxes are, so it owns focus, Enter and
    Space activation, and its name;
  - the well is a 45px round `div` with a 2px border;
  - the shape is a `div` of the rounded `boxed × 1.25` size, with a 1.5px `currentColor`-equivalent border and a 2px
    radius.
- **Free's dashed shape.** If GPUI's `div` offers no dashed border, the dashes are painted with a small `canvas`: four
  edges of 3px on and 2px off. This is the one uncertainty in the layout (see Risks).
- **Icons:** Lucide's `rotate-cw`, `flip-horizontal`, `flip-vertical`, `arrow-left-right` and `crop`, the glyphs
  `gui_tauri` draws, added to `assets/icons` beside the existing Lucide set. They are drawn at 18px (`size-4.5`).
  Lucide renamed the two mirrors, and `lucide-react`'s `FlipHorizontal` and `FlipVertical` are aliases of
  `square-centerline-dashed-horizontal` and `square-centerline-dashed-vertical`, the names Kit ships. So the files are
  saved under those names, and `assets.rs` exposes them as `FLIP_HORIZONTAL` and `FLIP_VERTICAL`.

### D6. The miniature's button

`sidebar.rs`'s `Miniature` draws an `outline`, `icon-sm` `ui::Button` with the `crop` icon and `bg-secondary`. It sits
absolute, 12px from the right and bottom of the 144px area, and only while the miniature is drawn. Its accessible label
is `crop.open`, and it calls `crop::open(current path)`.

`gui-shell` records this as the one control acting on an image that is hidden rather than disabled without one.

### D7. i18n

These keys are added to every `crates/gui/locales/*.yml`:
- `crop.title`, `crop.aspectRatio` and `crop.zoomHint`;
- `crop.ratio.free` and `crop.ratio.square`;
- `crop.width` and `crop.height`;
- `crop.open`, `crop.rotate`, `crop.flipHorizontal`, `crop.flipVertical` and `crop.swap`;
- `common.apply` and `common.reset`.

The wording is copied from the matching `gui_tauri/frontend/i18n/locales/*.json`, which is read and never edited. The
"Dimensions" heading reuses `navbar.dimensions.title`, as the reference does. The existing i18n catalogue test, which
checks that every locale has every key, guards the result.

### D8. The side-by-side with `gui_tauri`

This runs after the dialog works. One application runs at a time, because they share the single-instance lock.
Screenshots are taken of both in the same state, using `fixtures/test.dat` and window size:
1. The dialog freshly opened.
2. 16:9 locked, then swapped.
3. Turned +12°, with one mirror.
4. Re-opened after applying a -45° framing.
5. Magnified by about 3x.

This covers slice 2's deferred items:
- **(a)** The stencil's outline, hovered edge, thirds grid and handle colours are compared at 4x crop of a screenshot.
- **(b)** While magnified, dragging the rectangle to the pane's edge stops it there, and the view does not follow.
- **(c)** Dragging on the photograph outside the rectangle pans it.
- **(d)** The body's cursor: `gui_tauri` shows `move` and GPUI shows `OpenHand`. This is recorded as an accepted gap,
  since GPUI has no move cursor.

The findings go into this section. A difference in the dialog is fixed in this slice. A difference in the cropper is
fixed in `crop/cropper.rs` only if it is a mismatch against what slice 2's design says. Otherwise it is recorded here
as a gap.

#### Findings (task 5.1, 2026-12-03)

Run on macOS at 1280x720, one application at a time, on `fixtures/test.dat` (a 640x640 JPEG), driven with `cliclick` and
compared on full-resolution screenshots. Synthetic drags occasionally left a drag held until the next press, in both
applications alike, so a result that depended on one was repeated before it was recorded.

**Fixed in this slice:**
- *Ratio options were centred.* Kit's base `Button` centres what it holds, so each option shifted by its label's width.
  They now start at the left, as the reference's `text-left` does.
- *Free's dashes.* GPUI's `border_dashed` lays five short dashes to a side of the 23px box, and the browser two 6px
  ones. Free's outline is painted (D5's canvas) with the browser's pattern.
- *The `0°` label sat 5px low.* The reference's slider root is the 6px track tall, since Radix's thumb is out of flow,
  so its `top-full` is 3px under the track's centre line. Now it matches to the pixel.
- *The slider's value bubble was drawn under the dialog.* The bubble is deferred at priority 1, and Kit's dialog at
  `10 + layer`. `ui::Slider` now defers it at Kit's `POPUP_PRIORITY`, which Kit documents for surfaces above dialogs.
- *(a) The thirds grid was dimmer.* Each of the widget's grid lines is two cells' 0.4 borders laid over each other,
  which composites to 0.64, centred on the third. `crop/cropper.rs` now paints that, and matches to the pixel. The
  outline (0.3) and the handles (white) already matched to the pixel. The hovered edge was not sampled.

**Matches:** the card's inset, the title bar, the column and its headings, the wells' colours (the marked well's
`secondary` fill is the same pixel value), the marks (drawn over the thumb in both), re-opening on a -43° framing (a
fine rotation of -43° and no quarter turn, the same rectangle), and a press on the cropper leaving a focused field
focused. **(b)** In both, the rectangle is confined to the visible area while magnified, and the view does not follow it.

**Recorded gaps:**
1. *Turning keeps the scale in the reference.* At a fine rotation the reference keeps the rectangle's on-screen size
   and clips the turned corners at the boundary. `gui` refits the grown extent inside the boundary, so the photograph
   shrinks as it turns. This is slice 2's D8 (the extent fitted at scale 1), so it is a cropper gap and a candidate for
   a follow-up change.
2. *Where a swap lands.* After 16:9 on the 640x640 photograph, the reference's swap leaves 360x640 at x≈219: the widget
   first reshapes to the largest 9:16 inside the old rectangle, centred, and the swap keeps that rectangle's top-left.
   `gui` keeps the old rectangle's top-left (D1), so x=0. `gui-crop` does not fix the position.
3. *(c) Panning.* A drag outside the rectangle pans in both. With the rectangle at the visible area's edge, the
   reference was seen once to carry the rectangle with the pan, which moved the framing. `gui` holds the pan instead
   (slice 2 D5). Observed in one run only.
4. *(d) The body's cursor.* `gui_tauri` shows `move`, and GPUI has none, so `gui` shows `OpenHand`. Accepted.
5. *The zoom hint wraps differently.* The browser balances it with `text-wrap: pretty`, which GPUI has no equivalent of.
6. *Monospaced digits render heavier.* This applies app-wide, the navbar's dimensions included: it is GPUI's
   rasterisation, not this dialog's styling.
7. *The ruler spans the whole track.* This follows the reference's `inset-x-0`, so marks 0 and 12 sit 8px outside the
   thumb's centre at -90 and +90, where Radix stops the thumb. Task 3.3's wording asked for the thumb's centre. The
   inset is one constant (`MARK_INSET`).

## Risks / Trade-offs

- **[A dashed border may not exist in GPUI]** → D5's canvas fallback is small and local to the Free option.
- **[The slider's marks may drift from the thumb's track]** → The overlay copies the slider's inset, and a bounds test
  pins both ends.
- **[A seeded rectangle off by a pixel would re-run the chain]** If seeding changed a rectangle by rounding, Apply with
  no change would record a different framing and re-run everything. → The model holds full-resolution floats, `seed`
  stores the recorded integers exactly, and `crop()` rounds an integral float to itself. A test applies a seeded,
  untouched model and asserts that no `Reframed` is emitted.
- **[Typing under a lock departs from the reference]** D1 shrinks both edges where the reference lets the widget
  reconcile them. → `gui-crop` asks for the ratio to be kept. The side-by-side compares what each does at the extent
  and records any visible difference.
- **[A modal opened from the menu bar over the dialog]** `Modal::of` already shows one modal at a time, and the menu's
  Settings item refuses while a modal is up, as it does for Select faces. → No new handling. Task 4.1's test opens
  Settings from the menu with the dialog up and checks that the dialog stays.

## Open Questions

None. The `crop_applied` deferral changes slice 2's series plan, and proposal.md says so.

## Validation

- **Platform:** macOS (Apple Silicon). The side-by-side runs there, which is where `gui_tauri` is also run. Windows
  and Linux are untested, and the dialog uses only elements the Settings and Select faces dialogs already use on all
  three.
- **Execution providers:** not involved directly. Applying a framing starts a run through slice 1's path, which already
  covers CPU and CoreML.
