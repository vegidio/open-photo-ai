## 1. Telemetry lifecycle

- [x] 1.1 Start telemetry in `lib.rs::run` right after `settings::init`, only when the stored `analytics` is on. Log `NoCollector` at `debug` and a start error at `warn`, and set a process-wide opted-out flag for a launch that begins off (D1). Verify with unit tests on the gating function (off never calls start, on calls it once) modelled on `gui_tauri`'s `begin_with` tests.
- [x] 1.2 On a settings Save that turns `analytics` off, stop telemetry off the main thread *before* the settings are written or anything is recorded. On a Save that turns it on, record only that it takes effect at the next launch (D2). Verify with a recorder test: no event or span is recorded before the stop, the opt-out opens no span, and a boot with an unchanged choice records nothing.
- [x] 1.3 Add one quit handler that runs `settle_cache_writes(5s)` (warn `target: "gui"` if abandoned), then `"Open Photo AI is closing"` with `uptime` at `target: "gui"`, then `telemetry::stop`, ordered before the runtime shuts down (D3). Verify with a test that the closing record is recorded before the stop, and one that the settle runs before the runtime's quit handler.

## 2. Events

- [x] 2.1 Create `crates/gui/src/events.rs`: `TARGET = "gui::event"`, one function per event from the spec's table, typed enums for every closed value, and `format_list`/`formats_of` (D4). Verify with unit tests for `format_list` (`Holiday.JPG, scan.tiff, IMG_2.jpg` -> `jpg,tiff`), for `SettingKey` excluding analytics, and a test that the events and fields shared with `cli/src/events.rs` use the same names.
- [x] 2.2 Send `app_ready` once on setup success, with processor, language, background, autopilot, `window_width` and `window_height`. Send `settings_saved` from the Save's diff (never naming analytics, nothing when nothing changed, nothing on a save that turns analytics off). Verify with gpui tests covering the spec's "becomes ready", "save that changes nothing" and "analytics and language" scenarios.
- [x] 2.3 Send `files_added` (`browse`, `empty`, `drop`) and `files_refused` from `images/opening.rs`. Verify with gpui tests that a mixed drop sends one of each with the right counts and formats, and no file name.
- [x] 2.4 Send `enhancement_added` (manual) and `enhancement_removed` from the enhancements menu and row, and `enhancement_added` (autopilot) plus `autopilot_run` from Autopilot's apply path, never from `analyse_for_export`. Verify with gpui tests for the spec's "three suggestions" and "export's own analysis" scenarios.
- [x] 2.5 Send `preview_mode_changed` from the drawer and `crop_applied` from the crop dialog (only when the framing changed, with `rotated`, `flipped`, `has_ratio`), and remove the two `gui-analytics port` notes there. Verify with gpui tests that applying an unchanged framing sends nothing.
- [x] 2.6 Send `export_started` and `export_finished` (`file_count`, `exported`, `completed`, `duration_ms`) from the export batch, including on abort. Verify with a gpui test for the spec's "aborted export" scenario.
- [x] 2.7 Send `tensorrt_prompt_answered` from `tensorrt.rs` and `update_opened` from the navbar, and remove the remaining `gui-analytics port` notes (`tensorrt.rs`, `settings/mod.rs`, `settings/dialog/mod.rs`). Verify with gpui tests for both events, and that `grep -rn "gui-analytics port" crates/gui/src` finds nothing.

## 3. Root spans

- [x] 3.1 Add the `gui::command` span helper: `info` spans under target `gui::command`, with `outcome`/`error` recorded at the end, running the future under the span across the tokio spawn (D5). Verify with a recorder test that an `opai::unit` span opened inside has the action's span as its parent, that a failure records `outcome=failed` and `error`, and that a stop records `stopped` with no `error`.
- [x] 3.2 Wrap every action that starts `opai` work: `open_images`, `describe_images`, `enhance`, `suggest`, `detect_faces`, `export`, `reveal_export`, `reveal_image`. Verify with a test listing these names, matching how `gui_tauri`'s `every_registered_command_opens_its_span` pinned them, and that no span carries a path field.

## 4. Verification

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test -p gui`, and verify all pass.
- [x] 4.2 With a dev build that names the collector: launch with analytics on, open, enhance, autopilot, crop, export, save settings, and quit. Then verify in Grafana (`service_name=opai`, `deployment_environment_name=development`, `app=gui`) that the session record, the `gui::event` records for each action, `gui::command` traces with `opai` units beneath, and the closing record all arrived. Then turn analytics off, save, act again, and verify that nothing more arrives. Record the platform tested in design.md.
