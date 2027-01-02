## Context

See proposal.md - Why. The behaviour is specified in `gui-crop`. This document covers how the GPUI `gui` comes to
have an element that does it.

What slice 1 left in place (`crates/gui/src/images/`):

- **`Crop`** (`crop.rs`): two flips, a turn in integer millidegrees (positive clockwise), and a rectangle.
  - The rectangle is in the *turned* photograph's coordinates, at the file's full resolution.
  - `frame` applies a framing in the order flip, flip, turn, cut.
  - `Crop::new` refuses a rectangle with no area. It still carries `expect(dead_code)`.
- **`Framings::set`** normalises a framing that changes nothing to `None`.
- **`Backend::render(path, Rendition { identity, bound, crop: None }, Keep::Decoded)`** answers an unframed rendition
  as an `Arc<RenderImage>` (BGRA bytes) through the decoded and rendition caches.
- **The canvas's zoom** (`images/views.rs`, `preview/mod.rs`) reacts to `on_scroll_wheel` and `on_pinch` with a
  fixed step per event, whatever its magnitude.

What the reference does (`gui_tauri/frontend/features/crop/`). It wraps `react-advanced-cropper` 0.20.1 /
`advanced-cropper` 0.17.1, and these behaviours are what this slice re-derives:

- **Geometry:**
  - A 6px ring (`p-1.5`) inside the pane keeps the 10px handles whole.
  - The photograph is clipped to the boundary inside that ring, so a magnified photograph never shows pixels the
    rectangle cannot reach (`ClippedBackground`).
- **Stencil styling:**
  - edge lines 1px `rgba(255,255,255,0.3)`, white on hover;
  - 10px square handles in the stencil's colour;
  - a thirds grid, made permanent with `opacity-100`;
  - the surround made transparent.
- **Constants:** `MIN_CROP_SIZE` = 16 rendition pixels, `CROP_ZOOM_WHEEL_RATIO` = 0.025 of the current scale per
  wheel event (a pinch arrives as a ctrl-wheel), and `CROP_DIALOG_BOUND` = 3072.
- **A turn** (`rotateImageAlgorithm`):
  1. The rectangle keeps its size, as far as the size limits and the ratio allow.
  2. Its centre turns with the photograph, about the photograph's centre, into the new extent.
  3. It is then moved back inside.
- **A mirror** (`flipImageAlgorithm`): the rectangle's centre is reflected about the photograph's centre in the
  *unturned* frame, then turned back. The size is unchanged.
- **The turn is split** into quarter turns and a fine rotation (`splitAngle`, `snapToStep`, `signedAngle`). A quarter
  turn snaps to the next multiple of 90 and zeroes the fine rotation.

What constrains the approach:

- **GPUI cannot draw a turned image.** `paint_image` emits a `PolychromeSprite`, which carries no transformation
  (slice 1, Context). The turned photograph has to be turned pixels.
- **GPUI-Kit offers nothing that reproduces the cropper.** The project's preference order is a Kit styled
  component, then a Kit base primitive, then raw GPUI, and both earlier steps were tried:
  - `gpui_kit::component` has no cropper, stencil or free-transform component.
  - `gpui_kit::base::resizable` (`panel`, `resize_handle`) resizes sibling panels along one axis of a split layout.
    It cannot place a free rectangle over an image, resize it from corners, or constrain it to an aspect ratio, a
    turned extent or a minimum.
  - `img()` cannot turn what it draws.

  This slice is therefore raw GPUI: `canvas` painting inside a `div` that carries the input listeners, as the
  preview's own canvas already is.

## Goals / Non-Goals

**Goals:**

- One model of the cropper's state, free of GPUI and fully unit-tested. Every rule about where the rectangle may be
  lives in it, and the element only maps pixels to it.
- A rectangle that reads out as slice 1's `Crop` with no conversion step that can lose a pixel.
- A turn that keeps up with a slider drag, measured rather than assumed.

**Non-Goals:**

- The dialog and anything on it: the ratio grid, the dimension fields, swap, the slider, the quarter-turn and mirror
  buttons, Reset, Cancel, Apply, the zoom hint, i18n and analytics. All of that is slice 3. This slice exposes the
  operations those controls call. It does not draw the controls.
- Seeding the cropper from a recorded framing, swapping, typed dimensions and reset. These are slice 3's, built on
  this model.
