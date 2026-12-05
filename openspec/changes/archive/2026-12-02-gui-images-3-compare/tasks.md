## 1. The stored mode

- [x] 1.1 Move `PreviewMode` from `drawer/mod.rs` to `preview.rs`, per D1:
  - derive `Serialize`/`Deserialize` with `rename_all = "lowercase"`;
  - make `Default` `Side`;
  - add `preview_mode` to `Settings`, read through a lenient `deserialize_with` that maps an unknown value to `Side`
    and logs a warning.

  Verify with pure tests in `settings.rs`:
  - `"full"`, `"side"` and `"split"` read back as written;
  - a missing field reads as `Side`;
  - `"zoom"` reads as `Side` and leaves `autopilot`, `processor` and `tensorrt_asked` as written;
  - a write produces the reference's lowercase spellings.

## 2. The comparison control

- [x] 2.1 Make the control live per D2:
  - set `LIVE.preview_mode = true`;
  - select `has_image.then_some(settings::get(cx).preview_mode)`;
  - have `on_change` write the pressed item's value through `settings::update`;
  - have `Drawer` observe the settings;
  - remove `SegmentedControl::on_change`'s `dead_code` allowance;
  - leave a comment naming the deferred `preview_mode_changed { mode }` event (D7).

  Verify:
  - the updated `Availability` tests pass;
  - GPUI tests check that with no image the control is disabled and nothing is chosen;
  - GPUI tests check that with an image it shows the stored mode, that pressing each item stores it, and that
    pressing the chosen item keeps it chosen.
- [x] 2.2 Add the tooltip per D5:
  - move the setup dialog's arrow painter to `ui::tooltip` and have the dialog use it there;
  - build the bubble on Kit's styled `Tooltip`, restyled to `TooltipContent`, shown by a base `TooltipOverlay`
    the control keeps, placed on the top side with offset 0;
  - add an optional per-segment tooltip to `SegmentedControl`, given each segment's label;
  - install `TooltipDefaults` with a zero show delay in `lib.rs`.

  Verify:
  - the setup dialog's "Copied!" test still passes;
  - a GPUI test checks that hovering an enabled item shows its label above it;
  - a GPUI test checks that hovering a disabled item shows nothing.

## 3. The canvas

- [x] 3.1 Replace `side_by_side` with `comparison(mode, drawer_open)` per D3:
  - change `pane_size(canvas)` to `pane_size(canvas, mode)`;
  - in Full, draw the enhanced pane alone with its label at the right;
  - in Split, draw the original as the one flex child and the enhanced pane absolutely over the inset box, for now
    unclipped;
  - have `Preview` observe the settings and re-run `follow` when they change.

  Verify:
  - a pure test checks `pane_size` per mode;
  - GPUI tests check one plate across the inset box in Full;
  - GPUI tests check two plates at identical bounds in Split;
  - GPUI tests check each mode's labels at 10px, and at 138px with the drawer unfolded.
- [x] 3.2 Check the pixel follow across a mode change, per D3. Verify with the scripted backend:
  - Side → Full asks for a rendition only when the power-of-two bound grows;
  - Full → Side asks for nothing;
  - the plate keeps its fitted size from the record's dimensions while a larger rendition is pending.

## 4. The divider

- [x] 4.1 Add the split clip per D4:
  - write `split_clip(inset_box, divider) -> (clip_bounds, pane_offset)`;
  - add a `divider: f32` field on `Preview`, starting at `0.5`;
  - wrap the enhanced pane in an `overflow_hidden` clip box at the divider, with the pane moved back by the same
    amount;
  - reset the divider to `0.5` when `Files` reaches zero images.

  Verify:
  - pure tests check `split_clip` at 0, 0.5 and 1, with the offset cancelling the clip;
  - a GPUI test checks that the overlay's visible bounds start at the divider and the enhanced plate's bounds equal
    the original's;
  - a unit test checks that the divider resets on reaching zero.
- [x] 4.2 Draw the divider per D4:
  - the 2px `foreground` line, drawn last;
  - the 32px handle with its 2px border on `background/75`;
  - add Lucide's `chevrons-left-right` at stroke 1.5 as `icon::CHEVRONS_LEFT_RIGHT`, drawn at 16px;
  - `CursorStyle::ResizeLeftRight`.

  Verify:
  - the asset test lists the new icon;
  - a GPUI test checks that the line and the handle are centred where D4 places them at the start.
- [x] 4.3 Make the divider draggable per D4:
  - use `on_drag` with a `DividerDrag` marker and a zero-size view;
  - make a press set the divider at once;
  - have the container's `on_drag_move::<DividerDrag>` set the clamped fraction.

  Verify with GPUI tests:
  - a drag moves the clip and leaves both plates' bounds unchanged;
  - dragging past either edge stops at 0 or 1;
  - a press on a pane away from the divider does not move it;
  - the drop mark is not drawn during a divider drag;
  - the divider keeps its place across a change of current image and a change of mode.
- [x] 4.4 Make the divider keyboard-operable and announced per D4:
  - give it a focus handle in the tab order;
  - give it the slider role, the `preview.divider` label, a value from 0 to 100, a step of 2 and horizontal
    orientation;
  - make Left and Right, and the `Increment` and `Decrement` actions, move it by 0.02 and clamp it;
  - draw no focus ring, as the reference's `outline-hidden` divider draws none.

  Verify with GPUI tests using `test_tab` and key presses:
  - Tab reaches the divider;
  - each arrow moves it by 2%;
  - it stops at 0 and 100;
  - its reported value follows.

## 5. Strings

- [x] 5.1 Add `preview.divider` to all fourteen `crates/gui/locales/*.yml`, copied from `gui_tauri`'s catalogue for
  each language. Verify: the locale-completeness test passes.

## 6. Verification

- [x] 6.1 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`, then
  do a manual macOS run of a release build. Verify:
  - all three commands are clean;
  - each comparison, the divider (drag, keys, cursor) and the tooltips are screenshotted against `gui_tauri` and the
    design's screens and match, apart from the parity gaps named in the proposal;
  - the chosen comparison survives a restart;
  - a RAW switched Side → Full → Side decodes nothing on the way back.
