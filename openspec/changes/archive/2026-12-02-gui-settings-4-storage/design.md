## Context

See proposal.md (Why) for the motivation, and the `gui-settings` delta spec for the required behaviour. This section
covers only what shapes the approach.

- **The dialog today** (`crates/gui/src/settings/`).
  - `SettingsDialog` holds the draft (`Settings`, `Copy`), the current `PageId` and `ExportControls`, the input states
    that outlive a render.
  - `pages::PAGES` is the one table the nav, the header and Reset read. `Field` lists every drafted preference, and a
    test checks each is on exactly one page.
  - `render` matches on `PageId` for the body and wraps it in one scrolling pane (`settings-pane`, `p-6 gap-5`).
  - `save` flushes the export boxes, then `settings::update(merge(..))`. `cancel` emits `Closed`.
  - `dialog::overlay` is what the shell draws last while the dialog is up: `modal::surface` on `modal::overlay` (Kit's
    base `Dialog`, controlled, focus-trapping), with Escape routed to `cancel`.
- **`opai` already does the work** (`storage-1-opai`, archived). All are async methods on `Opai` that do their I/O on
  blocking threads:
  - `cache_usage() -> CacheUsage { mode, bytes: Option<u64> }`;
  - `clear_cache()`;
  - `installed_models() -> Vec<InstalledModel>`, in catalogue order;
  - `delete_model(ModelRef) -> Deleted`, which can fail with `InUse`, `NotInstalled` or `Io`;
  - `sweep_models(max_age) -> Swept`.

  `Opai` is cheap to clone (an `Arc`). The GUI keeps it in the `setup::Ready` global, and the dialog opens only once
  setup has finished.
- **Reaching `opai` from GPUI.** `runtime::handle(cx)` gives the tokio handle. The established pattern is
  `handle.spawn(fut)`, with the `JoinHandle` awaited from a `cx.spawn` task that updates the view through a weak
  handle. GPUI's thread never blocks.
- **The design.** Screen 17e (Storage) and screen 17f (the delete confirmation) are in the Claude Design artifact
  "Open Photo AI", `project/Main.dc.html`. `gui_tauri` has neither, so the artifact is the only reference. Measurements
  below are taken from it.
- **Failure notices.** `general.rs` has a private `notify_failure` (Kit `Notification`, danger-tinted) used by Show
  logs.

## Goals / Non-Goals

**Goals:**

- Draw 17e and 17f to the design, on the same building blocks as slices 1 to 3.
- Keep the two actions (Free cache, Delete model) out of the draft, and the two preferences in it.
- Measure disk only when the user looks at the Storage page, never on the GPUI thread.
- Run the sweep exactly once per launch, after setup, from the saved preferences.

**Non-Goals:**

- Anything `opai` decides: what counts as in use, what is old enough, how sizes are measured.
- Refreshing the list live while the page is open, for example as a run installs a model. The page reads the disk
  when it is shown and after each action.
- Reporting the sweep's result in the UI. It is logged only.
- Localised number formatting for sizes. The design's `1.8 GB` is drawn with a `.` in every language.

## Decisions

### D1. Two drafted preferences, one new page row

- `Settings` gains two fields, serialized by their field names like the rest:
  - `auto_delete: bool`, default `true`;
  - `auto_delete_days: u16`, default `30`.
- Both use `deserialize_with` lenient readers in a new `settings/storage.rs`:
  - a non-bool `auto_delete` reads as `true`;
  - a `auto_delete_days` that is not a number, or is outside `1..=365` after rounding, reads as `30`;
  - each logs a warning and costs the file nothing else, as `lenient_qualities` does.
- `pages.rs`:
  - `PageId::Storage`;
  - `Field::AutoDelete` and `Field::AutoDeleteDays`, each with its `copy` arm, so `Field::ALL` grows to nine;
  - the fifth `PAGES` row, with `icon::HARD_DRIVE`, `settings.pages.storage.*` and both fields.

  Reset, `merge` and the "every field on one page" test then cover them with no new mechanism.