- The dotted surface behind the photograph. The dialog draws it; the cropper paints nothing behind the photograph.

## Slices

The `gui-crop` series ports Crop/Rotate (design screen 19) to the GPUI `gui`. It is three slices, in order:

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-crop-1-seam` | The `Crop` value and its composition, each image's framing, and every reader following it (canvas, compare, miniature, navbar, run, detections, analysis, faces dialog). Verified with an injected framing; no UI. | - | done (archived 2026-12-03) |
| 2 | `gui-crop-2-cropper` | The cropper element, in raw GPUI. The photograph turned and mirrored on the CPU (`rust_sak::image::rotate` on a bounded rendition, off the main thread, latest wins). The rectangle with its outline, thirds grid and eight handles. Moving and resizing with clamping, the minimum size and a locked ratio. Wheel and pinch zoom, clipped to what the rectangle can reach. Includes measuring how fast the rotation is during a slider drag. | 1 | **current** |
| 3 | `gui-crop-3-dialog` | The Crop/Rotate dialog. Title bar and the dotted surface. The ratio grid with inverses. Width and height in the photograph's pixels, and their swap. The -90..+90 slider with 15-degree marks, the quarter turn and both mirrors. Reset, Cancel and Apply (Apply writes slice 1's framing). Re-opening on the recorded framing. The miniature's Crop/Rotate button, `crop_applied` analytics, and i18n in every locale. Adds swap, typed dimensions, reset and seeding to slice 2's model. Removes the `expect(dead_code)` markers on `Crop::new`, `Framings::set`, `framings::set` and slice 2's `crop` module (on `mod crop;` in `lib.rs`), which the dialog brings into use. Holds the side-by-side comparison with the running `gui_tauri`, which MUST include what slice 2 took from the pinned `advanced-cropper` / `react-advanced-cropper` sources instead of the running window: (a) the stencil's computed colours (outline, hovered or dragged edge, thirds grid, handles; D9); (b) that a magnified view confines the rectangle to the visible area rather than following it (D5); (c) that a drag on the photograph outside the rectangle pans (D5); (d) the body's cursor, where GPUI has no `move` cursor (D9). | 1, 2 | pending | 1, 2 | pending |

Decisions carried in from the series discussion:

- The design's screen 19 dims the area outside the rectangle. `gui_tauri`, which outranks the design artifact, does
  not, and `gui-crop` says it must not. This slice does not dim it.
- Choosing a ratio fits the largest rectangle of it to the *photograph*, centred on the current rectangle. That is
  `gui-crop`'s rule, and it diverges from the reference, which fits inside the current rectangle.

## Decisions

### D1. Where it lives: a `crop/` module in `gui`, in three files

- **`crop/geometry.rs`** is the model (D2-D5). It is plain Rust with no GPUI, so every rule is a unit test.
- **`crop/turned.rs`** is the turned preview (D6, D7): pixels in, pixels out, and a latest-wins request on the
  background executor.
- **`crop/cropper.rs`** is the `Cropper` entity and its element (D8-D10). It maps the pane to the model and the model
  to paint calls.

Slice 3's dialog goes in the same module (`crop/dialog.rs`). The module is `pub(crate)` and mounted by nothing in this
slice, so its declaration in `lib.rs` (`mod crop;`) carries
`#[cfg_attr(not(test), expect(dead_code, reason = "...gui-crop-3"))]`, as slice 1 did for `Crop::new`. Slice 3 removes
it from there.

It is in `gui`, not `opai`, for the reason the proposal gives: it is an interactive element in one window's
coordinate space. `cli` has no use for it.

### D2. The model works in the photograph's own pixels, in floating point

`Model` holds the following:

| Field | Meaning |
|-------|---------|
| `photo: (u32, u32)` | The file's dimensions (`ImageRecord.dimensions`), not the rendition's. |
| `quarters: u8` (0..=3) and `fine_millidegrees: i32` (-90 000..=90 000) | The turn, as the two controls hold it. |
| `flip_horizontal`, `flip_vertical` | The two mirrors. |
| `rect: Rect<f64>` | The rectangle, in the turned photograph's space, at full resolution. |
| `ratio: Option<f64>` | The locked ratio, width over height. `None` is free. |
| `min_edge: f64` | The smallest either edge may be. |

How the derived values are worked out:

