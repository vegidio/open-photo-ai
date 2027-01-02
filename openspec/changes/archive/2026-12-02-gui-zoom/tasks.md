## 1. The view model

- [x] 1.1 Add `images/views.rs` with `View`, `View::FITTED` and the pure `clamp`, `offset`, `zoom_about`, `pan` and
  `viewport` per D1 and D2, plus `ZOOM_MIN`, `ZOOM_MAX`, `ZOOM_WHEEL_STEP = 0.05` and `ZOOM_BUTTON_STEP = 0.5`.
  Verify with unit tests:
  - fitted, one-axis and both-axes overflow;
  - `zoom_about` keeps the anchor's photograph point at the anchor;
  - `pan` stops with the edge at the pane;
  - `viewport` is (0, 0, 1, 1) when fitted.
- [x] 1.2 Add the global `Views` entity per D3: `get`, `set`, `zoom_to`, the published viewport, and pruning of
  closed paths by observing `Files`. Verify with unit tests:
  - an absent path reads `FITTED`;
  - `close` and `close_all` drop the closed paths' views;
  - a reopened path reads `FITTED`.

## 2. The canvas

- [x] 2.1 Draw each pane's plate at `fitted × scale`, positioned at `offset(clamp(view))` per D7. Both panes read the
  current path's view. Verify with GPUI tests:
  - at 1x the plate's bounds equal today's;
  - after a `Views` write of 2x, the plate is twice the fitted size and centred;
  - in Side by Side and Split, both plates have the same relative offset.
- [x] 2.2 Add wheel and pinch zoom per D5: `on_scroll_wheel` and the pinch handler on each pane, a fixed 0.05 step
  per event, anchored at the pointer, with propagation stopped. Verify with GPUI tests:
  - a wheel-up over a pane raises the scale by 0.05 and keeps the pointer's photograph point under it;
  - a wheel-down at 1x stays at 1x;
  - a wheel event over the drawer and over the sidebar changes nothing.
- [x] 2.3 Add pan per D6:
  - a `PanDrag` drag on the pane, coalesced to one `Views` write per frame;
  - `OpenHand` and `ClosedHand` cursors;
  - the divider's line and handle still take their own presses.

  Verify with GPUI tests:
  - dragging a 2x image moves the plate by the drag;
  - dragging past an edge stops at it;
  - dragging a fitted image leaves it centred;
  - dragging the divider moves no plate.
- [x] 2.4 Ask for renditions on the whole-level ladder per D8:
  - add a pure `ladder_bound(pane_device_px, scale, photo_long_edge)`, with the share cap computed from the
    renditions' share and the photograph's aspect ratio;
  - have `Preview::follow` use it, and re-run `follow` when the current view's level changes.

  Verify:
  - unit tests check the levels at 1.0, 1.05, 2.0, 7.99 and 8.0, the photograph-edge cap, and the share cap
    collapsing high levels to one bound;
  - a scripted-backend GPUI test checks one request per new level, none when zooming out, and that the plate keeps
    drawing the previous rendition at the new size while one is pending.

## 3. The drawer's zoom control

- [x] 3.1 Make the zoom row live per D4:
  - set `LIVE.zoom = true`;
  - sync the `SliderState` from the current view each render;
  - a user change writes `Views::zoom_to`;
  - − and + step by 0.5, clamped, writing nothing when unchanged.

  Verify with GPUI tests:
  - the row is enabled with an image open and disabled with none;
  - the slider follows a wheel zoom and an image switch;
  - + at 8x and − at 1x change nothing;
  - zooming from the drawer keeps the pane's middle point fixed.
- [x] 3.2 Add the slider's value bubble and hover ring in `ui/slider.rs`. The bubble shows `drawer.zoomScale` at one
  decimal above the thumb while it is hovered or dragged, reusing `ui::tooltip`'s bubble. Give the zoom slider a
  focus handle, so it is a tab stop once live. Verify with GPUI tests:
  - hovering the thumb shows "1x" at fitted and "2.4x" after a write of 2.4;
  - nothing is shown when not hovered;
  - Tab reaches the slider with an image open.

## 4. The miniature

- [x] 4.1 Publish the enhanced pane's `viewport` into `Views` after layout, only when it changes. Draw the
  sidebar's `border_2` white outline at those fractions of the drawn miniature per D9. Verify with GPUI tests:
  - the outline equals the miniature's bounds when fitted;
  - at 2x centred, it is the middle half on each overflowing axis;
  - it follows a pan, a comparison change and an image switch.

## 5. Verification

- [x] 5.1 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`, then
  run a release build manually on macOS. Verify:
  - all three commands are clean;
  - wheel, trackpad pinch, slider, buttons and pan behave like `gui_tauri` side by side;
  - the zoom bubble and the miniature's outline match `gui_tauri`'s screenshots;
  - a 24 MP JPEG is sharp at 8x;
  - a 50 MP or RAW file reaches the share cap, with a single request above it and no growth in memory per extra
    level;
  - closing a magnified image and reopening it shows it fitted.
