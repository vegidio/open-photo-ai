## 1. Settings and navbar

- [x] 1.1 Swap the Export and Storage rows in `PAGES` (`crates/gui/src/settings/pages.rs`). Make the settings dialog tests look up a page's nav index from `PAGES` by `PageId` instead of hard-coding `show(3, …)`, and assert the order General, Performance, Enhancements, Storage, Export. Verify with `cargo test -p gui settings`.
- [x] 1.2 In the navbar's Dimensions card (`crates/gui/src/navbar.rs`), replace `grid_cols(2)` with `grid_cols_max_content(2)` and give each label cell a 56px minimum width. Add a test that the gap between a label's right edge and its value's left edge is 12px (`gap-x-3`). Verify with `cargo test -p gui navbar`.

## 2. Sidebar and shared controls

- [x] 2.1 In `remove_button` (`crates/gui/src/enhancements/row.rs`), rest the ✕ at `secondary` and take `input` on its own hover, through the button's `Styled` refinements. If Kit's variant hover overrides the refinement, move the button to `BaseButton` (design decision 3). Verify that a test hovering the row and then the control reads the two backgrounds, and that no other secondary button changed (`cargo test -p gui enhancements`).
- [x] 2.2 Give the slider's range fill `rounded_l_full()` (`crates/gui/src/ui/slider.rs`). Verify that the existing slider tests still pass and that the Zoom, Export quality, Intensity and Crop sliders all show a round left end in the running app.
- [x] 2.3 Let `ui::Checkbox` (`crates/gui/src/ui/checkbox.rs`) take label content inside the base `Checkbox`. The root becomes the clickable row and the 16px box an inner element, styled from the state, with the focus ring on the box. The unlabelled path stays unchanged. Verify with new checkbox tests: pressing the label toggles it, the label is its accessible name, and a disabled one ignores the label. The existing checkbox and drawer strip tests must pass unchanged.
- [x] 2.4 Move the drawer's Select all label into its checkbox (`crates/gui/src/drawer/mod.rs`): the row's classes go on the checkbox root, the sibling text is removed and the fade is applied once. Add a test that presses the label's text through none, some and all, and one for the disabled state. Verify with `cargo test -p gui drawer`.

## 3. Preview

- [x] 3.1 Make the drawer's `slide()` transition `pub(crate)`, and drive the pane labels' bottom offset in `crates/gui/src/preview/mod.rs` through Kit's `transition` towards `label_bottom(drawer_open)`. Add a test that advances the clock halfway through an unfold and finds the label between 10px and 138px, and at 138px once the slide ends. Then confirm in the running app that the labels slide with the drawer and turn back with it when the drawer folds mid-unfold.

## 4. Verification

- [x] 4.1 Run `cargo fmt --all`, `cargo clippy -p gui --all-targets -- -D warnings` and `cargo test -p gui`, all clean. Then compare side by side with `gui_tauri`, never running both at once: screenshot the settings nav, the Dimensions card, a hovered enhancement row with the pointer on the row and then on the ✕, the Zoom and Export sliders at a low value, and the drawer header. Record the intended differences (1, 3, 6) as matching the delta specs. Then `openspec validate polish-gui-hover-sliders-labels --strict` passes.

## 5. Found during verification

- [x] 5.1 On the Settings dialog's Storage page, name the face-finding model's family "Detection" rather than "Face detection": rename the catalogue key `settings.storage.faceDetection` to `settings.storage.detection` in every locale of `crates/gui/locales`, and update the storage format tests (English and German). Verify with `cargo test -p gui storage`.
- [x] 5.2 Stop the crash while the Settings dialog is open (`range end index out of range` / `unbalanced scene layers` in `gpui-pre`'s `Scene`): draw the Settings and Crop/Rotate dialogs uncached inside their overlay (design decision 7). Add a test that the Settings dialog is rebuilt every time the modal layer is, which fails with the dialog cached. Verify with `cargo test -p gui`.
- [x] 5.3 Print a backtrace on any panic in development: `just run` sets `RUST_BACKTRACE=1` for `gui`, `gui_tauri` and `cli`.
