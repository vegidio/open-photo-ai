## 1. Switching a removal's model

- [x] 1.1 Add `Masks::set_model(path, model)` and `store::set_model(path, model, cx)` in `crates/gui/src/removal/store.rs`
  (design §3): rebuild the removal on the kept mask, keep the mask and coverage, emit `Remasked` and notify only on a
  change. Verify with unit tests: a switch changes `model`, `removal` and the line and keeps `covered`; the current
  model or a path with no mask is no change; a `set` after a switch keeps the switched model; another path is untouched;
  Settings' default is not read.

## 2. One panel and tray for both kinds of row

- [x] 2.1 Introduce the `Subject` enum (design §1) and make `ModelTray` take it: the family, the chosen option and the
  write come from the subject, with `Subject::Removal` calling `store::set_model`. Verify that the existing
  `model_tray.rs` tests pass unchanged, plus a new test that a removal subject offers Dubai HD, Dubai SD, Abu Dhabi HD
  and Abu Dhabi SD with the kept one chosen.
- [x] 2.2 Make `options::panel` take a `Subject`, title it from `presented(family)`, and add the
  `Subject::Removal => [tray, separator, mask_block]` arm. Verify that the existing `options.rs` tests pass unchanged.
- [x] 2.3 Add `mask_block` in `options.rs` (design §4), mirroring `faces_block`: the `removal.mask` heading, the
  centred `removal.maskHelp`, and an always-enabled full-width `removal.editMask` button that dismisses the panel and
  calls `removal::open`. Give it the `mask-block` and `edit-mask` selectors. Verify with a test that the block sits
  under a separator below the tray at the Faces block's spacing.

## 3. The removal row opens its options

- [x] 3.1 Give `RemovalRow` the popover, bounds and popover subscription `EnhancementRow` keeps (design §2), sharing
  the common part rather than copying it. Its trigger toggles the panel through the same `toggle` and press handling
  as `trigger_button`, and the row draws `options::panel(path, Subject::Removal(kept.model), ..)` while it is open.
  Verify that the enhancement rows' existing tests still pass.
- [x] 3.2 Replace the test "operating the row opens the dialog" in `row.rs` with tests for the spec's scenarios: the row
  opens the panel and no dialog; Escape, the close control, a press outside and a second press on the row close it
  with nothing re-run; Edit mask closes the panel and opens the dialog on the image's mask.
- [x] 3.3 Add tests for switching from the row's panel: choosing Abu Dhabi SD updates the row's line to
  "Abu Dhabi, N% removed, SD" with the same N, starts one run and leaves the panel open; the second image and Settings'
  default are unchanged; choosing the chosen option starts no run; Edit mask followed by Apply keeps the switched
  model. Also add a test that the menu's Object Removal entry still opens the dialog directly.

## 4. Strings

- [x] 4.1 Add `removal.maskHelp` and `removal.editMask` to all 14 locale files in `crates/gui/locales`, translated, with
  the help text's line break. Verify with the i18n completeness check or test that every locale has both keys, and by
  showing the panel in a non-English locale with no missing key.

## 5. Specs, checks and visual verification

- [x] 5.1 Update the doc comments that describe the old behaviour (`RemovalRow`'s "Operating it opens the Object
  Removal dialog", `removal/mod.rs`'s "dialog (screen 20a)" now being screen 20b, the menu module's note). Verify by
  grepping for the old wording.
- [x] 5.2 Run `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test` for the workspace, and verify all
  three pass.
- [x] 5.3 Run the app, open an image, apply a mask, operate the Object Removal row, and screenshot the panel. Verify
  against screen 20a of the "Open Photo AI" design artifact (layout, spacing, colours, copy), then verify that Edit mask
  opens the dialog and that switching the model re-runs the image.
