## 1. Model (GPUI-free)

- [x] 1.1 Add `Framing` to `images/crop.rs` (design D3):
      - `Framing::of(photo, Option<Crop>)`, with `to_framed` and `to_photo`;
      - the mirrors, the signed turn about the centre into the turned extent, and the rectangle's offset.

      Verify with unit tests:
      - a round trip within 1e-9;
      - the identity for no crop;
      - a cross-check against `frame()` itself: sampled photograph pixels land where `frame()` put them, at 0°, 90°,
        30° and −45°, with each mirror.
- [x] 1.2 Add `removal/brush.rs` (design D4):
      - capsule rasterisation of a photograph-space polyline at radius `size/2/s`, with a 1 px anti-aliased edge;
      - Paint as `max`, Erase as `min(c, 255−a)`;
      - only the clipped bounding box is visited, and the dirty box is returned.

      Verify with unit tests:
      - a segment drawn as N events leaves no gaps;
      - paint then erase along one path empties it;
      - the covered width is `2r ± 1`;
      - nothing outside the box changes;
      - a press without movement makes one disc.
- [x] 1.3 Add `removal/history.rs` (design D5):
      - 256×256 tile patches, with before bytes captured on the first write of a stroke and after bytes on release;
      - Clear as one step;
      - undo, redo, and a new step clearing the redo stack;
      - a 256 MiB budget that drops the oldest steps and still keeps one oversized step.

      Verify with unit tests: undo and redo restore exact bytes; redo is cleared after a new step; the budget evicts
      oldest-first; undo during an open stroke is refused.
- [x] 1.4 Add `removal/store.rs`, the `Masks` entity (design D2):
      - keyed by path, holding `Arc<Mask>` and `covered`, computed on `set`;
      - `get`, `set` and `remove`;
      - pruned on `Files` change;
      - initialised at startup beside `framings`.

      Add the coverage-text helper ("Dubai, N% removed" or "Dubai, < 1% removed"). Verify with unit tests for prune on close, `covered` on a
      known mask, the rounding of the text, and that `Run` and `Autopilot` are not woken by a `set` (no subscription
      path from `Masks` to them).
- [x] 1.5 Add `RemovalPrefs` to `Settings` (design D10): mode, tool, brush, colour `"#RRGGBB"` and opacity, each read
      leniently with the defaults Paint, Brush, 40, `#EF4444` and 50. Verify with serde tests:
      - a file without the key reads as the defaults;
      - a brush of 1000 or a bad hex reads as that field's default while the other preferences are kept;
      - the values round-trip.

## 2. Dialog (GUI)

- [x] 2.1 Add `removal/canvas.rs`, the raw-GPUI element (design D6, D7):
      - the framed rendition, built on a background task, with the dotted surface until it lands;
      - the incremental BGRA overlay, sampled through `to_photo`, re-sampled per dirty box at most once per frame,
        with the old image dropped;
      - the brush ring, solid or dashed, with its halo, centred on a crosshair pointer (GPUI 0.3.14 cannot hide it);
      - zoom about the pointer with `views::zoom_about` and `clamp` (1–8x), not written to `Views`;
      - pan with Space+drag or a middle drag; left drag strokes through `brush` and `history`.

      Verify with GPUI tests: a stroke covers the photograph pixels under it on a turned and mirrored framing; a pan
      and a zoom leave the mask unchanged; a middle drag paints nothing.
- [x] 2.2 Add `removal/dialog.rs` (design D8) to the 20a layout:
      - the title bar with close;
      - Mode and Tool through `ui::segmented_control`, with Auto disabled and its tooltip;
      - the brush slider (4–200) with "N px";
      - the hint line for the mode and tool;
      - the Kit `ColorPicker` swatch with the five featured colours and the hex label;
      - the opacity input with % (clamped to 0–100);
      - Clear mask, the undo and zoom hints, and Cancel and Apply (pinned under the scrolling controls), with Clear and
        Apply unavailable while the mask is empty.

      The dialog edits a clone of the image's mask, or a new empty one. Apply calls `Masks::set`. Cancel, the close
      control and Escape write nothing, and a press on the backdrop does nothing. Prefs are written on close by any
      route, only if changed. Record in this task's note whether the colour trigger is the styled `ColorPicker` or
      fell back to the base one (design Risks). Verify with GPUI tests:
      - Apply records the mask;
      - Cancel after clear-and-paint leaves the stored mask byte-identical;
      - an empty mask disables Apply and Clear;
      - an opacity of 150 becomes 100;
      - prefs persist and reload.

      Note: the colour trigger is Kit's **styled** `ColorPicker`, its swatch sized to 34px through `Sizable`
      (`Size::Size(px(34))`); no fallback to the base picker was needed. Its border is Kit's own (the value darkened)
      rather than 20a's `#3f3f46`. The prefs are written explicitly on every close route (Apply, Cancel, Escape, the close
      control, and the shell when the image closes behind the dialog), not on the entity's release, whose timing a
      held handle can delay.
