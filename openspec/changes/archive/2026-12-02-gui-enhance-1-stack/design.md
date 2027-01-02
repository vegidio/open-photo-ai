## Context

See proposal.md - Why. The current state of `crates/gui`:

- **The sidebar** (`sidebar.rs`) draws the Autopilot switch, a disabled *Add enhancement* button, and the Export
  button. Nothing below them.
- **Per-image state** already has a pattern: `images/views.rs` keeps each open image's zoom in a global entity keyed by
  path, and prunes it from `Files` when images close.
- **Popup menus** also have a precedent: `file_menu.rs` explains why Kit's styled `DropdownMenu`/`PopupMenu` could not
  reproduce the reference's menus, and builds one on Kit's base `PopoverState` + `Positioner` instead.
- **Default models**: `settings::enhancements::resolved` already answers "which model does this family start with", for
  the Settings page.
- **Everything needed from `opai` already exists:**
  - `catalogue()`, with per family its apply `order`, variants, precisions, labels and each `Range` parameter's
    starting `default`;
  - `VariantEntry::published` / `VariantEntry::build`;
  - `suggested_scale(width, height)`.
- **The reference implementation**: `gui_tauri`'s `features/enhancements/AddEnhancement.tsx`, `EnhancementList.tsx`
  and `EnhancementRow.tsx`, together with `lib/enhancements.ts` and `stores/enhancements.ts`.
- **Crop is not ported yet**, so the "framed dimensions" the reference passes to the scale suggestion are the file's
  own dimensions for now.

## Goals / Non-Goals

**Goals:**
- Give each open image an in-memory enhancement list that is shaped for the later slices. Slice 2 builds its chain
  from it, and slices 3–5 edit its entries in place.
- Make screens 10 and 15 identical to `gui_tauri`: menu geometry, rows, the info line and the hover ✕.

**Non-Goals:**
- Running anything, progress, or enhanced pixels (slice 2).
- Opening an enhancement's options. In this slice a row is not a button; only its ✕ is.
- Faces, Autopilot and Recolor (see proposal.md - Not in this slice).
- Analytics events. The reference sends `enhancement_added`, but `gui-analytics` is not ported, so its port adds the
  event.

## Slices

The `gui-enhance` series ports manual enhancements (design screens 10, 11, 11b, 12, 13, 14, 14b and 15) end to end.

| # | Change | Delivers | Screens | Depends on | Status |
|---|--------|----------|---------|------------|--------|
| 1 | `gui-enhance-1-stack` | Each image's own enhancement list; the add menu with already-added entries unavailable; sidebar rows in apply order with their info line; remove on hover or focus | 10, 15 | — | **current** |
| 2 | `gui-enhance-2-run` | The list drives `opai::process`: the enhanced pane draws the result and is labelled Enhanced; progress chip on the canvas; a new run replaces the one in flight; failures reported; the result released when its image closes | (06) | 1 | pending |
| 3 | `gui-enhance-3-options` | A row opens its options popover, anchored to the row. The popover has: the model tray (HD/SD per model, download-size tip on HD); the upscale scale control (typed value, Max, 1x/2x/4x/Custom); and, for colorization, the model only | 11, 13 | 2 | pending |
| 4 | `gui-enhance-4-intensity` | The amount control (typed % field and slider): Strength for denoise and sharpen (0–300%, 100 marked); Bias for light adjustment and colour balance (−100…100%, 0 marked) | 11b, 12 | 3 | pending |
| 5 | `gui-enhance-5-faces` | Face detection for a face recovery, the face-recovery options with *Select faces (N)*, the Select faces dialog (one box per face, apply or dismiss), and the face count in the row | 14, 14b | 3 | pending |

Out of the series:
- **Autopilot analysis** (screens 04/05) is a series of its own.
- **Colorization's Recolor toggle** (screen 13) is a change of its own. It is not in `gui_tauri` or `opai` and is not
  specified anywhere yet.

## Decisions

### D1. The list is a global `Enhancements` entity keyed by image path, pruned from `Files`

It follows `images/views.rs`: a `HashMap<PathBuf, Stack>` in a global entity, with `init` and an accessor. An observer
of `Files` drops every key that is no longer open.

- **Reopening starts empty.** A closed image's list is gone, so the same file opened again finds nothing. That is what
  "An image opened again with Autopilot off" requires.
- **Nothing to persist.** The list is never written to settings.

*Alternative:* put the list on `ImageRecord` in `Files`. This was rejected because `Files` is the open-image set that
the drawer, navbar and preview all observe. Every list edit would redraw all of them, and the record would stop being
a plain description of a file.

### D2. An entry holds what the user controls as `opai` types; the `Operation` is built from it

```
Enhancement {
    family:    opai::Family,
    model:     ModelChoice,   // codename + precision, the type Settings already uses
    amount:    Amount,        // None | Scale(opai::Scale) | Strength(opai::Strength) | Bias(opai::Bias)
}
fn operation(&self) -> Result<opai::Operation, BuildError>
    // VariantEntry::published(family, codename)?.build(precision, &values)
```

**Why not store the `opai::Operation` itself?**
- `ParameterValues` and the operations expose no getters for their amounts. The info line and the later option
  controls would have to recover values that the entry can simply hold.
- Face recovery cannot be built meaningfully until its faces exist (slice 5).

**What `operation()` gives:**
- One building path, `opai`'s own seam. The GUI never matches on families to construct models.
- A refusal (unknown model, unpublished precision) surfaces at build time, which is where slice 2 reports it.

**Adding an entry is refused** when `operation()` fails: for example, a stale Settings choice for a model the catalogue
no longer publishes. This is logged, and the menu closes without adding anything. The refusal can be tested without
running anything.

