## Context

See proposal.md for why. This is what slice 1 left in place:

- **`settings/mod.rs`** stores `Settings`, which is `Copy`:
  - `autopilot`, `processor`, `preview_mode`, `language`, `background` and `analytics`;
  - flattened into `gui-settings.json` beside `tensorrt_asked`;
  - each surface field is read leniently with `deserialize_with`.

  `processor` is the exception. It is a plain `ExecutionProvider` field, so an unknown spelling fails the whole file
  and drops the TensorRT record with it.
- **`settings/pages.rs`** holds:
  - `PAGES`, with General only;
  - `PageId { General, #[cfg(test)] Test }` and `TEST_PAGES`, so the tests can change page;
  - the `Field` enum with `reset` / `copy`;
  - `merge`, built from the table.
- **`settings/dialog.rs`** holds:
  - the `SettingsDialog` view, which owns `draft: Settings`;
  - a `match page.id` that picks the page body;
  - `App::open_settings`, which creates the dialog with `cx.new(SettingsDialog::new)`.

  The dialog can only open when setup is `Idle`, because `Modal::of` puts setup and the TensorRT question first. So
  `Setup::providers()` is always `Some` by the time the dialog opens.
- **`ui::Select<T>`** draws a 180x34 trigger and an item-aligned menu:
  - `menu_geometry` assumes every row is one `ITEM_HEIGHT`;
  - there are no separators;
  - there is no size override.
- **`ui::RadioGroup<T>`** draws a ring, a label and an optional tile above, in `columns` columns.
- **`opai`** publishes:
  - `catalogue()`: every family's variants, in chooser order, each with its `label` and `precisions`, also in
    chooser order;
  - `VariantEntry::published(family, codename)`;
  - `Family::APPLY_ORDER`, the seven enhancement families;
  - `SupportedProviders::supports`, from `rust-sak::ai`.

The behavioural reference is `gui_tauri`:

- `features/settings/PerformancePage.tsx`:
  - `PROCESSOR_LABELS`;
  - `offeredProcessors`;
  - `resolveProcessor`;
  - the card markup and badges.
- `features/settings/EnhancementsPage.tsx`:
  - the `COLUMNS` grid, `minmax(0,1fr) 180px 72px` with `gap-4 px-4`;
  - the 36px header and the 50px rows;
  - the select's separators.
- `lib/enhancements.ts`:
  - `ENHANCEMENTS`, with the icons and name keys;
  - `modelChoice`;
  - `qualityAt` / `TIERS`;
  - `modelLabel`;
  - `familiesWhere`.
- `stores/settings.ts`:
  - `PROCESSORS` order;
  - `repairModels`;
  - `repairExcluded`;
  - `autopilotExcluded`.

The design artifact's screens 17b and 17c agree with the reference on the layout. Where they differ, the reference
wins.

## Goals / Non-Goals

**Goals:**

- Two new pages, added through the slice 1 seam: a table row, a `Field` per preference and a page body. The frame,
  the nav and Reset are not changed.
- `Settings` stays `Copy`, so the draft, `merge` and `Field::copy` work unchanged.
- No model vocabulary of `gui`'s own. Every name, codename, precision and order comes from `opai::catalogue()`.
- Screens 17b and 17c match `gui_tauri` pixel for pixel.

**Non-Goals:**

- Consuming these preferences. Running on the chosen processor, building an added enhancement from its default model,
  and filtering Autopilot's families all belong to later ports.
- The Export page and its quality slider row.
- A migration of the Tauri app's `localStorage`. `gui` never read it, as slice 1 established.

## Decisions

### D1. The processor is read leniently, and offered and resolved where it is drawn

`processor` gets a `deserialize_with = "lenient_processor"`, like its siblings. Anything `ExecutionProvider` does not
deserialize reads as `Auto`, with a warning, and costs nothing else in the file.

Two pure functions in `settings/performance.rs` decide what the page offers and shows:

- **`offered(providers: Option<&SupportedProviders>) -> Vec<ExecutionProvider>`** walks a local
  `ORDER = [Auto, TensorRt, Cuda, CoreMl, WebGpu, Cpu]`. It always keeps `Auto` and `Cpu`, and keeps every other entry
  `providers.supports(..)` answers true for. The CPU is kept whatever the report says, because every automatic choice
  falls back to it. (`rust-sak` always reports it anyway.)
  - `None` offers Auto and CPU. That case cannot be reached today, but it is the honest fallback.
  - Walking `ORDER` rather than `ExecutionProvider::ALL` fixes the reference's presentation order without a sort.
  - A provider `rust-sak` adds later is not offered until it is named here. That is the reference's rule too.
- **`shown(stored, offered) -> ExecutionProvider`** returns `stored` if it is offered, and `Auto` otherwise.

The dialog takes the providers report when it is created. `SettingsDialog::new` gains a
`providers: Option<SupportedProviders>` argument (`Copy`), and `App::open_settings` passes `setup.providers()`. The
report does not change during a session, so a copy taken at open is never stale.

**Resolution is not a repair on read.** The draft keeps the stored value, and the page shows `shown(..)`. A user with
CUDA stored on a machine whose driver is gone sees Auto chosen. If they save without touching the page, CUDA is kept.
If they later reinstall the driver, CUDA comes back. This matches `gui_tauri`'s `resolveProcessor`. It is also the
only option, because `settings::init` runs before setup has a report to repair against.

The future run port must therefore read the processor through the same `shown(..)`, never through the raw field. The
doc comment on `Settings::processor` says so.

Choosing a card writes `draft.processor` to the chosen value.

*Alternative:* repair the stored processor when setup reports. This was refused. It writes the file on every launch
on such a machine, and it erases a choice the user made, because a driver that is missing today may be back tomorrow.

### D2. A model choice is a catalogue reference, so `Settings` stays `Copy`

```rust
pub struct ModelChoice { pub codename: &'static str, pub precision: Precision }   // Copy
pub struct ModelChoices([Option<ModelChoice>; 7]);                                // indexed by APPLY_ORDER position
```

`codename` is borrowed from the catalogue's own `VariantEntry`, so a `ModelChoice` cannot name something the
catalogue does not publish.

- **`None` means "never chosen"**, as `language: None` does in slice 1. Reset clears every family to `None`.
  `Settings::default` has every family `None`, and the field is omitted from the file while every entry is `None`.
- **On disk** it is a JSON object keyed by family, `{"denoise": "<codename>_<precision>"}`, with the reference's
  value spelling. Only `Some` entries are written.
- **On read**, done by `lenient_models`:
  - A value that is not an object reads as empty, with a warning.
  - An entry is kept only if all of these hold:
    - its key is an `APPLY_ORDER` family in `Family`'s serde spelling;
    - its value is a string;
    - splitting the string at the **last** `_` gives a codename that `VariantEntry::published(family, codename)` finds
      and a precision that is in that variant's `precisions`. Precision spellings contain no `_`, so the last
      underscore is always the boundary, whatever the codename holds.

    Any other entry is dropped with a warning, so it reads as the default.
  - This covers both "a model is no longer published" and "a precision is no longer published" in one place. It meets
    "a remembered value the application no longer offers reads as a supported value".

The functions in `settings/enhancements.rs`:

- `ModelChoices::get(family)` and `set(family, Option<ModelChoice>)`.
- `default_model(family) -> Option<ModelChoice>`: the family's first catalogue variant at its first precision.
  `None` only if the catalogue publishes nothing for the family.
- `resolved(choices, family) -> Option<ModelChoice>`: the stored choice, or `default_model`. The page draws this, and
  the add-enhancement port reads the same function.

*Alternatives:*

- **A `HashMap<Family, String>`, as the reference's `Partial<Record>`.** Refused. It makes `Settings` non-`Copy`,
  which costs `clone`s through the draft, `merge` and every `settings::get`. It also keeps strings the catalogue
  cannot honour, so every reader has to resolve them. Resolving once, on read, gives every later reader a value that
  is valid by construction. Neither front end can change the catalogue at run time, so checking against it on read is
  final.