- The Save comment's `settings_saved { changed }` list gains `autoDelete` and `autoDeleteDays`, for the
  `gui-analytics` port.

*Alternative considered:* one `Option<u16>` field, where `None` means off. The design keeps the number visible, and
keeps it, while the switch is off. Turning the switch back on must bring the old number back, so the two are separate.

### D2. `StoragePage`: the page's runtime state, owned by the dialog

The state that is not a preference lives in a new struct beside `ExportControls`, owned by `SettingsDialog` and
dropped with it:

```rust
pub struct StoragePage {
    measured: Measure,                 // NotYet | Loading | Ready { cache: CacheUsage, models: Vec<InstalledModel> } | Unavailable
    generation: u64,                   // bumped per load; a result from an older load is ignored
    freeing: bool,                     // Free cache in flight
    freed: bool,                       // "Cache is empty" until the dialog is reopened
    asking: Option<InstalledModel>,    // the confirmation is up for this model (17f)
    deleting: Option<ModelRef>,        // a delete in flight; its trash button is disabled
    days: Entity<InputState>,          // the auto-delete box, committed like the Export boxes (D6)
}
```

- **When it measures.** The first time the Storage page is shown in a dialog, and again after every action. The
  measure is never taken when the dialog opens, because walking several GB of models is wasted work for a user
  changing the language. Reopening the dialog creates a new `StoragePage`, so the figures are fresh each time.
- **How.** `load` clones `Opai` from the `Ready` global, then spawns
  `async { (opai.cache_usage().await, opai.installed_models().await) }` on the runtime handle. A `cx.spawn` awaits it
  and writes `Ready { .. }` through the dialog's weak handle, if `generation` still matches.
  - No `Ready` global or no runtime gives `Unavailable`: sizes read as a dash, the list is empty, and Free cache is
    disabled.
  - A listing error gives the same `Unavailable`, plus a failure notice.
- **While `Loading`:** the sizes read as a dash, the list is empty and Free cache is disabled. A measure of a few
  hundred folders is quick enough that no spinner is drawn. Only the first measure shows `Loading`: a re-measure after
  an action keeps the figures already drawn until the new ones arrive, so the list does not empty and refill under
  the pointer.

*Why the dialog owns it, not a global.* Nothing outside the dialog reads it, and its lifetime is the dialog's: a fresh
dialog must measure afresh. A global would need invalidating instead.

### D3. Presentation helpers, pure and tested (`settings/storage.rs`)

- `format_bytes(bytes) -> String`, the design's `fmtMB` over binary megabytes (MiB):
  - under 1000 MiB: `"{n} MB"`, rounded;
  - from 1000 MiB: `"{x:.1} GB"`, MiB / 1024.

  The design labels binary units "MB" and "GB", and this matches it.
- `days_since(last_used, now) -> Option<u64>`: whole 24-hour periods, floored. A time later than now reads as 0.
  `None` stays `None`.
- `last_used_label(days)`:
  - 0 gives `settings.storage.today`;
  - 1 gives `settings.storage.yesterday`;
  - anything more gives `t_plural("settings.storage.daysAgo", n)`;
  - `None` gives "—".

  The confirmation lowercases nothing itself. It has its own whole forms per locale, `dialogs.deleteModel.usedToday`,
  `usedYesterday` and `usedDaysAgo_*` ("Used 3 days ago"), since wrapping the table's capitalised label in one
  `"Used %{when}"` would read "Used Today". An entry with no recorded use leaves that segment out.
- `is_stale(last_used, now, draft)`: true when `draft.auto_delete` is on and the model has gone unused for longer than
  `sweep_age(draft)`. It compares the exact elapsed time, as `opai`'s sweep does (`last_used < now - max_age`), not
  the whole days the table shows, so a model 30 days and an hour old is amber at 30 days: the sweep would take it,
  although its label still reads "30 days ago". A model with no recorded use is never stale. It reads the draft, so the
  amber hint follows the switch and the box before Save.
- `is_default(model, draft)`: true when `enhancements::resolved(&draft.models, model.family)` names `model.codename`.
  Detection has no resolved choice and gets no badge.
