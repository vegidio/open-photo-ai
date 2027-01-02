## 1. Settings model

- [x] 1.1 Add `metadata` (default Keep) and `remove_location` (default on) to `Settings`, each with a lenient reader that falls back to its default, and update the documented file shape. Verify with tests in `settings/tests.rs` for the defaults, a round trip, and an unreadable value costing no other preference.
- [x] 1.2 Add both to `pages::Field` and the Export page's fields. Verify the page tests cover each field being on exactly one page, Export's reset restoring both, and `merge` copying both.
- [x] 1.3 Add `metadata` and `removeLocation` to `events::SettingKey`. Verify with a test that changing each one names it in `settings_saved`.

## 2. Settings > Export page

- [x] 2.1 Give `SegmentedControl` a text-only labelled form with 28px items, as screen 18d draws it. Verify with a test that choosing an item reports its value and that the existing segmented control tests still pass.
- [x] 2.2 Add the settings strings to all 14 locale files, reusing the export dialog's existing translations where the text is the same, and extend the Export page's description. Use the copy decided in design.md. Verify the locale tests pass and that every locale file has every new key.
- [x] 2.3 Draw the metadata card below the quality card: the Metadata control, and the Remove location switch with its locked state. Verify with dialog tests that an edit is discarded by Cancel and stored by Save, that the switch is locked on under Remove all, and that the user's own choice returns with Keep all.

## 3. Export dialog

- [x] 3.1 Fill the batch `Snapshot`'s metadata fields from the saved settings. Verify with export dialog tests that the export request carries the defaults (Keep, location removed) and each changed preference.
- [x] 3.2 Remove the metadata card, the two `ExportChoices` fields with their readers, and the export dialog's metadata strings from all 14 locale files. Verify with tests that the dialog draws no metadata control and that a file with the old keys keeps its other export choices, and search `crates/gui` for leftover uses.

## 4. Documentation and verification

- [x] 4.1 Update the README's export step to say the metadata choice is in Settings > Export and that the location is removed by default. Verify by reading the rendered step.
- [x] 4.2 Run `cargo fmt --check`, `cargo clippy` and `cargo test` for the workspace. Verify all three pass.
- [x] 4.3 Run the app and take screenshots of Settings > Export, in both metadata states, and of the export dialog. Compare them with `project/Screen-17d.dc.html` (18d) and the export screens (17a) in the design artifact. Then export a photograph that has a GPS position with the defaults and with Remove location off, and verify the position is absent from the first file and present in the second.
