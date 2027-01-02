## Why

Slice 1 delivered the Settings dialog with only its General page. The user still cannot reach three preferences that
`gui-settings` requires:

- **The processor.** It can only be set by answering the TensorRT question.
- **Each enhancement's default model.**
- **Which enhancements Autopilot may suggest.**

This is slice 2 of the `gui-settings` series. It adds the Performance page (screen 17b) and the Enhancements page
(screen 17c) to the page table, so the dialog shows four pages except Export, which slice 3 adds.

## What Changes

- **Two new pages in the page table**, after General: Performance (Lucide `cpu`) and Enhancements (Lucide
  `sparkles`). Each has its own title and description. The nav, the header and Reset already read the table, so
  nothing else in the frame changes. The test-only second page from slice 1 is removed, and its tests use the real
  pages.
- **Performance page (screen 17b): the processor.**
  - One card per processor. The list is built from the providers report that setup produced. It always holds Auto
    and CPU, plus each accelerator the report names. The order follows `gui_tauri`: Auto, TensorRT, CUDA, CoreML,
    WebGPU, CPU.
  - Every card shows its name and a sentence saying what picking it means. Auto carries a "Recommended" badge.
    WebGPU carries an "Experimental" badge.
  - The whole card is the hit target. The chosen card has a `primary` border and a `primary/6` fill.
  - If the stored processor is one this machine does not offer, the page shows Auto. That covers a removed driver or
    a settings file copied from another machine.
  - If the stored processor is a value this build does not recognise, it now reads as Auto, logged with a warning.
    The rest of the file is still read. Today such a value makes the whole file fail to load, which also loses the
    TensorRT record.
  - Choosing a processor records it in the draft, and Save records it in the settings file. Nothing else happens,
    because `gui` runs no model yet.
- **Enhancements page (screen 17c): one table, one row per enhancement.**
  - The rows follow the library's apply order: Denoise, Face Recovery, Colorization, Light Adjustment, Color Balance,
    Sharpen, Upscale. Detection has no row.
  - Each row shows the enhancement's icon and name, a default-model select and an Autopilot switch.
  - **The default model.**
    - The select offers each of the family's models at every precision `opai::catalogue()` publishes for it. A rule
      separates one model from the next.
    - The label is the model's catalogue name plus a quality tier. The first precision is HD and the second is SD. A
      third precision is labelled with its own spelling, for example `int8`. A model with one precision gets no tier.
    - If the user has never chosen, or chose a model or precision that is no longer published, the select shows the
      catalogue's first model at its first precision.
    - The choice is stored as `<codename>_<precision>`, as `gui_tauri` spells it.
  - **Autopilot.**
    - A switch per enhancement, on by default. Its accessible label names the enhancement.
    - The file stores the enhancements switched **off** (`autopilot_excluded`), in apply order. So a family added in
      a later version starts allowed, and so does a file that has no such list.
    - A list that cannot be read is treated as allowing everything. An unknown entry in the list is dropped.
- **Reset to defaults.**
  - On Performance it puts the processor back to Auto.
  - On Enhancements it clears every model choice and allows every enhancement.
  - The TensorRT record is untouched, as before.
- **Two control extensions.**
  - `ui::Select` gains separators between items.
  - `ui::Select` gains a height and width override, so the Enhancements table can draw it at 32px high and full
    column width.
  - `ui::RadioGroup` gains a card layout: the radio sits beside a name, an optional badge and a description, and the
    whole card is the hit target.
- **Not in this slice:**
  - the Export page (slice 3);
  - running a model on the chosen processor;
  - using the default model when an enhancement is added;
  - asking Autopilot for only the allowed enhancements.

  `gui` has no enhancement runs, add menu or Autopilot analysis yet. The changes that port those read these stored
  preferences.
- **Also not in this slice:** the `settings_*` analytics events for these fields. They are named in the Save comment
  for the `gui-analytics` port, as in slice 1.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-settings` already requires everything this slice delivers. Its requirements describe behaviour, not the
toolkit, and `gui_tauri` still meets all of them. The change sets `skip_specs: true`. The requirements involved are:

- "The processor choice offers what this machine turned out to support"
- "Each enhancement can be given the model it defaults to"
- "The user can choose which enhancements Autopilot may suggest"
- "The settings surface is divided into pages, one shown at a time", now for General, Performance and Enhancements
- "A page's settings can be reset to their defaults", for the same three pages
- "The preferences the settings surface holds survive a restart"
- "A setting is a draft until it is saved, and cancelling restores everything"
- The scenarios of "The answer to the TensorRT question sets the processor" that read the Performance page

Some requirements are still only partly met after this slice. Each one names the change that completes it:

- **The page requirements** name four pages, and this slice delivers three. Slice 3 adds Export.
- **"Each enhancement can be given the model it defaults to"** is met for choosing, storing and resolving the default.
  Using it when an enhancement is added comes with the port of the add-enhancement flow.
- **"The user can choose which enhancements Autopilot may suggest"** is met for choosing and storing.
  "Autopilot asks for only the enhancements the user allows" comes with the port of the Autopilot analysis. Until
  then `gui` runs no analysis, so the choice is honoured trivially.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched.

- `opai` already publishes everything these pages need:
  - the catalogue, with its order, display names and per-variant precisions (`opai::catalogue`);
  - the codename lookup (`VariantEntry::published`);
  - the apply order (`Family::APPLY_ORDER`);
  - the providers report (`SupportedProviders::supports`).
- What `gui` adds is its own preference storage and presentation:
  - how the GUI file spells a model choice and its exclusion list;
  - the HD/SD tier labels;
  - the processor cards' order, names, badges and descriptions.

  The CLI takes its model and processor per invocation and stores neither, so none of this is shared logic.
- The "first catalogue model at its first precision" default is a rule over the catalogue that `opai` already
  publishes. The CLI applies the same rule through its own argument defaults, and a CLI test pins that the two agree.

**`rust-sak`:** nothing new. `ExecutionProvider` and `Supported` already come from `rust-sak::ai` through `opai`. The
settings file already writes through `rust-sak::fs`.

**Kit:**

- The processor cards are on Kit's base `RadioGroup` / `Radio`, through `ui::RadioGroup`'s new card layout. Kit's
  styled `Radio` cannot draw the card, for the same reasons slice 1 recorded for the tiles.
- The model select is the existing `ui::Select` on base `Select`, extended with separators.
- The Autopilot switch is the existing `ui::Switch`, with the settings page's fills.
- No raw GPUI is needed.

**New dependencies:** none.

**i18n:** copied from `gui_tauri`'s catalogue into all fourteen `gui` locales:

- `settings.pages.performance.*`
- `settings.pages.enhancements.*`
- `settings.performance.*`
- `settings.enhancements.*`
- `enhancements.<family>.name` for the seven families
- `models.label` and `models.quality.{hd,md}`

**Assets:** these Lucide icons at stroke 1.5: `cpu`, `sparkles`, `waves`, `scan-face`, `paintbrush`, `sun`, `palette`
and `triangle`. `maximize-2` is already bundled.

**Estimated size:** 14 tasks.
