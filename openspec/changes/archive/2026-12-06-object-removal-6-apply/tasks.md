## 1. State (GPUI-free where it can be)

- [x] 1.1 Index `ModelChoices` by `Family::APPLY_ORDER` so that Object Removal has a model choice (design D5):
      - `lenient_models` accepts `object_removal`;
      - `AutopilotExcluded` and `lenient_excluded` ignore Object Removal;
      - `ENHANCEMENTS` and `ENHANCEMENT_ORDER` stay the seven families;
      - add the `OBJECT_REMOVAL` presentation entry, returned by `presented(Family::ObjectRemoval)`.

      Verify with unit tests in `settings/enhancements.rs`:
      - a file without `object_removal` reads Dubai at its first precision and keeps the other choices;
      - `"object_removal": "dubai_fp16"` round-trips;
      - an `object_removal` entry in the Autopilot exclusions is dropped and the rest kept;
      - Autopilot's requested families never include Object Removal.
- [x] 1.2 Make the mask store keep the built operation and its model (design D2):
      - `Kept { mask, covered, model, removal }`, built through `VariantEntry::build(..with_mask)`;
      - the model is Settings' resolved choice on the first mask, and is kept on later ones;
      - `set` reports no change for an identical operation;
      - add `store::removal(path, cx)`;
      - the row's line names the model from `model_options`, and `REMOVAL_MODEL` is deleted;
      - rewrite the module notes that say the mask changes no output.

      Verify with unit tests:
      - the first set takes the current default, and a later set keeps it after the default changes;
      - remove, then set, takes the new default;
      - an identical mask notifies nothing;
      - the line reads "Dubai, 25% removed".

      Time `Masks::set` in release on a 6000×4000 mask with three objects. If it takes over 16 ms, move the build to
      the background executor (design, Risks) and test that the row appears once the build lands.

## 2. Backend

- [x] 2.1 Replace `load_framed` with `load_source` (design D1, D4):
      - an optional removal runs by `Opai::process` on the unframed photograph, at the reader's depth, under its cancel
        token;
      - then `cropped`;
      - the progress wrapper maps stage 1 to f/N and stage 2 to (1+f·k)/N;
      - the removal stage is a `remove_objects` child span.

      `RunRequest`, `ExportRequest` and `detect` gain `removal: Option<Operation>`. `analyse` passes `None`. `Scripted`
      records the removal it was asked with.

      Verify with backend tests:
      - with no removal, the chain is unchanged and so are its identities;
      - with a removal, the result's identity differs from the unremoved one;
      - two crops of the same masked file run the removal once (the second is served by the run store);
      - the mapped fraction never decreases and reaches 1 once, for k = 0 and k = 3;
      - cancelling during stage 1 stops before stage 2.

## 3. Run, export and faces

- [x] 3.1 Make the run follow the mask (design D3, specs gui-enhance and gui-object-removal):
      - `Wanted` and `Held` gain `removal`, and `Run` observes the mask store;
      - an image with only a mask is run;
      - `skipped::marked` also requires the held removal to match the current one.

      Verify with `run.rs` tests on `Scripted`:
      - applying a mask to an image with no list starts one run that carries the removal;
      - applying an identical mask starts nothing;
      - a changed mask cancels the run in flight and starts one;
      - removing the row of an image with an upscale starts a run without a removal;
      - removing the row of an image with only a mask stops the run and releases the held result;
      - a mask set on a non-current image starts nothing;
      - a mask change clears the skip marks.

      Replace the store test `setting_a_mask_wakes_neither_the_run_nor_autopilot` with one stating that the run is
      woken and Autopilot is not.
- [x] 3.2 Make the export batch read each image's removal at its turn (design D3, spec gui-export).

      Verify with `export/batch.rs` tests:
      - a masked image's request carries its removal, and an unmasked one's carries `None`;
      - a mask applied while the batch waits on earlier files is the one used.
- [x] 3.3 Make faces follow the mask (design D3, spec gui-faces):
      - faces are recorded under the removal-folded framed key;
      - `Faces` discards an image's faces when its removal changes;
      - the picker's detection request carries the removal.

      Verify with `faces` tests:
      - faces recorded under the unmasked key are refused after a mask is applied;
      - a mask change discards found faces and resets the choice;
      - the detection request carries the removal;
      - a run's found faces are recorded under the key of the `Wanted` the run was made for.

## 4. GUI and i18n

- [x] 4.1 Add the Object Removal row to the Settings Enhancements page (design D5):
      - drawn first, from `OBJECT_REMOVAL`, with its model select;
      - the Autopilot cell is empty;
      - "Reset to defaults" clears its choice.

      Verify with `settings/dialog/tests.rs`:
      - the page lists eight rows with Object Removal first;
      - it offers Dubai HD and SD;
      - choosing SD and saving writes `"object_removal": "dubai_fp16"`;
      - its row has no switch;
      - cancel restores the choice.
- [x] 4.2 Name Object Removal in the canvas progress chip, and add the strings to all 14 locales:
      - `preview.progress.objectRemoval`;
      - the Settings row's name and description;
      - anything else 4.1 needs.

      Verify that the i18n tests (every key in every locale, the descriptions test) pass, and that `Indicator::of` on an
      Object Removal report reads its short name.
- [x] 4.3 Send analytics (design D6):
      - `enhancement_added(object_removal, user)` on an Apply that gives a path its first mask;
      - `enhancement_removed(object_removal)` from the row's ✕.

      Verify with recorded-telemetry tests:
      - apply, then edit and apply, then remove, sends exactly one added and one removed;
      - Cancel sends nothing;
      - the family field reads `object_removal`.

## 5. Verification

- [x] 5.1 Add an ignored-by-default integration test on the native backend:
      - open `fixtures/test.dat`;
      - set a mask over one region;
      - set a crop with a 15° turn that cuts through the region;
      - run on CPU and on CoreML.

      Check that:
      - the result has the framed size;
      - pixels far from the mask match the unmasked run of the same framing within 1/255;
      - a second crop serves the removal from the run store, with no Dubai pass, as shown in the log or the spans.

      Then export the same image at 16 bits and check that the file is 16-bit with the region changed.
- [x] 5.2 Take screenshots of the running app, with the `gui-test-notify` agent, and compare them with the Claude
      Design artifact (`project/Main.dc.html`):
      - the dialog (20a/20b) after Apply;
      - the sidebar with the Object Removal row first, its line naming Dubai;
      - the progress chip reading Object Removal;
      - the enhanced view with the object removed;
      - the Settings Enhancements page with the Object Removal row.

      The design has no Object Removal sidebar or Settings row, so judge those two against the neighbouring rows. Report
      every difference to the user.
- [x] 5.3 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
      Done when all three are clean.