- **Writing the resolved default rather than `None`.** Refused for the reason D1 of slice 1 gives for the language. It
  would freeze today's catalogue order into a preference the user never chose. Upscale's default (Tokyo, the first
  variant) is the reference's one recorded parity gap, and it stays one.

### D3. The Autopilot exclusions are a set of families stored as a list

`AutopilotExcluded` is a `Copy` bitset over `APPLY_ORDER` positions (a `u8`), with these methods:

- `contains(family)`;
- `set(family, excluded)`;
- `iter()`, which yields families in apply order.

- **On disk** it is `"autopilot_excluded": ["colorization", ...]`, always in apply order. So the file does not depend
  on the order the user clicked in, which matches `familiesWhere`. The field is omitted while the set is empty.
- **On read**, done by `lenient_excluded`:
  - A non-array reads as empty, with a warning.
  - An entry is dropped if it is not a string naming an `APPLY_ORDER` family. That covers `"detection"`, an unknown
    family and junk.
  - Duplicates collapse.

It stores exclusions rather than an allow-list because "never chosen means all allowed" and "a family added later
starts allowed" both hold with no repair step. An allow-list could not tell a family the user switched off from one
the file has never heard of. This is the reference's `autopilotExcluded` reasoning, which the spec requirement
restates.

The sidebar's global Autopilot switch (`autopilot: bool`) is a different preference and stays off the surface, as in
slice 1.

### D4. Two pages and three fields join the slice 1 seam

`pages.rs` changes as follows:

- `PageId` gains `Performance` and `Enhancements`.
- `PageId::Test` and `TEST_PAGES` are removed. The tests that move between pages now use General and Performance, and
  `SettingsDialog::with_pages` goes with them.
- `PAGES` becomes:
  - General: `[Language, Background, Analytics]`
  - Performance (`icon::CPU`): `[Processor]`
  - Enhancements (`icon::SPARKLES`): `[Models, AutopilotExcluded]`
- `Field` gains `Processor`, `Models` and `AutopilotExcluded`, with `copy` arms. `Field::ALL` grows to six, and the
  existing "every field is on exactly one page" test covers them.

`merge` is built from the table, so Save copies the new fields and still leaves `autopilot`, `preview_mode` and
`tensorrt_asked` alone.

The dialog's `match page.id` gains `performance::body(..)` and `enhancements::body(..)`. Both have the same signature
as `general::body`: the draft, the weak dialog, and the `App` context. Performance also takes the providers the dialog
holds.

Reset then behaves as follows:

- On Performance, the processor goes back to `Auto`. The TensorRT record stays, because `Field` cannot reach
  `Stored`. This meets the "Resetting the Performance page after answering" scenario.
- On Enhancements, every model choice goes to `None` and the exclusions to empty.

### D5. The Performance page: `ui::RadioGroup` gains a card layout

The reference draws each card as a `<label>` that wraps the radio:

- `flex items-start gap-3 rounded-lg border px-4 py-3.5`;
- chosen: `border-primary bg-primary/6`; otherwise `border-border`;
- a `gap-2.5` column of cards.

Inside each card:

- the radio, `mt-0.5`;
- the name at 14px, with an optional pill badge after it;
- the description at 12px `foreground-dim`, `leading-[1.55]`.

The badges are `h-5 px-1.75 rounded-full text-[11px] font-medium`:

- Recommended: `#7cc7ff` on `primary/14`;
- Experimental: `warning` on `warning/14`.

`ui::RadioGroup` gains a `card` layout rather than a second widget. It keeps the base `RadioGroup` / `Radio` roles,
the arrow-key movement and the focus ring it already has, and changes only the layout:

- `RadioOption` gains `description: Option<SharedString>` and `badge: Option<AnyElement>`;
- `RadioGroup::cards()` lays out the options as above;
- the whole card is a hit target, as the tile already is;
- each radio is named by its name alone, as the reference's `aria-labelledby` does. The description is not part of
  the name.

The group's accessible label is `settings.performance.aiProcessor.title`, because the page has no row label to borrow.

