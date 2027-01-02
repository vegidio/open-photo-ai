## 1. The rule

- [x] 1.1 Replace "Use raw GPUI only where GPUI-Kit does not cover a need" in `openspec/config.yaml` with the
  three-step order of preference from design D1 (styled component, then base primitive, then raw GPUI with the reason
  recorded). Verify the "GUI rewrite" context states the order and `openspec validate gui-kit-base-primitives` passes.

## 2. Controls on Kit base primitives

- [x] 2.1 Rebuild `ui::Switch` on `base::Switch` > `SwitchTrack` > `SwitchThumb` (D2), keeping the 32x18.4 track,
  the 16px thumb and the 14px travel, and the `on_color`/`off_color`/`label`/`on_change` API. Verify that the existing
  switch tests pass, that a new test shows the switch is reached with Tab and toggled with Space, and that the
  Autopilot switch matches `gui_tauri` in a screenshot, on and off.
- [x] 2.2 Rebuild `ui::Checkbox` on `base::Checkbox` > `CheckboxIndicator` (D2), mapping `CheckState`, including
  indeterminate. Verify that the existing checkbox tests pass, that a Tab-reachability test is added, and that the
  drawer's select-all checkbox matches `gui_tauri` in a screenshot.
- [x] 2.3 Rebuild `ui::Progress` on `base::Progress` (D2), keeping `.height()` and `.track()`. Verify that the
  existing progress test passes, that a test asserts the `ProgressIndicator` role and value, and that the setup
  dialog's row and overall bars match `gui_tauri` in a screenshot (run with `OPAI_GUI_SETUP_SCRIPT`).
- [x] 2.4 Rebuild `ui::SegmentedControl` on `base::ToggleGroup` + `base::Toggle` (D2): `input` for the selected item
  on the `secondary` tray, `muted-foreground` for the others, and items faded while disabled. Verify that the existing
  segmented-control tests pass, that a Tab-reachability test is added, and that the drawer header matches
  `gui_tauri` in a screenshot.
- [x] 2.5 Make `ui::Slider` stateful on `base::Slider` + `SliderState` with styled track, indicator and thumb (D4),
  and have `drawer.rs` own the `Entity<SliderState>` built from `ZOOM`. Verify that the existing slider test passes,
  that a test shows a disabled slider ignores a drag, and that the zoom slider matches `gui_tauri` in a screenshot.
- [x] 2.6 Draw the shadcn keyboard focus ring (`ring-[3px] ring/50`) on the switch, the checkbox and the segmented
  control, on keyboard focus only (D3). Verify in the running app that Tab shows the ring as `gui_tauri` does and
  that a click does not.
- [x] 2.7 Remove the hand-set `.role(..)` / `.aria_*` calls the primitives now provide, and update the module doc in
  `ui/mod.rs` to name the layer each control is built on. Verify that `cargo test -p gui` passes.

## 3. The setup dialog

- [x] 3.1 Try `base::Dialog` for the setup and failure dialogs (D5): `open(status.shows_dialog())`,
  `close_on_escape(false)`, `close_on_backdrop_press(false)`, and our card with a `black/50` backdrop. Accept it only
  if a screenshot matches `gui_tauri`, there is no motion beyond the reference's 200ms fade-in, a click on the switch
  behind it does nothing, Escape does nothing and the window does not drag while the dialog is up. If accepted, the
  shell passes `Shell::dialog_focus` to the dialog, focuses it when the dialog opens and releases it when the dialog
  closes (D5). If not, keep the overlay and write the failed check into D5 and into `setup/dialog.rs`'s module doc.
  Verify that the `app.rs` dialog tests (cannot be dismissed, blocks what is behind it, holds focus) pass either way.

## 4. Wrap-up

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets` and `cargo test --workspace`. Verify all
  three are clean.
- [x] 4.2 Compare the whole frame and the setup and failure screens side by side with `gui_tauri` (screenshots,
  including a keyboard Tab pass). Verify there is no visible difference beyond D3's focus ring, and record any parity
  gap left open.
