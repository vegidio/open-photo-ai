## Why

On a machine that supports TensorRT, `gui_tauri` asks once, after setup, whether to enable it: screen
"03 · First run — TensorRT detected". `crates/gui` now finishes setup (the `gui-setup` series) and holds the
provider report in `Ready`, but it never asks. It also has nowhere to record the answer: `gui-settings.json` stores
only Autopilot. Both `gui-setup` slices left this question as a separate change because it needs the settings its
answer is recorded in. This change ports it.

## What Changes

- **The question appears when it should.** Whether the TensorRT dialog is up is derived, never held. It is up when
  setup's status is `Ready`, `Ready.providers` offers TensorRT, and the question has not been answered. A failed
  setup never reaches `Ready`, a successful retry reaches it the same way a first attempt does, and the setup dialog
  is gone by the time the status is `Ready`. So the ordering rules of `gui-setup` follow without extra state.
- **Screen 03, in GPUI-Kit.** A card 512px wide:
  - a 48px title bar, "TensorRT Detected", with no close control;
  - the TensorRT logo at 96px tall;
  - three centred 13px paragraphs, with an emphasised clause inside the second;
  - No (secondary) and Yes (primary) buttons, at least 144px wide each;
  - a muted 12px footnote pointing at Settings › AI processor.

  The card cannot be dismissed without an answer, holds focus, and blocks what is behind it, the same way the setup
  dialog does.
- **The answer is recorded.** `Settings` gains the `processor` preference (`opai::ExecutionProvider`, default
  `Auto`). Yes sets `Auto`, No sets `Cuda`. `gui-settings.json` also gains `tensorrt_asked`, which is stored beside
  the preferences but is not one of them, so a later "Reset to defaults" cannot clear it. One `settings::update`
  writes the answer and the flag together, in one atomic file write.
- **No upgrade from `gui_tauri`'s answer.** `gui_tauri` kept the flag in the webview's `localStorage`, which this
  application cannot read. A user upgrading on an RTX machine is asked once more. **BREAKING** (behaviour): the
  `gui-settings` requirement to honour the replaced application's answer is withdrawn.
- **Emphasis inside a translated sentence.** A small helper reads `<b>…</b>` and `<u>…</u>` in a catalogue string
  and draws it as GPUI `StyledText` with bold or underline runs. A translator can then move the emphasis wherever it
  belongs, as `gui_tauri`'s `<Trans>` allowed. Later screens with the same pattern can reuse it.
- **The logo.** `gui_tauri`'s `logo_tensorrt.avif` (474×216) is converted once to a lossless WebP at the same size
  and committed under `crates/gui/assets`, because GPUI cannot decode AVIF.
- **A debug script.** `OPAI_GUI_SETUP_SCRIPT=tensorrt` ends with a report that offers CUDA and TensorRT, so the
  dialog can be seen and screenshotted on a Mac. Release builds compile none of it.
- **Strings.** The `dialogs.tensorRT.*` keys plus `common.yes` and `common.no`, in all 14 locales.
- **Deferred.** `gui_tauri` tracks `tensorrt_prompt_answered { accepted }`. `crates/gui` has no analytics yet, so
  this event is left to the `gui-analytics` port, and the design records it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-settings`: "The answer to the TensorRT question sets the processor, and is remembered apart from the
  preferences" no longer requires an answer recorded by the replaced application to be read as answered. Its
  upgrade scenario is rewritten so the upgrading user is asked once more; it now requires the processor and the record
  to be stored together, and gains a scenario for stored preferences that predate the record.

`gui-setup`'s "A machine that supports TensorRT is asked once whether to use it" already describes this behaviour in
terms that are independent of the toolkit. It is implemented here unchanged.

## Impact

- **Crates.** `gui` only. The change touches:
  - `settings.rs` (the `processor` preference, the `tensorrt_asked` flag and an `answer_tensorrt` writer);
  - a new `tensorrt.rs` view (the dialog);
  - `app.rs` (deriving and drawing the dialog, and its focus);
  - `setup/script.rs` (the `tensorrt` script);
  - a new rich-text helper under `ui/`;
  - `assets.rs`, the WebP logo, and the locales.

  `opai` and `cli` are untouched.
  - **Why this is in a front end.** Asking a question once and remembering that it was asked is a GUI concern. The
    CLI takes its provider from `--processor` on every run and stores nothing. `opai` already owns detection
    (`SupportedProviders`) and the provider type (`ExecutionProvider`), and both are used as they are.
- **`rust-sak`.** The atomic settings write already uses `rust_sak::fs`, and the processor is
  `rust_sak::ai::ExecutionProvider` through `opai`. Its serialised spelling (`"Auto"`, `"CUDA"`) is the one
  `rust-sak` documents as stable. Nothing else applies: there is no I/O, hashing or download here.
- **New dependencies.** None. The logo is converted at authoring time, not at build or run time.
- **Not used yet.** Nothing reads `processor` until enhancement and the Settings dialog (screen 17b) are ported.
  This change makes sure that the answer, which is asked only once, is recorded correctly in the meantime.
- **Task estimate: 11.** This is a single change outside any series. `gui-setup`'s design names it as "the
  TensorRT question".
