## Why

Of the `gui` crate's controls, only the button and the separator are built on GPUI-Kit. The switch, the checkbox, the
slider, the progress bar and the segmented control are drawn in raw GPUI, and so is the setup dialog's overlay. When
`gui-shell-2-empty` (D1) and `gui-setup-1-progress` (D4, D5) made those choices, they compared the design only against
Kit's *styled* layer (`gpui_kit::component`), whose sizes are fixed. They never looked at Kit's *unstyled* layer,
`gpui_kit::base` (`gpui-base`). That layer has a primitive for every one of those controls and for a modal host. Each
primitive owns state, focus, keyboard input and accessibility, and leaves layout, sizes and colours to the
application. The rule for this GUI is to use GPUI-Kit as much as possible and build from scratch only when no Kit
component can reproduce the design. The current code does not follow that rule, and every raw control is something
we maintain ourselves. The slider has no dragging yet, so it is cheaper to fix this now than after the zoom is built
on the raw version.

## What Changes

- `ui::Switch` is rebuilt on `base::Switch` + `SwitchTrack` + `SwitchThumb`, at the reference's 32x18.4 track and
  16px thumb.
- `ui::Checkbox` is rebuilt on `base::Checkbox` + `CheckboxIndicator`, with its checked and indeterminate states.
- `ui::Slider` is rebuilt on `base::Slider` + `SliderState` + `SliderTrack` / `SliderIndicator` / `SliderThumb`.
  The zoom slider stays disabled, as it is today. Dragging comes with the primitive and is wired up when the zoom is.
- `ui::Progress` is rebuilt on `base::Progress`, keeping the height and track colour each caller sets.
- `ui::SegmentedControl` is rebuilt on `base::ToggleGroup` + `base::Toggle`.
- The setup and failure dialog's overlay is tried on `base::Dialog`, controlled by `open(bool)` derived from the
  setup status, with Escape and backdrop dismissal turned off. If it cannot match the reference, the overlay drawn by
  `Shell` stays and the reason is written down.
- `openspec/config.yaml` records an order of preference for GUI building blocks:
  1. Kit's styled component, customised;
  2. otherwise a Kit base primitive, styled by the application;
  3. raw GPUI only when neither can reproduce the design, with the reason recorded in the change that does it.
- Each control's public API and look stay the same. Any visible difference from `gui_tauri` blocks the switch-over
  for that control, and it stays raw until the difference is fixed.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. No requirement in `gui-shell` or `gui-setup` changes. The controls look and behave as the specs already say,
and the dialogs stay impossible to dismiss. Keyboard focus that the primitives bring with them is covered in the
design, not added as a new requirement. This change sets `skip_specs: true`.

## Impact

- **Crates:** `gui` only (`src/ui/*`, `src/setup/dialog.rs`, `src/app.rs`). No logic moves or is added. These are
  view primitives, so nothing belongs in `opai`, and `cli` is untouched.
- **`rust-sak`:** not needed. This is GUI presentation and has no infrastructure.
- **Dependencies:** none new. `gpui_kit::base` is already in the graph through the pinned `gpui-kit = "=0.11.0"`.
- **Config:** `openspec/config.yaml`, the "GUI rewrite" context, gains the order of preference.
- **Task estimate:** about 10 tasks, within the 15-task limit. This is a single change, not a series.
