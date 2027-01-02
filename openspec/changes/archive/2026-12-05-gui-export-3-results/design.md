## Context

See proposal.md for why. This slice builds on the following.

- **Slice 2** (`gui-export-2-run`, archived) left:
  - `Stage::Done { path, bytes }`, where `path` is the name actually written (`_1` where one was taken) and `bytes` is
    what `opai::export::write` answered;
  - `Stage::Failed(Failure)` with `Unreadable`, `NotReady`, `Analysis(Option<String>)`, `Enhance(String)` and
    `Write { destination, message }`. These are the causes the reference's `describeExportError` tells apart, kept
    so this slice can compose the text;
  - the Failed pill drawn in red with `circle-alert`, with no hover, tooltip or click (`stage_pill` in
    `export/dialog.rs`);
  - the row's right column showing only the source size, and an empty 28px reveal slot (`REVEAL`).
- **`ui::tooltip`:**
  - `hover_with(trigger, label, overlay, HoverOptions { placement, offset, max_width })` shows Kit's base
    `TooltipOverlay` with a `foreground` bubble and arrow;
  - it hides on a press of the trigger, as Radix does;
  - `arrow` and `bubble` are public, and the setup dialog's "Copied!" composes them itself.
- **`images/reveal.rs`** (the drawer's "Show in Finder"):
  - `reveal_target` refuses a path that is not open, or not a file;
  - `reveal_with` sends the refusal to the log and `errors.revealFileFailed` to `settings::notify_failure`, and
    otherwise calls `cx.reveal_path`. The reveal is injected so tests open nothing;
  - its doc records the gap: `reveal_path` reports nothing back.
- **`ui::Select`'s popper menu** (slice 1) opens below the trigger on `popover`. `popper_geometry` cuts its height to
  the window. The menu draws a `{id}-check` on the chosen item.
- **The reference:**
  - `gui_tauri/frontend/features/export/ExportRow.tsx`: `FailedPill`, `RevealButton` and the size line;
  - `lib/export.ts`: `describeExportError` and `followedBy`;
  - `src/export/written.rs`: `Written` and `reveal_export`.
- **The design artifact:** `Main.dc.html`, states 16d (`completed`) and 16e (`error`). Its tooltip has a shadow and no
  arrow. The reference's has an arrow and no shadow. As in slices 1 and 2, the reference wins.

## Goals / Non-Goals

**Goals:**

- States 16d and 16e match the running `gui_tauri` in the same state:
  - the Failed pill's hover;
  - the red tooltip: its side, width, wrapping and text;
  - the copied confirmation;
  - the written size;
  - the reveal button.
- The reason a user copies is the same text the tooltip shows, character for character.
- Only files an export of this session wrote can be revealed, whatever asks.
- The format list's two carried gaps are gone, and every other select is unchanged.

**Non-Goals:**

- Detecting a file manager that fails to open. GPUI cannot report it, and the user chose to follow the drawer.
- Replacing `reveal_path` with platform code of our own.
- Analytics.
- `text-pretty`'s balanced wrapping, which GPUI does not have (slice 1 accepted this for the overwrite footnote).

## Slices

The `gui-export` series ports the export dialog to the GPUI `gui`. Its design screens are 16a-16e in the artifact;
slices 1 and 2 called them 17a-17e. It is three slices, in order:

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-export-1-dialog` | The idle dialog (16a, 16b). The sidebar button opens it. The queue snapshot in pipeline order. Rows with name, dimensions, types, size and a Queued pill. The settings column with remembered choices, the folder picker and the quality draft. Cancel. i18n. | - | done |
| 2 | `gui-export-2-run` | Running and ended (16c, 16d). The backend export seam at source depth through `opai::export::write`. The stages, Analysing for Autopilot and faces, the row and overall bars, the titles. Locked while running. Abort, Close, Export again. Save commits the quality. The queue follows the row in progress. | 1 | done |
| 3 | `gui-export-3-results` | The results (16d, 16e). The Failed pill's red tooltip with the composed reason, and click-to-copy with its confirmation. The written size. The reveal button, gated by a record of this session's written files, with the notice. The format list's clipping and missing checkmark, carried from slice 1. | 1, 2 | **current** |

## Decisions

### D1. The reason is composed from `Failure` by one pure function, at draw time

`export::batch::describe(&Failure) -> String` ports `describeExportError` and `followedBy`. `followedBy` is the
translated sentence, then a space and the untranslated detail, where there is a detail.

| Failure | Text |
|---|---|
| `Unreadable` | `export.queue.unreadable` |
| `Analysis(reason)` | `export.queue.analysisFailed`, then `reason` where `Some` |
| `Write { destination, message }` | `export.queue.writeFailed` with `name` = the destination's file name and `folder` = its parent shown as a path, then `message` |
| `Enhance(message)` | `export.queue.enhanceFailed`, then `message` |
| `NotReady` | `export.queue.enhanceFailed`, then `notReady` |

- **`NotReady` carries its kind.** The reference reports the window's own mistakes (`notReady`, `unknownSource`) with
  their kind as the detail, for the bug report. Only `NotReady` exists in `gui`, and its detail is spelled as the
  reference's.
- **Composed when drawn, not when the row fails.** The reference composes once, because a React row re-renders from a
  store. `describe` is pure and cheap. Composing when drawn means a language change while the dialog is up re-words
  the tooltip. The click calls the same function, so the copy cannot drift from the bubble.
- **The detail is never translated.** It is the OS's or the library's own text, which someone can search for in a bug
  report.

### D2. The tooltip: a danger tone, a fixed width, and a pinned label

`ui::tooltip` gains four things, all opt-in through `HoverOptions`, so the model tray's and the other existing
tooltips are unchanged:

- **`tone: Tone`**, either `Inverted` (the default) or `Danger`.
  - Inverted is the current look: a `foreground` bubble with `background` text.
  - Danger is a `red-600` (`#dc2626`) bubble and arrow, with white text.
  - `arrow` and `bubble` take the tone, so the arrow follows the surface, as the reference's `[&_svg]:fill-red-600`
    makes it.
- **`width: Option<Pixels>`.** This is a fixed `w-75` (300px) that wraps inside, beside the existing `max_width`.
  - The Failed tooltip's text sits at `px-2.5 py-2`, `text-xs`, with a line height of 1.45 (17.4px).
  - It is left-aligned.
  - `line_height: Option<Pixels>` goes with it, for the 1.45 line height.
- **`padding: Option<(Pixels, Pixels)>`.** The bubble's horizontal and vertical padding, in place of the default
  `px-3 py-1.5`. The Failed tooltip uses it for its `px-2.5 py-2`.
- **`keep_on_press: bool`.** The trigger's press does not hide the bubble.
  - The reference's Failed tooltip is controlled, so a click leaves it open.
  - The label is then changed under the pointer: the host calls `request_show` again with the new label. For this,
    `hover_with` returns or exposes a way to re-show at the last bounds: `tooltip::show(overlay, bounds, label,
    options)`, sharing `content`.

**The Failed pill** (`stage_pill`'s Failed arm):

- It becomes a stateful, clickable element:
  - `rounded-full h-5 px-2 gap-1.25 text-xs`;
  - red-500 at 14%, brightening to 24% on hover;
  - red-400 text;
  - a pointer cursor.
- Its tooltip uses `Placement::Left`, an offset of 8, `Danger`, a width of 300 and `keep_on_press`.
- The dialog holds `copied: Option<usize>`, the row whose reason was copied.
  - **A click** writes `describe(failure)` with `cx.write_to_clipboard` and sets `copied`. It then re-shows the bubble
    reading `export.queue.copied`.
  - **Leaving the pill** clears `copied` and hides the bubble. So a second hover reads the reason again, as the
    reference's `onPointerLeave` does.
- **No timer.** The setup dialog's "Copied!" clears itself after a time. The reference's export pill holds the
  confirmation until the pointer leaves, and this port does the same.
- **Keyboard.** The reference also opens the tooltip on focus. The queue takes no keyboard focus in `gui` (slice 2,
  D8), so hover and click are the only routes. This is recorded, not built.

**Rejected alternative: drawing the bubble in the dialog**, as setup's "Copied!" does. That would duplicate the
overlay's placement, its flipping and its fade. The bubble must stay over the pill as the queue scrolls, which the
overlay already does.

### D3. The written size

When the stage is `Done { bytes, .. }`, the size line in the right column (`gap-1.5`, `foreground-dim`, 12px) gains
two things after the source size:

- the 12px `arrow-right`, as the dimensions line uses it;
- `queue::format_size(bytes)` in `ZINC_200`.

A Failed or stopped row shows the source size alone, as 16e draws it.

### D4. The record of written files, and the reveal

**`export/written.rs`** holds `Written`, a GPUI `Global` wrapping a `HashSet<PathBuf>`:

- **`keep(path)`** is called by the batch loop exactly where `ExportOutcome::Exported { path, .. }` becomes
  `Stage::Done`. A `Stopped` or `Failed` outcome records nothing.
- **Nothing is ever removed**, as in the reference. A `Global` outlives every dialog, so a file written by an earlier
  batch of this session stays revealable. The record dies with the process, so it covers this session only.
- **Paths are compared verbatim, not canonicalised.** Both sides come from the same `PathBuf` that the seam answered.
- **Why a record of its own:** the drawer's entitlement is `Files`, the open images. An export's output is not an open
  image, and admitting it into `Files` would make it one. The reference keeps `Written` apart from `Opened` for the
  same reason.

**The reveal.** The drawer's last step is promoted for its second caller, as the project promotes code rather than
copying it:

- `images/reveal.rs`'s notice-and-reveal step becomes `reveal::show(target: Result<PathBuf, impl Display>,
  notice_key, selector, window, cx, reveal)`. It goes in a small shared module, `crate::reveal`.
- The drawer passes `reveal_target(files, path)` and `errors.revealFileFailed`, so its behaviour is unchanged.
- The export passes `written::reveal_target(path)` and `errors.revealFailed`, which adds "The file is still saved at
  its export location." `written::reveal_target` refuses in two cases:
  - `NotExported(path)`: not in `Written`;
  - `Missing(path)`: no longer a file.
- The full refusal goes to the log, and the catalogue's sentence goes to a danger notice, as for the drawer.
- Otherwise `cx.reveal_path(target)` is called. Its failure cannot be seen: this is the accepted gap.

**The button** goes in the slot `REVEAL` already reserves. It is drawn only while the stage is `Done`.

- `size-7`, `rounded-md`.
- `secondary` background and `muted-foreground` icon; on hover, `input` background and `foreground` icon.
- The keyboard focus ring, as other `ui` buttons draw it.
- The 16px Lucide `folder` icon, from Kit's icon set if it is there. Otherwise `folder.svg` is added to
  `crates/gui/assets/icons`, from the Lucide release the others came from, at stroke 1.5 as the reference draws it: its
  `LucideProvider` sets `strokeWidth={1.5}` for every icon.
- Its accessibility label is `reveal::show_in_key()`, the drawer menu's "Show in Finder" wording, as the reference's
  `aria-label={showInLabel(t)}`.
- The click reveals `Stage::Done`'s `path`, which is the numbered name.

### D5. The format list's two carried gaps, fixed in `ui::Select`'s popper menu

Slice 2's side-by-side check found two gaps:

- the format list stops at the settings card's bottom edge, while the reference's runs past it to the window's margin;
- the list shows no check on the chosen item.

Neither cause has been confirmed yet. The task starts by reproducing each in a GPUI test (the menu's bounds, and
`export-format-check`) and then fixes it.

Candidates, in the order to check them:

- **Clipping:**
  1. The deferred menu inherits a content mask from the dialog's or the column's `overflow_hidden`.
  2. Kit's `Positioner` clamps against a bound other than the window.
  3. `popper_geometry` is given a viewport other than the window's.

  The fix must leave the non-popper selects' item-aligned placement as it is. Their tests pass unchanged.
- **The check:**
  1. The popper's chosen-item comparison sees a different `selected` from the one the trigger shows.
  2. The icon is drawn but in `popover`'s own colour, or behind the item's hover fill.

  The reference's popper item draws the same `size-3.5` check at `right-2`.

The Save to select keeps its existing behaviour: no item is checked while a browsed folder is shown (slice 1, D5).

### D6. i18n

These keys are copied from `gui_tauri`'s `en.json` and each other locale, with `{{x}}` converted to `%{x}`, into all
fourteen `gui` locales:

- `export.queue.{writeFailed,enhanceFailed,unreadable,analysisFailed,copied}`;
- `errors.revealFailed`.

`errors.revealFileFailed` and the `menu.file.showIn*` keys already exist.

## Crates and dependencies

- **`opai`:** untouched. The bytes and the written path are what `export::write` already answers.
- **`gui`:**
  - the reason's composition;
  - the tooltip's tone, width and pinned label;
  - the written-file record and the shared reveal step;
  - the row's size, pill and button;
  - the select fix;
  - i18n.

  None of it is logic the CLI would need. The CLI prints its failures and paths, and reveals and copies nothing.
- **`cli`:** untouched.
- **`rust-sak`:** nothing used and nothing missing. A file-manager reveal does not belong in a general-purpose
  library while GPUI already offers one, and the record is a `HashSet`.
- **New crates:** none.

There are no model sessions, memory budgets or execution providers in this slice. Exports run exactly as slice 2 runs
them.

## Risks / Trade-offs

- **A file manager that fails silently.** The user clicks, nothing opens, and no notice appears. This is accepted, by
  the user's choice, to match the drawer. The notice still covers what `gui` can see: a path it refuses, and a file
  moved or deleted since it was written.
- **`ui::tooltip` and `ui::Select` are shared.** Mitigation: every addition is opt-in and its default is today's
  behaviour, and the existing tooltip and select tests must pass unchanged. The select fix is checked on the Settings
  dialog's selects as well as the export dialog's.
- **Greedy wrapping.** A long OS message wraps line by line where the reference balances its lines. This is recorded
  as a gap if the side-by-side check shows it, as in slice 1.
- **The pinned label's re-show.** It uses the bounds from the last frame. The queue cannot scroll under a stationary
  pointer that is clicking, so those bounds are current.

## Validation

- **Unit tests:**
  - `describe` for every `Failure`, including a `Write` naming `photo-opai.webp` in `/exports` followed by the OS's
    text, and `Analysis(None)` with no trailing space;
  - `Written` recording only `Exported`, under the numbered path;
  - `written::reveal_target` refusing an unrecorded path and a missing file.
- **GPUI tests on the scripted backend:**
  - hovering a Failed pill shows the tooltip with `describe`'s text;
  - a click puts that text on the clipboard and the tooltip reads "Copied to the clipboard";
  - leaving the pill and hovering it again shows the reason;
  - a Done row draws the written size and the button, and a Failed row draws neither;
  - the button reveals the `_1` path through an injected reveal;
  - an unrecorded or deleted path raises the notice and reveals nothing;
  - the format menu runs past the card and checks the chosen format;
  - the existing tooltip and select tests pass unchanged.
- **Side by side** with the running `gui_tauri` on macOS, in 16d and 16e, one application at a time (they share the
  single-instance lock):
  - the tooltip hovered;
  - the copied state;
  - a Done row's size and button;
  - the format menu open;
  - a real reveal in Finder of a `_1` file.
- **Platforms:** validated on macOS only. `reveal_path` and the clipboard on Windows and Linux are untested here. They
  are GPUI's own implementations, which the drawer and setup already rely on. No execution provider is involved.