- **`extent()`** is `w·|cos t| + h·|sin t|` by `w·|sin t| + h·|cos t|`, the formula `rust_sak::image::rotate` and
  the widget's `rotateSize` share.
- **`millidegrees()`** combines the turn into the shortest signed angle, at most half a turn either way. This is
  `signedAngle`, and it is what `gui-crop` requires a turn be recorded as.
- **`crop() -> Option<Crop>`** works as follows:
  1. Round the rectangle to whole pixels.
  2. Clamp it inside the *floored* extent. `rotate` rounds its canvas outward, so a floored rectangle is always
     strictly inside the pixels `frame` cuts from, which is the direction the reference's measurement 2 says this
     must err in.
  3. Hand it to `Crop::new` with the flips and `millidegrees()`.

  Deciding that an unchanged framing records nothing stays `Framings::set`'s job (slice 1).

**Why full-resolution floats rather than the rendition's integers, as the widget has it:** the reference converts at
Apply with a factor, and its controller documents the cost. A rectangle covering the whole of a 2560-wide rendition
multiplies out to 7910 of a 7911-wide photograph, so it has to compare in widget space to avoid recording a framing
that changes nothing. Holding the model at full resolution removes the conversion entirely:
- the whole photograph is exactly `0, 0, w, h`;
- a typed dimension (slice 3) is exact;
- only drawing goes through the rendition's scale.

Floats rather than integers, because drags and turns move the rectangle by fractions of a full-resolution pixel and
rounding on every event would make it creep.

**The minimum** is the reference's 16 *rendition* pixels expressed in the photograph's: `16 × factor`, where
`factor = longest photo edge / longest rendition edge`, at least 1. This is the reference's own "conservative
reading". On a photograph under the bound it is exactly 16.

*Alternative considered:* the model in rendition pixels, as in the widget. Rejected for the off-by-one above, which
would otherwise come back in slice 3's Apply.

### D3. The turn and the mirrors move the rectangle as the reference widget does

- **The fine rotation** sets `fine_millidegrees` and applies the delta from the previous total.
- **The quarter turn** snaps the total down to the quarter turn at or below it, adds one, and zeroes the fine
  rotation (`snapToStep`). With 7° in force it lands on 90°. With -7° in force it lands on 0°, which is exactly what
  the reference does.
- **What a turn by `delta` does to the rectangle** (`rotateImageAlgorithm`):
  1. Its centre is turned by `delta` about the photograph's centre and re-based into the new extent.
  2. Its size is kept, reduced only if it no longer fits the new extent. Under a locked ratio both edges shrink
     together.
  3. It is moved inside the extent.

  The rectangle's *size* in photograph pixels therefore survives a slider sweep from 0 to 30 and back. Its position
  can drift when step 3 had to push it in, as it does in the reference.
- **A mirror** (`flipImageAlgorithm`) toggles the flag, and reflects the rectangle's centre about the photograph's
  centre in the unturned frame (turn back by the total, reflect, turn forward). Its size is unchanged, and a second
  identical mirror returns it exactly. The model applies flips before the turn, which is `frame`'s order, so the
  pixels `crop()` names are the pixels drawn.

### D4. Moving and resizing, with a locked ratio

`drag(handle, delta)` covers nine grips: the body, four edges and four corners.

- **The body** translates the rectangle and clamps it inside the extent. Its size never changes.
- **A corner** moves its two edges, and the opposite corner stays put.
- **An edge** moves itself, and the opposite edge stays put.
- **The limits.** Each moving edge stops at the extent and at `min_edge` from its anchor.
- **Under a ratio**, the rectangle is constrained around the same anchor:
  - a corner follows whichever edge the pointer moved proportionally further, and the other edge is derived;
  - an edge drives its own dimension, and the perpendicular dimension is derived and centred on the rectangle's
    centre line, which is how the widget's edge handles behave under `aspectRatio`;
  - the result is then shrunk, keeping the ratio and the anchor, until it fits the extent and is above the minimum
    on both edges.
- **A ratio's minimum.** Where the ratio cannot satisfy `min_edge` on the short edge, the short edge is held at
  `min_edge` and the long edge is derived from the ratio. The ratio wins over the minimum on the long edge only.

**Locking a ratio** (`set_ratio(Some(r))`) reshapes the rectangle to the largest `r` rectangle that fits the extent,
centred on the current rectangle's centre, then moves it inside. This is `gui-crop`'s rule. It means 16:9, then 3:2,
then 16:9 again lands the same size as the first 16:9. **`set_ratio(None)`** only releases the lock.

