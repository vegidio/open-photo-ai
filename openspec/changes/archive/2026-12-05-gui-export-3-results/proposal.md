## Why

The GPUI `gui` now runs an export batch (slice 2), but a row that ends gives the user nothing more to act on. A Failed
row cannot say why it failed, a Done row does not show the size written, and a written file cannot be found from the
dialog. The `gui-export` requirements for a batch's results are still met only by the frozen `gui_tauri`.

This is slice 3, the last of the `gui-export` series. It ports the dialog's results: design screens **16d** (ended)
and **16e** (ended with a failure), `exportState: 'completed'` and `'error'` in the design artifact's `Main.dc.html`.
Slices 1 and 2 named these 17d and 17e; in the artifact, 17d and 17e are Settings pages.

## What Changes

- **The Failed pill explains itself.**
  - Hovering it shows the reason in a red tooltip to the pill's left, 300px wide and wrapped.
  - The reason is one translated sentence followed by the untranslated detail from the OS or the library, as the
    reference composes it:
    - a write names the file and the folder: "Couldn't write {name} to {folder}." followed by the OS's text;
    - a failed analysis reads "Autopilot couldn't analyse this image.", followed by its reason where there is one;
    - a file that cannot be read reads "Couldn't read this image.";
    - any other failure reads "Couldn't enhance this image.", followed by the library's text.
  - The pill brightens on hover.
  - Clicking it copies the reason to the clipboard. The tooltip then reads "Copied to the clipboard" until the pointer
    leaves.
- **The written size.** A Done row shows the source size, an arrow, and the size written in `zinc-200`.
- **The reveal control.** A Done row shows a 28px folder button in its reserved slot. It shows the written file,
  selected, in the platform's file manager: the numbered name, where one was taken.
  - **A record of the files this session's exports wrote.** Only those can be revealed. It is filled from each
    `Exported` answer, never cleared, and outlives the dialog.
  - **The notice.** Where the file is not in the record, or is no longer on disk, nothing opens. The user is told the
    file manager could not open and that the file is still saved at its export location.
  - **A known gap:** a file manager that fails to open cannot be detected. GPUI's `reveal_path` reports nothing back,
    which is the gap the drawer's "Show in Finder" already accepts. The user chose to follow the drawer.
- **Carried from slice 1** (found in slice 2's side-by-side check):
  - the format list is cut at the settings card's bottom edge, where the reference's extends past it;
  - the format list has no checkmark on the chosen item, where the reference's has one.

  Both are fixed in `ui::Select`'s popper menu.
- **i18n.** These keys are copied from `gui_tauri`'s catalogue into all fourteen `gui` locales:
  - `export.queue.{writeFailed,enhanceFailed,unreadable,analysisFailed,copied}`;
  - `errors.revealFailed`.
- **Not in this slice:** the `export_*` analytics events, left for the `gui-analytics` port.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-export` already requires everything this slice delivers. Its requirements describe behaviour, not the
toolkit, and `gui_tauri` still meets them. The change sets `skip_specs: true`.

This slice meets these requirements in `gui`:

- "A file that fails does not stop the batch": the part slice 2 left, the red tooltip, the reason and the copy;
- "Each queued row describes the file it will write": the size written, its last part;
- "Saving runs the queue one file at a time and reports each file's stage": the scenario's "Done with its written
  size";
- "A written file can be shown in the file manager": revealing the file actually written, refusing a path no export of
  this session wrote, and the notice.

**One gap left against the spec, as in the drawer:** the clause "Where the file manager cannot be opened, the user
SHALL be told" is met only where `gui` can tell: a path it refuses, or a file gone from disk. A file manager that fails
silently is not reported, because GPUI gives no answer.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched.

- Nothing here is shared logic:
  - the failure's text is presentation over the causes slice 2 already keeps;
  - the record of written files is a GUI entitlement. The CLI prints its paths and reveals nothing;
  - the tooltip, the button and the select fix are views.
- The written size is the `bytes` that `opai::export::write` already answers. Slice 2 keeps it in `Stage::Done`.

**`rust-sak`:** nothing needed. It has no file-manager reveal and no UI. The reveal is GPUI's `App::reveal_path`, which
the drawer already uses, and the record is an in-memory set.

**Kit:** these are built on the existing `ui` controls:

- the tooltip on `ui::tooltip`'s hover machinery and Kit's base `TooltipOverlay`, extended with a tone and a pinned,
  updatable label;
- the button on `ui::Button`'s ghost look, or a styled `div` matching the drawer's icon buttons;
- the clipboard on `App::write_to_clipboard`;
- the notice on `settings::notify_failure`.

No raw GPUI beyond what those modules already use.

**New dependencies:** none. If Kit's icon set has no Lucide `folder`, one SVG is added to `crates/gui/assets/icons`,
under its existing Lucide licence.

**Estimated size:** 10 tasks.
