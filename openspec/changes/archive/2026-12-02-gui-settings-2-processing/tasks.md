## 1. Stored preferences

- [x] 1.1 Read `processor` leniently, per D1.
  - Add `lenient_processor`: anything `ExecutionProvider` cannot deserialize reads as `Auto`, with a warning.
  - Note on `Settings::processor` that readers resolve it through `performance::shown`.

  Verify with pure tests in `settings/mod.rs`:
  - an unknown spelling, a number and a missing field each read as `Auto`;
  - in each case `autopilot`, `preview_mode`, `language`, `background`, `analytics` and `tensorrt_asked` stay as
    written;
  - every `ExecutionProvider` round-trips.
- [x] 1.2 Add the `models` field, per D2.
  - `ModelChoice { codename: &'static str, precision }` and `ModelChoices([Option<ModelChoice>; 7])`, indexed by
    `APPLY_ORDER` position.
  - Serialized as `{"<family>": "<codename>_<precision>"}`, writing `Some` entries only and omitting the field while
    everything is `None`.
  - `lenient_models`: split each value at the last `_`, then check the codename with `VariantEntry::published` and the
    precision against that variant's `precisions`.
  - Add `default_model(family)` and `resolved(choices, family)` in `settings/enhancements.rs`.

  Verify with pure tests:
  - a round trip;
  - each of these is dropped and the rest of the file kept: an unknown codename, an unpublished precision, another
    family's codename, the `detection` key, a non-string value, a non-object value;
  - every catalogue codename and precision pair parses back;
  - every `APPLY_ORDER` family has a default, which is its first variant at its first precision;
  - a stored choice wins over the default.
- [x] 1.3 Add `autopilot_excluded`, per D3.
  - A `Copy` bitset over `APPLY_ORDER`.
  - Serialized as a list in apply order, omitted while empty.
  - `lenient_excluded` drops non-arrays, `detection`, unknown entries and duplicates.

  Verify with pure tests:
  - setting the families in reverse order still writes apply order;
  - each repair case;
  - a missing field allows every family.

## 2. The page table and the dialog

- [x] 2.1 Extend `pages.rs`, per D4.
  - Add `PageId::{Performance, Enhancements}` and `Field::{Processor, Models, AutopilotExcluded}`, with their `copy`
    arms.
  - Add the two `PAGES` rows, with the Lucide `cpu` and `sparkles` icons at stroke 1.5, added to `assets.rs`.
  - Remove `PageId::Test`, `TEST_PAGES` and `SettingsDialog::with_pages`, and move their tests to the real pages.

  Verify with pure tests:
  - `Field::ALL` has six entries and each is on exactly one page;
  - resetting Performance restores only `Auto`;
  - resetting Enhancements restores only the empty models and exclusions;
  - `merge` copies exactly the six fields.

  Verify also that the asset test lists the new icons.
- [x] 2.2 Pass the providers report to the dialog, per D1.
  - `SettingsDialog::new` takes `Option<SupportedProviders>`, and `App::open_settings` passes `setup.providers()`.
  - Add the Performance and Enhancements arms to the body `match`.
  - Correct the Save comment to name `settings_saved { changed }` and the six fields, per D8.

  Verify with GPUI tests:
  - the nav lists three pages, and choosing each shows its title and description;
  - a draft change on General survives a trip to Performance and back.

## 3. Performance page (screen 17b)

- [x] 3.1 Add `offered` and `shown` in `settings/performance.rs`, per D1.

  Verify with pure tests:
  - RTX gives Auto, TensorRT, CUDA, CPU;
  - Mac gives Auto, CoreML, CPU, and also WebGPU when the report names it;
  - CPU-only gives Auto, CPU;
  - `None` gives Auto, CPU;
  - CUDA on CPU-only shows Auto, and CUDA on RTX shows CUDA.
- [x] 3.2 Add the card layout to `ui::RadioGroup`, per D5.
  - `RadioOption` gains `description` and `badge`, and `RadioGroup::cards()` draws them.
  - The chosen card has a `primary` border and a `primary/6` fill. The others have a `border` border.
  - The whole card is a hit target.
  - The radio is named by its name alone.

  Verify with GPUI tests:
  - a press on the description chooses that option;
  - the arrow keys still move the choice;
  - the existing tile-layout tests pass unchanged.
