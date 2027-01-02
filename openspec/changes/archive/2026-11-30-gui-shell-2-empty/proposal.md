## Why

Slice 1 left the GPUI-Kit window as a 48px navbar strip over an empty background. Screen "01 · Empty state" is that
strip plus the canvas, the folded drawer and the sidebar, and every later screen is this frame with something inside.
This slice draws the whole empty frame so it matches `gui_tauri` side by side, and makes the one control that works
with no image open, Autopilot, work.

## What Changes

- **The four-region layout.** The navbar over a row holding the canvas region and the 256px sidebar. The canvas is
  inset 48px from the bottom, and the drawer is drawn over that inset rather than beside it, as `App.tsx` and
  `Preview.tsx` arrange them.
- **The navbar's contents.** Settings and About are drawn as ghost buttons after the spacer, before the version.
  Both are inert: their dialogs are later changes.
- **The empty canvas.** The dotted surface (a 1px `surface-dot` dot every 48px over `background`) with the
  invitation drawn over it: the 72px folder icon, "Drag and drop images / to start editing them", "OR", and a
  Browse images button. Browse is inert, because opening images is a later change.
- **The folded drawer header.** The fold toggle, Add images, the select-all checkbox with its label, the
  three-way preview-comparison control with its three custom icons, and the zoom group (minus, slider, plus).
  Everything except Add images is drawn disabled, as `DrawerHeader.tsx` draws it with no image open. Add images is
  drawn enabled, as in `gui_tauri`, but is inert until opening images lands.
- **The sidebar.** "No preview available" in the miniature area. A live Autopilot switch that reads and writes the
  settings file slice 1 added. Add enhancement and Export image drawn disabled.
- **App-styled controls.** Buttons, separators, the switch, the checkbox, the slider and the segmented control drawn
  to the vendored shadcn/ui geometry and states that `gui_tauri` uses. This includes 50% opacity when disabled, which
  Kit's own disabled styling does not produce.
- **Icons at the app's stroke.** The Lucide icons this frame uses, re-vendored at `gui_tauri`'s stroke width of 1.5
  (1.25 for the empty-canvas folder), and the three preview-mode icons, served ahead of Kit's stroke-2 catalogue.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. Everything this slice draws is already required by `gui-shell`: the four regions, the canvas inviting an
image, image controls shown but unavailable with nothing open, the drawer starting folded, the sidebar reporting no
preview, and Autopilot on by default and remembered. The specs describe behaviour, not the toolkit, and stay the
parity contract. The change sets `skip_specs: true`.

## Impact

- **Crates.** `gui` only: layout, views, app-styled controls and icon assets. `opai` and `cli` are untouched. Nothing
  here is logic that the CLI could use. The only state involved is the Autopilot preference, which slice 1 already
  placed in `gui`'s settings file.
- **`rust-sak`.** Nothing applies. This slice is drawing and asset loading. The settings file's atomic write
  (`rust-sak::fs`) is slice 1's and is reused as it is.
- **New dependencies.** None. The icons are vendored SVG files: Lucide's ISC-licensed paths with the stroke width
  changed, and the three preview-mode paths from `gui_tauri`.
- **i18n.** No new keys. Slice 1 brought every string this frame draws, in all 14 locales.
- **Deliberate gaps, closed by later changes.**
  - The canvas is always dotted. `gui_tauri`'s default background is the particle field, which arrives with the
    background setting.
  - Settings, About, Browse images and Add images do nothing yet.
  - There is no update button, no drop region and no drawer body or unfold.
- **Task estimate: 13.** This is slice 2, the last, of the `gui-shell` series. `design.md` lists the series.
