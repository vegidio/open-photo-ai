## Context

See proposal.md for why. This is what slices 1 and 2 left in place:

- **`settings/mod.rs`** stores `Settings`, which is `Copy`:
  - `autopilot`, `processor`, `preview_mode`, `language`, `background`, `analytics`, `models` and
    `autopilot_excluded`;
  - flattened into `gui-settings.json` beside `tensorrt_asked`;
  - every surface field read leniently with `deserialize_with`, so one bad value costs only itself.
- **`settings/pages.rs`** holds:
  - `PAGES`, with General, Performance and Enhancements;
  - the `Field` enum (six fields) with `reset` / `copy`, and the test that every field is on exactly one page;
  - `merge`, built from the table.
- **`settings/dialog.rs`** holds the `SettingsDialog` view, which owns `draft: Settings`, and a `match page.id` that
  picks the page body. Each body is a free function over `&Settings` and a `WeakEntity<SettingsDialog>`, whose
  controls call `SettingsDialog::edit`.
- **`ui::Slider`** draws the reference's slider on Kit's base `Slider`:
  - its value lives in a caller-owned `Entity<SliderState>`;
  - its only caller is the drawer's zoom, which is disabled until an image is open, so nothing observes a drag yet;
  - it takes no focus handle, so it is not a tab stop;
  - its track is always `muted`.
- **`gui` has no text input** of any kind yet.
- **`opai::export`** publishes `ExportFormat` (with `ALL`, `name()` and `FromStr`), and `capabilities()`. That
  returns every format in chooser order, each with `quality: Option<QualityRange { min, max, default }>`. AVIF, HEIC,
  JPEG and WEBP have a range of 1 to 100, starting at 60, 60, 90 and 75. The other four formats have none.
- **`ui::modal`** routes Escape to the dialog's cancel through Kit's `Dialog::close_on_escape`.

The behavioural reference is `gui_tauri`:

- `features/settings/ExportPage.tsx`: `parseQuality`, `QualityBox` and the row grid;
- `stores/settings.ts`: `QualityChoices`, `clampQuality` and `repairQuality`;
- `features/settings/pages.ts`: the Export row, with `keys: ["quality"]`.

The design artifact's screen 17d draws the same grid, `72px | 1fr | 56px`, 56px high, with `gap-5` and `px-4`.

## Goals / Non-Goals

**Goals:**

- The qualities are a `Copy` field of `Settings`, so the draft, `merge` and Reset keep working unchanged.
- `gui` names no format, bound or default. Every one of them is read from `opai::export::capabilities()`.
- The slider and the typed box can never show different values once the box is not being edited.

**Non-Goals:**

- Using the qualities in an export. The `gui-export` port reads them through `quality_for` (D1).
- A general-purpose `ui::Input` with placeholder, clear button, masking or validation. This slice needs one
  single-line box, and the export window's prefix and suffix boxes will extend it when that port arrives.
- Keyboard focus for the drawer's zoom slider. The zoom change tracks its own handle.

## Decisions

### D1. The record is an array over `ExportFormat::ALL`, so `Settings` stays `Copy`

`ExportQualities([Option<u8>; 8])` is indexed by the format's position in `ExportFormat::ALL`. `None` means the user
never chose, and the format reads as its published default.

- **One slot per format, not one per lossy format.** A lossy-only array would need its own list of the four lossy
  formats, a constant `gui` would have to keep in step with `opai`. Over `ALL`, `opai` alone decides which slots can
  ever be `Some`: `set` and the lenient read refuse a format whose capability has no range.
- **`quality_for(record, format) -> Option<u8>`** answers the stored value, or the published default, or `None` for a
  lossless format. The page draws from it, and the `gui-export` port will write with it.
- **Serialized** as `{"<format name>": n}`, `Some` entries only, in `ALL` order. The field is skipped while every slot
  is `None`, as `models` is. This is the reference's `quality` record, spelled the same.
- **`lenient_qualities`** follows the reference's `repairQuality` and the requirement "a remembered value outside those
  bounds or absent altogether SHALL be replaced with that format's starting value". It reads a `serde_json::Value`:
  - a non-object reads as empty, with a warning;
  - an entry is kept only if all of these hold:
    - its key parses as an `ExportFormat`;
    - that format has a `QualityRange`;
    - its value is a finite JSON number inside `min..=max`;
  - a kept value is rounded;
  - any other entry is dropped with a warning, and the rest of the record and of the file are kept.

  Out of bounds drops rather than clamps, as the reference does. A stored 4000 written by something other than this
  application is no evidence the user wanted 100.

Alternatives:

- A `BTreeMap<ExportFormat, u8>`. Rejected: it makes `Settings` not `Copy`, which every slice so far relies on (the
  draft is `self.draft` copied, `merge` folds by value).
- Storing all four values always. Rejected: a default moved in a later `opai` would then never reach a user who had not
  chosen, and the reference stores only what was moved.

### D2. One page and one field join the seam

- `PageId::Export` and `Field::Quality`, with the `copy` arm, and a fourth `PAGES` row (`icon::UPLOAD`,
  `settings.pages.export.*`, `fields: &[Field::Quality]`).
- `Field::ALL` grows to seven. The existing test that every field is on exactly one page covers it.
- Reset on Export is then `Field::Quality.reset`, which empties the record, so every format reads its default.
- `merge` copies seven fields.
- The Save comment's list for `settings_saved { changed }` gains `quality`, which is the key the reference's
  `changedSettings` reports.

### D3. The page holds per-format control state; the draft stays the only truth

The slider and the box need `Entity<SliderState>` and an input-state entity, which must outlive a render. They are
created once, when the dialog is, in an `ExportControls` struct the dialog owns: one `(slider, input)` pair per format
with a range, in `capabilities()` order.

- **Each box keeps an `editing` flag**: whether it holds text typed since its last commit that differs from the
  value it shows. The input's `Change` event sets it by comparing the text with `quality_for(draft, format)`. It
  doesn't simply set it on every `Change`, because Kit also emits a `Change` that leaves the text as it was (one
  follows Enter). A commit clears it.
- **Draft to controls.** Before drawing the Export page, the dialog sets each slider's value to
  `quality_for(draft, format)` when it differs. It sets the text of each box **that is not editing** the same way. So
  Reset, and the value a typed commit wrote, reach both controls on the next render. No second copy of the value is
  kept anywhere.

  The sync can't go by focus. Moving focus out of a box draws a frame, which runs the sync, before GPUI reports `Blur`.
  A sync that skipped only focused boxes would put the draft's value back over the typed text, and the commit would
  then read the old value ("250" committed as 90). A focused box with nothing typed follows the draft, so Reset
  reaches it.
- **Slider to draft.** A subscription to `SliderEvent::Change` writes the rounded value into the draft through
  `edit`. A drag therefore updates the box live, as the reference's does.
- **Box to draft.** Subscriptions to the input's `Blur` and `PressEnter` events commit **only while the box is
  editing**. Committing runs `parse_quality` on the text:
  - `Some(n)` writes `n` into the draft;
  - `None` leaves the draft alone.

  Either way, the box then shows the draft's value. So Enter on "250" reads "100" while the box keeps focus, and "abc"
  goes back to what it held. Nothing takes effect while typing.

  **This deliberately differs from the reference.** There, focusing a box and leaving it commits the shown value even
  when nothing was typed, which pins a format the user never moved to today's default. Here that records nothing, so
  the format keeps following `opai`'s published default, as D1 intends.
- **Flush before the dialog's own actions.** `ExportControls::flush` commits every box that is editing. Save, Reset
  and a page change call it before acting. In the webview, pressing one of those takes focus from the box first, so
  the box commits before the press acts. GPUI reports `Blur` only after the press has run. Without the flush, Save
  would drop the typed value, and a `Blur` arriving after Reset would write it back over the reset.
- **A press on anything not focusable in the dialog commits the box.** The dialog's root tracks its own
  `FocusHandle`. When a press lands on something that can't take focus, such as a row's name or the card's
  background, GPUI gives focus to the innermost element that tracks a handle: the dialog's root. That takes focus
  from the box, which then commits, as a click does in the webview. A focusable element that is pressed (a slider, a
  button, the box itself) takes focus first and stops it there. The root sits inside the overlay, so Escape still
  reaches the dialog.
- **`parse_quality(text, range) -> Option<u8>`** is a pure function:
  - trimmed-empty text is `None`;
  - text that does not parse as a finite `f64` is `None`;
  - otherwise the value is rounded and clamped into the range.

  It is the reference's `parseQuality`, and the unit tests cover the spec's scenarios: 42, 250, 0, empty, "abc",
  "41.6" and " 7 ".
- **Focus.** Each slider gets its own `FocusHandle` (D5) and each box its input's own handle, so Tab walks
  slider, box, slider, box, in row order.

Alternatives:

- Keeping the controls' state in the page body, recreated per render. Rejected: a drag would lose its state every
  frame.
- Making each row its own view entity. Rejected as more machinery than one struct of pairs. The dialog is already the
  one entity the controls write to.

### D4. The typed box: Kit's styled `Input` first, base second

