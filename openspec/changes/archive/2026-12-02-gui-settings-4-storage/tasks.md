## 1. Stored preferences and the page table

- [x] 1.1 Add the two preferences, per D1 and D8, in a new `settings/storage.rs`.
  - `Settings` gains `auto_delete: bool` (default `true`) and `auto_delete_days: u16` (default `30`), each with a
    lenient `deserialize_with` reader:
    - a non-bool `auto_delete` reads as `true`;
    - a `auto_delete_days` that is not a number, or is outside `1..=365` after rounding, reads as `30`;
    - each logs a warning and keeps the file's other fields.
  - Update `Default` and the module doc's list of stored preferences.
  - Add `sweep_age(&Settings) -> Option<Duration>`.

  Verify with pure tests:
  - a round trip;
  - `"yes"`, `0`, `366`, `-1` and `null` each read as the default and keep `quality`, `models` and `tensorrt_asked`;
  - `29.6` reads as 30;
  - a file without either field reads as on and 30;
  - `sweep_age` is `None` when off, and 30 days when on at 30.
- [x] 1.2 Extend `pages.rs` and the assets, per D1.
  - Add `PageId::Storage`, plus `Field::AutoDelete` and `Field::AutoDeleteDays` with their `copy` arms, and grow
    `Field::ALL` to nine.
  - Add the fifth `PAGES` row with `icon::HARD_DRIVE`, `settings.pages.storage.*` and both fields.
  - Bundle Lucide `hard-drive.svg` and `trash-2.svg` under `assets/icons`, with constants in `assets.rs`.
  - Add `autoDelete` and `autoDeleteDays` to the Save comment's `changed` list.

  Verify with pure tests:
  - the table lists General, Performance, Enhancements, Export, Storage;
  - every field is on exactly one page;
  - resetting Storage restores only the two fields;
  - `merge` copies exactly nine fields;
  - `changed()` sets both, and every existing reset test still passes.

## 2. Presentation helpers

- [x] 2.1 Add the D3 helpers to `settings/storage.rs`: `format_bytes`, `days_since`, `last_used_label`, `is_stale`,
  `is_default` and `family_label`.

  Verify with pure tests:
  - `format_bytes` gives "0 MB", "512 MB", "999 MB", "1.0 GB" at 1000 MiB, and "1.8 GB";
  - `days_since` gives 0 for the same day and for 23 h, 1 for 25 h, 0 for a future time, and `None` for `None`;
  - `last_used_label` gives "Today", "Yesterday", "2 days ago" and "—" in English;
  - `is_stale`: 30 days and an hour against 30 is stale (as the sweep takes it), exactly 30 days is not, no recorded
    use is not, and nothing is stale with the switch off;
  - `is_default` follows a draft model choice, falls back to the catalogue default, and is never true for New York;
  - `family_label(Detection)` gives the face-detection string.
- [x] 2.2 Share the typed-number rule, per D7.
  - Add `parse_clamped(text, min, max)` to `rows.rs`.
  - Make `export::parse_quality` a wrapper over it.
  - Add `storage::parse_days`, over `1..=365`.

  Verify:
  - every existing `parse_quality` test passes unchanged;
  - `parse_days` gives 42 for "42", 365 for "500", 1 for "0", 8 for "7.6", and `None` for "" and "abc".

## 3. Controls

- [x] 3.1 Give `ui::Input` a `.disabled(bool)`, per D7.
  - First check whether `gpui_kit::component::input` has a disabled state, and use it if so. Otherwise skip
    `track_focus`, ignore input, and draw the text and border at 50% opacity.
  - Record which path was taken in the module doc.

  Verify with GPUI tests:
  - a disabled box does not take focus when clicked, and typing changes nothing;
  - an enabled box behaves as before, and the Export page's tests pass unchanged.
- [x] 3.2 Add `ButtonVariant::Destructive` (background `#dc2626`, or `danger` if it matches, with white text) and the
  amber `warning_text` (`#fbbf24`) to `AppTheme`, each with a comment naming the design value.

  Verify with a GPUI test that a Destructive button draws, and fires `on_click`, like a Primary one.
- [x] 3.3 Check that `ui::modal::overlay` stacks, per D5.
  - Draw a second dismissible overlay above the settings overlay in a GPUI test, then check that:
    - Escape reaches only the top one;
    - Tab stays inside it;
    - a press on its backdrop reaches nothing below.
  - If any of these fails, apply D5's fallback (a focused layer inside the settings overlay) and state in
    `storage.rs`'s module doc which one was used.

  Verify: the test above passes on whichever path is kept.

## 4. Page state and actions

