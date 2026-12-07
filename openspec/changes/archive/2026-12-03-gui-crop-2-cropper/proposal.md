## Why

Slice 1 (`gui-crop-1-seam`) gave every open image a framing and made every reader honour it, but nothing in the GPUI
`gui` can set one yet. The Crop/Rotate dialog (slice 3) needs something to put in its left pane: a photograph you can
turn and mirror, and a rectangle you can drag over it. That is the `react-advanced-cropper` widget in `gui_tauri`.
GPUI-Kit has no equivalent, and GPUI cannot draw a turned image. This slice builds that cropper so slice 3 only lays
out controls around it and wires them to it.

This is slice 2 of the `gui-crop` series (see design.md - Slices).

## What Changes

Task estimate for the whole feature: about 35, in three slices. Slice 1 is done. This change is estimated at **14**.

**Crates touched: `gui` only.** `opai`, `cli` and `rust-sak` are not changed.

**Why the cropper is in `gui` and not `opai`.** It is an interactive element: pointer hit-testing, a pane-sized view,
zoom, and the rectangle a user drags in that view's coordinate space. `cli` has none of these. The only piece with
pixels in it, turning and mirroring a reduced copy for display, is one call to `rust_sak::image::rotate` plus the
`image` crate's flips. That is not logic a second front end would share.

**`rust-sak`.** Tag 26.12.0, already pinned, is enough. `gui` already enables `image` (slice 1), and `image::rotate`
does the arbitrary-angle, expanding, positive-clockwise turn this needs. Nothing is missing.

**In `gui`, a new `crop/` module:**

- **The cropper's model** (`crop/geometry.rs`). It is pure, GPUI-free state and maths, all in the photograph's own
  full-resolution pixels:
  - the turn, held as quarter turns plus a fine rotation;
  - the two mirrors;
  - the turned photograph's extent, which grows to hold its turned corners;
  - the rectangle, always inside the extent and never under the minimum on either edge;
  - an optional locked ratio. Locking one reshapes the rectangle to the largest rectangle of that ratio that fits
    the photograph, centred where the rectangle was. That is `gui-crop`'s rule, not the reference's fit-inside;
  - moving, and resizing from each of the eight handles, with clamping, the minimum and the ratio;
  - what a turn and a mirror do to the rectangle, matching the reference widget;
  - reading the result back out as slice 1's `Crop`.
- **The turned preview** (`crop/turned.rs`). A bounded, unframed rendition (from `Backend::render` with `crop: None`)
  is mirrored and turned on the CPU, on the background executor. A newer request supersedes an older one, so
  dragging the slider never queues stale turns.
- **The cropper element** (`crop/cropper.rs`), in raw GPUI:
  - it draws the turned photograph fitted in its pane, inside a ring that keeps the handles whole;
  - the rectangle has an outline, a permanent thirds grid and eight square handles, and the area outside it is not
    dimmed;
  - it hit-tests the handles, the edges and the body, with matching cursors;
  - the mouse wheel and the trackpad pinch magnify it about the pointer, and the magnified photograph is clipped so
    every pixel drawn can be reached by the rectangle;
  - it notifies its owner whenever the rectangle or the transform changes.
- **A measurement of how fast the turn is during a slider drag**, on a 60-megapixel photograph at the cropper's
  bound. The design sets a frame budget. If the measurement misses it, the cropper turns a draft copy at a smaller
  bound while the drag lasts and the full copy once it settles.

**Still no way for a user to frame a photograph.** The dialog that mounts the cropper is slice 3. Here the cropper is
verified by unit tests of the model and by GPUI tests that drive it with simulated pointer, wheel and pinch events.
The running application looks and behaves exactly as it does today.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. What the cropper must do is already in `gui-crop`:
- the rectangle with its outline, its thirds grid, its handles and no dimmed surround;
- clamping to the photograph and the minimum size;
- the turn from -90 to +90 and the extent growing to hold it;
- the quarter turn zeroing the fine rotation;
- the mirrors as their own state;
- the locked ratio and how choosing one reshapes the rectangle;
- dimensions in the photograph's own pixels;
- magnifying without changing the framing, and every pixel drawn being reachable.

This slice ports that behaviour to the GPUI `gui`, as slice 1 did, so the change sets `skip_specs: true`.

## Impact

- **Code:** `crates/gui` only:
  - new: `crop/mod.rs`, `crop/geometry.rs`, `crop/turned.rs` and `crop/cropper.rs`;
  - changed: `lib.rs`, to declare the module. Nothing mounts it until slice 3, so the module carries an
    `expect(dead_code)` marker that slice 3 removes, as slice 1's `Crop::new` does.
- **Dependencies:** none added. `rust-sak` keeps tag 26.12.0 and the features slice 1 enabled.
- **User-visible:** nothing until slice 3 mounts the cropper in the dialog.
