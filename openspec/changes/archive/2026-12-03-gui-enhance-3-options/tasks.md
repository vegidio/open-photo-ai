## 1. Editing an entry (`gui`)

- [x] 1.1 Add `Enhancement::with_model(choice)` and `Enhancement::with_scale(f64)` to `enhancements/entry.rs`
      (design D3):
      - `with_model` keeps the amount and re-clamps it to the new variant's published range;
      - `with_scale` clamps with `Scale::clamped` against the selected variant's published `scale` range.

      Verify: unit tests show that:
      - switching Kyoto HD to Tokyo SD keeps the scale;
      - switching a denoise's model keeps its strength;
      - `with_scale(12.0)` gives 8;
      - `with_scale(1.5)` gives 1.5;
      - `with_scale(0.2)` gives 1;
      - the info line follows each edit (`Tokyo, 4x, SD`).
- [x] 1.2 Add `Enhancements::replace(path, enhancement)` to `enhancements/mod.rs` (design D3). It validates through
      `operation()`, answers `false` for an identical value or a family not in the list, and edits in place. Verify:
      - unit tests show an edit keeps apply order and list length;
      - an identical value answers `false`;
      - a refused build writes nothing;
      - a GPUI test with the scripted backend shows that a changed model starts exactly one new run replacing the one
        in flight, and that an identical replace starts none.

## 2. Shared UI (`gui`)

- [x] 2.1 Extend `ui::tooltip::hover` with a placement, an offset and a maximum width, and make `arrow` draw from the
      side it points from (design D5). Existing callers keep `Top` unchanged. Verify:
      - a GPUI test shows a left-placed tooltip ends 16px left of its trigger, wraps within 288px and draws its arrow
        on its right edge;
      - the existing tooltip tests still pass unchanged.

## 3. The options panel (`gui`)

- [x] 3.1 Make the row the options trigger (design D1):
      - `RowState` gains a `PopoverState`;
      - the row is a focus stop ahead of the ✕, and opens on a click, Enter or Space;
      - it draws `secondary` while open;
      - the ✕ is revealed when either the row or the ✕ holds focus.

      Verify: GPUI tests show that:
      - Tab reaches the row and then its ✕;
      - Enter opens the panel;
      - Escape closes it and returns focus to the row;
      - the ✕ still removes the entry, and removing it closes nothing else.
- [x] 3.2 Build `enhancements/options.rs`, the frame (design D2), on base `PopoverState` + `Positioner`:
      - placement: left of the row, 16px gap, top at the row's vertical centre;
      - 296px wide, 10px radius, border and shadow;
      - the 40px header with the name and the close ✕ (`common.close`);
      - the body column at `14px 12px` padding and a 16px gap;
      - the family body chosen in one `match`.

      Verify: GPUI tests show that:
      - the panel's bounds are 296px wide, 16px clear of the sidebar, with the top at the row's centre;
      - it stays inside a 1280×720 window when opened from the last of seven rows;
      - the ✕ and a click outside close it;
      - opening and closing writes nothing to `Enhancements` and starts no run.
- [x] 3.3 Build `enhancements/model_tray.rs` (design D4):
      - a titled two-column grid of base `Toggle`s, one per `model_options` entry, in catalogue order;
      - the chosen option drawn on `input`, and the hover fill at `input`/40%;
      - choosing writes `with_model` through `replace`, and the chosen option writes nothing.

      Settle first whether Kit 0.11's base `ToggleGroup` takes the grid, or one flex row per model. Record the result in
      the module docs. Verify: GPUI tests show that:
      - an upscale's tray offers 8 options in order, with Kyoto HD chosen;
      - choosing Tokyo SD changes the entry and the row's line, with the panel still open and anchored;
      - pressing the chosen option starts no run;
      - the arrows and Space choose from the keyboard.
- [x] 3.4 Add the description marker and tooltip to each model's first option (design D4, D5):
      - a 13px `warning` info glyph at 5px/5px, and 18px left padding on items that have it;
      - its own hover target, showing `enhancements.<family>.models.<codename>` to the left;
      - no marker where the key does not resolve.

      Verify: GPUI tests show that:
      - only first options carry a marker;
      - hovering the marker shows the model's description;
      - hovering elsewhere on the item shows none.
- [x] 3.5 Build `enhancements/scale.rs` and put it in the upscale body under a separator (design D6):
      - the field: an `InputState` in the row's keyed state, at 34px, mono, with the `x` unit;
      - Max as a `Secondary` button;
      - the 1x/2x/4x/Custom toggles at 1:1:1:2;
      - typing, leaving the field, Max, the shortcuts and reseeding as D6 specifies.

      Verify: GPUI tests show that:
      - typing `12` writes 8 and selects Custom;
      - `1.` then `5` writes 1.5 and selects Custom;
      - an empty field writes nothing and, once blurred, shows the entry's value again;
      - `2` selects 2x;
      - Max writes 8;
      - Custom and the chosen shortcut write nothing;
      - tabbing through the field starts no run;
      - a shortcut press reseeds the field.

## 4. Strings (`gui`)

- [x] 4.1 Add `enhancements.modelSelector`, `enhancements.scale.{title,max,custom,shortcut}` and the 19
      `enhancements.<family>.models.<codename>` descriptions to all fourteen `crates/gui/locales/*.yml`. Copy them from
      `gui_tauri`'s catalogues, converting `{{x}}` to `%{x}` (design D7). Verify: a test in `i18n.rs` shows that:
      - every key is present in every locale file, not through the `en` fallback;
      - none keeps `{{`;
      - every model `opai::catalogue()` publishes for the seven families has a description in `en`.

## 5. Verification

- [x] 5.1 Run `gui` and `gui_tauri` side by side on `fixtures/test.dat` at 1280×720 in the same state. Capture
      screenshots of both:
      - screen 11: an upscale's panel open, with Kyoto HD at 2x;
      - the description tooltip on Kyoto's marker;
      - Custom chosen after typing 1.5;
      - screen 13: a colorization's panel open, with Delhi HD;
      - a denoise's panel showing the tray alone;
      - the panel opened from the last of several rows.

      Then change a model with the processor set to CPU and then to CoreML, and confirm the chain re-runs and the row's
      line follows. Verify: the panel's place, size, header, tray, marker, tooltip and Scale block match. Fix any
      difference or record it here. The denoise panel's missing amount control is the expected slice-4 gap.
      **Result (macOS, Apple Silicon):**
      - **Matched after fixes:** panel position and size, header, tray grid and fills, markers, the Custom state at 1.5x,
        Colorization's panel, and the last-of-seven panel kept inside the window.
      - **Fixed during verification:**
        - An extra 8px gap under the tray: the tooltip layer was a flex item in the tray's column.
        - Kit's horizontal separator had no height of its own; it is now 1px.
        - Wrapped description tooltips now use a 16px line height, as `text-xs` does, instead of GPUI's ~19px.
      - **Matched to the running reference over the design:** the Scale field and Max split the row 126 / 136, not
        equal widths. CSS takes `flex-1`'s zero basis from the content box, so each starts from its own padding.
      - **Expected gap:** Denoise's panel has no Strength control until slice 4.
      - **Re-runs:** a model change re-ran the chain on CPU, and on CoreML (log: Tokyo SD, `provider=CoreML`,
        finished in 28.3s). The row's line followed each change.
      - **Outside this slice, not fixed:** `gui`'s sidebar thumbnail stays blank, and the preview of `test.dat` is slow
        to appear (the probe refuses the `.dat` extension).
- [x] 5.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`. Verify:
      all three are clean.