The names are product names and are not translated: Auto is `settings.performance.aiProcessor.auto`, and the others
are `TensorRT`, `CUDA`, `CoreML`, `WebGPU` and `CPU`, as in `PROCESSOR_LABELS`. The descriptions are
`settings.performance.processor.<id>.description`, with the reference's lowercase ids.

`#7cc7ff` has no theme token, as the reference notes. It becomes a named constant in `performance.rs`. `warning` and
`primary` come from the theme.

*Kit:* the styled `component::Radio` was ruled out in slice 1, and nothing about the card changes that. The base
primitives keep the roles and keyboard. No raw GPUI is needed.

### D6. The Enhancements page: one card, one grid row per family

The page body is one `rows::card` holding:

- **A header row**: 36px high, 12px `font-medium` `foreground-dim`. It holds "Enhancement", "Default model" and
  "Autopilot", the last aligned right.
- **One 50px row per `Family::APPLY_ORDER` entry.** Each row has:
  - a 16px icon in `muted-foreground` and the name at 14px, truncated;
  - the select;
  - the switch, aligned right.

GPUI has no CSS grid template with `minmax`. The columns are a flex row with `gap_4` and `px_4`: the name column is
`flex_1 min_w_0`, the select column is a fixed 180px, and the switch column is a fixed 72px. That gives the same
geometry. One `columns()` helper is shared by the header and every row, so the two stay aligned, which is the
reference's `COLUMNS` reasoning.

**Icons and names.** A local `ENHANCEMENTS` table maps each family to its icon asset and name key, in the reference's
pairing:

| Family | Lucide icon |
|---|---|
| Denoise | `waves` |
| Face Recovery | `scan-face` |
| Colorization | `paintbrush` |
| Light Adjustment | `sun` |
| Color Balance | `palette` |
| Sharpen | `triangle` |
| Upscale | `maximize-2` |

Each name key is `enhancements.<camelCase>.name`. A test asserts that the table covers `APPLY_ORDER` exactly, which
is the reference's `_EveryOperationIsOffered`. The table is the one the sidebar's add menu will reuse.

**The select.**

- **Items.** Built by `model_options(family) -> Vec<ModelOption>` from the catalogue entry. There is one option per
  variant per precision, in catalogue order, each carrying:
  - `choice: ModelChoice`;
  - `label`;
  - `first`, true for a variant's first precision.
- **Labels.** `models.label` with `%{model}` and `%{quality}`. The quality is chosen by position:
  - index 0 is `models.quality.hd`;
  - index 1 is `models.quality.md` ("SD");
  - any later index is the precision's serde spelling.

  A variant published at one precision is labelled with its catalogue name alone. This reproduces the reference's
  `qualityAt` exactly, including Osaka's `[Fp16, Int8]`, which reads HD / SD.
- **Selection.** The selected value is `resolved(draft.models, family)`.
- **Editing.** Choosing an item writes `Some(choice)` into the draft. Choosing the default explicitly stores it. That
  matches the reference, which stores whatever the user picked.
- **Separators.** A separator goes before each `first` option except the first one.
- **Accessible label.** The enhancement's name.
- **Size.** 32px high, filling its 180px column (`h-8 w-full`).

**`ui::Select` extensions.**

