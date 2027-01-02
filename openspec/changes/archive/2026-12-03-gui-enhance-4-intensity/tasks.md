## 1. Editing an amount (`gui`)

- [x] 1.1 Add `Enhancement::amount_range()` and `Enhancement::with_amount(unit)` to `enhancements/entry.rs` (design D1):
      - `amount_range` reads the selected variant's published `bias` or `strength` range, and is `None` for any other
        amount;
      - `with_amount` clamps to that range, then applies `Bias::clamped` or `Strength::clamped`, and returns any other
        entry unchanged.

      Verify: unit tests show that:
      - a light adjustment's range is −1…1, and a denoise's is 0…3;
      - `with_amount(0.25)` on a light adjustment gives a bias of 0.25 and the line `Paris, 25%, HD`;
      - `with_amount(-2.0)` on a bias gives −1;
      - `with_amount(4.0)` on a sharpen gives 3;
      - `with_amount(-0.2)` on a denoise gives 0;
      - an upscale and a colorization are returned unchanged;
      - `with_model` from Stockholm to Malmö keeps a strength of 1.5.

## 2. Shared UI (`gui`)

- [x] 2.1 Add `fill(bool)` to `ui::Slider` (design D2), on by default. With `fill(false)`, only the track colour is
      drawn. Verify:
      - a GPUI test shows no `primary` range element under a `fill(false)` slider, and that one is still drawn by
        default;
      - the existing slider, drawer-zoom and Export tests pass unchanged.

## 3. The amount control (`gui`)

- [x] 3.1 Build `IntensityField` in a new `enhancements/intensity.rs`, and hold it in `RowState` for bias and strength
      entries (design D3):
      - an `InputState`;
      - a `SliderState` over the range in percent with a step of 5;
      - the drag position;
      - a tab-stop focus handle for the slider;
      - a subscription to `Enhancements` that reseeds the text and the thumb, and clears the drag, when the entry
        changes elsewhere.

      Verify: GPUI tests show that:
      - a light adjustment's row holds a field seeded at 50 with the slider bounded −100…100;
      - a denoise's row holds one seeded at 100 and bounded 0…300;
      - an upscale's, a colorization's and a face recovery's rows hold none;
      - the field is dropped when the entry is removed.
- [x] 3.2 Draw `IntensityControl` (design D3):
      - the label row with the 13px label, and the field a third wide, 32px high, mono, with `%`;
      - 20px below it, the slider box with a 4px margin, drawn with `track(input)` and `fill(false)`;
      - the mark, 10px in `foreground_faint`, 8px below the box, centred at `fraction × (W − 16) + 8`;
      - the label as both the field's and the slider's accessible name.

      Verify: GPUI tests show that:
      - the mark *0* sits under the thumb's centre at a bias of 0;
      - the mark *100* sits under the thumb's centre at a strength of 100%;
      - the field is a third of the row wide.
- [x] 3.3 Implement typing and the slider (design D4, D5).

      Typing:
      - an empty field and `-` are held;
      - the leading integer is clamped, written through `replace` and shown;
      - non-numbers are ignored;
      - Blur restores the entry's percent.

      The slider:
      - `Change` shows the dragged value in the field and writes nothing;
      - `Release` clears the drag and writes;
      - with no published range it is disabled and unmarked;
      - the `SliderState` is rebuilt when a model change brings a different range.

      First settle whether Kit's arrow step from an off-grid value (23 → ?) matches Radix's snap to 30. If it does not,
      snap before writing, and record the result in the module docs. Verify: GPUI tests with the scripted backend
      show that:
      - typing `25` into a bias writes 0.25 and moves the thumb to 25;
      - `-` writes nothing and starts no run, and `-30` then writes −0.3;
      - `150` into a bias writes 1;
      - `400` into a strength writes 3;
      - `-20` into a strength writes 0;
      - `1.` leaves `1` in the field;
      - clearing the field and tabbing away writes nothing and shows the carried value;
      - a drag across several steps shows each step in the field and starts exactly one run, at the released value;
      - one arrow key press writes one step;
      - re-typing the carried value starts no run.
