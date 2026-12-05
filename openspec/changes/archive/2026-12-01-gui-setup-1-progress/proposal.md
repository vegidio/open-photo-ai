## Why

The GPUI-Kit window draws the empty frame (screen 01), but it never initializes `opai`. It installs nothing,
loads no runtime and has no `Opai` handle, so no later screen can do anything. Screen "02 · Setup" is what
`gui_tauri` shows while the application installs itself on first launch. This slice ports it: the application
starts itself, shows what it is installing and how far along it is, and keeps the ready handle for every later
slice.

## What Changes

- **The application starts itself.** As soon as the window exists, `gui` begins `Opai::initialize` with no
  prompt. There is at most one initialization at a time, and once one succeeds it is not repeated for the life
  of the process.
- **A tokio runtime owned by `gui`.** `Opai::initialize` runs on tokio and GPUI's executor is not tokio, so
  `run()` builds a multi-thread runtime after `prepare_library_path` and the log sink, just as `cli` builds its
  own.
- **The opai-to-GPUI bridge.** The `on_plan` and `on_progress` callbacks are called on tokio threads. They send
  their reports into a channel, and a foreground task drains it in batches and redraws once per batch. This
  replaces `gui_tauri`'s IPC `Channel<SetupEvent>` and its serialized wire types. There is no serde and no event
  name.
- **The setup state and its rules.** An entity holds the rows, the status (idle, running, ready or failed) and
  any failure. The overall figure weighted by size, the installed count and the live state of each row (the
  hand-off rule) are pure functions with unit tests. They are the same rules as `stores/setup.ts`, re-derived.
- **Screen 02: the setup dialog.** A card that cannot be dismissed, drawn over the frame, which:
  - opens on the first actual transfer, so a launch with nothing to install shows no dialog at all;
  - shows the header (tinted Download tile, title, two sentences), the overall count, percentage and bar, and
    one row per component (icon, monospace name, size, state, and a track while it is working);
  - carries the note about GitHub throttling, and a footer with Quit, which exits the application;
  - goes away when initialization succeeds.

  The dialog blocks the live Autopilot switch behind it.
- **The ready handle.** The `Opai` the initialization produced, and its `SupportedProviders`, are kept in a GPUI
  global, which is where later slices reach them (enhancement, the TensorRT question).
- **A failure leaves the dialog in place.** A failed initialization is logged, and the dialog stays up in its
  progress state with Quit as the way out. The failure state itself (screen 02b: outcomes, the reason, Try again)
  is slice 2.
- **A debug-only scripted setup.** In debug builds only, an environment variable replaces the real
  initialization with a scripted fake: a multi-row plan with timed progress, optionally ending in a failure. It
  makes the dialog reproducible for screenshot checks. A real run on macOS plans only one row (the ONNX Runtime),
  so it cannot show the queued state, the hand-off or the weighting otherwise.
- **Assets and strings.** The Lucide icons the dialog draws, vendored at `gui_tauri`'s stroke widths. The
  `setup.*` progress keys in all 14 locales.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-setup` already requires all of this, and its specs describe behaviour, not the toolkit. The
behaviour required includes:

- the library search path being established first;
- the self-start;
- the single initialization;
- the dialog appearing only when there is work;
- every component listed with its own state and the hand-off;
- the weighted overall measure;
- the throttling explanation;
- the dialog not being dismissable, with Quit;
- taking the dialog down when the application is ready.

The change sets `skip_specs: true`.

## Impact

- **Crates.** `gui` only. The change adds the setup module (state, rules, bridge), the dialog's views, a
  progress-bar control in `ui/`, icon assets, locale keys, and the runtime and initialization wiring in `lib.rs`
  and `app.rs`. `opai` and `cli` are untouched.
  - **Why this logic is in a front end.** Composing the plan's rows into one size-weighted figure, the hand-off
    rule and the row states are decisions about drawing a dialog. `opai`'s design already declined to own them
    (`add-gui-3-init-plan`). `cli` renders the same two callbacks as lines of text and needs none of it.
  - **The runtime.** Each front end owns its own runtime, as `cli` already does. `opai` stays runtime-agnostic.
- **`rust-sak`.** Nothing here duplicates one of its modules.
  - The transfer, retries, hashing and extraction are `fetch`, `crypto`, `fs` and `ai`, already used inside
    `opai` on the path this slice reports on.
  - This slice moves no bytes. It relays reports and draws them.
  - `rust-sak` has no UI, no async-runtime and no channel module, and none belongs there.
- **New dependencies.**
  - `tokio` in `gui`, with `rt-multi-thread`. It is already in the workspace through `opai` and `cli`, at the
    same version.
  - The cross-thread channel comes from a crate already in GPUI's graph (`async-channel` or `futures`). The
    design decides which.
  - No new crate enters the build.
- **i18n.** About 13 `setup.*` keys (title, the two header sentences, the plural installed count, four row
  states, throttling, footer, Quit) in all 14 locales, copied from `gui_tauri`'s catalogues.
- **Deliberate gaps, closed by later changes.**
  - The failure state (screen 02b) is slice 2.
  - The TensorRT question needs the settings it records into, so it belongs to a later change.
  - Single-instance handling is not part of this series. A second launch that reaches the claim fails
    initialization with `AlreadyRunning`, and the dialog stays up until slice 2 renders it.
- **Task estimate: 13.** This is slice 1 of 2 in the `gui-setup` series. `design.md` lists the series.
