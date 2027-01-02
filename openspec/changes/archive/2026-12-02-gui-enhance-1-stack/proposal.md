## Why

Screens 10 and 15 show how the user builds an image's enhancement list by hand: an *Add enhancement* menu, and a row
for each enhancement in the sidebar that says what it will do and can be removed. `gui` draws the *Add enhancement*
button, but it is always disabled, and nothing holds an enhancement list. Until this exists, the GPUI window can open
and compare photographs but cannot be asked to do anything to them.

This is slice 1 of the `gui-enhance` series (see design.md - Slices), which ports manual enhancements (screens 10, 11,
11b, 12, 13, 14, 14b and 15) end to end. This slice is the list itself. Running it is slice 2.

## What Changes

- **Each open image gets its own enhancement list**, held in memory and keyed by the image. Moving between images
  keeps each list. Closing an image drops its list, so reopening the same file starts empty. Nothing is persisted.
- **The *Add enhancement* button becomes live** whenever an image is open. It opens a 230px menu to the left of the
  sidebar (screen 10) with the seven enhancements in order: Denoise, Face Recovery, Colorization, Light Adjustment,
  Color Balance, Sharpen and Upscale. Each entry has its Lucide glyph. An enhancement already in the list stays in the
  menu, drawn as unavailable.
- **Choosing an entry adds that enhancement** to the current image's list and closes the menu. It does not open the
  enhancement's options. A new enhancement arrives with:
  - **Model:** the default model chosen in Settings, or the catalogue's first one if the user never chose.
  - **Amount:** the starting value the catalogue publishes. That is a bias of 50% for light adjustment and colour
    balance, and a strength of 100% for denoise and sharpen.
  - **Upscale scale:** `opai::suggested_scale` for the image's dimensions.
  - **Colorization:** its model alone.
  - **Face recovery:** its model and no faces yet. Slice 5 brings detection.
- **The list is drawn in apply order**, which comes from the catalogue, whatever order the enhancements were added in.
  Each row (screen 15) shows:
  - the family glyph;
  - the enhancement's name;
  - an italic info line, such as *Kyoto, 2x, HD*, *Gothenburg, 100%, HD* or *Delhi, HD*. Face recovery shows *Athens,
    HD* until its faces are known.
- **Each row can be removed** with an ✕ button. The button appears when the pointer is over the row or the row holds
  focus, and the keyboard can reach it. Removing a row leaves the rest of the list in order.
- **Strings:** `enhancements.info`, `enhancements.infoModel`, `enhancements.infoScale` and `enhancements.remove` are
  added to all fourteen locales, copied from `gui_tauri`'s catalogues.
- **Not in this slice:**
  - **Running the chain:** the enhanced pane keeps drawing the original (slice 2).
  - **Opening an enhancement's options from its row** (slices 3–5).
  - **Face detection and the face count** (slice 5).
  - **Autopilot's suggestions** (a series of its own).
  - **The Recolor toggle** that screen 13 shows. It is not in `gui_tauri` or `opai` and is deferred to its own change.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-enhance` already requires everything this slice delivers:

- "Each open image carries its own enhancements";
- "An enhancement is added from a menu of what can be run";
- "An enhancement in the list says what it will do";
- "An enhancement can be removed".

Those requirements describe behaviour, not the toolkit, so they remain the parity contract. A few are only partly met
until later slices:

- "The enhancements decide what the enhanced view shows" (slice 2).
- "A face-recovery enhancement in the list reports how many faces it will restore" (slice 5). The row shows the model
  and quality only, which the spec allows while faces are not known.
- The Autopilot scenario of "An image opened again with Autopilot on" (the Autopilot series).

The change sets `skip_specs: true`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched. `opai` already publishes everything the list is built from:

- `catalogue()`, with each family's apply order, its variants, precisions, labels and starting values;
- `VariantEntry::published` and `VariantEntry::build`, which turn a model choice and values into an `Operation`;
- `suggested_scale`.

The list itself is window state: which enhancements the user has stacked on which open image. The CLI takes its chain
from arguments and has no such state, so the list belongs in `gui`.

**rust-sak:** nothing applies. The slice is in-memory state and views, with no IO, hashing, fetching or caching.

**Code:**
- A new `enhancements/` module in `gui` holds the per-image list, which is pruned when images close. It follows the
  pattern of `images/views.rs`.
- `sidebar.rs` makes *Add enhancement* live and draws the rows.
- A new add-menu view is built the way `file_menu.rs` is: Kit's base `PopoverState` and `Positioner`.
- The fourteen `crates/gui/locales/*.yml` files gain the four strings.

**Estimated tasks:** about 12, within the 15-task limit.