- [x] 3.3 Draw the Performance page body.
  - One card per `offered` processor, with the product names and the translated descriptions.
  - The Recommended badge (`#7cc7ff` on `primary/14`) on Auto, and the Experimental badge (`warning` on `warning/14`)
    on WebGPU.
  - The group label is `settings.performance.aiProcessor.title`.
  - The selection is `shown(draft.processor, offered)`, and choosing writes the draft.

  Verify with GPUI tests:
  - an RTX report draws four cards and a CPU-only report draws two;
  - with CUDA stored and a CPU-only report, Auto is chosen;
  - after answering No to the TensorRT question, CUDA is chosen;
  - choosing a card changes only the draft.

## 4. Enhancements page (screen 17c)

- [x] 4.1 Add `model_options(family)`, per D6.
  - One option per variant per precision, in catalogue order, each carrying a `first` flag.
  - Labels use `models.label`. The quality is HD, then SD, then the precision's own spelling. A single-precision
    variant has no tier.

  Verify with pure tests:
  - the tier labels;
  - no tier for a single-precision variant;
  - Osaka reads HD / SD;
  - the `first` flags;
  - the options count equals the catalogue's variant × precision count for every family.
- [x] 4.2 Extend `ui::Select`, per D6.
  - Add `SelectItem::separator_before`, drawn as a 9px `my-1 h-px bg-border` rule.
  - Make `menu_geometry` work from row offsets.
  - Make the keyboard highlight skip separators.
  - Add `Select::size` for the trigger.

  Verify:
  - the existing `menu_geometry` tests pass, plus a separator case that keeps the chosen item centred on the
    trigger;
  - a GPUI test checks that the arrow keys cross a separator onto the next item;
  - the language select is unchanged.
- [x] 4.3 Draw the Enhancements page body.
  - Add the local `ENHANCEMENTS` table of icons and name keys, with Lucide `waves`, `scan-face`, `paintbrush`, `sun`,
    `palette` and `triangle` at stroke 1.5, added to `assets.rs`.
  - The 36px header and the seven 50px rows, through one shared `columns()` helper.
  - The select at 32px × 180px, with separators between variants.
  - Factor the settings switch fills into a `rows::switch` helper used by Analytics and these rows.
  - The switch's label is `settings.enhancements.autopilotLabel`.

  Verify with pure tests that `ENHANCEMENTS` covers `APPLY_ORDER` exactly.

  Verify with GPUI tests:
  - seven rows in apply order;
  - each select shows `resolved(..)` and lists every option;
  - choosing a model and toggling a switch change only the draft.

## 5. i18n, integration and checks

- [x] 5.1 Copy the strings from `gui_tauri`'s catalogue into all fourteen `crates/gui/locales/*.yml`, converting
  `{{x}}` to `%{x}`:
  - `settings.pages.performance.*`
  - `settings.pages.enhancements.*`
  - `settings.performance.*`
  - `settings.enhancements.*`
  - `enhancements.<family>.name`
  - `models.label`
  - `models.quality.{hd,md}`

  Verify that the locale-completeness test passes.
- [x] 5.2 Add GPUI tests that span the whole dialog.
  - Cancel after changing the processor, a model and an Autopilot switch leaves `settings::get` and the file
    unchanged.
  - Save writes all three, with the reference's spellings.
  - Reset on Enhancements, then Save, leaves neither `models` nor `autopilot_excluded` in the file.
  - Reset on Performance after a TensorRT No answer, then Save, gives `Auto` and keeps `tensorrt_asked`.

  Then run all of these with no warnings and no failures:
  - `cargo fmt --check`
  - `cargo clippy -p gui --all-targets -- -D warnings`
  - `cargo test -p gui`
- [x] 5.3 Check screens 17b and 17c by hand on macOS. Use the `gui-test-notify` agent to screenshot the Performance
  and Enhancements pages, including an open model select with separators. Compare them against `gui_tauri` and the
  design artifact, and record any parity gap in the archive notes.

  **Parity notes (5.3, macOS, compared with the running `gui_tauri` and screens 17b/17c):**
  - The Performance page matches: cards, badges, fills, spacing, and the cards offered on this Mac (Auto, CoreML,
    WebGPU, CPU).
  - The Enhancements table matches: the header, the 50px rows, the icons, the 180px select column, the switch, and the
    open menu (item-aligned, with a rule between models, spilling over the footer as Radix does).
  - **Gap: the select's height.** `gui_tauri` draws it 36px high, not the 32px D6 assumed: its `SelectTrigger` carries
    `data-[size=default]:h-9`, an attribute-variant class that `twMerge` does not merge with the page's `h-8` (or with
    `CONTROL`'s `h-[34px]`), and which wins on specificity. `gui` draws it at 32px, as D6 states. The same cause
    makes the General page's language select 36px in the reference against 34px in `gui` (slice 1).

