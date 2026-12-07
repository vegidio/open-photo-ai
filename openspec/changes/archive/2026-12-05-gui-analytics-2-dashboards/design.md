## Context

What the dashboards read today (all three are in the Grafana folder "Open Photo AI", tag `opai`):

| Dashboard | UID | Panels | Read Faro |
|---|---|---|---|
| Usage & Performance | `opai-usage` | 33 | 17 (GUI branch of 10 GUI+CLI panels, and 7 GUI-only panels) |
| Users & Devices | `opai-users` | 25 | 7 (Sessions, Countries, Cities, map, "Where machines come from", UI language, window size) and one half of "Geo agreement" |
| Errors & Health | `opai-health` | 21 | 3 ("Window exceptions" stat and table, "Files refused") and one `gui::frontend` logs panel |

They share four variables: `env`, `version` (regex textbox, default `26\.1[0-2]\..*|2[7-9]\..*`),
`exclude_machines`, and `app` (`All: .*`, `GUI: (gui)?`, `CLI: cli`).

The two shapes, as observed in Loki on 2026-12-05:

- **Faro** (`gui_tauri`'s window): streams `{service_name="opai", kind="event"|"exception", deployment_environment=…, app="opai"}`,
  logfmt body, `event_name`, `event_data_<param>`, `app_version`, `session_attr_machine_id`, `geo_country_iso`,
  `browser_language`, `browser_viewportWidth`. Queries override `app` to `gui` with `label_format`.
- **Records** (`opai` telemetry, GUI and CLI): stream `{service_name="opai", deployment_environment_name=…}`,
  with structured metadata `target`, `app`, `service_version`, `machine_id`, `session_id`, hardware and
  `location_*` resource attributes, and one field per event parameter. The message is the event name.
  `gui::event` and `cli::event` records use the same event and field names (`count`, `source`, `formats`,
  `family`, `format`, `processor`, `file_count`, `exported`, `completed`, `duration_ms`). This was pinned by
  slice 1's test. The GUI adds `language`, `background`, `autopilot`, `window_width`, `window_height`, `mode`,
  `rotated`, `flipped`, `has_ratio`, `changed` and `accepted`.

The facts that shape the approach:

- The stream selectors keep the two shapes apart. Record queries use `deployment_environment_name`. Faro streams carry
  `deployment_environment` instead, so a record query never matches a Faro line, and nothing extra is needed to
  exclude old Faro data.
- `gui_tauri`'s backend also sent records with `app=gui`, and with no `app` in 26.10.1–26.10.4. It never sent
  `gui::event`: in 30 days there are 24 `gui::event` records in production, all from development builds. So an
  event panel cannot count the same action twice, once from Faro and once from records.
- The `gui::command` spans already have the `gui_tauri` command names and an `outcome` attribute (seen in dev Tempo:
  `open_images`, `suggest`, `enhance` with `outcome=stopped`, `export`). The Tempo panels ("Failing requests",
  "Model runs", "Cache lookups") select by span name and attributes. They already work for `gui`.
- Loki holds nothing older than 26.10.0 in the last 60 days.

## Goals / Non-Goals

**Goals:**
- Every panel reads only records and spans. No panel reads Faro.
- One query per panel where the GUI and the CLI both have the data. The **App** variable picks between them, as it
  does for every other record panel.
- Panels keep their titles, positions and visuals unless their meaning changes.

**Non-Goals:**
- New panels or new metrics beyond the replacements listed in D4 and D5.
- Showing `gui_tauri`'s past Faro events (the user decided this, see proposal.md).
- A JSON copy of the dashboards in the repo.
- Changing what `gui` or `cli` send.

## Decisions

### D1. One record branch for GUI+CLI panels, selected by target

Each panel that today joins a Faro branch with a `cli::event` branch (with `label_replace(…, "src", …) or …`)
becomes one query:

```
sum(sum_over_time({service_name="opai", deployment_environment_name="$env"} |= `export_finished`
  | target=~`(gui|cli)::event` | service_version=~`$version` | machine_id!~`$exclude_machines`
  | app=~`$app` | unwrap exported [$__range]))
```

- The `src` label and `or` exist only to keep two same-labelled series apart. With one branch they go.
- *Rejected: keep two branches, `gui::event` and `cli::event`.* The field names are identical by design, so a
  second branch only doubles the query.
- The line filter stays `|= `<event>``, as the CLI branches did. The message is the bare event name, and no event
  name contains another, so the substring match is exact. `update_opened` is the only event name that appears in
  no panel.

Affected (Usage): Images exported, Files added, Autopilot runs, Enhancements added by family, Manual vs autopilot,
Files added by format, Files added by source, Export formats, Processor setting at launch.

**Export batch (p50 / p90)** keeps four series, GUI and CLI p50/p90, by grouping `by (app)` instead of two
branches. The legend is `{{app}} p50`.

### D2. GUI-only panels read `gui::event`

Crops applied, Enhancements removed by family, Preview mode changes, Settings changed, Background at launch,
TensorRT prompt answers (Usage), and Files refused by format (Health) read
`target=`gui::event`` with the plain field (`family`, `mode`, `changed`, `background`, `accepted`, `formats`).
They keep their "(GUI)" suffix.

### D3. Users & Devices reads the backend

| Panel | Was (Faro) | Becomes (records) |
|---|---|---|
| Sessions | `session_start` (GUI) + `telemetry started` (CLI) | `telemetry started`, `target=opai::telemetry`, every app |
| Countries / Cities | distinct `geo_country_iso` / `geo_city` | distinct `location_country` / `location_country, location_city` |
| Machines by country | `geo_country_iso`, per `session_attr_machine_id` | `location_country` per `machine_id`. The geomap's lookup field becomes `location_country` (ISO-2, as `geo_country_iso` was) |
| Where machines come from | Faro country/city | `location_country`, `location_city` per `machine_id`: the query of today's "Machines by backend location", which this panel replaces |
| UI language (machines) | `browser_language` | `language` of `gui::event` `app_ready`, base part before `-`/`_`, distinct `machine_id` |
| Window size (sessions, top 8) | `browser_viewport*` | `window_width`×`window_height` of `app_ready`, distinct `session_id` |

- **Sessions** now counts launches the backend started telemetry for. For `gui_tauri` history these are backend
  launches, not window sessions. The two differ only when the window failed to load. The "Sessions by app" panel
  on Usage already counts this way.
- **The "Location: backend (ipinfo) vs window (Faro)" row is removed.** "Geo agreement per machine" has no Faro
  side left. "Machines by backend location" would duplicate "Where machines come from" exactly, so its query moves
  there and the row goes. The descriptions of Countries and Cities say the location is ipinfo's, looked up by the
  backend.
- **The "Hardware" row** is retitled to drop "(from the build after 26.10.0 onwards)", and its text panel drops
  the cutoff sentence. With `$version` at `.*` the remark only describes data that has aged out.

### D4. The GUI's own failures replace the window's exceptions

`gui` has no window exceptions. A failure in the GUI's own code is a `warn` or `error` record whose target is
`gui` or `gui::…` (slice 1, D6). Health becomes:

| Was | Becomes |
|---|---|
| "Window exceptions" stat (`kind="exception"`) | "GUI errors": `app=gui`, `target=~"gui(::.*)?"`, `detected_level="error"` |
| "Window exceptions (Faro)" table (`type, value, context_type`) | "GUI errors & warnings (numbers folded to N)": the same selector with `error\|warn`, by `target` and the message with numbers folded, like "Top error & warning messages" |
| "Window-reported problems (gui::frontend)" logs | "GUI problems": the raw `warn`/`error` records of that selector |

- `opai`'s records (`opai::…` targets) stay in the existing "Errors", "Top messages" and "Recent errors" panels. The
  new panels show only the failures that `opai` does not cover.
- These panels ignore **App**. They are GUI-only by selector. Their titles start with "GUI" ("GUI errors",
  "GUI errors & warnings", "GUI problems") instead of ending with "(GUI)", and the Health header says that panels
  named **GUI …** read only the GUI's own records and ignore App.
- They select `app=gui` exactly, not `$app`'s `(gui)?`. So `gui_tauri`'s 26.10.1–26.10.4 records, which carry no
  `app`, are left out, even though `$app` counts them as the GUI. This is accepted: those builds' GUI-target
  warnings are history that is aging out of Loki, and an exact `app=gui` keeps CLI records out without relying on
  the target alone.

### D5. Variables and text

- `version`: default (`current` and `query`) becomes `.*` on all three dashboards. The textbox stays, so a
  regex can still narrow it.
- `app` is unchanged. `GUI: (gui)?` still matches `gui_tauri`'s 26.10.1–26.10.4 backend records, which have no
  `app`, and `gui`'s `app=gui`.
- Each dashboard's header text drops the Faro sentences ("the window's Faro events count as the GUI", "Faro data
  is always the GUI's", "Sessions adds CLI runs to the window's sessions"). Every other description that names
  Faro is rewritten to say which record or span it reads.

### D6. Editing through the Grafana MCP, one dashboard at a time

Each dashboard is read in full, edited, and written back with `update_dashboard`. Before an edit, its current
version number is noted (`list_dashboard_versions`), so a restore is one step. After each write, every changed
panel's query is run against `development` (slice 1's sessions) and `production` to check that it parses, that GUI
panels return the dev data, and that CLI panels return the same totals as before.

