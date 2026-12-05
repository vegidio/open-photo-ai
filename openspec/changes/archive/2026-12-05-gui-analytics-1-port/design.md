## Context

`gui_tauri` tracked from two places (see proposal.md, Why):

- **Its backend (Rust).** `opai::telemetry::start` ran in Tauri's `setup`, gated on `analytics.json`, a file the
  webview mirrored its stored choice into, because Rust had to decide before the webview loaded. Every IPC command ran
  in a `gui::command` span that continued the webview's `traceparent`. On exit it called `settle_cache_writes`, wrote
  `"Open Photo AI is closing"` (`target: "gui"`, `uptime`), then `telemetry::stop`.
- **Its window (React).** Grafana Faro sent the session, 13 usage events (`frontend/lib/events.ts`), exceptions from
  `lib/report.ts`, and one client span per request.

`gui` is one Rust process. Its settings are in memory from `settings::init`, its "requests" are direct calls into
`opai` on the tokio runtime, and its records already go through `opai::logging`'s subscriber, which carries the
collector layer and sends nothing until `telemetry::start`. The CLI already sends usage events the way this design
does (`cli/src/events.rs`, `target = "cli::event"`).

`opai`'s unit spans (`opai::unit`) take the current span as their parent, and the collector's filter is `info` for
every target, so `gui::event` and `gui::command` records and spans reach it with no filter change.

## Goals / Non-Goals

**Goals:**
- The same observations `gui_tauri` made, through `opai`'s one OTel pipeline.
- Event names and parameter names identical to `cli::event`, so slice 2 can query both applications with one
  selector.
- Opt-out semantics identical to `gui_tauri`'s: stop before recording, never send the opt-out, opt-in at next launch.

**Non-Goals:**
- Dashboards, and the `$version` default. That is slice 2.
- A Faro-compatible payload from Rust, a separate GUI session, or geolocation. `opai`'s session record already
  carries the machine, the OS, the hardware and the location.
- Capturing GPUI-internal failures the GUI does not already record. Panics are already recorded by `opai::logging`'s
  panic hook.
- A raise-and-exit for a second launch (see Risks).

## Decisions

### D1. Start at launch from the in-memory choice, before `Opai::initialize`

In `lib.rs::run`, right after `settings::init(cx)`: `if settings::get(cx).analytics { opai::telemetry::start() }`,
logging `Sending::NoCollector` at `debug` and an error at `warn`, as `gui_tauri`'s `analytics::begin` did. A launch
with it off sets the process's opted-out flag.

- *Why here:* the `"initialized"` and `"the dependency is ready"` records the dashboards read are emitted during
  `Opai::initialize`, and records emitted before `start` reach only the file.
- *Rejected: the `analytics.json` mirror.* It existed only because Tauri's Rust half started before the webview had
  read its store. `gui` reads its own settings first. The file is not read or written. A stale one left by
  `gui_tauri` is ignored.

### D2. Opt-out stops before the Save is recorded

The Save in `settings/dialog` compares the draft with the stored settings. When `analytics` goes from on to off,
it calls `opai::telemetry::stop()` (off the main thread: it can wait one export timeout), *then* writes the settings
and records anything. A process-wide `OPTED_OUT` flag mirrors `gui_tauri`'s, so the "turned off" and "turned on, takes
effect next launch" `info` records are written only when something changed, and only to the file after the stop.

- `settings_saved` is computed from the same comparison, with `analytics` excluded from the key set by type, as
  `SettingKey = Exclude<keyof SettingsData, "analytics">` did. It is sent *before* the stop only if analytics stays
  on. A save that turns analytics off sends no event at all.

### D3. Quit order: settle, record, stop

One `cx.on_app_quit` handler in `lib.rs`: `opai::settle_cache_writes(5s)` (warn `target: "gui"` on `false`), then
`info!(target: "gui", ?uptime, "Open Photo AI is closing")`, then `telemetry::stop()`. `uptime` is measured from
`run`'s first line. The `target` and the message are unchanged from `gui_tauri`, because the "Median session length"
panel matches both.

- It must run before `runtime.rs`'s quit handler shuts the tokio runtime down, or before the `Opai` handle in
  `setup::Ready` is dropped, whichever settles the cache first. The task pins that order with a test, as
  `the_sessions_end_is_recorded_before_telemetry_stops` did.

### D4. Events are records, in `crates/gui/src/events.rs`

One function per event, each `tracing::info!(target: "gui::event", <fields>, "<event_name>")`, modelled on
`cli/src/events.rs`: `format_list`, typed enums for every closed value (`Source::{Browse, Empty, Drop}`,
`EnhancementSource::{Manual, Autopilot}`, `PreviewMode`, `SettingKey`), and no `&str` parameter that a caller could
fill with user text. Spellings are the ones `gui_tauri`'s `events.ts` used (`browse|empty|drop`,
`manual|autopilot`, the processor, background and language tags), which `cli` also uses where it overlaps.

- *Why `gui`, not `opai`:* most events are about GUI controls the CLI does not have, and the CLI's catalogue is
  already written. The shared part is a naming convention, pinned by a test in `gui` that compares the overlapping
  event and field names with `cli`'s documented ones. Moving the catalogue into `opai` would put UI vocabulary
  (preview modes, the TensorRT prompt) into the library.
- *Rejected: Faro's shape from Rust.* It would add a second sender and endpoint to keep old queries working for a
  frozen GUI.