- [x] 3.4 Add the four families' bodies to `options.rs`'s `match`: tray, separator and `IntensityControl`, labelled
      *Bias* (mark 0) for light adjustment and colour balance, and *Strength* (mark 100) for denoise and sharpen
      (design D3). Face recovery keeps the tray alone. Verify: GPUI tests show that:
      - each of the four panels shows its label and mark under a separator;
      - face recovery's and colorization's panels show none;
      - opening and closing a denoise's panel writes nothing and starts no run;
      - a committed amount updates the row's info line with the panel still open and anchored.

- [x] 3.5 Write a typed value once typing pauses for 300 ms (design D7): leaving the field writes it at once; emptying
      the field or dragging the slider drops it. Verify: GPUI tests show that:
      - typing `2` then `5` writes nothing until the pause, then writes 25% once and starts one run;
      - each keystroke restarts the pause;
      - Tab writes a waiting value at once, and only once;
      - emptying the field, or a drag, drops a waiting value.

## 4. Strings (`gui`)

- [x] 4.1 Add `enhancements.bias` and `enhancements.strength` to all fourteen `crates/gui/locales/*.yml`, copied from
      `gui_tauri`'s catalogues (design D6). Verify: the `i18n.rs` key test, extended with both keys, shows each present
      in every locale file directly, not through the `en` fallback.

## 5. Verification

- [x] 5.1 Run `gui` and `gui_tauri` side by side on `fixtures/test.dat` at 1280×720 in the same state. Capture
      screenshots of both:
      - screen 11b: a light adjustment's panel at 25%;
      - screen 12: a denoise's panel at 100%;
      - a colour balance at −40%;
      - a sharpen at 300%;
      - the field emptied with the caret in it.

      Then commit an amount with the slider, with the processor set to CPU and then to CoreML, and confirm the chain
      re-runs once and the row's line follows. Verify: the label row, field, track, thumb, mark and spacing under the
      tray match. Fix any difference or record it here.
      **Result (macOS, Apple Silicon):**
      - **Setup:** the two cannot run at once (`opai`'s single-instance lock), so each state was captured in turn, with
        the same four rows (Denoise, Light Adjustment, Color Balance, Sharpen) at 1280×720. `test.dat` was opened
        through a `.jpg` copy of it, since the file dialogs filter by extension.
      - **Matched after fixes:** in all five states (light adjustment 25%, denoise 100%, colour balance −40%,
        sharpen 300%, the emptied field with its caret), the label row, the field (its width, height, mono text and
        `%`), the bare `input` track, the thumb, the mark and the spacing under the tray. The marks' centres measure the
        same as the reference's to the device pixel ("0" at 295, "100" at 213, from the panel's edge), and the thumb
        is within one device pixel.
      - **Fixed during verification:**
        - The slider and mark were drawn 5px low. Radix places its thumb absolutely, so the slider box is only the 6px
          track and the thumb overhangs it. The box is now 6px, with the slider drawn 5px above it.
        - The focused field drew Kit's focus ring and `ring` border. The reference's bare `outline-hidden` input draws
          neither, so the field sets `focus_bordered(false)`.
        - The mark "100" wrapped one digit per line in its zero-width anchor, and "0" sat 3.5pt right of centre, because
          Taffy does not centre an overflowing child. The text is now centred in a 40px box of its own, without wrapping.
        - The row's view did not redraw when only the field changed (a drag shown in the field, a rebuilt slider): the
          row's keyed state now relays the field's notifications, as it does the popover's.
      - **Re-runs:** a slider drag on the denoise showed each position in the field and started exactly one run on
        release, with Auto resolving to CoreML (log: `dn-stockholm-fp32-t2.05`, `provider=CoreML`), and again with the
        processor set to CPU (`t1.5`, `provider=CPU`). The row's line followed each one (`Stockholm, 205%, HD`, then
        `150%`), with the panel still open. The processor was set back to Auto afterwards.
      - **As in the reference, not changed:** typing writes at each keystroke that reads as a number, so typing `25`
        writes 2% and then 25% (the log shows `b0.02` then `b0.25`, the first run cancelled by the second).
      - **Outside this slice, not fixed:** `gui`'s sidebar sits about 1pt lower than `gui_tauri`'s, and GPUI renders
        text slightly heavier than WebKit. Both are visible throughout the window, not only in this panel.
- [x] 5.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`. Verify:
      all three are clean.
