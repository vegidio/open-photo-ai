## Why

Screens 11 and 13 show an enhancement's options: choosing a row in the sidebar opens a panel where the user picks its
model and, for an upscale, its scale. In `gui`, after slices 1 and 2, an enhancement runs with the model and amount it
was added with and nothing can change them. To change a model, the user has to remove the enhancement, change the
Settings default and add it again.

This is slice 3 of the `gui-enhance` series (see `gui-enhance-1-stack`'s design.md - Slices). Slices 1 and 2 built the
list and run it. This slice opens a row's options. Slice 4 adds the amount control, and slice 5 adds faces.

## What Changes

- **Every row becomes the trigger for its options**, as in `gui_tauri`'s `EnhancementRow.tsx`. A click, or Enter or
  Space with the row focused, opens a panel anchored to the row. While the panel is open, the row keeps the `secondary`
  background, as it does on hover. The row becomes the row's focus stop, ahead of its ✕, and the ✕ is still revealed on
  hover or focus.
- **The options panel** (`OptionsPanel.tsx`, screen 11):
  - **Size and placement:** 296px wide with a 10px radius, opening to the left of the sidebar with a 16px gap. Its top
    edge is level with the row's vertical centre, and it is kept inside the window.
  - **Header:** 40px high, holding the enhancement's name and a close ✕ (`common.close`), with a rule under it.
  - **Body:** padded `14px 12px`, with 16px between sections.
  - **Closing:** Escape, the ✕, or a click outside closes it. Focus then returns to the row.
- **The model tray** (`ModelTray.tsx`), offered for every family:
  - The tray is titled *AI Model*.
  - It is a two-column grid with one row per model: HD on the left and SD on the right (or the precision's own name
    where the model is not published at two tiers). Options come from the catalogue, in catalogue order.
  - The model in use is drawn as chosen.
  - Choosing another option switches the enhancement to that model and precision and keeps its amount. Choosing the
    option already chosen does nothing.
  - The first option of each model carries a yellow ⓘ marker. Hovering the marker shows that model's description in a
    tooltip to the left of the marker, at most 288px wide. The design artifact labels this marker a "download-size" tip.
    The running `gui_tauri` shows the model's description in it, and this slice follows the reference.
- **The upscale's Scale control** (`ScaleControl.tsx`, screen 11), under a separator:
  - **The typed field** holds a decimal value with an `x` unit. Its bounds are the selected model's published `scale`
    range, read from the catalogue (1–8 today).
  - **While typing:** a value above the maximum is brought down as it is typed. A trailing `.`, an empty field or a value
    below the minimum is held unchanged.
  - **On leaving the field:** a held value settles inside the range. A value that did not change writes nothing.
  - **Max** sets the published maximum.
  - **The 1x / 2x / 4x / Custom row** shows the current value as chosen. Custom is chosen when the value matches none of
    the shortcuts, and is twice as wide. Pressing Custom, or the shortcut already chosen, changes nothing.
- **Colorization's options** are the model tray alone (screen 13, without Recolor).
- **Denoise, sharpen, light adjustment, colour balance and face recovery** open the same panel with the model tray
  alone in this slice. Slice 4 adds the amount control under the tray for the first four, and slice 5 adds *Select
  faces* for face recovery. The user chose this so that every row behaves the same from this slice on.
- **Writing the list:**
  - Changing a model or a scale edits the entry in place. Slice 2's run observer then replaces any run in flight with a
    run of the new list.
  - Opening and closing the panel writes nothing, so it never stops or starts a run.
  - The row's info line follows the edit (`Kyoto, 4x, HD`).
- **The tooltip helper gains a left placement**, so the model description can be shown beside the marker. Until now
  `ui::tooltip::hover` only placed its bubble above the trigger.
- **Strings:**
  - `enhancements.modelSelector`;
  - `enhancements.scale.{title, max, custom, shortcut}`;
  - the 19 `enhancements.<family>.models.<codename>` descriptions.

  All are added to the fourteen `crates/gui/locales/*.yml`, copied from `gui_tauri`'s catalogues with `{{x}}` converted
  to `%{x}`.
- **Not in this slice:**
  - **The amount control** (slice 4).
  - **Face detection, *Select faces* and the face count** (slice 5).
  - **Colorization's Recolor toggle**, which is deferred to a change of its own, as slice 1 recorded.
  - **Analytics events**, because `gui-analytics` is not ported.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-enhance` already requires what this slice delivers:

- "An enhancement's model and amount can be changed": the model tray, the descriptions, the typed and clamped scale
  with its shortcuts and Max, the published range, and that opening the options changes nothing.
- "A colorization's model can be changed from its options".
- "An enhancement in the list says what it will do" (its scenario "The line follows the enhancement").
- "The enhancements decide what the enhanced view shows" (its scenario "An enhancement is changed while one is
  running").

Those requirements describe behaviour, not the toolkit, so they remain the parity contract. The amount half of the first
requirement, and the per-family bias and strength option requirements, stay partly met until slice 4. The face-recovery
requirements stay partly met until slice 5. The change sets `skip_specs: true`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched. `opai` already publishes everything the panel is built from:

- each variant's precisions, label and per-variant `ParameterKind::Range` for `scale`;
- `Scale::clamped`;
- `VariantEntry::published`/`build`, which already validate an edited entry.

What the panel holds (which row is open and the text in the typed field) is window state. Turning a typed string into a
scale is input handling for one widget. Both belong in the front end. The clamp itself is `opai`'s `Scale::clamped`
against the catalogue's bounds, and `gui` keeps no numbers of its own. The CLI takes its values from arguments and has
no panel.

**rust-sak:** nothing applies. The slice is views and in-memory edits, with no IO, hashing, fetching or caching.

**Code:**
- `enhancements/row.rs`: the row becomes a focusable trigger with an open state.
- New `enhancements/options.rs`: the panel frame, built like `enhancements/menu.rs` on Kit's base `PopoverState` +
  `Positioner`.
- New `enhancements/model_tray.rs` and `enhancements/scale.rs`.
- `enhancements/mod.rs`: an in-place edit of an entry.
- `enhancements/entry.rs`: switching a model, and setting a scale within the published range.
- `ui/tooltip.rs`: a placement and a maximum width for `hover`.
- `crates/gui/locales/*.yml` and `i18n.rs` tests.

**Size:** about 13 tasks, inside the 15-task limit for one change.
