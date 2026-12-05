## Context

After the `gui-shell` series, `crates/gui` draws the whole empty frame:

- the token table, Geist, `rust-i18n` with `t_plural`, and the settings global;
- the `ui/` controls (Button, Switch, Checkbox, Slider, SegmentedControl);
- the icon source `AppAssets`, which serves `icons/app/*.svg`.

`main.rs` already calls `prepare_library_path` as its first statement and carries the result into `run()`, which
logs a failure once the log sink exists. Nothing calls `Opai::initialize` yet. See proposal.md for what this slice
adds.

**What `opai` offers.**

- `Opai::initialize(name, Some(InitOptions { app, on_plan, on_progress, .. }))` is `async` and needs a **tokio**
  runtime, because it uses `tokio::task::spawn_blocking` inside.
- `on_plan` receives the whole plan once as `&[PlannedDependency { dependency, size }]`, before anything moves.
- `on_progress` receives `Progress { dependency, phase, bytes, total, fraction }`. `fraction` never decreases for
  one dependency and is `1.0` only when that dependency is finished.
- A dependency that is already installed reports once, as `Phase::AlreadyInstalled`.
- Both callbacks are `Arc<dyn Fn + Send + Sync>` and are called on whichever tokio thread is doing the work.
- `Dependency`, `Phase` and `InitError` are `#[non_exhaustive]`.
- `Opai` is `Clone`, a handle over an `Arc`. It holds the single-instance claim, and the ONNX environment behind
  it is process-wide.

**What the reference draws** (`gui_tauri/frontend/features/setup/`):

- **The card (`surface.ts`):** `SETUP_SURFACE` is 560px wide (`max-w-[35rem]`), `rounded-xl`, `border`, `bg-card`,
  no padding, with the shadow `0 24px 60px rgb(0 0 0 / .7)`. It sits over Radix's overlay, which is `bg-black/50`,
  centred, with a 200ms fade and zoom-in-95.
- **The header (`SetupHeader`):**
  - `flex-row gap-4 px-6 pt-6 pb-5`;
  - a 40px icon tile, `rounded-[10px]`, with a border, `primary/28` border and `primary/12` fill, holding a
    Download icon at 20px and stroke 1.5;
  - the title at 16px semibold, tracking -0.01em;
  - the description at 13px/1.6, with `min-h-[2lh]` so it always reserves two lines.
- **The overall progress (`OverallProgress`):** `mx-6 mb-4 gap-2`. The installed count (`text-xs`
  muted-foreground) and the percentage (mono `text-xs`) sit on one baseline row, over an `h-1.5 bg-secondary` bar.
- **The list (`SetupBody`, `ComponentRow`):**
  - `mx-6 rounded-lg border overflow-hidden`;
  - each row is `border-b px-3 py-2.5`, with a 15px icon at stroke 1.75, the name in mono 13px truncated, the
    size in mono 12px `foreground-dim`, and the state right-aligned in a `w-26` (104px) column;
  - a working row has a 14px second-line slot, indented 25px, with a `h-1 bg-secondary` track at its bottom;
  - `PRESENTATION` defines each state's icon, accent, name colour and tint:

    | State | Icon | Accent | Name colour | Row tint |
    |---|---|---|---|---|
    | installed | Check | `success-bright` | muted | none |
    | downloading | Download | `primary` | foreground | `primary/6` |
    | extracting | PackageOpen | `primary` | foreground | `primary/6` |
    | queued | Clock | `foreground-dim` | `foreground-dim` | none |
- **The note (`SetupNote`):** `mx-6 mt-4 gap-2.5 rounded-lg border bg-background p-3`, with an Info icon (16px,
  stroke 1.5, muted) and the text at `text-xs/1.6` muted.
- **The footer:** `mt-5 border-t px-4 py-3 gap-3`. The footer sentence (`text-xs foreground-dim`, flex-1) and a
  secondary Quit button.
- **Progress (`components/ui/progress.tsx`):** a `rounded-full overflow-hidden` track with a `bg-primary`
  indicator.
- **Sizes (`size.ts`):** decimal units. One decimal for GB, whole MB, whole KB.

**The rules (`stores/setup.ts`):**

- `overall = Σ(size·fraction) / Σ size`.
- `installed = count(fraction ≥ 1)`.
- `settled(row)` is `installed` if the row is finished, and its reported state otherwise.
- `live(row)` keeps a finished row in its reported state while every row after it is still queued (the
  hand-off), and is `settled(row)` otherwise.