- [x] 2.3 Add keyboard handling (design D9): the `ObjectRemoval` key context, `Undo` and `Redo` bound per platform,
      undo refused mid-stroke, and Space held for panning but not taken from the opacity field. Then measure a
      full-diagonal stroke on a 24 MP photograph on macOS and record the per-frame overlay time in this task's note
      (design Risks). Verify with GPUI tests for undo/redo across two strokes and a Clear, and with a unit test of
      the binding table on each `target_os`.

      Note (measured, release build, Apple Silicon, `removal::canvas::tests::overlay_speed`): a full-diagonal stroke on a
      6000×4000 photograph turned 30° and mirrored, drawn through a 3072×2048 rendition, 120 pointer events with a
      200-photograph-pixel brush. Per event (segment, history capture, dirty-box re-sample and the new image's copy):
      median 0.82 ms, p95 0.98 ms, worst 5.1 ms. Release of the stroke: 0.97 ms. A full overlay pass (a colour or
      opacity change): 15.6 ms. GPU upload of the overlay is not in these numbers; it is judged in the running app (3.1).
      The overlay-tile fallback was not needed. The dialog's body holds its own focus under `ObjectRemoval`, taken on
      open, because Kit's `Dialog` tracks the shell's focus on its root and the card is a descendant of it.
- [x] 2.4 Wire the shell (design D11): `Opened::Removal` and `open_removal(path)` in `app/mod.rs`, requiring a record
      with dimensions and no other modal, closing on `Closed`, and closing without writing if the image closes behind
      it. Verify with an app test: open, close the image from the menu bar, and the dialog is gone with no mask
      recorded.
- [x] 2.5 Add the menu entry and the row (design D11):
      - `menu.rs`: Object Removal first, with the eraser glyph, unavailable when the image has a mask, opening the
        dialog without adding anything.
      - `row.rs`: the Object Removal row first when the image has a mask, with the coverage line; activating it opens
        the dialog, and ✕ calls `Masks::remove`.

      Update the menu-order tests to the new order. Verify with tests:
      - the menu order;
      - choosing the entry leaves `Enhancements` unchanged;
      - after Apply, the row is first and reads the coverage;
      - ✕ removes the mask and re-enables the menu entry;
      - no run is started by Apply or ✕.
- [x] 2.6 Add every new i18n key to all 14 locale files:
      - the menu entry and the row;
      - the coverage line, including "< 1%";
      - the title, Mode, Paint, Erase, Tool, Brush, Auto and the Auto tooltip;
      - brush size, the four hints, Mask, Mask colour and opacity;
      - Clear mask, the undo hint, the zoom hint, Cancel and Apply.

      Reuse existing keys where they already exist, such as Cancel and Apply. Verify with the existing locale
      completeness test (`i18n.rs`) passing.

## 3. Verification

- [x] 3.1 Run the app on macOS. Take screenshots of the add menu and of the dialog in Paint (Brush) and in Erase, with a
      mask painted on a turned and cropped image, and with the colour picker open. Compare them with the artifact's 10a
      and 20a, read from `project/Main.dc.html` and the `Screen-10` and `Screen-19b` overrides. Fix any differences,
      and record any that are deliberate (for example, the ring drawn at its true size) in this task's note.
      Note (macOS, Apple Silicon, debug build): the add menu matches 10a (Object Removal first with the eraser,
      entries already added dimmed). The dialog matches 20a's card, title bar, dotted pane and column (Mode, Tool with
      Auto unavailable, "Brush size … N px", the hint per mode, the 34px swatch with its hex and the 76px opacity field,
      Clear mask, the zoom hint, Cancel and Apply). Painted, erased, undone (⌘Z) and redone (⇧⌘Z) live; on a mirrored,
      fine-turned framing the stroke lands under the pointer and an applied mask follows a later reframing. The row
      reads "Dubai, 1% removed" and starting it re-ran nothing. Fixed during the pass: the ring is drawn only over
      the photograph, not the dotted surface around it. Deliberate differences: the ring is the brush's true size (20a
      draws it at 0.66), it is centred on a crosshair pointer (GPUI 0.3.14 cannot hide the pointer), and the swatch's
      border is Kit's own. Known: Kit's colour-picker popover opens below the swatch and overhangs the card's right edge
      by about 25px (it stays inside the window; `ColorPicker::anchor` did not move it).
- [x] 3.2 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace`, and fix anything they report. Done when all three pass.