- `family_label(family)`: the existing `enhancements.<family>.name` strings, plus a new
  `settings.storage.faceDetection` for New York.

### D4. The page layout fills the pane instead of scrolling it

In the design, the models card is `flex: 1; min-height: 0` and only its list scrolls. A flex-filling child inside the
pane's `overflow_y_scroll` would get no bounded height. So for `PageId::Storage`, `render` builds the pane as a plain
column (`flex-1 min-h-0 p-6 gap-5`, same header) with no scroll handle. The body is then:

- **Cache card.** `rows::card` styling, `px-4 py-3.5`, `justify-between gap-6`.
  - Left: the label "Image cache" with the size beside it in `13px` mono `muted_foreground`, and the 12px
    description.
  - Right: a 120×34 outlined `ui::Button` (`Outline` variant, `13px`). It reads "Free cache", or "Cache is empty" in
    dimmed text and disabled after a free. It is also disabled while `freeing`, `Loading` or `Unavailable`.
- **Models card.** `flex-1 min-h-0 rounded-lg border overflow-hidden`, a column:
  1. Header: "Models" with the total size and count, using `t_plural("settings.storage.modelsTotal", n, size)`, and
     the 12px description. `px-4 py-3.5`, bottom border.
  2. The auto-delete row: `px-4 py-2.5`, bottom border.
     - On the left, "Delete models not used for", the 56×30 days box, then "days". The label is drawn as
       `settings.storage.autoDelete.before` and `.after` around the box, so each language can place the number.
     - On the right, a `ui::Switch`.
     - The text is `foreground` while on and dimmed `#8b8b95` (`muted_foreground`) while off, and the box is disabled
       while off.
  3. Column header: a grid `1fr 128px 72px 88px 28px`, `gap-3`, `h-8`, `pl-4 pr-2.5`, `12px` medium, dimmed,
     bottom border. Size is right-aligned.
  4. The list: `flex-1 min-h-0`, scrolling vertically with Kit's base `Scrollbar`. Each row is the same grid at
     `h-10` with a bottom border:
     - the label, plus a Default pill (`h-[18px] px-1.5 rounded-full 11px`, `muted` background);
     - the family label;
     - the size, 12px mono, right-aligned;
     - the last use, amber (`#fbbf24`, a new `AppTheme` token `warning_text`) when stale;
     - a 28×28 ghost trash button (`trash-2`, 15px, hover `red/14%` background with `#f87171`), whose accessibility
       label is "Delete model".

     The row being asked about has a `red/8%` background and its trash button keeps the hover colours, as 17f draws
     it.

The colours without a token (`#8b8b95`, `#fbbf24`, `#f87171`, `#dc2626`) follow how earlier slices handled them: an
existing token where one matches, otherwise a named constant or `AppTheme` field with a comment naming the design
value.

### D5. The confirmation (17f) is a second overlay, drawn by `dialog::overlay` above the settings card

- `dialog::overlay` draws the settings overlay as today. While `StoragePage::asking` is `Some`, it draws a second
  `modal::overlay("delete-model", ..)` after it, with its own focus handle (owned by `StoragePage`) and
  `Dismiss::Escape(cancel_ask)`. The newest dialog holds focus, so Escape and Tab reach only the confirmation, and its
  backdrop occludes the settings card. Closing it hands focus back to the dialog's `focus` handle.
- Card: `modal::surface("delete-model", px(440.0))`, with no title bar.
  - Top block, `p-6 pb-5 gap-4`:
    - a 40×40 `rounded-[10px]` icon well, `red/12%` with a `red/28%` border, holding the 20px `trash-2` in
      `#f87171`;
    - the title, 16px semibold: `dialogs.deleteModel.title` ("Delete %{model}?");
    - the 13px body: `dialogs.deleteModel.body`, with the freed size.
  - Summary strip, `mx-6 px-3 py-2.5 rounded-lg`, a `background` well with a border: the name and Default pill, the
    family, the size and "Used …".
  - For a default model, the 12px amber line `dialogs.deleteModel.defaultWarning` with `%{enhancement}`.
  - Footer, `mt-5 px-4 py-3`, top border, `justify-end gap-3`: Cancel (`Secondary`) and **Delete model**, a new
    `ButtonVariant::Destructive` with background `#dc2626` (theme `danger`, if it matches) and white text.
