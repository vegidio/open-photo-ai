## Why

The GPUI GUI (`crates/gui`) sends nothing to Grafana: it never starts `opai`'s telemetry, and none of the usage events
`gui_tauri` sends exist in it. `gui` is now the GUI that is released, so every release since the switch is invisible
on the dashboards: no sessions, no enhancements, no exports, no failures. `gui_tauri` sent half of what it tracked
through Grafana Faro, from its webview, and `gui` has no webview, so that half is redesigned rather than ported.

This is slice 1 of 2 (`gui-analytics-1-port`). Slice 2 (`gui-analytics-2-dashboards`) moves the Grafana dashboards
onto what this slice sends, once it reaches Loki.

## What Changes

- **Telemetry lifecycle in `gui`.** Start `opai::telemetry` at launch when the stored analytics choice is on. A Save
  that turns analytics off stops sending at once, before anything is recorded, and the opt-out itself is never sent.
  Turning it on takes effect at the next launch. On quit: let the run cache finish its last writes (warning if they
  are abandoned), record that the session is closing with its uptime, then stop telemetry and flush.
- **Usage events as records.** The 13 events `gui_tauri` sends through Faro (`app_ready`, `files_added`,
  `files_refused`, `enhancement_added`, `enhancement_removed`, `autopilot_run`, `preview_mode_changed`,
  `crop_applied`, `export_started`, `export_finished`, `settings_saved`, `tensorrt_prompt_answered`,
  `update_opened`) become `info` records under the target `gui::event`, with the event as the message and each
  parameter as a field. Names and parameters are those `cli::event` already uses, so the GUI and the CLI can be
  queried alike. The closed, anonymous vocabulary is unchanged.
- **`app_ready` carries the window's size** (`window_width`, `window_height`), which Faro used to send as the
  browser's viewport.
- **A root span per action that starts `opai` work.** Opening images, enhancing, analysing, detecting faces,
  exporting and revealing a file each run inside a span named as the `gui_tauri` command was, so `opai`'s unit spans
  are one trace beneath a named request, as they were under the IPC spans.
- **Removed, not ported:** Faro, the `traceparent` header, the `analytics.json` mirror, the `set_analytics` and
  `telemetry_ids` commands, and the window's separate session. These were workarounds for the webview boundary.
- The `// gui-analytics port` deferral notes left in `gui` are resolved.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-analytics`: rewritten for a GUI that is one process. Telemetry starts and stops with the analytics choice,
  usage events are `gui::event` records, user actions are root spans, and the session's end is recorded. The
  window/backend split, Faro and per-request `traceparent` stitching are removed.
- `logging`: the window's own failures are no longer kept from the collector to be sent through Faro. In a GUI that
  is one process they are ordinary records, sent once like any other.

## Impact

- **Crates:** `gui` only. `opai` already provides everything this needs (`telemetry::start`/`stop`,
  `settle_cache_writes`, unit spans that parent to the current span), and `cli` is untouched.
  - The event catalogue lives in `gui` (`crates/gui/src/events.rs`), beside the CLI's own `cli/src/events.rs`.
    These are product events about the GUI's controls (crop, comparison view, settings, the TensorRT question,
    the update notice) that the CLI has no counterpart for. The two catalogues share names, not code.
- **rust-sak:** `o11y` already covers export, batching, the session record and stop-with-flush, through
  `opai::telemetry`. Nothing is missing, and nothing new is built.
- **Code:** `gui/src/lib.rs` (start, quit), `settings` (opt-out on Save, `settings_saved`), a new `events.rs`, and
  the call sites in `images/opening.rs`, `enhancements`, `autopilot.rs`, `drawer`, `crop/dialog.rs`, `export`,
  `tensorrt.rs`, `navbar.rs` and `setup`.
- **No new dependencies.** No i18n strings, and nothing visible changes.
- **Observability:** GUI events move from Faro's shape (`kind="event"`, `event_data_*`) to `target=gui::event`
  records. The dashboards' GUI panels read nothing from `gui` until slice 2 updates them.
- **Estimated tasks:** 13.