- A row shows a track only while it is working.
- The status moves from idle to running on the first progress report that is not `installed`. The dialog is up
  while the status is running or failed.

**Where Kit differs.**

- Kit's `Dialog` renders through the `Root` that `gpui_kit::open_window` already wraps around `Shell`. It has
  `keyboard(false)`, `overlay_closable(false)`, `close_button(false)` and `width(..)`, but it brings its own
  padding, header slot and entrance motion.
- Kit's `Progress` has a fixed height and only lets you set its colour.

## Goals / Non-Goals

**Goals:**

- A real first launch on macOS installs the ONNX Runtime with the dialog up. The dialog disappears when the
  initialization succeeds. A second launch shows no dialog at any point.
- The scripted setup (D7) reproduces a multi-row install. A side-by-side screenshot of each state matches
  `gui_tauri`'s dialog in layout, spacing, colours, typography and icons. Those states are: rows queued, the first
  row downloading, the hand-off, extracting, and several installed.
- The rules are pure functions with unit tests. Slice 2 reads the same rows with the same rules and adds only what
  is specific to the failure.
- Later slices find the ready `Opai` and the tokio runtime in one place each.

**Non-Goals:**

- The failure state, Try again, the reason line, and the summary of what stopped. Those are slice 2. This slice
  keeps the rows and the failure in state, and leaves the dialog where it is.
- Cancelling an install. Quit is the only way out, as in the design.
- Keyboard focus inside the dialog beyond what Kit gives, and accessibility roles. Kit's buttons keep their own.
- Model installs. `Dependency::Model` would arrive through the same callback, but initialization installs no
  models.

## Decisions

### D1. `gui` owns a multi-thread tokio runtime, built in `run()` and kept as a global

`run()` builds `tokio::runtime::Builder::new_multi_thread().enable_all()`. It does this after the log sink is
installed and before `application()`. `main.rs` then holds the order its SAFETY comment needs: no thread exists
before `prepare_library_path`. The runtime lives in `runtime.rs` and is stored as a GPUI global, so that later
slices (enhancement, export) spawn on the same runtime. The global is an enum:

- `Runtime::Running(tokio::runtime::Runtime)`: built and running;
- `Runtime::Unavailable(SharedString)`: it failed to build, or it has already been shut down. The reason is the
  message a caller reports.

Callers never match on the enum. They call `runtime::handle(cx) -> Result<Handle, SharedString>`, which returns a
cloned `tokio::runtime::Handle` to spawn on, or the reason there is none. A missing global (no runtime was ever
installed, as in tests) is an error too, not a panic.

GPUI code never blocks on the runtime. Work is put on it with `handle.spawn(..)`, and the `JoinHandle` is awaited
from a GPUI task (`cx.spawn`). A tokio `JoinHandle` is a plain future that any executor can poll.

**Ending the runtime.** On `cx.on_app_quit`, the global is replaced with `Unavailable`, and the runtime taken out
of it is shut down with `shutdown_background()`. A later `handle(cx)` therefore reports that the runtime was shut
down instead of spawning onto a dead one. A plain `Drop` would wait for blocking tasks to finish, and a Quit pressed during a
multi-gigabyte LZMA2 expansion would then hang the process for a minute. A runtime that fails to build is logged,
and the window opens without it: the setup state goes straight to failed with the build error, and slice 2
renders that failure.

*Alternative:* tokio inside `opai`, with `opai` exposing a handle. This was rejected. `cli` already builds its own
runtime with its own reasons (signals, `#[tokio::main]` avoided). Moving it into `opai` would change `cli` for no
gain and make the core library choose a threading model for every front end.

*Alternative:* driving the future with GPUI's executor and a compatibility layer. This was rejected because
`tokio::task::spawn_blocking` panics outside a tokio context, and `opai` calls it.

### D2. Reports cross from tokio to GPUI over an unbounded `async-channel`, drained in batches

The `on_plan` and `on_progress` closures each hold a clone of an `async_channel::Sender<Report>`, where `Report`
is `Plan(Vec<PlanRow>)` or `Progress(ProgressRow)`. Each closure maps `opai`'s report to the GUI's own row type and
calls `try_send`. A closed channel means the window went away, which must not fail the install, so it is logged
at debug level and ignored.

A foreground task, started with `cx.spawn` on the setup entity, loops:

1. it awaits one report;
2. it drains everything else already queued (`try_recv`);
3. it applies the whole batch to the rows;
4. it calls `cx.notify()` once.

