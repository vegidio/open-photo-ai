## Why

The released GUI is now `gui` (GPUI-Kit). Slice 1 (`gui-analytics-1-port`) made it send its usage events as
`gui::event` records, its actions as `gui::command` spans, and its session through `opai`'s telemetry. But the
three Grafana dashboards still read the GUI from Grafana Faro (`kind="event"`, `event_data_*`,
`session_start`, `kind="exception"`), which `gui` no longer sends. Once the first `gui` release reaches users, every
GUI panel goes blank.

This is slice 2 of 2 (`gui-analytics-2-dashboards`). It is the last slice of the series.

## What Changes

- **Faro is removed from every query** on the three dashboards (Usage & Performance, Users & Devices,
  Errors & Health). Every panel reads only what `opai`'s telemetry sends: records, and Tempo spans. The Faro data
  `gui_tauri` already sent stays in Loki but is no longer shown. GUI-only panels stay empty until the first `gui`
  release sends data.
- **Usage panels read events as records.** A panel that has GUI and CLI data reads both with one selector
  (`target=~"(gui|cli)::event"`), and the existing **App** variable tells them apart. This works because both
  applications use the same event and field names. GUI-only panels (crops, removed enhancements, preview modes,
  settings, background, TensorRT answers) read `gui::event`.
- **Users panels read the backend.** Sessions are `telemetry started` records for every app. Countries, cities and
  the map come from the backend's `location_*` fields (ipinfo). UI language and window size come from `app_ready`.
- **The Faro-vs-backend geo comparison is removed.** "Geo agreement per machine" goes. The backend-location table
  stays as the Reach row's "Where machines come from", and the separate "Location" row goes.
- **Window-exception panels are replaced with GUI error panels.** Faro's exception stat and table and the
  `gui::frontend` log panel become the error and warning records from the GUI's own code (`app=gui`, target
  `gui` or `gui::*`).
- **`$version` defaults to `.*`** on all three dashboards. Nothing older than 26.10.0 is left in Loki (checked over
  60 days), so the old default `26\.1[0-2]\..*|2[7-9]\..*` no longer excludes anything and would eventually stop
  matching new versions.
- **Text panels and descriptions** no longer mention Faro, "window sessions" or the version cutoff for hardware
  fields.
- **The `service_version >= 26.10.0` rule is dropped** from the project's `CLAUDE.md` Observability section.
  `service_name = opai` stays.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. The dashboards are Grafana resources outside the repository. No application behaviour and no requirement
in `openspec/specs` changes: `gui-analytics` already specifies what is sent, and this change only changes what
Grafana reads. The change sets `skip_specs: true`.

## Impact

- **Crates:** none. No Rust code changes in `opai`, `gui` or `cli`.
- **rust-sak:** not involved. Nothing in it is needed.
- **Grafana:** dashboards `opai-usage`, `opai-users` and `opai-health` (folder "Open Photo AI") are edited through
  the Grafana MCP. Grafana stays the only place they are stored. Its version history is the rollback. No JSON
  copy goes into the repo.
- **Repo:** `CLAUDE.md` (one line).
- **Data:** gui_tauri's past Faro events (≈125k in the last 30 days, 26.10.x–26.11.0) are no longer shown.
  gui_tauri's backend records (`app=gui`, or no `app` for 26.10.1–26.10.4) still count toward record-based panels:
  sessions, machines, hardware, errors and initialization.
- **Estimated tasks:** 10.