### Where the work lives

- `opai`, `gui`, `cli`: unchanged.
- `rust-sak`: not involved.
- Grafana: the three dashboards. Repo: `CLAUDE.md`.
- No new crates.

## Slices

| # | Change | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `gui-analytics-1-port` | Telemetry lifecycle, 13 `gui::event` events, root spans, quit flush, spec rewrite | none | done (archived 2026-12-05) |
| 2 | `gui-analytics-2-dashboards` | All three dashboards read only records and spans. GUI+CLI panels use one `(gui\|cli)::event` selector. Users reads the backend's sessions and location. GUI error panels replace Faro's exceptions. The geo comparison is removed. `$version` defaults to `.*`. The `>= 26.10.0` Grafana rule is dropped from CLAUDE.md. | 1, with its events in Loki (dev is enough) | **current** |

## Risks / Trade-offs

- [GUI-only panels are empty until the first `gui` release reports] → Accepted (proposal.md). Dev data proves each
  query: check it with `$env=development`.
- [`gui_tauri`'s Faro history is no longer shown] → It stays in Loki until retention removes it. An ad-hoc Explore
  query can still read it. Accepted by the user.
- [Sessions changes meaning for `gui_tauri` history (backend launches, not window sessions)] → Small difference,
  and it now matches "Sessions by app". The panel description says so.
- [The geomap stops placing markers if `location_country` is not ISO-2] → Observed as `AE` in Loki. Task 3.2
  checks that the map draws a marker in dev.
- [`$version=.*` also shows dev builds' fixed `26.10.0`] → Only with `$env=development`. Production builds carry
  real versions.
- [A dev `export` span from before slice 1's fix carries a path in `error`] → It is from a build before D5's
  fixed reasons (2026-12-05 07:09), in development only. No panel shows span `error` values. Nothing to change.
- [A bad write breaks a dashboard] → D6: the version is noted before each write, and Grafana can restore it.

## Migration Plan

Apply the edits in the order of the tasks: Usage, then Users, then Health. Each is a single `update_dashboard`
write. To roll back, restore the noted version from the dashboard's version history. Nothing in the repo or in
any release depends on the dashboards.

**Validated on:** 2026-12-05, against slice 1's dev sessions (macOS, Apple M2 Max, machine `4905398b…`, so
`$exclude_machines` was set to `^$` for the dev checks). No platform or execution provider is involved: the change
only edits dashboard queries.

Versions before the edits (restore points): `opai-usage` v20, `opai-users` v21, `opai-health` v14. After:
`opai-usage` v21, `opai-users` v22, `opai-health` v15.

- **Dev, App = GUI** (range 2026-12-04 → now): every GUI panel returned slice 1's data. Usage: files added 7,
  autopilot runs 3, images exported 2, crops 2, enhancements by family and source, `jpg`/`empty`/`avif`,
  processor `auto`, background `particles`, settings changed `language`, export batch `gui p50` 215.5 ms /
  `gui p90` 231.1 ms. Users: sessions 12, 1 country / 1 city (`AE`, Ras Al Khaimah), UI language `en`/`pt`,
  window size 1728×1032. Health: "Failing requests ≤24h" lists the `export` command span. Empty without error, as
  expected: enhancements removed, preview mode changes, TensorRT answers, files refused (events the dev sessions
  never sent), and the three GUI error panels (the dev sessions logged no `gui`/`gui::*` warning or error).
- **Production, App = CLI** (last 7 days): the 10 merged GUI+CLI usage panels return exactly the old CLI branch's
  values (e.g. images exported 117, files added 3941, autopilot runs 314, export batch p50 11649 ms / p90
  125499.9 ms). Only the Export batch series names changed, from `CLI p50` to `cli p50` (`{{app}} p50`). Over 30
  days production holds 8077 `cli::event` and no `gui::event` records.
- **Production parse check:** the GUI error panels return `gui_tauri`'s `gui::command` warnings (38 in 7 days).
- **Geomap marker:** checked visually on a second attempt with the image renderer ("Machines by country",
  `$env=development`, `$exclude_machines=^$`, last 2 days). One marker, labelled 1, is drawn on the United Arab
  Emirates. The query returns `location_country=AE`, and the layer looks it up by `location_country` in Grafana's
  `countries.json`. (The first render attempt had timed out.)
- No query on any of the three dashboards contains `Faro`, `kind=`, `event_data_`, `session_attr_`, `geo_`,
  `browser_` or `deployment_environment=` (checked on the saved JSON).
