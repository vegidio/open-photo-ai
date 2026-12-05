## 1. The cropper's model (`gui`, `crop/geometry.rs`)

- [x] 1.1 Add the `crop` module (`crop/mod.rs`, `pub(crate)`, declared in `lib.rs`). Mark it with
      `#[cfg_attr(not(test), expect(dead_code, reason = "...gui-crop-3"))]` (design D1). Add `Model` with:
      - its fields (design D2);
      - `Model::new(photo, rendition_longest_edge)`, which sets `min_edge = 16 × factor`;
      - `extent()`;
      - `millidegrees()`, as the shortest signed turn.

      Verify: unit tests show that:
      - a new model's rectangle is exactly `0, 0, w, h` with no turn and no mirror;
      - the extent at 30° on 800×400 is 892.82…×746.41…;
      - three quarter turns plus -10° record as +80° and not -280°, and a fine -45° records as -45 000;
      - `min_edge` is 16 under the bound and scales with the factor over it.
- [x] 1.2 Add `Model::crop() -> Option<Crop>`: round the rectangle, clamp it inside the floored extent, then
      `Crop::new` (design D2). Verify: unit tests show that:
      - the default model's crop covers exactly the photograph, so `Framings::set` normalises it to `None`;
      - a turned model's crop stays strictly inside the canvas `frame` produces for it;
      - `frame` at full resolution with the model's crop, on a synthetic picture with marked pixels, cuts the pixels
        the model's rectangle names, including under each mirror.
- [x] 1.3 Add the turn and the mirrors (design D3): `set_fine_rotation`, `quarter_turn`, `flip_horizontal` and
      `flip_vertical`, each moving the rectangle as `rotateImageAlgorithm` and `flipImageAlgorithm` do. Verify: unit
      tests show that:
      - a fine rotation grows the extent and keeps the rectangle's size where it fits;
      - 7° then a quarter turn gives 90° with the fine rotation zeroed, and -7° then a quarter turn gives 0°;
      - four quarter turns return to 0;
      - each mirror applied twice restores the rectangle exactly;
      - a rectangle that no longer fits a turned extent is shrunk, keeping a locked ratio, and moved inside.
- [x] 1.4 Add `drag(grip, delta)` for the body, the four edges and the four corners with no ratio (design D4).
      Verify: unit tests show that:
      - the body moves and stops at every edge of the extent without changing size;
      - each edge and each corner resizes against its anchor;
      - no edge passes the extent or shrinks below `min_edge`;
      - a drag that crosses the opposite edge stops at the minimum rather than flipping the rectangle.
- [x] 1.5 Add the locked ratio (design D4):
      - `set_ratio(Some(r))` fits the largest `r` rectangle to the extent, centred on the current rectangle;
      - `set_ratio(None)` only releases the lock;
      - every grip keeps the ratio while it is locked, including at the extent and at the minimum.

      Verify: unit tests show that:
      - choosing 16:9 gives the largest 16:9 that fits, centred where the rectangle was;
      - 16:9, then 3:2, then 16:9 gives the first 16:9's size;
      - dragging each corner and each edge under 4:3 keeps 4:3 within a pixel;
      - a ratio whose short edge would fall under the minimum holds the short edge at `min_edge`.

## 2. The turned preview (`gui`, `crop/turned.rs`)

- [x] 2.1 Add `turn(source: &RenderImage, flip_h, flip_v, millidegrees) -> Arc<RenderImage>`: mirror in place, then
      `rust_sak::image::rotate`, over the BGRA bytes (design D6). With no turn and no mirror it answers the source.
      Verify: unit tests show that:
      - a 12° turn of a BGRA frame has the turned extent's dimensions and zero in the fourth byte of its exposed
        corners;
      - a pure-blue BGRA pixel is still pure blue after a turn, so channel order survives;
      - a horizontal mirror of a two-column frame swaps the columns;
      - no turn and no mirror answers the same `Arc`.
- [x] 2.2 Add `Turned`, with a generation counter and at most one in-flight background task, latest wins. A stale
      result is discarded on landing, and each replaced image is released with `window.drop_image` once nothing draws
      it (design D6). Verify: GPUI tests show that:
      - three requests in one frame land only the third;
      - a result whose generation is stale is never drawn;
      - after a simulated 50-step turn sweep, at most two turned images remain alive.