### D5. Zoom is a view over the model, never part of it

`Zoom { scale, centre }` belongs to the cropper, not the model. `crop()` never reads it, and `gui-crop` says
magnifying changes nothing that is recorded.

- **Range.** The scale starts at 1, where the extent is fitted inside the boundary. It goes no lower. Its ceiling is
  the scale at which the visible area is no smaller than the rectangle on either axis, which is the widget's own
  restriction (the visible area may not be smaller than the coordinates).
- **Steps.** Each wheel event multiplies the scale by `1 ± 0.025` about the pointer, whatever the event's magnitude,
  as `CROP_ZOOM_WHEEL_RATIO` does. `PinchEvent` takes the same step in the direction of its delta's sign. The
  canvas's `views::zoom_about` arithmetic is reused through a small shared helper if its signature fits, and is
  otherwise re-stated over `f64`, because the canvas's step is additive and this one is multiplicative.
- **Panning a magnified view.** A drag that starts on the photograph outside the rectangle pans the view and is
  clamped so the extent always covers the boundary.
- **Confining the rectangle.** When magnified, the rectangle stays inside the visible area: a drag stops at the
  boundary rather than the view following it, and a pan or a zoom that would leave part of it out of view is held.

**Settled by task 4.3** (recorded 2026-12-03), from the pinned `advanced-cropper` 0.17.1 / `react-advanced-cropper`
0.20.1 that the running `gui_tauri` executes, rather than by driving the running window:
- `state/moveCoordinates.js` and `state/resizeCoordinates.js` merge `coordinatesToPositionRestrictions(visibleArea)`
  into the rectangle's limits (the resize also caps its size at the visible area's). The rectangle is **confined** to
  the visible area; the view does not follow it.
- `BackgroundWrapper` takes `moveImage` and defaults it to `true`, so a drag on the photograph outside the rectangle
  **pans**. `transformImageAlgorithm` moves the visible area only as far as keeps the rectangle inside it.
- One divergence, kept on purpose: under `transformImage.adjustStencil` (the `Cropper` default) the widget's zoom scales
  the rectangle *with* the visible area, so magnifying changes the framing. `gui-crop` says magnifying SHALL NOT change
  the rectangle, so this element stops at the rectangle-filling ceiling instead.

Because this was read from the sources rather than observed, slice 3's side-by-side with the running `gui_tauri` checks
the confinement and the pan on screen (Slices, row 3, items b and c).

The confinement is what makes "every pixel drawn is reachable" hold: the visible area is the boundary, and the
rectangle reaches every edge of it.

### D6. The turned preview: a bounded rendition, mirrored and turned on the background executor

- **The source** is `Backend::render(path, Rendition { identity, bound: CROPPER_BOUND, crop: None }, Keep::Decoded)`.
  - `CROPPER_BOUND` is 3072, the reference's `CROP_DIALOG_BOUND`, which covers the pane at 2x on wide windows.
  - It is unframed whatever framing is recorded, as `gui-crop` requires.
  - Through the existing caches, a photograph the canvas already decoded is not decoded again.
- **The turn** is `turn(source: &RenderImage, flips, millidegrees) -> Arc<RenderImage>`:
  1. Take the frame's BGRA bytes as an `RgbaImage`. Every step is channel-order agnostic: the mirrors move whole
     pixels, and `rotate`'s bilinear sampler treats the four channels alike and writes zero in the fourth for the
     exposed corners, which is alpha in BGRA too.
  2. Apply `image::imageops::flip_horizontal_in_place` / `flip_vertical_in_place`.
  3. Then `rust_sak::image::rotate(DynamicImage::ImageRgba8(..), degrees)`.
  4. Hand the result back as a `RenderImage`.

  With no turn and no mirror it answers the source itself.
- **Latest wins.** `Turned` holds a generation counter and at most one in-flight `Task`.
  - A new request bumps the generation and replaces the task. Dropping the old one cancels it before it starts, and
    a turn already running finishes but is discarded on landing because its generation is stale.
  - Requests therefore never queue: a drag that outpaces the turn shows the most recent angle that finished.