- `SelectItem` gains `separator_before: bool`. A separator is the reference's `SelectSeparator`: `-mx-1 my-1 h-px
  bg-border`, which is 9px of vertical space.
- `menu_geometry` takes the item rows' offsets rather than `ITEM_HEIGHT * index`. That keeps the item-aligned
  placement exact when separators are present. Its existing tests are extended with a separator case.
- `Select::size(Size<Pixels>)` overrides the 180x34 default, for the trigger only. The menu keeps its item metrics.
- Keyboard highlight skips separators, which are not items.

**The switch.**

- It is `ui::Switch` with the settings page's fills, `input` off and the `foreground` thumb. Slice 1's
  `analytics_row` already pins these fills, so they are factored into a `rows::switch(id)` helper both pages use.
- It is checked while the family is not in `draft.autopilot_excluded`, and toggling it flips membership.
- Its label is `settings.enhancements.autopilotLabel` with `%{name}`, so the seven switches can be told apart.

### D7. Where the work divides

Everything is in `gui`.

- **`opai`** already publishes what is needed: the catalogue, `VariantEntry::published`, `APPLY_ORDER`, and the
  providers report through `rust-sak::ai`. No new `opai` API is needed.
  - The default rule ("first variant, first precision") is a one-line read of that catalogue.
  - The CLI pins the same rule for its own defaults in `cli/src/autopilot.rs`'s
    `every_default_is_the_catalogues_first_variant`.
- **`gui`** adds three kinds of code:
  - storage: the file's spelling of a model choice and of the exclusions;
  - presentation: tiers, labels, card order, badges and icons;
  - the dialog wiring.

  The CLI stores no preference and draws no chooser, so none of this belongs in `opai`.
- **`rust-sak`:** no new feature. `ExecutionProvider` and `Supported` are `rust-sak::ai`'s. The settings write
  already uses `rust-sak::fs`.
- **New crates:** none.

### D8. Deferred analytics events

`gui_tauri` sends one event on Save, `settings_saved { changed }` (`features/settings/useSettingsDialog.ts`).
`changed` lists the preference keys that changed, and never includes `analytics` (`lib/events.ts`'s `SettingKey`).
This slice adds three keys that list may name: `processor`, `models` and `autopilotExcluded`.

Slice 1's Save comment names per-field events, such as `language_changed`, that the reference does not send. This
slice corrects that comment to name `settings_saved` and its `changed` list, which now covers the six surface
fields. The `gui-analytics` port implements the event from the comment.

## Slices

The `gui-settings` series ports the Settings dialog. Screens 17 to 17d already exist in `gui_tauri`. Screen 17e
(Storage) is new.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-settings-1-frame` | The dialog (dismissible modal, nav, scrolling pane, footer); the draft with Save, Cancel and per-page Reset; the page table; General: language select with stored language at startup, analytics switch, background radio tiles, Show logs; the particle field on the canvas and in the tile; `ui::Select`, `ui::RadioGroup`; i18n | `gui-images` series (done) | done |
| 2 | `gui-settings-2-processing` | Performance (screen 17b): processor cards built from the providers setup reported, Auto recommended, an unoffered provider shown as Auto, an unknown one read leniently. Enhancements (17c): per-enhancement default model and precision from the `opai` catalogue, and the Autopilot exclusions in `gui-settings.json`. `ui::Select` separators and size; `ui::RadioGroup` cards | 1 | **current** |
| 3 | `gui-settings-3-export` | Export (17d): per-format quality sliders with typed entry, bounds and lenient read (AVIF 60, HEIC 60, JPEG 90, WEBP 75) | 1 | pending |
| 4 | `storage-1-opai` | In `opai`: run-cache size and clear; installed models grouped by model name (every artifact and its compiled engines) with sizes; a last-used record written by every run, from GUI or CLI; delete a model, refused while it is leased or loaded; the auto-delete sweep run once after setup, skipping models in use | none | pending |
| 5 | `gui-settings-4-storage` | Storage (17e): image cache row with Free cache; models table with Default badge, size, last used and delete, which happen at once with a confirmation; auto-delete switch and days as drafted preferences (default on, 30 days); the `gui-settings` delta that makes the pages five and exempts Storage's actions from the draft | 1, 4 | pending |

Outside this series:

- the `gui-analytics` port;
- the ports of the enhancement run, the add menu and the Autopilot analysis. These read `shown(..)`, `resolved(..)`
  and `autopilot_excluded` from this slice.

## Validation

This slice is verified on macOS (Apple Silicon) only. No execution provider is exercised, because nothing runs a
model.

**Pure tests:**

- **The processor.**
  - Unknown, wrongly typed and missing values read as `Auto`, and leave `autopilot`, `preview_mode`, `language`,
    `background`, `analytics` and `tensorrt_asked` as written.
  - Every `ExecutionProvider` round-trips in its stable spelling.