## 3. The `Cropper` entity (`gui`, `crop/cropper.rs`)

- [x] 3.1 Add the `Cropper` entity (design D10):
      - `Cropper::new(record, cx)` asks `Backend::render` for an unframed rendition at `CROPPER_BOUND` = 3072 with
        `Keep::Decoded`, and builds the model at the defaults;
      - the operations, which forward to the model and request a new turn when the turn or a mirror changed;
      - the readers (`rectangle`, `fine_rotation`, `crop`);
      - `EventEmitter<CropperChanged>`.

      Verify: GPUI tests with the scripted backend show that:
      - it asks for one rendition, with `crop: None`, even when the image carries a framing;
      - each operation emits `CropperChanged` once and a no-op emits none;
      - a turn or a mirror requests a new turned image, and `set_ratio` does not.
- [x] 3.2 Measure the turn (design D7). Add an `#[ignore]` timing test that turns a 3072-pixel source made from
      `fixtures/test.dat` at 1°, 12°, 45° and 89°, 20 times each, in a release build, and prints the median and p95.
      Record the numbers in design.md D7.
      - If the median is over 33 ms, implement the 1024-pixel draft and the 150 ms settle inside `turned.rs`, and add
        a GPUI test showing a burst of requests draws drafts and then one full-size turn.

      Verify: `cargo test -p gui --release -- --ignored turn_speed` runs on macOS and D7 holds measured numbers.

## 4. The cropper element (`gui`, `crop/cropper.rs`)

- [x] 4.1 Draw the element (design D8, D9):
      - it fills its pane, with the 6px ring and the boundary;
      - the turned photograph is painted into the extent's screen rectangle under a boundary content mask;
      - the outline, the permanent thirds grid and the eight 10px handles are painted under the pane's mask;
      - nothing is painted outside the rectangle.

      First read the stencil's computed colours (lines, the hover line, the grid and the handles) from the running
      `gui_tauri` (only `gui_tauri` running, never alongside `gui`), and note them in the code. Verify: GPUI tests
      show that:
      - the photograph is fitted as large as the boundary allows;
      - every handle at the photograph's edge lies wholly inside the pane;
      - `to_screen` and `to_model` round-trip within a pixel at scales 1 and 3.
- [x] 4.2 Add the pointer (design D4, D9):
      - hit-testing with handle, then edge band, then body precedence;
      - the cursors for each grip;
      - drags that map screen deltas through `to_model` into `Model::drag`;
      - the hovered or dragged edge drawn white.

      Verify: GPUI tests with simulated mouse events show that:
      - dragging the south-east handle resizes from the north-west anchor;
      - dragging the body moves the rectangle and stops it at the photograph's edge;
      - a drag under a locked ratio keeps it;
      - each grip reports its cursor;
      - `rectangle()` follows the drag in the photograph's pixels.
- [x] 4.3 Add zoom and pan (design D5). First settle the open question on the running `gui_tauri`: when magnified,
      is the rectangle confined to the visible area or does the view follow it, and does a drag outside the rectangle
      pan? Record the answer in design.md D5. Then:
      - `on_scroll_wheel` and `on_pinch` multiply the scale by `1 ± 0.025` per event about the pointer, between
        fitted and the rectangle-filling ceiling;
      - panning follows the recorded behaviour;
      - zooming and panning never emit `CropperChanged`.

      Verify: GPUI tests show that:
      - a wheel event magnifies about the pointer and leaves `rectangle()` and `crop()` unchanged;
      - zoom stops at fitted and at the ceiling;
      - when the view is magnified until it fills the boundary, the rectangle can be dragged out to the drawn
        photograph's edge with no unreachable strip;
      - a pinch takes the same step as a wheel event.

## 5. Housekeeping

- [x] 5.1 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace`. Verify:
      - all three are clean;
      - the `crop` module's `dead_code` marker is the only new one;
      - the running `gui` looks and behaves exactly as before, since nothing mounts the cropper.