- **Sprites are released.** Each replaced turned image is passed to `window.drop_image` once nothing draws it, so a
  slider drag does not fill GPUI's sprite atlas with a few hundred 37 MB textures. This is the same obligation
  `Backend::forget` meets for enhanced results.

*Alternative considered:* turning through `Rendition { crop: Some(whole turned extent) }`, which slice 1's `frame`
already supports. Rejected: every slider position would become a cache entry in the rendition cache's byte budget,
evicting the canvas's renditions to hold angles that are never asked for again.

### D7. How fast the turn must be, and what happens if it is not

The slider (slice 3) sends a turn per pointer event. The budget is **a median of 33 ms or less** (two frames at 60
Hz) per turn of a 3072-pixel source, measured in a release build on Apple Silicon at 1°, 12°, 45° and 89°. A source at
the bound is what a 60-megapixel photograph reduces to.

Task 3.2 measures it with an `#[ignore]` timing test and records the numbers in this section. The outcome decides one
thing inside `turned.rs`, and nothing outside it:

- **Within budget:** the source is turned directly on every request.
- **Over budget:** while requests keep arriving, the turn works from a *draft*, the source reduced to 1024 on its
  longest edge (once per open). When no newer request has arrived for 150 ms, the full source is turned. The drawn
  image is scaled to the same extent either way, so only its sharpness changes.

Measured numbers (task 3.2, 2026-12-03): `cargo test -p gui --lib --release -- --ignored turn_speed --nocapture` on
an Apple M2 Max. The fixture enlarged to the bound is a 3072x3072 square, 9.4 megapixels, which is more than the
6.3 megapixels a 60-megapixel 3:2 photograph reduces to, so these are pessimistic by about half.

| Turn | Full source: median / p95 | Draft (1024): median / p95 |
|------|---------------------------|----------------------------|
| 1°   | 136 / 142 ms              | 15.0 / 15.1 ms             |
| 12°  | 142 / 150 ms              | 15.6 / 16.3 ms             |
| 45°  | 158 / 159 ms              | 16.6 / 17.1 ms             |
| 89°  | 155 / 157 ms              | 15.1 / 15.2 ms             |

Making the draft costs 51 ms, once per source. **Over budget**, so the fallback is implemented: a request arriving
within 150 ms of the one before is turned from the draft, and the full source once 150 ms pass with no newer request.
A request on its own, such as a quarter-turn button, is turned from the full source at once.

### D8. Layout: a boundary inside a ring, and a fitted extent inside the boundary

| Region | What it is |
|--------|------------|
| **pane** | Whatever the owner gives the element. It fills it (`size_full`), as the reference's `size-full` does. |
| **boundary** | The pane inset by `HANDLE_RING` = 6px on every side. The extent is fitted (contain) and centred inside it at scale 1. |
| **photograph clip** | Exactly the boundary. The photograph is painted with a content mask of the boundary, so a magnified photograph never fills the ring. This is `ClippedBackground`, and it is what makes every drawn pixel reachable (`gui-crop`). |
| **stencil clip** | The pane. The outline, the grid and the handles are painted under the pane's mask, so a handle on the photograph's edge overhangs into the ring and is drawn whole. |

`to_screen` and `to_model` map between the model's full-resolution space and window pixels:
`screen = boundary_origin + fit_offset + (model − zoom_origin) × fit_scale × zoom`. They are the only place the
rendition's size never appears: the turned image is painted into the extent's screen rectangle, whatever its own
pixel size.

### D9. Drawing and hit-testing the stencil

Painted in one `canvas` pass, after the photograph:

- **The outline:** four 1px lines at `rgba(255,255,255,0.3)`. An edge the pointer is over, or is dragging, is drawn
  white, as the widget's `--hover` line is.
- **The thirds grid:** two vertical and two horizontal 1px lines, always drawn.
- **The handles:** eight 10×10px squares centred on the corners and the edges' midpoints.
- **No surround:** nothing is painted outside the rectangle.

The colours (task 4.1) are read from `react-advanced-cropper` 0.20.1's own `dist/style.css`, which `gui_tauri` imports
unmodified into Tailwind's `components` layer, and where the `currentColor` chain resolves: `.advanced-cropper` sets
`color: white`, and nothing between it and the stencil sets another.

