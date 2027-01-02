## 1. Rules (`gui`)

- [x] 1.1 Add `export::batch::describe(&Failure) -> String` (design D1). It ports `describeExportError` and
      `followedBy`: a translated sentence, then a space and the untranslated detail where there is one. `NotReady`
      gives the detail `notReady`. Verify with unit tests:
      - `Write { destination: /exports/photo-opai.webp, message: "Permission denied" }` reads "Couldn't write
        photo-opai.webp to /exports. Permission denied";
      - `Analysis(None)` is the sentence alone, with no trailing space;
      - `Analysis(Some(r))` and `Enhance(m)` end with their detail;
      - `Unreadable` reads "Couldn't read this image.".
- [x] 1.2 Add `export/written.rs` (design D4).
      - `Written` is a GPUI `Global` set of paths. `keep` is called by the batch loop exactly where
        `ExportOutcome::Exported` becomes `Stage::Done`.
      - `reveal_target(path)` refuses `NotExported` for a path not in the record, and `Missing` for a path that is no
        longer a file.

      Verify with tests:
      - a batch whose file is written as `_1` records the `_1` path and not the name asked for;
      - a stopped or failed file records nothing;
      - `reveal_target` refuses an unrecorded path, and refuses a recorded file once it is deleted.

## 2. Shared controls (`gui`)

- [x] 2.1 Promote the drawer's notice-and-reveal step to `crate::reveal::show`. It takes the target result, the notice
      key and selector, and an injected reveal. Move `images/reveal.rs` onto it, keeping `errors.revealFileFailed`.
      Verify that the existing `images::reveal` tests pass unchanged.
- [x] 2.2 Extend `ui::tooltip`'s `HoverOptions` (design D2). All four are opt-in and default to today's behaviour:
      - `tone`: `Inverted` or `Danger`. Danger is a red-600 bubble and arrow with white text;
      - `width`: a fixed width that wraps, with an optional line height;
      - `padding`: the bubble's padding in place of `px-3 py-1.5`;
      - `keep_on_press`.

      Add a way to re-show the bubble with a new label at the trigger's last bounds. Verify with GPUI tests:
      - a Danger bubble and its arrow paint red-600;
      - a fixed-width label wraps inside 300px;
      - a press leaves a `keep_on_press` bubble shown, and the re-show swaps its text;
      - the existing tooltip tests (the model tray, the segmented control, the slider) pass unchanged.
- [x] 2.3 Fix the popper menu's two carried gaps in `ui::Select` (design D5).
      - First write the failing GPUI tests: the export dialog's open format menu ends below the settings card's
        bottom edge, and draws `export-format-check` on the chosen format.
      - Then find the cause among D5's candidates and fix it in the popper path only.

      Verify that the new tests pass, and that every existing select test passes unchanged, including the Settings
      dialog's item-aligned selects and Save to showing a browsed folder with no item checked. The one exception is
      the popper geometry test that encoded the old always-below placement: that placement is the gap being fixed, so
      the test is replaced, not kept.
      Recorded (2026-12-05): neither of D5's candidates. Side by side in a 1280×720 window, the reference's Radix
      popper flips the nine formats above the trigger (floating-ui `flip`), past the card's top edge, all in view with
      the chosen one checked; `gui` always opened below, was cut at the window's margin, and never scrolled, so a
      chosen WEBP (the last) fell out of view with its check. `popper_geometry` now opens below where the menu fits,
      otherwise on the roomier side cut to it, and scrolls the chosen item into view. The item-aligned path is
      untouched; the one popper geometry test that encoded the old placement was replaced.

## 3. The rows (`gui` views)

- [x] 3.1 Make the Failed pill interactive (design D2).
      - Hover brightens it from red-500 at 14% to 24%, with a pointer cursor.
      - Its tooltip shows `describe(failure)` on the left, at an offset of 8: Danger, 300px wide, `px-2.5 py-2`,
        `text-xs` at a line height of 1.45, left-aligned.
      - A click writes the same text to the clipboard, sets the dialog's `copied` row and re-shows the bubble reading
        `export.queue.copied`. Leaving clears it.

      Verify with GPUI tests on the scripted backend:
      - hovering a failed write shows its composed reason;
      - a click puts exactly that text on the clipboard and the bubble reads "Copied to the clipboard";
      - leaving and hovering again shows the reason.
- [x] 3.2 Draw a Done row's results (design D3, D4).
      - After the source size: the 12px `arrow-right`, then `format_size(bytes)` in `ZINC_200`.
      - In the reserved slot: the 28px folder button. It is `rounded-md` on `secondary` with a `muted-foreground`
        16px folder icon, turns `input` and `foreground` on hover, and has the focus ring. Its accessibility label is
        `show_in_key()`. Add Lucide's `folder.svg` to `assets/icons` if Kit's set has none.
      - The click calls `reveal::show` with `written::reveal_target` and `errors.revealFailed`.

      Verify with GPUI tests:
      - a Done row draws "1.50 MB → 2.00 KB" and the button;
      - Failed and Queued rows draw neither;
      - the button reveals the `_1` path through an injected reveal;
      - a deleted file raises the `errors.revealFailed` notice and reveals nothing.

## 4. Strings (`gui`)

- [x] 4.1 Add `export.queue.{writeFailed,enhanceFailed,unreadable,analysisFailed,copied}` and `errors.revealFailed`
      to all fourteen `gui` locales, copied from `gui_tauri`'s locales and converted from `{{x}}` to `%{x}`. Verify
      with the existing locale-completeness test, and check that `writeFailed` interpolates `name` and `folder` in
      `en`, `de` and `ja`.

## 5. Verification

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test` for the workspace, and verify all
      three pass.
- [x] 5.2 On macOS, compare with `gui_tauri` side by side, running one application at a time and quitting each before
      starting the other.
      - Export a four-file batch with one file whose folder refuses the write, and one file written as `_1`.
      - In both applications, screenshot:
        - 16e with the Failed tooltip hovered;
        - the copied state;
        - 16d's Done rows with sizes and buttons;
        - the format menu open.
      - Verify that the clipboard holds the tooltip's text, and that the button opens Finder with the `_1` file
        selected.

      Record any gap that is left, including the greedy versus balanced wrapping of the tooltip.
      Recorded (2026-12-05, macOS, Autopilot on, PNG, overwrite off): `gui` wrote `a.png`, `b_1.png` (b.png taken) and
      `c.png` and failed `d` on the read-only folder ("3 of 4 written, 1 failed"). The Failed tooltip matches the
      reference in side, 300px width, padding, 1.45 line height, centring and arrow; the clipboard held its text
      exactly; the copied state matches; the folder button opened Finder with `b_1.png` selected. The format menu now
      flips above as the reference's does. Fixed on the way: the tooltip's and the pill's reds were Tailwind 3's hex
      values; `gui_tauri` is on Tailwind 4, whose oklch reds are now used in sRGB (#e7000b, #fb2c36, #ff6467).
      Gaps left: the bubble reads #d42d23 against the reference's #d42422, as GPUI draws in sRGB and WebKit draws
      oklch in the display's gamut; the tooltip wraps greedily (breaks after `/` where the reference breaks after
      `claude-`). Not compared: the reference's Done rows, as the frozen release build failed every file of a batch
      with the read-only file's write error (a `gui_tauri` bug, also with that file left out).
