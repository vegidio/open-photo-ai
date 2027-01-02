## Context

See proposal.md - Why. The current state that shapes the approach:

- `setup::Setup` ends a successful attempt in `Phase::Ready` and sets the `Ready { opai, providers }` global. The
  setup dialog is derived from `status().shows_dialog()`, and `Shell` keeps a `dialog_focus` handle that it focuses
  while the dialog is up and releases afterwards (`app.rs`).
- `settings.rs` keeps `Settings { autopilot }` in a `Store` global and writes `gui-settings.json` atomically in the
  background, ordered by generation. Unknown fields are ignored on read, and absent ones take their defaults.
- `opai` re-exports `ExecutionProvider` and `SupportedProviders` (`rust_sak::ai`). `ExecutionProvider` serialises as
  `"Auto"`, `"CPU"`, `"CoreML"`, `"CUDA"`, `"TensorRT"` and `"WebGPU"`. rust-sak documents these spellings as stable.
- GPUI's `ImageFormat` has no AVIF. The reference logo (`gui_tauri/frontend/assets/logo_tensorrt.avif`) is 474×216.
- Every existing `OPAI_GUI_SETUP_SCRIPT` value ends in a failure or holds forever. None reaches `Ready`, which needs a
  real `Opai`.
- The reference is `gui_tauri`'s `TensorRTDialog.tsx`. The archived `add-gui-tensorrt-prompt` design gives its layout
  in Tailwind terms, and the Claude Design screen "03 · First run — TensorRT detected" gives it in pixels. The two
  agree.

## Goals / Non-Goals

**Goals:**

- Show the dialog under exactly the `gui-setup` requirement's conditions, derived from state that already exists plus
  one stored flag. Nothing holds an "is open" flag.
- Write the answer and the flag in one atomic file write.
- Keep the flag outside the struct that a future Settings dialog drafts and resets.
- Draw the screen to the pixel values of the design and `gui_tauri`.

**Non-Goals:**

- Reading the processor anywhere. Enhancement and the Settings dialog (screen 17b) are later ports.
- Migrating any of `gui_tauri`'s `localStorage` preferences (see the `gui-settings` delta).
- The `tensorrt_prompt_answered` analytics event. It is deferred to the `gui-analytics` port, which must add it with
  `{ accepted: bool }`, as `gui_tauri` sends it.
- A link from the footnote to Settings. In the design, "AI processor" is underlined text, not a control.

## Decisions

### D1. Stored shape: the preferences nested beside the flag, in one file

```rust
#[serde(default)] pub struct Settings { pub autopilot: bool, pub processor: ExecutionProvider }  // preferences
#[serde(default)] struct Stored { #[serde(flatten)] settings: Settings, tensorrt_asked: bool }    // the file
```

`gui-settings.json` stays flat:

```json
{ "autopilot": true, "processor": "Auto", "tensorrt_asked": true }
```

`Store` holds a `Stored`. `read`, `load` and `write` move to `Stored`. `get` still returns `Settings`, and `update`
still edits `Settings` only, so Autopilot's existing callers do not change. A new
`answer_tensorrt(cx, enable: bool)` writes the processor and the flag in one edit and one `write_in_order`. A
`tensorrt_asked(cx)` getter reads the flag.

- **Why not a field of `Settings`.** `Settings` is what the future settings surface drafts and resets, and
  `Settings::default()` is what "Reset to defaults" reads. A flag inside it would be reset with the page, which the
  requirement forbids. This is the same reasoning `gui_tauri` used to keep `tensorrtAsked` out of `SettingsData`.
- **Why not a second file.** The answer and the flag would become two writes, with a window in which the processor is
  saved and the flag is not. The modified requirement now requires them to be stored together.
- **Old files.** A file with only `autopilot` reads as `processor: Auto` and `tensorrt_asked: false`, through
  `#[serde(default)]` on both structs. An unknown processor spelling makes the file malformed, and the existing
  tolerant `load` answers that with the defaults.
