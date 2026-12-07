## 1. Settings: the processor and the answered flag

- [x] 1.1 Add `processor: ExecutionProvider` (default `Auto`) to `Settings`, and introduce `Stored { #[serde(flatten)]
      settings, tensorrt_asked }` as the file's shape (D1). Move `read`, `load`, `write` and the `Store` global onto
      `Stored`, and keep `get` and `update` working on `Settings`, so Autopilot's callers do not change.

      Verify with unit tests:
      - a file holding only `{"autopilot": false}` reads as `processor: Auto` and `tensorrt_asked: false`, and keeps
        Autopilot off;
      - a round-trip writes the flat JSON `{"autopilot", "processor": "CUDA", "tensorrt_asked"}`;
      - an unknown processor spelling is malformed and gives the defaults;
      - the existing settings tests still pass.
- [x] 1.2 Add `settings::answer_tensorrt(cx, enable)`, which sets `processor` to `Auto` or `Cuda` and `tensorrt_asked`
      to true in one edit and one ordered write, and `settings::tensorrt_asked(cx)`.

      Verify with GPUI tests: Yes writes `Auto` and the flag even though the processor was already `Auto`; No writes
      `Cuda` and the flag; and replacing `Settings` with `Settings::default()` (what a Reset will do) leaves the flag
      set.

## 2. The rule for when the question is up

- [x] 2.1 Add the pure `Modal` rule over `(Status, Option<&SupportedProviders>, tensorrt_asked)` (D2).

      Verify with a unit test of the full truth table:
      - Running and Failed give `Setup`, whatever the providers and the flag say;
      - Ready with TensorRT and no answer gives `TensorRt`;
      - Ready without TensorRT, or with the question answered, gives nothing;
      - Idle gives nothing.
- [x] 2.2 Wire the rule into `Shell` (`app.rs`): `render` and the focus observer go through `modal()`, `dialog_focus`
      serves whichever modal is up, and Shell also observes the settings, so answering re-derives the modal.

      Verify that the existing setup-dialog focus and blocking tests still pass unchanged.

## 3. Screen 03 (frontend)

- [x] 3.1 Add the `ui::rich` tag parser (`<b>`, `<u>`, with literal fallback) that feeds
      `StyledText::with_highlights` (D4).

      Verify with unit tests: bold and underline ranges at the right byte offsets in a non-ASCII string; nested and
      adjacent tags; and that an unbalanced or unknown tag is drawn literally.
- [x] 3.2 Add the `dialogs.tensorRT.{title, logoAlt, intro, optimization, question, footer}` and `common.{yes, no}`
      keys to all 14 `crates/gui/locales/*.yml`, copied verbatim from `gui_tauri`'s catalogues, markup included (D7).

      Verify with a test that every key resolves in all 14 locales and that each of their strings parses with
      balanced tags.
- [x] 3.3 Convert `crates/gui_tauri/frontend/assets/logo_tensorrt.avif` once to a lossless WebP at 474×216
      (`crates/gui/assets/images/logo_tensorrt.webp`), and serve it from `assets.rs` under an `images/app/` prefix
      (D5).

      Verify with a test that the asset source returns the bytes and that they decode as a 474×216 WebP image.
- [x] 3.4 Factor the backdrop, card surface and close-less 48px title bar out of `setup/dialog.rs` as far as both
      cards need them, then build `tensorrt.rs`. It holds the logo at 96px tall, the three paragraphs (the
      emphasised clause in white bold), No (`Secondary`) and Yes at `min_w(144px)`, and the footnote, to screen 03's
      values (D3).

      Verify that the setup dialog's existing GPUI tests pass unchanged and that the card's debug bounds are 512px
      wide.
- [x] 3.5 Add GPUI tests in `app.rs` for the dialog in the running shell:
      - it is up only on Ready with TensorRT and no answer;
      - it is never up while the setup dialog is;
      - Escape and a click outside leave it up;
      - it holds focus, and Tab cannot reach the Autopilot switch behind it;
      - Yes and No each take it down and leave `processor` at `Auto` or `Cuda` respectively, with the flag set;
      - after a successful retry that follows a failure, it is up.

## 4. Debug script and checks

- [x] 4.1 Add `OPAI_GUI_SETUP_SCRIPT=tensorrt` to `setup/script.rs`. It runs the real initialization and returns its
      `Ready` with `cuda` and `tensorrt` set (D6). Document it, and how to see the question again, in the module's
      table.

      Verify by running the debug build on macOS with the variable set: the question appears after start-up,
      answering writes `gui-settings.json`, and a relaunch does not ask again.
- [x] 4.2 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace`, and verify that all three pass. Then compare a screenshot of the `tensorrt` script
      run with screen 03 of the design and with `gui_tauri`'s dialog: the layout, spacing, type, colours and copy
      match.