The project's rule is styled component, then base primitive, then raw GPUI. The reference's box is shadcn's `Input`
at `h-8 px-1 text-center font-mono text-[13px]`, with a `background` well, an `input` border, `rounded-md`, and the
focus ring `ring/50` at 3px.

- **First choice: `gpui_kit::component::input::Input`** over its `InputState`. It is shadcn-modelled and exposes
  `h`, `appearance`, `bordered` and `Styled` refinements. `ui::Input` wraps it with the reference's sizes and colours:
  - the `background` fill;
  - the `input` border;
  - centred 13px mono text.
- **Fallback: base `InputBase` / `InputState`**, with every size and colour set by `ui::Input`. This is used only if
  the styled `Input` cannot centre its text or cannot take the reference's fill and ring. The implementing task
  records which one it used and why.
- Both emit `InputEvent::{Change, PressEnter, Focus, Blur}`, which is all D3 needs.
- **Numeric only by commit, not by filter.** The reference uses `type="text"` with `inputMode="numeric"`: anything can
  be typed, and the commit rule repairs it. A `pattern`/`validate` filter would refuse keystrokes the reference
  accepts, such as a minus sign. So none is set.

Kit's styled `NumberInput` was considered and rejected. It draws steppers and steps on Up and Down, which the
reference's box does not have.

### D5. `ui::Slider` gains a track colour, a focus handle and a value step

- `.track(color)` overrides the `muted` track. The Export page passes `theme.input`, as the reference's
  `**:data-[slot=slider-track]:bg-input` does.
- `.focus(&FocusHandle)` is passed to the base `Slider::track_focus`. The slider then becomes a tab stop that the
  arrow keys step, and draws the reference's `focus-visible:ring-4 ring/50` on the thumb while focused.
- Value changes already reach the caller through `SliderState`'s `SliderEvent`. D3 subscribes to them, so the slider
  itself gains no callback.
- The zoom slider passes neither option and is drawn exactly as before. Its existing tests are the check.
- **The thumb stays as `gui_tauri` draws it**: 16px with a `primary` border. The design artifact's screen 17d draws
  a 14px thumb with a grey border. The running `gui_tauri` and its code come first in the project's order of
  authority, and the artifact settles only what they leave unclear. So this is not a parity gap, and it is not
  changed here.

### D6. Escape in the box cancels the dialog

In the reference, Escape is left to the dialog: it cancels, and the uncommitted text goes with the draft. Kit's
input binds `escape` in its own key context (with `clean_on_escape` off by default), and an input action may stop the
keystroke before it reaches the dialog's `close_on_escape`.

- The implementing task tests Escape with focus in the box.
- If the input swallows it, `ui::Input` rebinds Escape in its own context to propagate. Which mechanism it is depends on
  what Kit's action handler does, so it is settled in the task with a test, not here.
- The box is not committed on that path. The dialog is dropped, and a `Blur` that arrives during teardown writes to a
  draft nobody will save.

### D7. Where the work divides

- **`opai`**: nothing new. It already publishes the formats, ranges and defaults, and clamps what it is handed when
  encoding.
- **`gui`**:
  - the record and its file spelling;
  - `quality_for` and `parse_quality`;
  - the page, the slider extension and `ui::Input`.

  All of these are GUI preference storage and presentation.
- **`cli`**: nothing. It takes `--quality` per invocation.

The only rule both front ends share is "a missing quality is the format's default", and that is already `opai`'s
`recommended_encode_options(format, None)`.

**`rust-sak`:** nothing used beyond what the settings file already uses (`rust-sak::fs` for the atomic write), and
there is no gap to fill. **No new crates.**

## Slices