- **The answer is written even if it equals the current value.** A No on a fresh install changes the processor, but a
  Yes leaves it at `Auto`. `answer_tensorrt` always changes the flag, so `update`'s "unchanged, skip the write" check
  never suppresses it.

### D2. The dialog is derived in `Shell`, as one of at most one modal

```
            Setup.status()
                 |
      Running/Failed ---------------------------> Modal::Setup
                 |
               Ready --+-- Ready.providers.tensorrt
                       +-- !settings::tensorrt_asked ---> Modal::TensorRt
                       |
                otherwise -----------------------------> none
```

`Shell::modal(cx) -> Option<Modal>` replaces the bare `shows_dialog()` check in `render` and in the focus observer.
The existing `dialog_focus` handle becomes the handle of whichever modal is up. The two dialogs can never be up
together, and the rules for focusing on show, holding focus and blocking what is behind are identical. Shell now
re-derives on a settings change as well (`settings::observe`), so answering takes the dialog down. The rule is a pure
function over `(Status, Option<&SupportedProviders>, bool)` and is unit-tested apart from GPUI.

- **Alternative: a TensorRT entity with its own open state.** This was rejected. It is the "is open" flag that the
  requirement's ordering rules make unnecessary, and it would need syncing with both the setup status and the
  settings.

### D3. The card is built from Kit and the existing `ui::Button`

The card reuses the setup dialog's overlay pieces: the backdrop, the card surface (`#18181b`, a 1px border, a 12px
radius, and the `0 24px 60px rgb(0 0 0/.7)` shadow) and the 48px title bar without a close control. These are factored
out of `setup/dialog.rs` into a shared `ui` helper only as far as both cards need them. The body follows the design:

- a column with 24px padding and a 24px gap;
- the logo at `h(96px)` with its aspect ratio kept, so it is about 211px wide;
- the text column with a 12px gap, at 13px with a line height of 1.6, centred;
- the buttons in a row with a 12px gap, `min_w(144px)`, 36px tall: `Secondary` for No, primary for Yes;
- the footnote at 12px, line height 1.6, in the muted foreground colour.

Escape and clicks outside reach the card's own handlers, which do nothing, exactly as in the setup dialog. Kit
preference order: step 1, Kit's styled `Button`, through the existing `ui::Button`, as used today. Raw GPUI is not
needed.

### D4. Inline emphasis: a tag parser feeding `StyledText`

`ui::rich::parse(&str) -> (SharedString, Vec<(Range<usize>, HighlightStyle)>)` recognises only `<b>…</b>` (bold, and
an optional colour that the caller supplies: white in the optimisation sentence, unchanged in the footnote) and
`<u>…</u>` (underline). It is drawn with `StyledText::with_highlights`. The keys keep `gui_tauri`'s markup, so the
catalogues are copied verbatim. A tag that is unbalanced or unknown is drawn literally, never dropped. A test parses
every `dialogs.tensorRT.*` string in all 14 locales and asserts that the tags are balanced, so a bad translation
fails CI instead of showing angle brackets.

- **Alternative: split each sentence into three keys (before, bold, after).** This was rejected. It fixes the word
  order for every language, which is what `<Trans>`'s named tags avoided.

### D5. The logo: lossless WebP at the source size

`logo_tensorrt.avif` is decoded once and saved as a lossless WebP at 474×216, `crates/gui/assets/images/logo_tensorrt.webp`.
It is embedded the way the icons are, with `include_bytes!` behind the asset source, under a new `images/app/`
prefix, and drawn with `img(...)`. The conversion is a one-time authoring step done with any local tool. It is not a
build script and adds no dependency to `gui`. WebP was chosen over PNG for size: GPUI decodes both natively.

- **Alternative: decode AVIF at run time through `rust-sak`'s `image` feature.** This was rejected. It would link
  avif-rs's native build into `gui` for one static logo.

### D6. The `tensorrt` debug script runs the real initialization and widens the report

