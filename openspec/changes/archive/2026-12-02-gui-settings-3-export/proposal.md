## Why

Slices 1 and 2 delivered three of the Settings dialog's four pages: General, Performance and Enhancements. The user
still cannot set the one preference `gui-settings` names that is left: **the encoding quality of each lossy export
format**. `gui` stores no quality at all, so the export port would have nothing to read.

This is slice 3 of the `gui-settings` series. It adds the Export page (screen 17d) to the page table. After it, the
dialog has the four pages the `gui-settings` spec names.

## What Changes

- **A fourth page in the page table**, after Enhancements: Export, with the Lucide `upload` icon (already bundled),
  its own title and description. The nav, the header and Reset already read the table, so the frame does not change.
- **Export page (screen 17d): one card, one row per lossy format.**
  - The rows are the formats `opai::export::capabilities()` publishes with a quality range, in its order: AVIF, HEIC,
    JPEG, WEBP. The lossless formats (BMP, GIF, PNG, TIFF) get no row.
  - Each row is the reference's `72px | 1fr | 56px` grid, 56px high: the format's name, a slider and a box the number
    can be typed into.
  - The bounds (1 to 100) and each format's starting value (AVIF 60, HEIC 60, JPEG 90, WEBP 75) come from the
    published `QualityRange`. `gui` restates neither.
  - **The slider.** Dragging or using the arrow keys sets the format's quality in the draft, in steps of 1. Its track
    is drawn on `input` rather than `muted`, as the reference draws it on this page.
  - **The typed box.**
    - While focused it holds its own text, so typing "4" on the way to "42" does not move the slider.
    - Leaving the box or pressing Enter commits: the number is rounded and brought to the nearest bound.
    - An empty box, or text that is not a number, goes back to the value it held.
    - While not focused it shows the draft's value, so the slider and the box always agree.
    - Escape in the box cancels the whole dialog, as it does in the reference, and drops the uncommitted text with the
      draft.
- **Stored per format, only where the user chose one.**
  - `gui-settings.json` gains `quality`, an object keyed by the format's spelling (`{"jpeg": 42}`), written only
    while it holds an entry. A format with no entry reads as its published starting value.
  - **Read leniently.** Each of these drops the entry and keeps the rest of the file: an unknown format, a lossless
    format, a value that is not a number, zero, or a value outside the bounds. The format then reads as its starting
    value. A non-object `quality` reads as empty. This follows the reference, and the spec's "replaced with that
    format's starting value".
- **Reset to defaults on Export** clears every quality, so every format reads its starting value again. It touches no
  other page's preferences.
- **Two control extensions.**
  - `ui::Slider` gains a track-colour override and a focus handle, so it is a tab stop that the arrow keys move. Its
    value changes reach the caller. The drawer's zoom slider is unchanged.
  - A new `ui::Input`, a single-line text box built on Kit, styled as the reference's `Input` at `h-8`, centred
    `text-[13px]` mono.
- **Not in this slice:**
  - writing an export with these qualities, which comes with the `gui-export` port;
  - the export window's own quality slider, also part of that port;
  - the Storage page (slices 4 and 5);
  - the `settings_*` analytics events. As in slices 1 and 2, `quality` is named in the Save comment for the
    `gui-analytics` port.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-settings` already requires everything this slice delivers. Its requirements describe behaviour, not the
toolkit, and `gui_tauri` still meets all of them. The change sets `skip_specs: true`. The requirements involved are:

- "Each lossy export format keeps its own quality", in full;
- "The settings surface is divided into pages, one shown at a time", now complete with its four pages;
- "A page's settings can be reset to their defaults", now for all four pages;
- "The preferences the settings surface holds survive a restart", now including the export qualities;
- "A setting is a draft until it is saved, and cancelling restores everything", whose scenarios name an export
  quality.

One requirement is still only partly met after this slice:

- **"Each lossy export format keeps its own quality"** is met for setting, storing and reading the qualities. An
  export written at them comes with the `gui-export` port, which reads `Settings::quality` through the resolver this
  slice adds. Until then `gui` writes no export, so the choice is honoured trivially.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched.

- `opai` already publishes everything the page needs, through `opai::export::capabilities()`:
  - which formats take a quality;
  - the bounds `MIN_QUALITY` and `MAX_QUALITY`;
  - each format's starting value, from `image::default_quality`.
- The encoder side is `opai`'s too: `recommended_encode_options` clamps whatever it is handed.
- What `gui` adds is its own preference storage and presentation:
  - how the GUI file spells the record;
  - the typed box's commit rule;
  - the rows.

  The CLI takes `--quality` per invocation and stores nothing, so none of this is shared logic.

**`rust-sak`:** nothing found, and nothing needed. The settings file already writes through `rust-sak::fs`. Nothing in
`rust-sak` draws a control or parses a typed number, and neither belongs there.

**Kit:**

- The slider is the existing `ui::Slider` on Kit's base `Slider`, extended. Its `SliderEvent::Change` carries the
  value to the draft.
- The typed box tries Kit's styled `Input` first (`gpui_kit::component::input`), customised through its `Styled`
  refinements, `h` and `appearance`. It falls back to base `InputBase` / `InputState` only if the styled component
  cannot draw the reference's box. See design D4.
- No raw GPUI is needed.

**New dependencies:** none.

**i18n:** copied from `gui_tauri`'s catalogue into all fourteen `gui` locales:

- `settings.pages.export.{title,description}`;
- `settings.export.{avif,heic,jpeg,webp}.title`;
- `settings.export.valueLabel`, converted from `{{format}}` to `%{format}`.

**Assets:** none. `upload` is already bundled.

**Estimated size:** 11 tasks.