- **`offered`.**
  - An RTX report gives Auto, TensorRT, CUDA, CPU.
  - A Mac report gives Auto, CoreML, CPU, plus WebGPU when the report names it.
  - A CPU-only report gives Auto, CPU.
  - `None` gives Auto, CPU.
- **`shown`.** CUDA on a CPU-only report shows Auto. CUDA on an RTX report shows CUDA.
- **The model choices.**
  - A round trip writes `"<codename>_<precision>"` for `Some` entries only, and omits the field while everything is
    `None`.
  - These each drop the entry and keep the rest of the file:
    - an unknown codename;
    - a known codename with an unpublished precision;
    - a codename from another family;
    - the `detection` key;
    - a non-string value;
    - a non-object value.
- **`default_model` and `resolved`.**
  - Every `APPLY_ORDER` family has a default, which is its first catalogue variant at its first precision.
  - A stored choice wins over the default.
- **`model_options`.**
  - Tier labels by position, and no tier for a single-precision variant.
  - Osaka reads HD / SD.
  - `first` marks each variant's first precision.
- **The exclusions.**
  - A round trip writes apply order whatever order they were set in.
  - A non-array, `detection`, unknown entries and duplicates are repaired.
  - A missing field means all allowed.
- **The page table.**
  - Every `Field` is on exactly one page.
  - Resetting Performance and resetting Enhancements each touch only their own fields.
  - `merge` copies the six surface fields and nothing else.
- **The enhancements table** covers `APPLY_ORDER` exactly.
- **`menu_geometry`** with separators.

**GPUI tests:**

- **The nav** lists General, Performance and Enhancements, and choosing one shows its header.
- **A page change keeps the draft**, now exercised on the real pages.
- **The Performance page:**
  - an RTX report draws four cards, and a CPU-only report draws two;
  - Auto carries Recommended;
  - a press anywhere on a card chooses it;
  - with CUDA stored and a CPU-only report, Auto is shown chosen;
  - after answering No to the TensorRT question, CUDA is shown chosen.
- **The Enhancements page:**
  - seven rows in apply order;
  - each select shows the resolved default, and lists every variant at every precision with separators between
    variants;
  - choosing an item and toggling a switch change only the draft.
- **Cancel and Save:**
  - Cancel after changing the processor, a model and an exclusion leaves `settings::get` and the file unchanged;
  - Save writes all three;
  - Reset on Enhancements, then Save, writes neither `models` nor `autopilot_excluded`.

**By hand:** screens 17b and 17c are screenshotted against `gui_tauri` and the design artifact, including the select
menu with separators open.

Windows and Linux are built in CI only. The TensorRT, CUDA and WebGPU cards are covered by the pure and GPUI tests
with synthetic reports. They are not seen on a real NVIDIA machine.

## Risks / Trade-offs

- **[The `last _` split depends on precision spellings containing no `_`.]** → `Precision` is `rename_all =
  "lowercase"` over single words. A test splits every catalogue codename and precision pair and checks that it parses
  back, so a future spelling with an underscore fails the test rather than the user's file.
- **[Resolving on read means a file written by a newer build with a newer model loses that choice when an older
  build reads it.]** → The older build only falls back to the default it would show anyway. The choice is lost only
  if the older build then saves the Enhancements page. That is the spec's "replaced with a supported one" rule, and
  the reference behaves the same way.
- **[Separators break `ui::Select`'s uniform-row arithmetic.]** → `menu_geometry` is changed to take row offsets, and
  its existing tests plus a separator case pin the change. If item-aligned placement still drifts with separators, the
  menu opens below the trigger for that select, and this is recorded as a parity note, as slice 1 did.
- **[The processor shown can differ from the one stored.]** → This is deliberate (D1). The comment on
  `Settings::processor` and `shown`'s doc comment both say that readers must go through `shown`.
- **[Fourteen locales gain about 25 keys.]** → They are copied from the reference's catalogues, and the
  locale-completeness test catches a missing key or plural form.