The `gui-settings` series ports the Settings dialog. Screens 17 to 17d already exist in `gui_tauri`. Screen 17e
(Storage) is new.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-settings-1-frame` | The dialog (dismissible modal, nav, scrolling pane, footer); the draft with Save, Cancel and per-page Reset; the page table; General: language select with stored language at startup, analytics switch, background radio tiles, Show logs; the particle field on the canvas and in the tile; `ui::Select`, `ui::RadioGroup`; i18n | `gui-images` series (done) | done |
| 2 | `gui-settings-2-processing` | Performance (17b): processor cards built from the providers setup reported, Auto recommended, an unoffered provider shown as Auto, an unknown one read leniently. Enhancements (17c): per-enhancement default model and precision from the `opai` catalogue, and the Autopilot exclusions in `gui-settings.json`. `ui::Select` separators and size; `ui::RadioGroup` cards | 1 | done |
| 3 | `gui-settings-3-export` | Export (17d): one row per format `opai` publishes a quality range for, each a slider and a typed box with commit-on-blur clamping; per-format record in `gui-settings.json`, read leniently, defaults from `opai` (AVIF 60, HEIC 60, JPEG 90, WEBP 75); `ui::Slider` track colour and focus; `ui::Input` | 1 | **current** |
| 4 | `storage-1-opai` | In `opai`: run-cache size and clear; installed models grouped by model name (every artifact and its compiled engines) with sizes; a last-used record written by every run, from GUI or CLI; delete a model, refused while it is leased or loaded; the auto-delete sweep run once after setup, skipping models in use | none | pending |
| 5 | `gui-settings-4-storage` | Storage (17e): image cache row with Free cache; models table with Default badge, size, last used and delete, which happen at once with a confirmation; auto-delete switch and days as drafted preferences (default on, 30 days); the `gui-settings` delta that makes the pages five and exempts Storage's actions from the draft | 1, 4 | pending |

Outside this series:

- the `gui-analytics` port;
- the ports of the enhancement run, the add menu and the Autopilot analysis, which read slice 2's preferences;
- the `gui-export` port, which reads `quality_for(..)` from this slice and extends `ui::Input` for the prefix and
  suffix boxes.

## Validation

This slice is verified on macOS (Apple Silicon) only. No execution provider is exercised, because nothing runs a
model. Windows and Linux are untested; nothing in the slice is platform-specific.

**Pure tests:**

- **The record.**
  - A round trip writes only `Some` entries, by format name, and omits the field while empty.
  - Each of these drops its entry and keeps the others, and the file's other preferences and `tensorrt_asked`:
    - an unknown format;
    - `png` (lossless);
    - `"90"` (a string);
    - `0`;
    - `101`;
    - `-5`;
    - `null`.
  - A non-object `quality` reads as empty.
  - `41.6` reads as 42.
- **`quality_for`.**
  - With an empty record: AVIF 60, HEIC 60, JPEG 90, WEBP 75, and `None` for BMP, GIF, PNG and TIFF.
  - A stored value wins over the default.
  - Setting one format leaves the others as they were.
- **`parse_quality`.** "42" gives 42, "250" gives 100, "0" gives 1, "" and "  " give `None`, "abc" gives `None`, and
  "41.6" gives 42.
- **The page table.**
  - `Field::ALL` has seven fields, each on exactly one page.
  - Resetting Export empties only `quality`.
  - `merge` copies seven fields.

**GPUI tests:**

- The nav lists four pages, and Export shows its title and description.
- The Export page draws four rows, AVIF, HEIC, JPEG, WEBP, each showing its default.
- A drag on JPEG's slider changes JPEG's draft value and its box, and no other format's.
- Typing 42 into JPEG's box and pressing Enter makes the draft and the slider 42.
- Typing 250 and moving focus away gives 100.
- Clearing the box and moving focus away keeps the previous value.
- Typing "4" without committing leaves the draft unchanged, and pressing inside that box keeps it uncommitted.
- Pressing a row's name while typing in its box commits the box.
- Focusing a box and leaving it, with Enter and with nothing typed, records no choice.
- Save or Reset pressed while a box still holds typed text: Save keeps the text, and the text doesn't come back after
  Reset.
- Escape with focus in the box closes the dialog and writes nothing.
- Reset on Export after changing JPEG and the language restores JPEG to 90 and keeps the language.
- Save after changing JPEG writes `"quality": {"jpeg": n}`. Cancel writes nothing.
- The zoom slider's existing tests pass unchanged.

**By hand:** screen 17d against the running `gui_tauri` and the design artifact, through the `gui-test-notify` agent.

## Risks / Trade-offs

- **[Kit's styled `Input` cannot centre its text or take the well's colours]** → Fall back to base `InputBase` (D4).
  The choice is recorded in the task, so the next input (the export window's) starts from the same one.
- **[The input consumes Escape before the dialog]** → A dedicated test, and a context rebinding in `ui::Input` (D6).
- **[A `Blur` during teardown edits a dropped dialog]** → The subscriptions hold a `WeakEntity`, so the edit is a
  no-op, and it could only reach a draft that is never saved.
- **[Draft-to-control sync fights a drag in progress]** → The sync writes a slider only when its value differs from
  the draft. A drag writes the draft first, so they agree on the next render and the sync does nothing mid-drag.
- **[A later `opai` adds a lossy format]** → It gets a row, a slot (via `ALL`) and its own default without a `gui`
  change. Its name falls back to the uppercase spelling until a catalogue names it, as the reference's
  `defaultValue: format.toUpperCase()` does.
- **[A later `opai` grows `ExportFormat::ALL`]** → The array length is `ALL.len()`, so it follows at compile time.