- `app_ready` adds `window_width` and `window_height`: the window's logical size in pixels when setup completes.

Call sites (the existing `gui-analytics port` notes mark most of them):

| Event | Where |
|---|---|
| `app_ready` | setup's success transition, once |
| `files_added` / `files_refused` | `images/opening.rs` (`browse`, `drop_paths`, the empty canvas's picker) |
| `enhancement_added` (manual) / `enhancement_removed` | `enhancements` menu and row |
| `enhancement_added` (autopilot) / `autopilot_run` | `autopilot.rs`'s `apply` path. Not `analyse_for_export`. |
| `preview_mode_changed` | `drawer/mod.rs` |
| `crop_applied` | `crop/dialog.rs`, only when the framing changed |
| `export_started` / `export_finished` | `export/batch.rs`, including on abort |
| `settings_saved` | `settings/dialog` Save (D2) |
| `tensorrt_prompt_answered` | `tensorrt.rs` |
| `update_opened` | `navbar.rs` |

### D5. Root spans replace the IPC command spans

A small `gui::command` helper opens `info_span!(target: "gui::command", "<name>", outcome = Empty, error = Empty)`
and runs the action's future under it with `Instrument`. Work is spawned on the tokio runtime, and a span does not
follow a spawn by itself. When the action ends, it records `outcome` (`finished | failed | stopped`) and `error` on a
failure. Names are those of the `gui_tauri` commands, so Tempo's "Failing requests" keeps grouping by them:
`open_images`, `describe_images`, `enhance`, `suggest`, `detect_faces`, `export`, `reveal_export`, `reveal_image`.

- No `traceparent`, and `with_parent` is not used: the span is the root.
- Fields are only `outcome` and `error`. No path, matching the reveal scenario.
- `error` is a fixed, path-free reason per failure kind (`"the enhancement failed"`, `"the result could not be
  written"`, ...), never the failure's text: `opai`'s errors name the files they failed on (`failed to read <path>: ...`).
  `gui_tauri` recorded the text and so sent paths. The full text stays in the log's records.
- Trivial reads that make no `opai` work (`catalogue`, `export_formats`, `input_extensions`) get no span.

### D6. The window's failures are ordinary records

`gui` never set `opai::logging::FILE_ONLY`, so its `warn!` and `error!` records reach the collector once telemetry
is running. That is the `logging` delta. Nothing is built. Faro's `kind="exception"` stream has no successor, and
slice 2 points the "Window exceptions" panels at `app=gui` error records.

### Where the work lives

- `opai`: unchanged. `telemetry::{start, stop}`, `settle_cache_writes`, the unit spans, the panic hook.
- `gui`: everything in this change.
- `cli`: unchanged.
- `rust-sak`: `o11y`, through `opai::telemetry`. No gap.
- No new crates.

## Slices

| # | Change | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `gui-analytics-1-port` | Telemetry lifecycle, 13 `gui::event` events, root spans, quit flush, spec rewrite | none | **current** |
| 2 | `gui-analytics-2-dashboards` | All three Grafana dashboards (Usage, Users, Health) read `gui::event`, `app=gui` sessions and errors, and `gui::command` spans beside the Faro branches. `$version` defaults to `.*`. The `>= 26.10.0` Grafana rule is dropped from CLAUDE.md. | 1, with its events reaching Loki (dev environment is enough) | pending |

## Risks / Trade-offs

- [Records before `settings::init` are file-only] → Only the logging-sink and library-path records come first. The
  same was true in `gui_tauri`.
- [A refused second launch now sends] → `gui` has no raise-and-exit, and a second launch fails setup with
  `AlreadyRunning`. With analytics on, that failed session is sent like any failed setup. This is accepted: it is
  a real failure the user saw. `gui_tauri` never sent it because its plugin exited first.
- [`telemetry::stop` on Save can block up to the export timeout] → Run it on the runtime, not on GPUI's main thread.
  Settings are written after it resolves.
- [Records in the instant before the opt-out's stop begins can still be sent] → The stop runs on a background thread,
  and its first statement closes `o11y`'s gate before it flushes. A record made on another thread between the Save and
  that statement (scheduling latency, microseconds) can still be sent. Accepted: closing it needs a synchronous,
  non-blocking gate, in `opai`'s collector filter or as a new `rust-sak` `o11y` API, which is not worth the gap.
- [Spans lost across spawns] → D5's helper is the only way an action starts `opai` work, and a test asserts that an
  `opai::unit` span's parent is the action's span.
- [Faro data and record data on different dashboards until slice 2] → GUI panels go blank for `gui` releases between
  this slice and the next. Slice 2 is ordered right after this one.
- **Validated on:** macOS (Apple M2 Max, CoreML), a dev build naming the collector, session
  `9ee26f2e-9f2b-4841-888e-c705e9d95af2` on 2026-12-05. Loki received the session record, the initialization,
  `app_ready` (1728×1032), `files_added`, `enhancement_added` (manual and autopilot), `autopilot_run`, `crop_applied`,
  `settings_saved` (`language`), `export_started`/`export_finished` and the closing record with its uptime. Tempo held
  `open_images`, `enhance`, `suggest`, `detect_faces`, `export` and `reveal_export` as roots with `outcome=finished` and
  `opai`'s units beneath. That run found the describe workers' `image_probe`/`image_identity` spans rooting traces of
  their own; `describe_all` now runs each worker inside the action's span. Windows and Linux are untested. There is
  nothing provider-specific in this change.