This replaces `gui_tauri`'s `Channel<SetupEvent>` and its serde wire types. It also replaces the "progress
thinning" the config lists among the webview workarounds. A burst of reports during a fast download becomes one
redraw, and no rate limit or timer is involved. One channel keeps the plan ahead of every progress report, which is
the ordering argument `gui_tauri` made.

`PlanRow { name, size }` and `ProgressRow { name, state, fraction }` are kept as plain Rust types. `name` is
`Dependency::as_str()`, as in `gui_tauri`: it is both the key and the label, untranslated, and nothing in `gui`
matches on `Dependency`. `RowState::of(Phase)` maps an unknown phase to `Downloading`, so a new phase reads as
work.

*Alternative:* `futures::channel::mpsc`. It is equivalent. `async-channel` was chosen because GPUI itself uses it
(it is in `gpui-pre`'s dependency list), so naming it adds nothing to the build. Its `Sender` is `Clone + Send +
Sync`, which `Arc<dyn Fn + Send + Sync>` requires, and `futures`' sender needs `&mut` or a lock for that.

*Alternative:* shared state (`Arc<Mutex<Vec<Row>>>`) written by the callbacks, plus a wake signal. This was
rejected. It needs its own "the plan has arrived" handling, and it reorders by design.

### D3. One `Setup` entity: rows, status, failure, and the single-flight guard

`setup/` (a module directory) holds:

- `state.rs`: the pure model and rules. These are `SetupRow { name, size, state, fraction }`,
  `RowState { Installed, Downloading, Extracting, Queued }`, `Status { Idle, Running, Ready, Failed }`, and the
  functions `overall`, `installed_count`, `settled`, `live`, `is_working` and `format_size`. They have no GPUI
  types and are unit-tested with synthetic four-row plans: the hand-off, the gap between two components,
  repeated reports, an already-installed row, and the weighted overall figure.
- `mod.rs`: the `Setup` entity, `start(cx)`, the bridge from D2, and the `Ready` global.

The status is the guard. `start` does nothing while the status is `Running` or `Ready`, and only `Idle` or
`Failed` begins an attempt.

The status alone is not quite enough, because an attempt that has started but has reported nothing except
already-installed rows is still `Idle`. A second `start` in that window would begin a duplicate attempt. So the
entity also keeps an `in_flight` flag: `begin` sets it, and `finish` clears it whatever the outcome. `start` begins
an attempt only when `in_flight` is false **and** the status is `Idle` or `Failed`.

Everything here runs on the GPUI main thread, so there is no lock. This replaces
`gui_tauri`'s `Setup<T>` async mutex. That mutex existed for React StrictMode's double mount, webview reloads and
concurrent IPC calls, and none of those exist here.

The rest of the status logic:

- `Idle` moves to `Running` on the first report whose state is not `Installed`, which is what keeps a launch with
  nothing to install free of any dialog.
- Success moves the status to `Ready` and stores `Ready { opai, providers }` as a global.
- Failure moves it to `Failed` and keeps the message.

`start` is the one entry point. Slice 2's Try again calls it again. It clears the failure, and the plan of the new
attempt replaces the rows.

*Alternative:* `gui_tauri`'s `Setup<T>` with an async mutex. This was rejected: it guards against concurrency that
GPUI's single-threaded entity model does not have. `opai` itself already tolerates a repeated `initialize` in one
process.

### D4. The dialog: Kit's `Dialog` if task 3.1 can make it match, otherwise an overlay drawn by `Shell`

This is the same rule as `gui-shell-2`'s D1. Task 3.1 opens Kit's `Dialog` with `keyboard(false)`,
`overlay_closable(false)`, `close_button(false)`, a 560px width, and refinements that remove its padding and set
the card's radius, border and shadow. It is compared by screenshot against `gui_tauri`. The overlay colour, the
padding, any title or close slot, and the entrance motion must all match or be removable. If they cannot be, the
fallback is used:

- `Shell` renders, as its last child, an `absolute inset-0` overlay in `black/50` that `.occlude()`s the mouse;
- inside it, a centred card;
- the overlay is shown while the status is running or failed;
- it holds focus, so Escape reaches nothing behind it.

Either way, the dialog is derived from the status and has no "is open" flag of its own. `gui_tauri` made the same
choice. The decision is recorded in task 3.1.

The dialog's views live in `setup/dialog.rs`. They are a `SetupDialog` that reads the entity, with the regions
built as plain functions. The regions are split the way `gui_tauri` splits them (header, overall, body, row, note,
footer), so that slice 2 swaps the header, the row outcomes and the footer and reuses the rest.

The row's 14px second-line slot is a fixed-height element with its content aligned to the bottom, as in
`ComponentRow`. That is what lets slice 2's reason line take the track's place without changing the row's height.

### D5. A `ui::Progress` bar in raw GPUI

`ui/progress.rs` draws a `rounded-full overflow-hidden` track with a `primary` indicator whose width is `value`
times the track width. The height and the track colour are set by the caller: `h-1` for a row and `h-1.5` for the
overall bar, both on `secondary`. Kit's `Progress` has a fixed height, so it was not used, which follows the same
rule as the switch and the slider in `gui-shell-2`. Radix's `transition-all` on the indicator is not reproduced. A
report changes the width directly, and at download rates the steps are a few pixels.

### D6. Icons and strings

**Icons.** They are vendored as in `gui-shell-2`'s D2: Lucide paths from `gpui-kit-assets` with the stroke width
rewritten, served under `icons/app/`. GPUI rasterises the stroke width that is written in the file, so an icon
drawn at two widths needs two files.

- `download.svg` at 1.5, for the header tile;
- `download-row.svg`, `check.svg`, `clock.svg` and `package-open.svg` at 1.75, for the rows;
- `info.svg` at 1.5, for the note.

The existing unit test that compares each copy with Kit's file grows to cover these.

**Strings.** The `setup.*` keys for screen 02 are added to all 14 `locales/*.yml`. They are copied from
`gui_tauri`'s catalogues with `{{x}}` turned into `%{x}`. The keys are:

- `title`, `components` and `cached`;
- `installed_one` and `installed_other`;
- `state.installed`, `state.downloading`, `state.extracting` and `state.queued`;
- `throttling`, `footer` and `quit`.

`setup.installed` needs a second variable (`%{installed}`) beside `%{count}`. `t_plural` gains a variant that
takes extra named arguments, so the substitution stays in one place rather than being done again at the call
site. The completeness test already checks every key in every locale.

### D7. A debug-only scripted setup, behind `OPAI_GUI_SETUP_SCRIPT`

The initialization is a seam. `start` runs either the real `Opai::initialize` or, **only in
`#[cfg(debug_assertions)]` builds** and only when `OPAI_GUI_SETUP_SCRIPT` is set, a scripted fake on the same
runtime. The fake sends `Report`s through the same channel on `tokio::time` delays:

- `progress`: a four-row plan with the real product names and sizes. The runtime is already installed, CUDA
  downloads and then extracts, the hand-off happens, cuDNN downloads, and then the script **holds** with no
  success. The dialog stays up, so it can be screenshot at any point.
- `failure`: the same script, which fails part way through CUDA's download with a realistic transfer message.
  In this slice the dialog simply stays up. Slice 2 renders the failure.

Release builds do not compile the fake. An unknown value is logged, and the real initialization runs.

**Why it exists.** On macOS the real plan is one row, so the queued state, the hand-off, the weighting and
extraction under a later row cannot be seen in a real run. The Tauri slice could only cover them with store tests.
The script makes them reproducible in `gui`.

`gui_tauri` is frozen and gets no fixture, so it can only show a one-row dialog on macOS too. Its screenshots
therefore cover the card, the header, the overall bar, a row in each state it reaches and the footer. The
multi-row states (queued, the hand-off, stacked rows) are checked against `gui_tauri`'s component code, its
geometry and `PRESENTATION`, and against the Claude Design file where someone who can open it compares them.

The real path is still verified by a real first launch, with a manual procedure described in the tasks: remove
the installed runtime directory, launch, and check the dialog and that it goes away.

*Alternative:* only the manual procedure. This was rejected because macOS cannot produce more than one row.
*Alternative:* a hidden setting or a CLI flag in release builds. This was rejected because it would ship a way to
fake setup to users.

### D8. The ready handle and its lifetime

`Ready { opai: Opai, providers: SupportedProviders }` is a GPUI global, set once on success and never replaced. A
retry happens only after a failure, when no `Ready` exists. It lives until the application quits.

- **It holds the claim.** `Opai`'s `Inner` holds the single-instance claim, the provider report, the session cache
  and the run cache. Storing it for the life of the application holds the claim for exactly that long, which is
  what the claim is for.
- **It keeps the inference environment.** The ONNX environment is process-wide and is never torn down. A failed
  attempt followed by a successful retry is therefore safe, as `opai` documents.
- **No sessions or memory budgets are touched in this slice.** The session cache stays empty until an enhancement
  slice runs a model through this handle.
- **How later slices use it.** They clone it out of the global, which only bumps a reference count, and move the
  clone into work spawned on D1's runtime.

## Work across crates

- **`gui`:** everything listed in D1 to D8.
- **`opai`:** untouched. The plan and progress reporting already have the shape this needs, since
  `add-gui-3-init-plan` was written for exactly this dialog. The weighting, the hand-off and the row states are
  presentation decisions, which `cli` would not need.
- **`cli`:** untouched.

## `rust-sak` and other crates

- **`rust-sak` features used:** none directly. `fetch`, `crypto`, `fs` and `ai` do the work inside `opai`, under
  the reports this slice draws. Nothing is missing that belongs in `rust-sak`. An async runtime, a cross-thread
  channel and a dialog are not infrastructure it covers, and they should not be.
- **`tokio`** (`rt-multi-thread`, `time`): it is already in the graph at 1.53.1 through `opai` and `cli`, and
  `opai`'s API requires it. `time` is for D7's script and is already enabled by `opai`.
- **`async-channel`:** already in the graph through GPUI. It is named directly so it can be used (D2).
- **New crates in the build:** none.

## Slices

The `gui-setup` series ports screens "02 · Setup" and "02b · Setup failed" to `crates/gui`. It depends on the
finished `gui-shell` series (screen 01).

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-setup-1-progress` | tokio runtime global, opai-to-GPUI report bridge, the `Setup` entity with pure rules, self-start, the non-dismissable setup dialog (header, overall bar, component rows with the hand-off, throttling note, Quit), the `Ready` handle global, `ui::Progress`, setup icons and the screen-02 keys in 14 locales, and the debug `OPAI_GUI_SETUP_SCRIPT` | `gui-shell` series (done) | **current** |
| 2 | `gui-setup-2-failure` | Screen 02b: `Failure::of(InitError)` (transfer, unrecoverable, other), settled outcomes per row, the stopped row, the four header summary shapes, the one-line reason with copy-on-click, the "Copied!" bubble and selectable text, the throttling note only for transfers, and Try again re-entering `start` | 1 | pending |

Planned as separate, later changes outside this series: the TensorRT question (it needs the settings answer it
records), and single-instance handling for a second launch.

## Validation

This slice is verified on macOS (Apple Silicon) only.

- **The real path.** A first launch with the runtime directory removed downloads and extracts the one-row plan
  with the dialog up, and takes the dialog down when it is ready. A second launch shows no dialog.
- **The multi-row states.** These come from D7's `progress` script, screenshot side by side with `gui_tauri` in
  the same states.

Windows and Linux are built in CI only. Their multi-row plans (CUDA, cuDNN, TensorRT on NVIDIA machines) and their
real runs are untested. No execution provider is exercised beyond what `Opai::initialize` does when it starts the
environment. The CPU and CoreML report is produced, stored in `Ready`, and not otherwise read in this slice.

## Risks / Trade-offs

- [Kit's `Dialog` may not let its padding, header or motion be removed.] → D4's fallback is an overlay drawn by
  `Shell`. Task 3.1 decides before any view depends on it.
- [Dropping the tokio runtime during an extraction would block the quit.] → `shutdown_background()` in
  `on_app_quit` (D1). The process is ending, and the half-written install is redone by `opai`'s own integrity
  check on the next launch.
- [A second launch hits `AlreadyRunning` with no single-instance handling.] → The failure is logged and the
  dialog stays up with Quit, as `gui_tauri` behaved before its own slice 5. A later change handles a second
  launch properly.
- [The overlay must swallow input to the live Autopilot switch, and to the window drag in the navbar strip.] → The
  fallback overlay `occlude`s across the whole window, including the navbar. Its screenshot task also checks that
  a click on the switch behind the dialog does nothing. If Kit's `Dialog` is used, its overlay is checked the same
  way.
- [Rows driven at download rate redraw often.] → D2 batches everything that is queued into one redraw, and GPUI
  redraws at most once per frame anyway.
- [The scripted fake can drift from what `opai` really reports.] → It sends the same `Report` values that the real
  closures build from `opai`'s types, through the same channel. Only where the values come from differs. It is
  debug-only and never reaches users.