`OPAI_GUI_SETUP_SCRIPT=tensorrt` calls the real `initialize`, then returns
`Ready { providers: SupportedProviders { cuda: true, tensorrt: true, ..real }, opai }`. That is the only fake, it is
in one place and it is `#[cfg(debug_assertions)]`, like the module. The answer is written for real. To see the
question again, the developer removes `tensorrt_asked` from `gui-settings.json`, and the script's doc table says so.

- **Alternative: a debug override that ignores the flag.** This was rejected. It would put a debug branch into the
  rule D2 tests, and the real write path is exactly what needs looking at.

### D7. Strings

The following keys are copied from `gui_tauri`'s catalogues into all 14 `crates/gui/locales/*.yml`:
`dialogs.tensorRT.{title, logoAlt, intro, optimization, question, footer}` and `common.{yes, no}`. They keep the
`<b>`/`<u>` markup, and `{{x}}` becomes `%{x}` where it occurs (none does today). `logoAlt` is the image's accessible
label.

## Division across crates

- **`gui`**: everything above.
- **`opai`**: unchanged. It owns detection (`SupportedProviders`) and the provider type (`ExecutionProvider`), and both
  are consumed as they are.
- **`cli`**: unchanged. It takes `--processor` on every run, stores nothing and has no first launch.

Asking once and remembering it is a GUI concern. No logic that both front ends would need is placed in `gui`.

## rust-sak

- **`fs`**: already used for the atomic settings write (`mk_temp_file_in`). Unchanged.
- **`ai`**: through `opai`, for `ExecutionProvider` and `Supported`. Its stable serde spellings are the stored form.
- Nothing else applies, and there is no gap to fill. No new crates.

## Execution providers: ownership and lifetime

This change does not create or hold sessions. It reads `Ready.providers`, the report that the single `Opai` computed
once at initialization. `Ready` is set once and never replaced. It records a preference that later enhancement code
will turn into a session request. CPU fallback stays with `opai`. A `Cuda` preference on a machine that later stops
offering CUDA is handled by the existing `gui-settings` rule that an unoffered processor reads as the automatic
choice. That rule is implemented when the Performance page is ported.

## Risks / Trade-offs

- [Upgraders on RTX machines are asked once more] → Accepted by decision. This is recorded in the `gui-settings`
  delta.
- [A stored processor that nothing reads yet] → It is still the correct record of a question that is asked once. The
  `gui-settings` rule for unoffered processors keeps a stale value safe later.
- [A tag parser in `gui` is a small DSL] → It is limited to two tags, with literal fallback and a catalogue test (D4).
- [The `dialog_focus` handle is shared between two modals] → The two are mutually exclusive by construction (D2), and
  the existing focus tests are extended to the TensorRT case.

## Validation

- Unit tests: the D2 rule (the full truth table, including Failed and a retry that succeeds), the D1 round-trips (an
  old file, the answer plus the flag, Reset leaving the flag), and the D4 parser plus the catalogue check.
- GPUI tests in `app.rs`: the card is up only when all three conditions hold, cannot be dismissed, holds focus, and
  goes away on either answer with the expected `processor`.
- Visual: macOS, with `OPAI_GUI_SETUP_SCRIPT=tensorrt`, compared with screen 03 and with `gui_tauri`.
- Deferred to the Settings dialog port (screen 17b): the `gui-settings` scenarios' "the Performance page shows …
  selected" clauses and the "Resetting the Performance page" scenario end to end. Here the reset is covered only at the
  store level, by replacing `Settings` with `Settings::default()`. That port must test them through its own surface.
- Not reproducible: the reference paragraphs' `text-pretty`. GPUI's `WhiteSpace` has only `Normal` and `Nowrap`, with
  no balanced or orphan-avoiding wrap, so a paragraph can end on a single word where the webview would not.
- Untested: a real RTX machine on Windows or Linux. The real path differs from the script only in where `tensorrt`
  comes from.