*Alternative:* add a gui-side match that calls `Denoise::stockholm(…)` and so on. This was rejected. It is the
per-family vocabulary the catalogue exists to keep out of front ends.

### D3. Starting values are read, not restated

| What | Where it comes from |
|------|---------------------|
| Model | `settings::enhancements::resolved(&settings.models, family)` |
| Bias or strength | the variant's `ParameterKind::Range { default, .. }` from the catalogue |
| Upscale scale | `opai::suggested_scale(record.width, record.height)`. When it answers `None`, the catalogue's scale default is used |

The GUI holds no numbers of its own. When crop is ported, its change switches the dimensions to the framed ones.

### D4. Apply order comes from the catalogue; menu order is the GUI's

- **Rows** are kept sorted by `FamilyEntry::order` on insert. That order is the one `Opai::process` runs in, so the
  list reads as it will run.
- **The menu's order** is a presentation list in `gui`. It is the same as `ENHANCEMENTS` in the reference: dn, fr, cl,
  la, cb, sh, up.
- **A test holds the two lists to each other.** They agree today, and the reference makes the same check.
- **Detection gets no entry in either list.** It publishes no `order`, so the menu never offers it.

### D5. The add menu is built like `file_menu.rs`, on Kit's base `PopoverState` + `Positioner`

**Why not Kit's styled components?** The same reasons `file_menu.rs` records apply here:
- `PopupMenu` draws its items at `text-sm` with its own paddings, which does not match this menu.
- The menu has to hang to the *left* of a full-width button inside a padded panel.

Step 2 of the config's GPUI-Kit order fits this case, so the menu is built on Kit's base primitives (step 2) rather
than raw GPUI.

**Geometry**, from the reference and screen 10:
- **Placement:** the menu opens to the left of the button, aligned to its start.
- **Horizontal offset:** `SIDEBAR_PADDING + ADD_MENU_GAP` = 24 + 16 = 40px from the button, so the menu's trailing
  edge is 16px clear of the sidebar.
- **Vertical offset:** 20px down from the button's top.
- **Size:** 230px wide, 4px padding.
- **Items:** 44px high, with 12px between glyph and label, 10px horizontal padding, a 20px glyph and 13px text.
- **Hover:** the `secondary` (#27272a) background.
- **Unavailable entries:** 50% opacity, as the running `gui_tauri` draws them (the design artifact draws 40%; the
  user chose the reference), and they do not respond.
- **While open:** the trigger keeps the secondary background, as in screen 10.
- **Keyboard:** Up/Down move between items, skipping unavailable ones. Enter chooses, and Escape closes and returns
  focus to the button.

Choosing an entry closes the menu first, then adds the enhancement. That way a list re-render never happens under an
open popover.

### D6. Rows: a focusable container with a revealed ✕

Each row (screen 15) is laid out as follows:
- min-height 52px, padding `8px 40px 8px 16px`, gap 12px, and a bottom border;
- a 20px glyph;
- the name at 13px;
- the info line at 12px, italic, in the dim foreground.

**The remove button:**
- **Look:** a 26px ✕, 8px from the right edge and centred vertically. It has the `secondary-hover` (#3f3f46)
  background and draws in the foreground colour.
- **When it shows:** while the row is hovered, or while focus is inside the row.
- **Keyboard:** the row is not focusable in this slice; the ✕ is the focus stop. Tab reaches it, its appearing on
  focus reveals it, and Enter or Space removes the row. The label "Remove enhancement" is its accessible name.
- **In slice 3** the row becomes the options trigger and focus moves to it, which matches the reference.

### D7. The info line is composed by the existing message keys and the catalogue's labels

**Model name:** the `VariantEntry` label, never title-cased from the codename. The catalogue already says "São Paulo"
and "Malmö".

**Quality:** `models.quality.{hd,md}`, whichever tier the chosen precision is, as the Settings page already resolves
it.

**The message key:**

| Enhancement | Key | Example |
|-------------|-----|---------|
| Scale | `enhancements.infoScale` | Kyoto, 2x, HD |
| Strength or bias | `enhancements.info` | Paris, 50%, HD |
| Colorization and face recovery | `enhancements.infoModel` | Delhi, HD |

The amount is shown as an integer percent. Face recovery stays on `infoModel` until slice 5 knows its faces, which is
exactly the reference's line for faces not yet known.

## Work division

- **`opai`:** unchanged. It already publishes the catalogue, the build seam and the scale suggestion.
- **`gui`:** the per-image list, the menu, the rows and the strings. All of this is window state and presentation.
  The CLI takes its chain from arguments and would not use any of it.
- **`cli`:** unchanged.
- **`rust-sak`:** no feature applies. No infrastructure is involved.
- **New crates:** none.

## Risks / Trade-offs

- **[Two lists in step]** The menu order and the catalogue's apply order are two lists that must stay in step.
  → A test asserts that they agree, as the reference does.
- **[Gaps visible in between]** A list that cannot run yet ships in between. The enhanced pane still shows the original
  and is labelled Original. → Slice 2 follows directly. The state is coherent, and the panes are named for what they
  draw.
- **[Uncropped scale]** The scale suggestion uses uncropped dimensions until crop is ported. → This is noted in D3. The
  crop change switches it.
- **[Settings change after adding]** A Settings default-model change after an enhancement was added does not change
  that enhancement. This is intended: an added enhancement carries its model.

## Validation

- **Platform:** validated on macOS (Apple Silicon), which the side-by-side screenshots with `gui_tauri` are taken on.
- **Untested:** Windows and Linux are not tested for this slice. It adds no platform-specific code.
- **Execution providers:** not involved. Nothing runs a model.