- [x] 4.1 Add `StoragePage` (D2), owned by `SettingsDialog`.
  - It measures the first time the Storage page is shown, through `Ready` and `runtime::handle`, with the generation
    check.
  - No `Ready` global, no runtime or a listing error gives `Unavailable`.
  - Add the days `InputState` with `sync`, Enter/blur commit and `flush`, called from `show`, `reset` and `save` beside
    Export's.
  - Add a `#[cfg(test)]` seam that sets a measured state directly.

  Verify with GPUI tests:
  - showing General does not measure;
  - showing Storage moves the state to `Loading` (with no runtime in tests, then to `Unavailable`);
  - a typed "500" committed by Enter puts 365 in the draft;
  - Save with the box still being edited saves the typed value.
- [x] 4.2 Add the D6 actions to `StoragePage`.
  - Free cache: freeing, then re-measure and set `freed`, or a notice on failure.
  - Delete: ask, cancel, confirm, then delete with one at a time. Handle `InUse`, `NotInstalled` and other errors as
    D6 states.
  - Move `notify_failure` from `general.rs` to `rows.rs`, per D9, keeping Show logs' selector.

  Verify with GPUI tests through the seam:
  - asking sets `asking`, and cancel clears it with the draft unchanged;
  - confirming moves the model to `deleting` and disables every trash button;
  - Show logs' notice test passes unchanged.

## 5. GPUI views

- [x] 5.1 Draw the Storage page body (17e), per D4.
  - Use the non-scrolling pane for `PageId::Storage`.
  - The cache card: size and Free cache / "Cache is empty", disabled as D4 lists.
  - The models card, with:
    - its header (total and count);
    - the auto-delete row with the `before`/`after` label around the box, and the `ui::Switch`, all dimmed and
      disabled while off;
    - the column header;
    - the scrolling list of rows with the Default pill, the amber stale use, and the trash button with "Delete model"
      as its accessibility label.

  Verify with GPUI tests through the seam:
  - three models give three rows in catalogue order;
  - the total and the count read as expected;
  - only the resolved default has the pill;
  - a 45-day-old row is amber with the switch on at 30, and not with it off;
  - toggling the switch changes only the draft and disables the box;
  - the list scrolls while the cache card and the models header stay put;
  - the nav lists five pages.
- [x] 5.2 Draw the confirmation (17f), per D5, from `dialog::overlay` while `asking` is set.
  - The 440px card: the icon well, title and body; the summary strip (with "Used …" left out when no use is
    recorded); the amber default warning for a default model only; Cancel and the Destructive **Delete model**.
  - The asked-about row is tinted, and focus returns to the dialog when the confirmation closes.

  Verify with GPUI tests:
  - the trash button on Osaka opens a dialog titled "Delete Osaka?" with no default warning;
  - on Kyoto (the default), the warning names Upscale;
  - Escape closes only the confirmation, and the settings dialog and its draft remain;
  - Cancel changes nothing.

## 6. The sweep after setup

- [x] 6.1 Add `settings::storage::sweep_after_setup(cx)`, per D8, and call it from `Setup::finish` on success, after
  `set_global(ready)`.
  - It reads the saved settings and `sweep_age`, spawns `sweep_models` on the runtime, and logs the summary, the
    skips and any error.

  Verify with GPUI tests in `setup/`:
  - with auto-delete off, nothing is spawned (assert through a counter seam on the spawn);
  - with it on, a success spawns exactly one sweep;
  - a failure followed by a successful retry spawns exactly one.

## 7. i18n

- [x] 7.1 Add the strings to all fourteen `gui` locales, in English from the design and translated for the rest.
  `gui_tauri` has no Storage page to copy from.
  - `settings.pages.storage.{title,description}`.
  - `settings.storage`:
    - `cache.{title,description,free,empty}`;
    - `models.description` and `modelsTotal_{one,other}` (with `%{size}` and `%{count}`);
    - `autoDelete.{before,after,label}`;
    - `columns.{model,enhancement,size,lastUsed}`;
    - `default`, `today`, `yesterday` and `daysAgo_{one,other}`, plus each locale's other CLDR plural categories that
      `i18n::t_plural` resolves;
    - `models.title` ("Models", the models card's heading);
    - `faceDetection`, `deleteLabel`, `freeFailed`, `inUse`, `deleteFailed` and `listFailed` (D2's listing-error
      notice).
  - `dialogs.deleteModel.{title,body,usedToday,usedYesterday,usedDaysAgo_*,defaultWarning,confirm}`: the "Used …"
    segment as whole sentences per locale rather than one `used` string around the table's label, which would read
    "Used Today" without lowercasing (see D3).

  Verify:
  - the existing locale-parity test, or one added if none exists, finds every key in every locale;
  - a GPUI test of the page in German draws without a missing-key fallback.

## 8. Checks

- [x] 8.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
  Then check by hand in the running app on macOS:
  - open Storage and read the sizes;
  - Free cache;
  - delete a model through the confirmation, and see it download again on its next use;
  - set auto-delete to 1 day, save, relaunch, and see a model unused for more than a day swept, in the log.

  Verify: all three commands pass, and each manual check behaves as the spec's scenarios state.
