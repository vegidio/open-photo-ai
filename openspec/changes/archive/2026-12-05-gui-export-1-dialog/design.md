## Context

See proposal.md for why. The pieces this slice builds on:

- **`opai::export`** is pure and in-process:
  - `name_for(source, &Naming) -> Named { name, format, extension }`;
  - `destination_for(source, &Naming, folder)`;
  - `FormatChoice` (Preserve or one of eight `ExportFormat`s, `Display`/`FromStr`/serde in one spelling);
  - `capabilities()`, which says which formats take a quality and their ranges.
- **`gui` already has:**
  - the window's `Files` (records in drawer order, the picked set by path);
  - `Enhancements::get(path)` (each image's stack), `upscale_factor`, and `framings::framed_dimensions`;
  - the renditions cache and `Backend::render(path, Rendition, Keep, cx)`, which the drawer's thumbnails use;
  - `settings::export::{quality_for, range, lossy}` over the stored qualities;
  - `storage::format::format_bytes` and the `ui` controls: `modal` with `Dismiss`, `Input`, `Select`, `Switch`,
    `Slider` (with `track`), `Progress` and `Button`;
  - `app.rs`'s `Modal` enum and `ModalLayer`, which already route Setup, TensorRT, Settings, Faces and Crop.
- **The sidebar's Export button** computes its availability and label (`sidebar.rs`, `Availability`), but has no
  click handler.
- **The settings file** (`settings/mod.rs`) holds `Stored { settings: Settings, tensorrt_asked }`. `Settings` is what
  the Settings dialog drafts and resets. `tensorrt_asked` sits beside it precisely so that a draft or a Reset cannot
  touch it.
- **The reference**, `gui_tauri/frontend/features/export/` and `stores/exportSettings.ts`, is read for behaviour and
  measurements: `ExportDialog.tsx`, `ExportQueue.tsx`, `ExportRow.tsx` and `ExportSettingsPanel.tsx`, plus
  `lib/export.ts`'s `groupByChain` and `queueQualityFor`.

## Goals / Non-Goals

**Goals:**

- Screens 17a and 17b, pixel-matched to the running `gui_tauri` in the same state. For each, the queue is grouped the
  same way, names follow the settings while idle, and the slider appears exactly when the reference's does.
- Every choice the dialog remembers survives a restart and is read leniently, as every other field of the settings
  file is.
- Slice 2 can add the batch without reshaping anything here. The dialog's state already has a phase, and the views
  already read stage and phase rather than assuming idle.

**Non-Goals:**

- Running anything, any stage but Queued, the bars moving, Abort, and the Close/Export again buttons (slice 2).
- The Failed tooltip, the written size, and the reveal control (slice 3).
- Following the row in progress when scrolling the queue (slice 2, where there is a row in progress).
- Analytics.

## Slices

The `gui-export` series ports the export dialog (design screens 17a-17e, files `Screen-16*`) to the GPUI `gui`. It is
three slices, in order:

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-export-1-dialog` | The idle dialog, 17a and 17b. The sidebar button opens it. The queue snapshot in pipeline order. Rows with name, dimensions, types, size and a Queued pill. The settings column: affixes, Save to with the folder picker, overwrite with its footnote, format, and the quality draft. Remembered choices. Cancel. Save drawn but inert. i18n. | - | **current** |
| 2 | `gui-export-2-run` | 17c and 17d. A backend export seam that runs the chain at source depth and writes through `opai::export::write`, beside the canvas run without disturbing its held result. Faces found at the framing before a face recovery. Autopilot analysis for an unanalysed image. One file at a time with the stages Queued, Analysing, Enhancing, Writing, Done and Failed (failure as a stage only). Row and overall bars, and the running and ended title summaries. Locked while running: no close box, Escape refused, settings disabled. Abort. Close and Export again. Save commits the quality draft to Settings. The queue follows the row in progress. | 1 | pending |
| 3 | `gui-export-3-results` | 17e and the rest of 17d. The Failed pill's red tooltip with the reason, and click-to-copy with its confirmation. The written size. The reveal control, with a record of the files this session's exports wrote, so that only those are revealed, and the notice when the file manager cannot open. | 1, 2 | pending |

## Decisions

### D1. The dialog's remembered choices live in `Stored`, beside `Settings`, not inside it

`Stored` gains `export: ExportChoices { prefix, suffix, folder: Option<PathBuf>, overwrite, format: FormatChoice }`.
It is serialised as `"export": {...}` and written as each choice changes. There is no draft and no Save, because the
queue's names are drawn from these values and would otherwise show names that will not be written. This is how the
reference writes them (`stores/exportSettings.ts`).

- **Why not a `Settings` field:** the Settings dialog drafts the whole of `Settings`, saves it whole and resets it
  per page. A Settings dialog opened, edited and saved while an earlier draft held stale export choices would roll
  them back. `tensorrt_asked` sits beside `Settings` for the same reason.
- **Why not a separate file:** one file keeps one atomic write path, one tolerant reader and one `.bad` copy. The
  reference used a separate localStorage key only because zustand stores are per key.
- **Leniency, field by field:**
  - a non-string affix reads as empty;
  - a folder that is not a non-empty string reads as the original directory;
  - anything but `true` reads as overwriting off;
  - a format `FormatChoice::from_str` rejects reads as PNG.

  Each is logged as the other lenient fields are, and costs the file nothing else.

The quality is not one of these. It stays `Settings::quality`, which the Settings Export page edits.

### D2. Names are asked of `opai::export` on every render, in-process

Each row calls `name_for` with the current `Naming`. Slice 2 claims through `destination_for` with the same naming, so
a row's name is the name the batch asks for.

`gui_tauri`'s `useExportNames` re-asked Rust over IPC on each keystroke. It kept only the latest answer and held the
previous names meanwhile, so typing did not flicker. All of that is a webview-boundary workaround: `name_for` is pure
and cheap, so `gui` drops it rather than porting it. There is no lag, so there is no "names from an earlier format"
check before the slider either.

### D3. The queue is a snapshot, grouped by family signature, taken when the dialog opens

When the dialog opens, `ExportDialog::new` reads the picked records in drawer order. It groups them by the sequence of
their stack's families (`[up]`, `[dn, up]`, `[]`) with `groupByChain`'s rule:

- groups ordered by their first member;
- members in drawer order.

The snapshot holds paths only. Everything a row shows (record, stack, framing) is read live while the batch is idle,
as the reference reads it. Closing a photograph is not reachable behind the modal, and a path whose record has gone
anyway draws no row, as in the reference.

The spec says "the same enhancements, in the same order". The reference keys on the families. A key that included
models or options would split a group that runs the same models after a parameter change. Ported as the reference
does it, keyed on families.

### D4. The quality slider and its draft

When the dialog opens, the draft is seeded from `Settings::quality` once. It is held by the dialog, and Cancel or
Escape drops it with the dialog. The slider is shown while every queued row's `Named::format` is the same format and
`settings::export::range` gives it a range: a port of `queueQualityFor`. Its value is the draft's entry for that
format, else `quality_for` (the stored value or the published default).

In slice 2, Save commits only the shown format's entry. A draft left on another format, by moving the slider and then
changing the format, was never shown as what the batch writes. The draft is shaped as `ExportQualities` so that
commit is one call.

### D5. Controls, and the two seam extensions

| Element | Built on | Notes |
|---|---|---|
| Dialog, backdrop, title bar, close box | `ui::modal`, `Dismiss::Escape` | Escape and the close box call `close`; a press on the backdrop is ignored, which that variant already does. |
| Overall bar (3px), later the row bar (2px) | `ui::Progress` | `h-0.75`, square, on `secondary`. |
| Prefix and suffix | `ui::Input` (Kit styled `Input`) | `h-8`, `text-[13px]`, `bg-background`, placeholder = label. Drawn through the opt-in `Input::field` (left-aligned sans at `px-2.5`), since the Export page's boxes are centred mono. |
| Save to | `ui::Select` (base `Select`) + **extension** | See below. 36px tall: the reference's `h-8` loses to the trigger's `data-[size=default]:h-9`. Opt-in `padding_x` (`px-2.5`) and `popper` (menu below the trigger on `popover`, as `position="popper"`). |
| Allow overwriting? | `ui::Switch` | Unchecked track `input`, checked `primary`, as the sidebar's switch. |
| Format | `ui::Select` | `w-35`, 36px, popper, as Save to. Labels: the eight upper-case names with JPEG as `JPG`, and `export.settings.format.preserve`. |
| Quality | `ui::Slider` with `.track(input)` | `w-35` with the 24px mono value. |
| Cancel, Save | `ui::Button` secondary and default | `h-9`, `flex-1`. |

- **`ui::Select` shows a value it does not offer.** The reference puts a hidden `SelectItem value="chosen"` carrying
  the folder's path, so the trigger can show it while the menu offers only Original directory and Browse.... The `gui`
  select gains an optional `shown: SharedString` that the trigger draws in place of the current item's label. The menu
  is unchanged, and no item is checked while it is set. Choosing Browse... reports `Browse`, which is never stored as
  the value: the dialog opens the picker and keeps the previous choice on dismissal.
- **`Backend::pick_folder(title) -> Task<Option<PathBuf>>`.** `Native` answers with `rfd::AsyncFileDialog::pick_folder`
  on the runtime it already picks files on. `Scripted` answers with a queued path or a dismissal, so the GPUI tests
  drive it. It is a backend method rather than a direct `rfd` call for the same reason `pick` is: tests cannot open a
  native panel.

No raw GPUI anywhere.

### D6. Measurements come from the reference's classes

- **Dialog:** `w-280 h-168`, capped at the window minus 32px each way, `rounded-xl`, `bg-card`, no padding.
- **Columns:**
  - queue: `flex-1 p-4 gap-3`, header `gap-2.5` with a 13px semibold title and a 12px faint note; list `gap-1.5`,
    scrolled vertically;
  - settings: `w-85 p-4 gap-3.5 border-l bg-#141417`; cards `rounded-lg border p-3 gap-2`, the format card `gap-2.5`.
- **Row:**
  - container `rounded-lg border p-2 gap-2`;
  - thumbnail `size-12 rounded-sm`, rendered at bound 96 framed, `Keep::Passing` as the drawer does;
  - text column `gap-0.75`;
  - right column `w-47.5 items-end gap-0.75`;
  - pill `h-5 px-2 rounded-full text-xs`, Queued on `secondary` with `foreground-dim`;
  - the 28px reveal slot drawn empty.
- **Types:** the record's extension upper-cased, then `Named::extension` upper-cased.
- **Size:** the reference's export `formatBytes` (binary KB or MB to two places), or an em dash where the size could not
  be read. Not the Storage page's `format_bytes`, which this section first named: that one rounds to whole MB.
- **Dimensions:** `navbar::format_dimensions`, promoted to a shared place as its second caller arrives.

Where the reference and the design disagree (for example, "Allow overwriting?" with the question mark), the reference
wins, per project context.

### D7. Where the dialog plugs in

- `Sidebar` emits `OpenExport` from the Export button.
- `Shell` subscribes, as it does for `OpenSettings`, creates the `ExportDialog` entity and adds `Modal::Export` to
  `Modal::of`'s precedence, after Crop.
- The dialog's own state is `Phase::Idle` only in this slice, an enum slice 2 extends. The footer's buttons are
  matched on it, so slice 2 adds arms rather than rewriting the footer.
- Save is drawn enabled and does nothing. Drawing it disabled would make the 17a comparison wrong, and the series is
  not released between slices. Its empty handler carries a marker that slice 2 removes, as the crop series did.

### D8. i18n

The keys are copied from `gui_tauri`'s `en.json` and each other locale, converted from `{{x}}` to `%{x}`, into all
fourteen `gui` locales:

- `export.title`;
- `export.settings.{title, filename.{title,prefix,suffix,allowOverwrite,sameLocationOverwrite,sameLocationRename},
  format.{title,preserve}, quality.title, location.{title,original,browse}}`;
- `export.queue.{title,pipelineOrder,queued}`;
- `export.summary.ready_{one,other}`;
- `dialogs.native.selectDirectory`.

`common.cancel` and `common.save` already exist. The remaining `export.*` keys arrive with the slices that draw them.

## Crates and dependencies

- **`opai`:** untouched. Every export rule the dialog shows is read from `opai::export`.
- **`gui`:** the dialog, the queue snapshot, the remembered choices, the select and backend extensions, and i18n.
  None of it is logic the CLI would need: the CLI names its outputs through the same `opai::export` calls, orders them
  as given, and stores no choices.
- **`cli`:** untouched.
- **`rust-sak`:** `fs`, already used by the settings file's atomic write. Nothing is missing.
- **New crates:** none. `rfd` is already a `gui` dependency.

## Risks / Trade-offs

- **Writing the settings file on every keystroke in the affix boxes.** Mitigation: the store already coalesces. Writes
  run in the background, one at a time and always of the newest value, so typing a word costs at most one write in
  flight and one queued.
- **A browsed folder that no longer exists** (unmounted, deleted) is still shown as the value. That matches the
  reference. Slice 2's write fails that file with the OS's reason, which is the spec's behaviour. The dialog does not
  pre-check, which would race anyway.
- **The `ui::Select` extension touches a shared control.** Mitigation: `shown` is opt-in, and the existing selects'
  tests must pass unchanged.
- **Save inert for one slice.** The series is not released between slices, and the marker keeps it from being
  forgotten.
- **Two visual gaps left from the 17a/17b comparison.** The reference wraps the overwrite footnote balanced
  (`text-pretty`), which GPUI has no equivalent for, so `gui` wraps it greedily. The queue header's "in pipeline
  order" note sits about 1.5px lower than the reference's. Both are accepted for this slice.

## Validation

- Unit tests: the grouping, the remembered choices' lenient reading, and the queue-quality rule.
- GPUI tests on the scripted backend: open and dismiss, live names, the footnote swap, the slider's presence and the
  draft discarded on Cancel, and the picker's dismissal keeping the choice.
- Side by side with the running `gui_tauri` on macOS in the 17a and 17b states, one application at a time (they share
  the single-instance lock).
- Platforms: validated on macOS only. The `rfd` folder picker exists on Windows and Linux but is untested there in
  this slice. No execution provider is involved.
