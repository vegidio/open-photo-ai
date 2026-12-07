## 1. Classification, rules and scripts

- [x] 1.1 Classify failures (D1):
      - split `SetupError::Runtime` into `Unavailable(String)` (no runtime, a failed build, or a shutdown) and
        `Lost(String)` (the attempt's task did not finish), and update `start` to raise each one where it
        applies;
      - add `Failure { Transfer, Unrecoverable, Other }`, `Failure::of(&InitError)` with `gui_tauri`'s arms and a
        `_ => Other` arm, and `SetupError::failure()`;
      - remove the `dead_code` allow on `Setup::failure()`.

      Verify with unit tests:
      - `HashMismatch` and `Transfer` give `Transfer`;
      - `UnsupportedPlatform` gives `Unrecoverable`;
      - `AlreadyRunning { holder: None }` gives `Other`;
      - `Unavailable` gives `Unrecoverable` and `Lost` gives `Other`;
      - `Display` is still the library's sentence alone.

      Verify also that slice 1's `Setup` GPUI tests still pass.
- [x] 1.2 Add the settled readings to `setup/state.rs` (D2): `stopped_row`, `Shape { Only, First, Last, Rest }` with
      `stopped_shape`, and `Outcome { Installed, Stopped, Skipped }` with `outcome(rows, index)`. All of them are
      free of GPUI types.

      Verify with unit tests on the four-row plan:
      - each of the four shapes;
      - a failure during a hand-off, where there is no stopped row and the finished row is `Installed`;
      - a row resting on `Extracting` at 1.0, which is `Installed` and not stopped;
      - every row already installed, where there is no stopped row and no shape;
      - an empty plan;
      - a one-row plan that fails while it downloads, which gives the `Only` shape.
- [x] 1.3 Extend the debug scripts (D9) with `failure-first`, `failure-last`, `failure-handoff`, `failure-none` and
      `failure-unrecoverable`, each with the moment, shape and kind given in D9's table. A Try again under a script
      plays the same script again.

      Verify that a debug build with each value ends Failed, with the expected `stopped_shape` and `Failure` logged
      at debug level, and that `cargo build -p gui --release` still compiles no script code.

## 2. Assets and strings (GUI)

- [x] 2.1 Vendor `triangle-alert.svg` (stroke 1.5), `triangle-alert-row.svg` (1.75) and `rotate-ccw.svg` (1.75) under
      `crates/gui/assets/icons/`, copied from `gpui-kit-assets` 0.11 and registered in `AppAssets` (D8). Add
      `--destructive-bright` (`#fca5a5`) to the theme as `AppTheme::destructive_bright` (D4).

      Verify that the extended asset tests pass: each new file loads and parses, is listed under `icons/app/`, and
      differs from Kit's file only in `stroke-width`.
- [x] 2.2 Add the ten `setup.error.*` keys to all 14 `crates/gui/locales/*.yml`, copied from `gui_tauri`'s catalogues
      with `{{x}}` turned into `%{x}`: `title`, `needs`, `summary.only`, `summary.first`, `summary.last`,
      `summary.rest`, `state.error`, `throttling`, `tryAgain` and `copied`.

      Verify that the locale-completeness test passes, and that a unit test renders `setup.error.summary.rest`
      with `finished = 1` and `total = 4` as "1 of 4 finished; one stopped partway and the rest weren't reached."
      in `en`.

## 3. The failure dialog (GUI)

- [x] 3.1 Reshape `setup/dialog.rs` so that the regions take their state (D3), without adding any failure view yet:
      - `header` takes an icon, a tint accent, a title and a description;
      - `row` takes a `Presentation` and an optional slot child;
      - `note` takes its text;
      - `Presentation::of_outcome` is added.

      Verify that the progress state draws exactly as before: slice 1's GPUI tests pass unchanged, and screenshots
      from `OPAI_GUI_SETUP_SCRIPT=progress`, taken before and after the change at the same moments, match.
- [x] 3.2 Draw the failure state's header, rows and footer, chosen through `setup.failure()` (D3):
      - the destructive TriangleAlert tile, `setup.error.title`, and `needs` followed by the summary for the shape;
      - each row's outcome, with no row showing a track, and the overall bar kept;
      - the footer with a spacer, a secondary Quit, and a default Try again with `rotate-ccw` that is omitted for
        `Unrecoverable`.

      Verify with GPUI tests:
      - for a transfer failure on a working row, the card height is the same before and after the failure, the
        stopped row is 54px and the other rows are 40px;
      - no `setup-row-*-track` exists in the failed state;
      - Try again is absent for `Unrecoverable` and present otherwise;
      - Escape, an outside click and a click on the Autopilot switch still change nothing.
- [x] 3.3 Draw the reason line (D4, D5): mono 11px on a 12px line height, `destructive_bright`, one line and
      ellipsised. It goes in the stopped row's slot, or under the list in `mx_6().mt_4()` when no row stopped.
      Decide the selectable-text approach and record it in this task:
      - Kit's `TextView` with `.selectable(true)` and `max_lines(1)` if it ellipsises;
      - otherwise the overlay fallback;
      - otherwise **stop and ask**.

      Verify:
      - with `failure-first`, the stopped row's line is ellipsised and does not wrap;
      - with `failure-none` and `failure-handoff`, the line is under the list;
      - a drag selects part of the line.

      **Decision (recorded).** `TextView::max_lines(1)` only clips (`max_h` + `overflow_hidden`, no ellipsis), and
      `TextView` takes Markdown or HTML only, never plain text. Kit has a better fit: `gpui_kit::base::SelectableText`,
      plain text over GPUI's `StyledText`, which honours the inherited `truncate()`. The line is drawn as
      `SelectableText` inside `div().truncate()`. It needs Kit's `TextSelectionLayer`, which `gpui_kit::open_window`'s
      `Root` already mounts. This is neither D5 option, and it is used because it fits better than both.

      **Verified:** on screen, `failure-first` and `failure` ellipsise on one line in the stopped row's slot.
      `failure-unrecoverable` and the GPUI test for the hand-off put the line under the list. **Not yet verified:**
      a drag selecting text. A synthesized CGEvent drag on the real window showed no selection highlight, with or
      without the click handler. It is not yet known whether that is the synthetic drag or the overlay. This needs a
      manual drag.

      **Outcome (2026-12-01):** a manual drag does not select the text either. The user accepted this as it stands:
      the line stays as drawn, and copy on click is how the reason is taken. This change modifies "The reason for the
      failure is on screen and can be copied" (`specs/gui-setup/spec.md`) so the reason no longer has to be
      selectable, and design D5 records the approach.
- [x] 3.4 Copy on click, and draw the "Copied!" bubble (D4, D6):
      - a click with no movement writes the **whole** message with `write_to_clipboard`;
      - `Shell.copied: Option<Task<()>>` is cleared after 1600ms;
      - the bubble is drawn with `deferred(anchored())` above the line, with the foreground fill, an arrow and a
        150ms fade.

      Verify with GPUI tests:
      - the clipboard holds the full message after a click, including the part that was not drawn;
      - the bubble exists after the click and is gone once the 1600ms timer has elapsed under the test executor;
      - a second click restarts the timer.

      Verify also by screenshot that the bubble on the top row is not clipped by the card.

      **Verified:** GPUI tests cover the whole message on a click, the 1600ms timer, the restart on a second click, and
      no copy on a drag. In the real app (`failure-first`, top row), a synthesized click put the full message on the
      clipboard (`pbpaste`). "Copied!" is centred above the line with its arrow, and the card does not clip it.
- [x] 3.5 Show the throttling note with `setup.error.throttling` only for `Failure::Transfer`, and wire Try again to
      clear `copied` and call `Setup::start` (D7).

      Verify with GPUI tests:
      - the note is present for `Transfer` and absent for `Other` and `Unrecoverable`;
      - Try again moves the status to Running, keeps the overlay up and focused, keeps the previous rows until a new
        plan arrives, and removes the bubble;
      - a second failure draws the second reason.

## 4. Verification

- [x] 4.1 Compare against `gui_tauri` by screenshot on macOS. Record the result in this task.
      1. Turn the network off and move the installed ONNX Runtime directory aside.
      2. Launch a release build of `gui`, then one of `gui_tauri`, so that both reach the `only` shape on their
         single row.
      3. Compare the card, the header, the row, the reason line, the note and the footer.
      4. Click the reason and paste the clipboard to confirm the whole message is there.

      Check every scripted shape and kind (`failure`, `failure-first`, `failure-last`, `failure-handoff`,
      `failure-none`, `failure-unrecoverable`) against `SetupFailure.tsx`, `OUTCOME` and the geometry in the design.

      **Result (2026-12-01):** the user ran the real `only` comparison against `gui_tauri` and it works. Screenshots
      of the scripted `failure` (rest), `failure-first`, `failure-last` and `failure-unrecoverable` matched
      `SetupFailure.tsx` and `OUTCOME`: the destructive tile, summary per shape, Error row with the reason in its slot,
      no tracks, note only for transfers, and Try again withheld for unrecoverable. The card height was the same as
      the progress state in English and Swedish. GPUI tests cover `failure-handoff` and `failure-none` (the reason
      under the list).
- [x] 4.2 Do a real retry on macOS. Starting from 4.1's failed `gui` launch, turn the network back on and press Try
      again.

      Verify that the progress dialog returns, the runtime installs, and the dialog goes away. Put the runtime
      directory back afterwards, or leave the install in place. Record the result in this task.

      **Result (2026-12-01):** the user ran it and it works.
- [x] 4.3 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`,
      and verify that all three pass with no new warnings.
