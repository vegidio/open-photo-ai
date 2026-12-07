## Why

After slice 1, a failed initialization in `crates/gui` is logged and the dialog stays up in its progress state.
It never says the attempt stopped, which component stopped or why, and Quit is the only way out. Screen
"02b · Setup failed" is what `gui_tauri` shows in that case. This slice ports it, so that a failure is stated,
its reason can be copied into a bug report, and a failure a second attempt could fix can be retried without
restarting the application.

## What Changes

- **The failure is classified.** `Failure::of(&InitError)` sorts a failure into one of three kinds. The kind
  decides two things: whether the throttling advice is shown and whether Try again is offered.
  - `Transfer`: `Download`, `HashMismatch` and `Transfer`. Advice shown, Try again offered.
  - `Unrecoverable`: `InvalidName`, `InvalidApp`, `UnsupportedPlatform`, `UnknownProvider` and
    `RuntimeUnavailable`. No advice, no Try again.
  - `Other`: every other variant, including ones added later. No advice, Try again offered.

  A failure that never reached `opai` is classified too. A runtime that is unavailable is `Unrecoverable`,
  because a retry would hit the same missing runtime. An attempt task that was lost is `Other`.
- **Settled outcomes and the stopped row.** Once an attempt has failed, each row is read **settled**, not live,
  using pure functions beside slice 1's rules:
  - `stopped_row` finds the row that was working when the failure arrived, or none;
  - `stopped_shape` gives `only`, `first`, `last`, `rest` or nothing;
  - each row's outcome is installed, stopped or never reached.

  These have unit tests, including the case of a failure during a hand-off.
- **Screen 02b, in the same card.** The failure state swaps three regions and reuses the rest:
  - **The header.** A destructive-tinted TriangleAlert tile, "Couldn't finish setting up", the "needs these
    components" sentence and, when there is a stopped row, the summary for its shape. The two-line box is
    reserved either way.
  - **The rows.** Each row shows its outcome. Installed and never reached are drawn exactly as in the progress
    state. Stopped is the failure state's own: TriangleAlert, destructive accent, a `destructive/6` tint and the
    label "Error". No row has a track. The overall bar is kept.
  - **The footer.** Quit, and Try again with a RotateCcw icon. Try again is withheld for `Unrecoverable`.
- **The reason, on one line.** The full `InitError` message is drawn in mono 11px `destructive-bright`, ellipsised
  instead of wrapped. If a row stopped, the reason sits in that row's 14px slot, where the track was, so the row
  keeps its height. If no row stopped, it sits under the list.
  - Clicking it copies the **whole** message to the clipboard.
  - A "Copied!" bubble confirms the copy for 1.6s.
  - The text on screen does not need to be selectable. Copy on click is how the reason is taken (see the modified
    requirement below).
- **The throttling note, only for transfers.** The note shows the failure state's own sentence, "retrying in a few
  minutes usually works", and only when the kind is `Transfer`.
- **Try again.** It calls slice 1's `Setup::start`. That puts the dialog back in its progress state, with the
  previous rows kept until the new plan replaces them. A retry that succeeds takes the dialog down. A retry that
  fails shows its own failure.
- **More debug scripts.** `OPAI_GUI_SETUP_SCRIPT` gains failures for each shape and kind, so each one can be
  reproduced for screenshot checks. Release builds still compile none of them.
- **Assets and strings.** Lucide `triangle-alert` at stroke 1.5 (header) and 1.75 (row), and `rotate-ccw` at 1.75.
  The ten `setup.error.*` keys are added to all 14 locales.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-setup`: "The reason for the failure is on screen and can be copied" no longer requires the reason's text to
  be selectable. In GPUI the one-line, ellipsised reason could not be made selectable (task 3.3), and copying on
  click already gives a bug report the whole message, which a selection of the drawn part could not.

Otherwise `gui-setup` already requires all of this, and its requirements describe behaviour, not the toolkit. The
requirements involved are:

- "A setup that fails leaves the dialog in place with what it had";
- "The failure dialog keeps every component's outcome and points at the one that stopped";
- "The reason for the failure is on screen and can be copied" (modified, as above);
- "The known cause is named only where it is the cause";
- "Try again is offered where a second attempt could succeed";
- "The failure dialog cannot be dismissed".

## Impact

- **Crates.** `gui` only. The change touches:
  - `setup/state.rs` (outcomes, the stopped row and the shape);
  - `setup/mod.rs` (`Failure`, the error's classification and the `failure()` accessor, which is now used);
  - `setup/script.rs` (more failure scripts);
  - `setup/dialog.rs` (the regions take their state, plus the failure header, rows, reason, bubble and footer);
  - `app.rs` (the copy confirmation's state, and Try again wired to `start`);
  - icon assets and the locales.

  `opai` and `cli` are untouched.
  - **Why the classification is in a front end.** Which failures get a paragraph of advice and which get a
    button are decisions about a dialog. `InitError` already exposes the variants for that purpose ("a front
    end reports each differently"). `cli` prints the message and exits, and has no button to withhold.
  - **Why the outcomes are in a front end.** The stopped row and the shapes are readings of the dialog's own rows,
    using slice 1's rules. `opai` declined to own those rules in `add-gui-3-init-plan`.
- **`rust-sak`.** Nothing applies. This slice moves no bytes and touches no files. A clipboard, a timer and
  one-line text are toolkit concerns that GPUI and GPUI-Kit cover.
- **New dependencies.** None. The clipboard is GPUI's `write_to_clipboard`. The reason is drawn with GPUI-Kit's
  `SelectableText`, which is already in the build (see design D5).
- **i18n.** Ten `setup.error.*` keys in all 14 locales, copied from `gui_tauri`'s catalogues with `{{x}}` turned
  into `%{x}`: `title`, `needs`, the four `summary.*`, `state.error`, `throttling`, `tryAgain` and `copied`.
- **Closes slice 1's gaps.** A failed attempt, including a second launch refused with `AlreadyRunning`, is now
  stated instead of standing in its progress state.
- **Task estimate: 13.** This is slice 2 of 2 in the `gui-setup` series, and the last. `design.md` lists the
  series.