- Backdrop: the design draws `black/55` here against `black/50` for Settings. `modal::overlay`'s backdrop is used
  as is, and stacking it over the first gives a darker layer, which is close to the design's intent. No new backdrop
  parameter is added.

*Fallback, if Kit's base `Dialog` cannot stack.* If it does not hand focus to the newer dialog, or the first still
takes Escape, then the confirmation is drawn inside the settings overlay instead: an absolutely positioned layer over
the whole window, holding its own occluding backdrop, with a `track_focus` handle that is focused while it is up and
an `on_key_down(Escape)` that stops propagation. Task 3.3 checks the stacking first.

*Alternative rejected:* letting the shell (`app::Modal`) own the confirmation. The shell's rule chooses one modal at a
time from application state, but this one belongs to the dialog's own state, and closing the dialog must close it too.

### D6. Actions: not drafts, at once, then re-measure

- **Free cache.**
  1. Set `freeing`.
  2. Spawn `opai.clear_cache()`.
  3. On `Ok`, spawn `cache_usage()`, store it, and set `freed`.
  4. On `Err`, show the notice `settings.storage.freeFailed` and keep the old size.
  5. Clear `freeing`.
- **Delete.**
  1. The trash button sets `asking`.
  2. Cancel or Escape clears it.
  3. **Delete model** moves the model from `asking` to `deleting`, closes the confirmation and spawns
     `opai.delete_model(model.model())`. Then:
     - `Ok`: re-measure (D2).
     - `Err(InUse)`: the notice `settings.storage.inUse` ("%{model} is being used by an enhancement. Try again when it
       finishes."). No re-measure, since nothing changed.
     - `Err(NotInstalled)`: re-measure, silently. It was already gone.
     - any other `Err`: the notice `settings.storage.deleteFailed`, then re-measure, since part of it may be gone.
  4. Clear `deleting`.

  Only one delete runs at a time. Every trash button is disabled while `deleting` is set, which keeps the state to
  one `Option`.
- **The dialog closed mid-action.** The tokio task runs to completion: `opai`'s delete is atomic with respect to runs,
  and a half-finished clear is `memo`'s concern. The GPUI task finds the dialog gone and does nothing, so no notice is
  shown. `opai` logs the outcome either way.
- **Draft.** Neither action touches `draft`. `save` and `cancel` do not look at `StoragePage`. Reset (`Field`s only)
  cannot reach it.

### D7. The days box reuses the Export commit rule

- `ExportControls` already implements "commit on Enter or blur, round and clamp, revert empty or non-numeric text".
  Its parser, `parse_quality(text, QualityRange)`, becomes a thin wrapper over a shared
  `parse_clamped(text, min, max) -> Option<f64>` in `rows.rs`. `parse_days(text) -> Option<u16>` uses it with
  `1..=365`.
- `StoragePage::days` follows the same lifecycle as one Export box:
  - `sync` from the draft while not focused;
  - commit on `PressEnter` or `Blur`;
  - `flush` from `show`, `reset` and `save`, so a typed-but-uncommitted value is saved, as Export's is.
- **Disabled box.** `ui::Input` gains `.disabled(bool)`. While disabled, it does not take focus and draws the text and
  border dimmed (`opacity-50`, shadcn's `disabled:` look). This is unverified: it uses Kit's input disabled state if
  `gpui_kit::component::input` has one. If not, the wrapper skips `track_focus` and sets the colours itself. Task 3.1
  checks this first.

### D8. The sweep: once, after setup, from the saved preferences

- `settings::storage::sweep_age(&Settings) -> Option<Duration>` is pure: `None` when `auto_delete` is off, otherwise
  `auto_delete_days × 86 400 s`.
- `Setup::finish`, on `Ok(ready)`, after `cx.set_global(ready)`, calls `settings::storage::sweep_after_setup(cx)`.
  That reads `settings::get(cx)` and `sweep_age`. When `Some`, it spawns `opai.sweep_models(age)` on the runtime and
  drops the `JoinHandle`: nothing in the UI waits on it. Then:
  - an `info` log sums up what was deleted (models and bytes);
  - a `warn` is logged per skip;
  - an `Err` is logged as `warn`.
- **Once.** `Setup::start` refuses to begin after a success, so `finish(Ok)` runs at most once per process. A retry
  after a failure reaches it only on the success. No extra guard is added.
- **Ownership and concurrency.** The GUI holds no session and no lock. `opai`'s reservation gate (`storage-1-opai`
  D5) skips models a run is holding and makes a run that asks for a model mid-delete wait and reinstall it. So the
  sweep can run while the user opens images or starts a run, with no ordering against the TensorRT question or
  anything else. The sweep never touches the run cache.
- A model with no recorded use gets a record dated now from `opai` and is kept, as the `model-storage` spec states,
  so the first launch after this release deletes nothing that predates recording.

*Alternative rejected:* also sweeping on Save when the preference changed. It was decided when this slice was
proposed that a saved change applies from the next launch, which keeps deletion to one predictable moment.

### D9. Notices are shared

`general.rs`'s `notify_failure` moves to `settings/rows.rs` as `notify_failure(selector, message, window, cx)`, so
Show logs and Storage's three failures draw one way. Show logs keeps its `show-logs-failed-notice` selector.

### D10. Division of work, `rust-sak`, crates

- **`opai`:** nothing. Every operation the page performs is an existing public method, and every rule (in use, age,
  grouping, sizes) is decided there.
- **`gui`:**
  - `settings/storage.rs`, holding the preferences, helpers, `StoragePage`, the body and the confirmation;
  - edits to `pages.rs`, `dialog.rs`, `mod.rs`, `rows.rs` and `general.rs`;
  - `setup/mod.rs`, for the sweep call;
  - `ui/input.rs` (disabled) and `ui/button.rs` (`Destructive`);
  - `assets.rs` and two icons;
  - the fourteen locale files.
- **`cli`:** nothing. It never sweeps, and it records use through `opai` already.
- **`rust-sak`:** no feature is used directly. `opai` uses `memo` (`clear`, 26.12.0) and `fs` underneath. Nothing is
  missing.
- **New crates:** none.

## Slices

The `gui-settings` series ports the Settings dialog. Screens 17 to 17d already exist in `gui_tauri`. Screens 17e
(Storage) and 17f (the delete confirmation) are new.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-settings-1-frame` | The dialog (dismissible modal, nav, scrolling pane, footer); the draft with Save, Cancel and per-page Reset; the page table; General: language select with stored language at startup, analytics switch, background radio tiles, Show logs; the particle field on the canvas and in the tile; `ui::Select`, `ui::RadioGroup`; i18n | `gui-images` series (done) | done |
| 2 | `gui-settings-2-processing` | Performance (17b): processor cards built from the providers setup reported, Auto recommended, an unoffered provider shown as Auto, an unknown one read leniently. Enhancements (17c): per-enhancement default model and precision from the `opai` catalogue, and the Autopilot exclusions in `gui-settings.json`. `ui::Select` separators and size; `ui::RadioGroup` cards | 1 | done |
| 3 | `gui-settings-3-export` | Export (17d): one row per format `opai` publishes a quality range for, each a slider and a typed box with commit-on-blur clamping; per-format record in `gui-settings.json`, read leniently, defaults from `opai`; `ui::Slider` track colour and focus; `ui::Input` | 1 | done |
| 4 | `storage-1-opai` | In `opai`: run-cache size and clear (with `rust-sak` `Memo::clear`, 26.12.0); installed models grouped by catalogue model with sizes; a last-used record written by every session acquisition, from GUI or CLI; delete a model, refused while in use, idle sessions released first; the age-based sweep | none | done |
| 5 | `gui-settings-4-storage` | Storage (17e): image cache row with Free cache (no confirmation); models table with Default badge, size, last used (amber when the sweep would take it) and delete behind the 17f confirmation; auto-delete switch and days as drafted preferences (default on, 30 days); the sweep once after setup; the `gui-settings` delta that makes the pages five and exempts Storage's actions from the draft | 1, 4 | **current** |

Outside this series:

- the `gui-analytics` port, which sends `settings_saved` with the keys the Save comment lists;
- the ports of the enhancement run, the add menu and the Autopilot analysis, which read slice 2's preferences;
- the `gui-export` port, which reads slice 3's qualities.

## Validation

To be validated on macOS (Apple Silicon) only. Windows and Linux are built in CI and not run.

- **Execution providers:** not involved. The page lists and deletes compiled engines through `opai`, whose own tests
  cover every provider's folder shape. No GUI test runs a model.
- **Pure tests:**
  - `format_bytes`: 0, 512 MiB, 999 MiB, 1000 MiB → "1.0 GB", 1.8 GiB;
  - `days_since`: same day, 23 h, 25 h, a future time, `None`;
  - `last_used_label` for 0, 1, 2 and `None`, in English;
  - `is_stale` with the switch on and off, and at the boundary (exactly 30 days is not stale; 30 days and an hour is);
  - `is_default` follows a draft choice, and detection is never default;
  - `parse_days`: "42", "500" → 365, "0" → 1, "", "abc", "7.6" → 8;
  - the lenient readers: `"yes"`, `0`, `366`, `-1`, `null` each read as the default and keep the other fields;
  - a round trip;
  - `sweep_age`: off → `None`, 30 → 30 days.
- **`pages.rs` tests:** five pages in order; every field on one page; resetting Storage restores only the two fields;
  `merge` copies nine.
- **GPUI tests** (`dialog.rs`), with `StoragePage` fed a measured state through a test seam, so no `Opai` is needed:
  - the page draws the cache size, the total and the count, and one row per model in order, with the Default badge
    on the resolved model only;
  - a stale row is amber with the switch on and not with it off;
  - the trash button opens the confirmation, whose title names the model, and it shows the default warning for a
    default model only;
  - Escape in the confirmation closes only it, and the dialog stays open with its draft;
  - the days box commits "500" as 365, and is disabled while the switch is off;
  - Cancel after toggling the switch writes nothing, and Save writes both fields.
- **Not covered by automated tests:**
  - the real `opai` calls, whose behaviour is `storage-1-opai`'s tests;
  - the notices' wording on real failures.

  The apply phase checks these by hand in the running app on macOS: open Storage, free the cache, delete a model and
  confirm it is re-downloaded on its next use.

## Risks / Trade-offs

- [Kit's base `Dialog` may not stack two focus traps.] → Task 3.3 checks it before building on it. D5's fallback, a
  layer inside the settings overlay, keeps the same look.
- [The 14 locales get new, machine-written translations rather than copies from `gui_tauri`.] → No reference
  translation exists for a new screen. The strings are short and plain. The English is the design's own copy.
- [A sweep that runs as the user starts their first enhancement may delete, then reinstall, a model they are about
  to use.] → Only models unused for longer than the age qualify, so the user would be returning to an old model in the
  exact second after launch. `opai`'s gate makes that run wait and reinstall rather than fail.
- [Sizes use binary units labelled MB and GB, as the design does, while macOS's Finder uses decimal.] → The design
  already uses binary units. A user comparing with Finder sees about 5% less here.
- [The page does not refresh while open.] → It is re-measured after each action and on each opening, and runs that
  install models while Settings is open are rare.

## Migration Plan

- **No migration step.** A `gui-settings.json` without the two fields reads them as on and 30 days.
- The first launch after this release sweeps with those defaults. Because `storage-1-opai` dates unrecorded models at
  their first sweep, nothing is deleted until a model has gone 30 days unused after that launch.
- **Rollback:** revert the commit. An older build ignores the two unknown fields, as the settings reader does by
  design.