| Part | Rule | Colour |
|------|------|--------|
| Outline | `.advanced-cropper-simple-line` | `rgba(255, 255, 255, 0.3)` |
| Hovered or dragged edge | `.advanced-cropper-simple-line--hover` | `white` |
| Thirds grid | `.advanced-cropper-stencil-grid` (`currentColor` borders) | `rgba(255, 255, 255, 0.4)` |
| Handles | `.advanced-cropper-simple-handler` (`background: currentColor`) | `white` |

They were not read as computed styles from the running window. Slice 3's side-by-side with the running `gui_tauri`
checks them on screen (Slices, row 3, item a).

**Hit-testing.** Precedence runs from the handles, to an edge band of 6px either side of the line, to the body. A
handle's hit square is 20px, wider than its 10px drawing, as the widget's handler wrapper is.

**Cursors:**

| Grip | GPUI cursor |
|------|-------------|
| North-west / south-east corners | `ResizeUpLeftDownRight` |
| North-east / south-west corners | `ResizeUpRightDownLeft` |
| North / south edges | `ResizeUpDown` |
| East / west edges | `ResizeLeftRight` |
| The body | `OpenHand` (`ClosedHand` while dragging) |

GPUI has no `move` cursor, so the body uses the closest it has. That is recorded as a parity gap for slice 3's
side-by-side (Slices, row 3, item d).

### D10. The `Cropper` entity's surface, for slice 3

The entity is `Entity<Cropper>`, and it implements `EventEmitter<CropperChanged>`.

**Constructor:**
- `Cropper::new(record: &ImageRecord, cx)` asks for the source rendition (D6) and builds the model at the defaults:
  the whole photograph, no turn, no mirror, free ratio.

**Operations:**
- `set_fine_rotation(degrees: f64)`, clamped to -90..=90 and stored as millidegrees;
- `quarter_turn()`;
- `flip_horizontal()`;
- `flip_vertical()`;
- `set_ratio(Option<f64>)`.

**Readers:**
- `rectangle() -> (u32, u32)`, the dimensions slice 3's fields show, in the photograph's pixels;
- `fine_rotation()`;
- `crop() -> Option<Crop>`.

**`CropperChanged`** is emitted after every operation and every drag event that changed the model. A zoom or a pan
never emits it.

Slice 3 adds `swap`, `set_width`/`set_height`, `reset` and `seed(Crop)` to the model and to this surface.

## Risks / Trade-offs

- **[The turn may not keep up with a slider drag]** → D7 measures it against a stated budget, and the fallback is
  already designed and lives inside `turned.rs`. Latest-wins means a slow turn shows a lagging angle, never a backlog.
- **[The drawn photograph lags the model during a drag]** The rectangle and extent are drawn from the model
  immediately, while the turned image lands a turn later. → The extent's screen rectangle comes from the model, and
  the last landed image is painted into it. For the length of one turn, the picture can lean a degree off the
  outline. D7's budget bounds that window. The alternative, holding the model back until pixels land, would make the
  slider feel sticky.
- **[Sprite atlas growth]** Every turned image is a new GPU texture. → D6 drops each replaced one. A GPUI test counts
  the live sprites after a 50-step simulated drag.
- **[Re-deriving the widget's resize rules]** `advanced-cropper`'s resize under a ratio has corner cases (hitting
  the extent on one axis, the minimum on the other). → D4 states the rules. The model tests cover every handle under
  free and locked ratios at the extent and at the minimum, and slice 3's side-by-side compares feel.
- **[Nothing in the running application uses the cropper yet]** → This was accepted for slice 1 on the same terms.
  GPUI tests drive the element with simulated pointer, wheel and pinch events. The `crop` module's `dead_code`
  marker names slice 3 as the change that removes it.
- **[Float model, integer `Crop`]** → `crop()` is the single rounding point, and it floors into the extent. A test
  feeds `crop()`'s output to `frame` at full resolution and checks the cut pixels against the rectangle the model
  describes.

## Open Questions

- ~~**Does the reference confine the rectangle to the visible area when magnified, or follow it?**~~ Settled in task
  4.3: it confines it, and a drag outside the rectangle pans. See D5.

## Validation

- **Platform:** macOS (Apple Silicon) only, which is also where D7's numbers come from. Windows and Linux are
  untested. The element uses only GPUI calls the preview canvas already uses on all three, plus `on_pinch`, which
  GPUI raises only where the platform reports pinches.
- **Execution providers:** not involved. The cropper touches no model sessions, memory budgets or providers.
