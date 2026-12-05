## 1. Usage & Performance (`opai-usage`)

- [x] 1.1 Note the dashboard's current version (`list_dashboard_versions`). Then rewrite the 10 GUI+CLI panels to one `target=~"(gui|cli)::event"` branch each, with no `src`/`or` (D1): Images exported, Files added, Autopilot runs, Enhancements added by family, Manual vs autopilot, Files added by format, Files added by source, Export formats, Processor setting at launch, Export batch (grouped `by (app)`, legend `{{app}} p50`/`p90`). Verify by running each new query with `$env=development` and seeing slice 1's GUI events, and with `$env=production` and seeing the same CLI totals as the old CLI branch.
- [x] 1.2 Rewrite the 6 GUI-only panels to read `gui::event` with plain fields (D2): Crops applied, Enhancements removed by family, Preview mode changes, Settings changed, Background at launch, TensorRT prompt answers. Verify each against `$env=development`. Dev must show the `crop_applied`, `settings_saved` (`language`) and `app_ready` (`particles`) events.
- [x] 1.3 Set `$version`'s default to `.*` and rewrite the header text without Faro (D5). Write the dashboard, then verify that no panel query contains `kind=`, `event_data_` or `session_attr_` (`get_dashboard_panel_queries`), and that the dashboard loads with no query errors.

## 2. Users & Devices (`opai-users`)

- [x] 2.1 Note the current version. Rewrite Sessions to `telemetry started` for every app, and Countries, Cities, Machines by country and Where machines come from to the backend's `location_country`/`location_city` per `machine_id`, with the geomap's lookup field set to `location_country` (D3). Verify in dev that Sessions counts slice 1's GUI launches and that the map draws a marker for the dev machine's country.
- [x] 2.2 Rewrite UI language to `app_ready`'s `language` (base part, distinct machines) and Window size to `window_width`×`window_height` (distinct sessions) (D3). Verify in dev that the panels show `en`/`pt` and `1728×1032`.
- [x] 2.3 Remove "Geo agreement per machine", "Machines by backend location" and the "Location: backend (ipinfo) vs window (Faro)" row. Retitle the Hardware row and trim its text panel. Rewrite the header text and every description that names Faro (D3, D5). Set `$version` to `.*`, then write the dashboard. Verify that no query reads Faro, that no panel below the removed row overlaps or leaves a gap, and that the dashboard loads with no query errors.

## 3. Errors & Health (`opai-health`)

- [x] 3.1 Note the current version. Replace the "Window exceptions" stat, the "Window exceptions (Faro)" table and the "Window-reported problems (gui::frontend)" logs panel with "GUI errors", "GUI errors & warnings" and "GUI problems", all selecting `app=gui`, `target=~"gui(::.*)?"` (D4). Rewrite Files refused by format to `gui::event` (D2). Verify each query parses against production and development.
- [x] 3.2 Set `$version` to `.*`, rewrite the header text without Faro, and write the dashboard. Verify that no query reads Faro, that "Failing requests ≤24h" lists dev `gui::command` names (`export`, `enhance`, …) with `$env=development`, and that the dashboard loads with no query errors.

## 4. Repo and verification

- [x] 4.1 With `$env=development` and App = GUI, open each of the three dashboards for a range that includes slice 1's sessions (2026-12-05), and confirm that every GUI panel has data, except for events the dev sessions never sent (`files_refused`, `enhancement_removed`, `preview_mode_changed`, `tensorrt_prompt_answered`, which show empty, not an error). Switch to App = CLI with `$env=production` and confirm the CLI totals match the values before the change. Record the result and the noted dashboard versions in design.md ("Validated on").
- [x] 4.2 In `CLAUDE.md`'s Observability section, drop `and service_version >= 26.10.0` so the rule reads `service_name = opai` only. Verify with `grep -n "26.10.0" CLAUDE.md` returning nothing.
