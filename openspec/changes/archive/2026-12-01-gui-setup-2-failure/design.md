## Context

Slice 1 (`gui-setup-1-progress`, archived) left the following in `crates/gui/src/setup/`:

- **`state.rs`**: `SetupRow`, `RowState` and `Status`, plus the rules `overall`, `installed_count`, `settled`,
  `live`, `is_working` and `format_size`. A private `is_finished` reads `fraction >= 1`.
- **`mod.rs`**: the `Setup` entity with these parts:
  - `start` as the one entry point, guarded by `in_flight` and the status;
  - the report bridge;
  - `SetupError::{Initialize(InitError), Runtime(String)}`, kept whole on failure;
  - `failure()`, which has a `dead_code` allow that names this slice.

  A retry from `Failed` sets the status to `Running` and clears the failure, and keeps the rows until the new plan
  arrives.
- **`dialog.rs`**: the overlay drawn by `Shell` (not Kit's `Dialog`; see slice 1, task 3.1), with these regions:
  - `card`;
  - `header`, which holds its two sentences in a box two lines tall;
  - `overall`;
  - `body` and `row`, where `row` has a `Presentation` table, and a 14px slot at the row's bottom that is drawn
    only while the row is working;
  - `note`;
  - `footer`.
- **`script.rs`**: debug-only scripts. `failure` fails part way through CUDA's download with
  `InitError::Transfer`.
- **`app.rs`**: `Shell` holds `dialog_focus` and focuses the overlay whenever the status shows the dialog.

The reference is `gui_tauri/frontend/features/setup/SetupFailure.tsx`, along with:

- `regions.tsx`, `ComponentRow.tsx` (`PRESENTATION`) and `stores/setup.ts` (`settledState`, `stoppedRow`,
  `stoppedShape`, `setupFailure`);
- the `Failure` enum in `gui_tauri/src/setup.rs`.

Its details, which this slice reproduces:

- **The header.** `SetupHeader` with TriangleAlert and the tint `border-destructive/28 bg-destructive/12
  text-destructive`. The title is `setup.error.title`. The description is `setup.error.needs`, followed by the
  summary for the shape, joined with one space, or the first sentence alone when there is no shape.
- **The rows.** `OUTCOME.installed` is `PRESENTATION.installed`. `OUTCOME.skipped` is `PRESENTATION.queued`.
  `OUTCOME.error` is TriangleAlert, `text-destructive`, a `text-foreground` name, `bg-destructive/6` and the label
  `setup.error.state.error`.
- **The reason.** A `<button>` that is `block h-3 w-full truncate text-left font-mono text-[11px] leading-3
  select-text text-destructive-bright`.
  - For the stopped row it is the row's slot child. Otherwise it sits in `mx-6 mt-4` under the list.
  - A click writes the whole message to the clipboard and holds a tooltip open with `setup.error.copied` for
    1600ms. The timer is cleared on unmount.
- **The tooltip.** `rounded-md bg-foreground px-3 py-1.5 text-xs text-background`, with a 10px rotated-square
  arrow, `sideOffset` 0, on the top side, entering with `fade-in-0 zoom-in-95`.
- **The note.** `SetupNote` with `setup.error.throttling`, shown only for `kind === "transfer"`.
- **The footer.** `mt-5 flex-row items-center gap-3 border-t px-4 py-3`. It holds a `flex-1` spacer, a secondary
  Quit, and, unless the kind is `unrecoverable`, a default Try again with `RotateCcw` at stroke 1.75.

**Where Kit and GPUI differ.**

- GPUI text is not selectable by default. GPUI-Kit's `TextView` (from `gpui-base`) has `.selectable(true)` and
  `max_lines`, but `max_lines(1)` only clips, and it takes Markdown or HTML only. Kit's `SelectableText` is plain
  text over GPUI's `StyledText` and honours an inherited `truncate()` (D5).
- GPUI's `tooltip` is driven by hover. It cannot be held open on a timer, so the "Copied!" bubble is drawn by this
  crate.
- The clipboard is `cx.write_to_clipboard(ClipboardItem::new_string(..))`.

## Goals / Non-Goals

**Goals:**

- Every `gui-setup` requirement about the failed state is met by `crates/gui` (proposal.md lists them).
- The rows and the shape are pure functions with unit tests, so the header, the stopped row and the outcomes all
  come from one reading of the rows and cannot disagree.
- For a transfer failure on a row that was working, the card is the same height in both states: a GPUI test checks
  it. Screenshots match `gui_tauri`'s failure dialog in layout, spacing, colours, typography and icons.
- Each kind and shape can be reproduced with a debug script. The `only` shape and a successful retry can also be
  reproduced for real on macOS, with the network off and then on again.

**Non-Goals:**

- Accessibility roles. `gui_tauri` switches to `alertdialog`. Slice 1 left roles out of scope, and they stay out.
- A height match for failures with no stopped row. `gui_tauri` swaps the note for the reason under the list there,
  and the heights differ in the reference too. The reference is reproduced, not improved on.
- Single-instance handling for a second launch. The `AlreadyRunning` failure is now drawn as an `Other` failure
  (Try again offered, as in `gui_tauri`). Raising the existing window is a separate change.
- The TensorRT question. It is a separate change outside this series.

## Decisions

### D1. `Failure` is a `gui` type derived from `SetupError`

`setup/mod.rs` gains `Failure { Transfer, Unrecoverable, Other }` and `Failure::of(&InitError)`. The arms are the
same as `gui_tauri`'s `Failure::of`:

- `Download`, `HashMismatch` and `Transfer` are `Transfer`;
- `InvalidName`, `InvalidApp`, `UnsupportedPlatform`, `UnknownProvider` and `RuntimeUnavailable` are
  `Unrecoverable`;
- the `_` arm is `Other`. `InitError` is `#[non_exhaustive]`, and `Other` is the safe default: it gives no advice
  that could be false, and keeps the button.

`SetupError` covers what never reached `opai`, and `Runtime(String)` holds two different situations. This slice
splits it:

- `Unavailable(String)`: the runtime global is missing, failed to build, or has been shut down. This is
  `Unrecoverable`, because every retry would meet the same missing runtime instantly. That is the "button that
  reproduces the error" the spec forbids.
- `Lost(String)`: the attempt's task did not finish (a panic or a cancellation). This is `Other`.

`SetupError::failure(&self) -> Failure` is the one place where a failure is classified. `Display` stays the
message: `InitError`'s own sentence, or the runtime's reason.

The failure is stored as the `SetupError` itself, not as a `(kind, message)` pair. The kind is derived when it is
needed, so the two cannot disagree. There is no serialization to force a copy.

*Alternative:* moving the classification into `opai`. This was rejected: it is a decision about a dialog's button
and its paragraph of advice. `cli` prints the message and exits, so it has nothing to decide.

### D2. Settled outcomes, the stopped row and the shape in `state.rs`

These are added beside the slice 1 rules, free of GPUI types:

- `stopped_row(rows) -> Option<usize>` is the first row whose `settled` state is working. It reads settled, not
  live and not the reported state, for two reasons:
  - a component that downloaded comes to rest on `Extracting` at fraction 1, and reading the report would blame
    the first component that succeeded;
  - a failure raised during a hand-off must not land on the row that has just finished.
- `Shape { Only, First, Last, Rest }` and `stopped_shape(rows) -> Option<Shape>`:
  - none when there is no stopped row;
  - `Only` for a one-row plan;
  - `First` when no row is finished;
  - `Rest` when any row is still `Queued`;
  - `Last` otherwise.
- `Outcome { Installed, Stopped, Skipped }` and `outcome(rows, index)`:
  - `Stopped` for the stopped row;
  - `Installed` when `settled` is `Installed`;
  - `Skipped` otherwise. This includes a working row that is not the stopped one, which cannot happen while
    installs are sequential, and is drawn as never reached rather than as work.

The unit tests reuse slice 1's four-row plan. They cover:

- each shape;
- a failure during a hand-off, where the finished row is `Installed` and there is no stopped row;
- a row that downloaded and rests on `Extracting` at 1.0, which is `Installed`;
- every row already installed, where there is no stopped row and no shape;
- an empty plan, where there is no stopped row and no shape.

### D3. The regions take their state, and the failure state is three swaps

`dialog.rs` is reshaped so that each region reads a description of what to draw instead of hard-coding the
progress state. The progress state's output must not change, and slice 1's GPUI tests must still pass unchanged.

- `header(HeaderContent { icon, tint, title, description })`. The tile's tint is the accent at 28% for the border
  and 12% for the fill, with the icon in the accent: `primary` for progress, `danger` (the theme's `--destructive`)
  for the failure. The two-line minimum height stays as it is.
- `Presentation` stays the progress state's table. `Presentation::of_outcome(Outcome)` gives:
  - `Installed`: `Presentation::of(RowState::Installed)`;
  - `Skipped`: `Presentation::of(RowState::Queued)`;
  - `Stopped`: the failure state's own entry, with `triangle-alert-row`, `danger`, `foreground`, `danger/6` and
    `setup.error.state.error`.

  Installed and never reached therefore come from the progress table itself. They cannot drift from it, which is
  what the spec requires.
- `row(rows, index, presentation, slot: Option<AnyElement>, cx)`. The 14px slot (with its bottom alignment and
  the 25px indent) is owned by the row, and whoever calls the row decides what goes in it: the track while
  working, the reason for the stopped row, or nothing.
- `note(text)`, which takes its sentence.
- `footer`. The progress footer is unchanged. The failure footer has a `flex-1` spacer, a secondary Quit and a
  default Try again. Try again has `rotate-ccw` (at 16px, the button's icon size) and is omitted for
  `Unrecoverable`.
- `overlay` chooses between the two states using `setup.failure()`. A status of `Failed` with a failure present
  draws 02b. Anything else draws 02. There is no second flag.

*Alternative:* two separate card builders. This was rejected for the same reason `gui_tauri` rejected two
components: they would duplicate the card, the overall bar and the list, and then diverge on widths and row
heights.

### D4. The reason line: one line, the whole message on a click

The element is `font_family(mono)`, 11px over a 12px line height, coloured `destructive-bright`, full width and
truncated with an ellipsis. It is the slot child for the stopped row. Otherwise it goes under the list in
`mx_6().mt_4()`.

The theme gains `--destructive-bright` (`#fca5a5`) as `AppTheme::destructive_bright`, next to `success_bright`.
Kit's theme has no field for it.

A click calls `cx.write_to_clipboard(ClipboardItem::new_string(message))` with the **whole** `SetupError`
message, then starts the confirmation (D6). Copy-on-click fires only for a click with no movement between mouse
down and mouse up, so a drag across the line does not copy. The cursor is a pointer.

### D5. The reason is drawn with Kit's `SelectableText`, and need not be selectable

The line is `gpui_kit::base::SelectableText` inside `div().truncate()`. `SelectableText` is plain text over GPUI's
`StyledText`, which honours the inherited `truncate()`, so the line is one line and ellipsised. It relies on Kit's
`TextSelectionLayer`, which the `Root` mounted by `gpui_kit::open_window` already provides.

The two options planned first did not fit:

- `TextView` with `.selectable(true)` and `max_lines(1)`: `max_lines` only clips (`max_h` plus `overflow_hidden`,
  no ellipsis), and `TextView` takes Markdown or HTML only, never plain text.
- A truncated `div` over a transparent selectable `TextView`: a selection there would cover text that is not drawn.

Selection does not work in practice: neither a synthesized nor a manual drag highlights any text (task 3.3). This
change therefore modifies the `gui-setup` requirement so that the reason does not need to be selectable. Copy on
click is how the reason is taken, and it gives the whole message, which a selection of the drawn part could not.

### D6. "Copied!" is a bubble drawn by the dialog, held for 1.6s

GPUI's tooltip appears on hover, which is the wrong trigger: a "Copied!" that showed on hover would claim a copy
before anything was copied. So the dialog draws its own bubble, anchored above the reason line and centred on it:

- `rounded-md`, the `foreground` fill, `px-3 py-1.5`, `text-xs` in `background`;
- a 10px square arrow rotated 45°, drawn as a small rotated path, since a GPUI div cannot rotate;
- drawn with `deferred(anchored())` so the card's `overflow_hidden` does not clip it;
- a 150ms fade in. Radix's zoom-in-95 is not reproduced, for the same reason as slice 1: GPUI cannot scale a div.

The "copied" state is view state, not setup state, so it lives on `Shell` beside `dialog_focus`, as
`copied: Option<Task<()>>`. A copy replaces the task with a timer that clears it after 1600ms and notifies, and
`Some` means the bubble is up. A second copy restarts the timer. Try again clears it, which drops the task and so
cancels the timer, just as `gui_tauri` clears its timer when the failure state unmounts.

### D7. Try again re-enters `start`

The button calls `setup.update(cx, |setup, cx| setup.start(cx))` and clears `copied`. Slice 1's `begin` already
does what a retry needs:

- `Failed` becomes `Running`;
- the failure is cleared;
- the rows are kept until the new plan replaces them;
- the overlay stays up, with focus held, because `shows_dialog` is true for both statuses.

A retry that succeeds sets `Ready`, and the dialog goes away. A retry that fails stores its own `SetupError`,
which is what the dialog then draws.

### D8. Strings and icons

- **Keys.** Under `setup.error` in all 14 `locales/*.yml`, copied from `gui_tauri`'s catalogues with `{{x}}`
  turned into `%{x}`: `title`, `needs` (`%{app}`), `summary.only`, `summary.first`, `summary.last` and
  `summary.rest` (`%{finished}`, `%{total}`), `state.error`, `throttling`, `tryAgain` and `copied`. The summaries
  are figures inside a sentence, not plurals, as in the reference, so `t!` with named arguments is enough. The
  locale-completeness test covers the new keys.
- **Icons.** Vendored as in slice 1 (a copy of `gpui-kit-assets` 0.11's Lucide file with the stroke width
  rewritten, under `icons/app/`):
  - `triangle-alert.svg` at 1.5, for the header tile;
  - `triangle-alert-row.svg` at 1.75, for the stopped row;
  - `rotate-ccw.svg` at 1.75, for Try again.

  The existing test that compares each copy with Kit's file covers them.

### D9. Debug scripts for each kind and shape

`script.rs` gains these values. Each plays slice 1's opening (plan, runtime already installed) and then fails:

| Value | Fails | Shape | Kind |
|---|---|---|---|
| `failure` (exists) | during CUDA's download | `rest` | Transfer |
| `failure-first` | the runtime, mid-download, on a plan where nothing is installed yet | `first` | Transfer |
| `failure-last` | TensorRT's download, after the other three finish | `last` | Transfer |
| `failure-handoff` | after CUDA finishes and before cuDNN reports | none | Other |
| `failure-none` | after every row reports installed | none | Other |
| `failure-unrecoverable` | before the plan, with `UnsupportedPlatform` | none, empty list | Unrecoverable |

`failure-none` uses an `InitError` that `Failure::of` sends to `_`. `failure-handoff` and `failure-none` show the
reason under the list.

A Try again under any script plays the **same** script again. That reproduces "a retry shows its own failure" and
the return to the progress state. A retry that succeeds cannot be scripted, because it needs a real `Opai`, and
inventing one is ruled out. It is verified for real (Validation).

## Work across crates

- **`gui`:** everything in D1 to D9.
- **`opai`:** untouched. `InitError` already has the variants the classification reads, and its `Display` is the
  reason that is shown.
- **`cli`:** untouched. It prints the error and exits.

## `rust-sak` and other crates

- **`rust-sak` features used:** none directly. Nothing in this slice is infrastructure it covers: the clipboard,
  the timer and one-line text belong to the toolkit.
- **New crates:** none. The clipboard is GPUI's. The reason is drawn with GPUI-Kit's `SelectableText` (D5), which
  is already in the build through `gpui-kit`.

## Slices

The `gui-setup` series ports screens "02 · Setup" and "02b · Setup failed" to `crates/gui`. It depends on the
finished `gui-shell` series (screen 01).

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-setup-1-progress` | tokio runtime global, opai-to-GPUI report bridge, the `Setup` entity with pure rules, self-start, the non-dismissable setup dialog (header, overall bar, component rows with the hand-off, throttling note, Quit), the `Ready` handle global, `ui::Progress`, setup icons and the screen-02 keys in 14 locales, and the debug `OPAI_GUI_SETUP_SCRIPT` | `gui-shell` series (done) | done (archived 2026-12-01) |
| 2 | `gui-setup-2-failure` | Screen 02b: `Failure::of(InitError)` (transfer, unrecoverable, other), settled outcomes per row, the stopped row, the four header summary shapes, the one-line reason with copy-on-click, the "Copied!" bubble, the throttling note only for transfers, and Try again re-entering `start` | 1 | **current** |

Planned as separate changes outside this series: the TensorRT question, which needs the settings it records its
answer into, and single-instance handling for a second launch.

## Validation

This slice is verified on macOS (Apple Silicon) only.

- **The `only` shape, for real.** Turn the network off, move the installed ONNX Runtime directory aside, and launch
  a release build of `gui` and then of `gui_tauri` in turn. Each fails with a transfer error on its single row.
  Compare the screenshots side by side, then click the reason and paste the clipboard.
- **A retry that succeeds, for real.** In the same `gui` session, turn the network back on and press Try again.
  The progress dialog returns, the runtime installs, and the dialog goes away.
- **The other shapes and kinds.** These come from D9's scripts. `gui_tauri` cannot be driven into them on macOS,
  so they are checked against `SetupFailure.tsx`, `OUTCOME` and the geometry above, and against the Claude Design
  file where someone who can open it compares them.

Windows and Linux are built in CI only. Their multi-row failures, with real CUDA, cuDNN or TensorRT transfers,
are untested. No execution provider is involved beyond what `Opai::initialize` does.

## Risks / Trade-offs

- [The reason cannot be selected.] → Accepted, and the `gui-setup` requirement is modified to match (D5). The
  copy-on-click path, which is what bug reports depend on, gives the whole message.
- [A drag across the reason could be taken for a click.] → Copy fires only for a click without movement. GPUI tests
  check that a click copies the whole message and that a drag does not.
- [The bubble is clipped by the card's `overflow_hidden`.] → It is drawn with `deferred(anchored())`, outside the
  card's clip. A screenshot of the top row's bubble confirms it.
- [The regions are refactored under a dialog that already works.] → Task 3.1 reshapes the regions before any
  failure view exists. Slice 1's GPUI tests (row heights, tracks only while working, Escape and outside clicks
  ignored, the switch behind the dialog blocked) must pass unchanged, and the screenshots of the progress script
  must match the ones from before the refactor.
- [`AlreadyRunning` now offers Try again, which fails again while the other instance runs.] → This matches
  `gui_tauri`, and the library's own message says "close it and try again". A later single-instance change
  removes the case.
