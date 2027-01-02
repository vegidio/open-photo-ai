## 1. Faces and the choice (`gui`)

- [x] 1.1 Add `FaceChoice` in a new `faces/choice.rs` (design D3). It holds `skipped` and `restored` sets of
      `opai::Rect`, and offers:
      - `keeps(face)`;
      - `chosen(found)`, the count of faces it keeps;
      - `after(shown, off) -> Option<FaceChoice>`, which leaves faces not shown untouched and answers `None` when
        nothing changed.

      Verify: unit tests show that:
      - a face of 512×512 or less is kept by default, and a larger one is not;
      - a skipped small face and a restored large face are honoured;
      - `after` records only exceptions to the default;
      - `after` keeps a face that was not shown as it was;
      - `after` answers `None` for an unchanged selection;
      - turning a large face on and then off again leaves no exception.
- [x] 1.2 Add the global `Faces` entity in `faces/mod.rs` (design D1):
      - `ImageFaces { identity, found: Option<Vec<Face>>, choice }`, keyed by path, with the `detecting` set;
      - `init`, which prunes from `Files`;
      - `record`, which refuses a closed path or a different identity, writes nothing for equal faces, and never
        writes the choice;
      - `set_choice`;
      - `get`.

      Verify: GPUI tests show that:
      - closing one image drops its faces and choice and keeps the others';
      - *Close all* drops all of them;
      - a record for a closed path is dropped;
      - a record for a still-open image that is not the current one is kept;
      - a second equal record does not notify;
      - recording faces leaves an existing choice untouched;
      - reopening a file starts with nothing held.

## 2. The run and the picker's detection (`gui`)

- [x] 2.1 Carry the choice into the run, and the faces out of it (design D4):
      - `RunRequest.choice`;
      - `run_chain` passes `FaceSelection::Detect` built from `choice.keeps`;
      - `RunOutcome::Enhanced.found`: `Found` becomes `Some(faces)`, `Failed` becomes `Some(empty)`, and `NotAsked`
        becomes `None`.

      Update `backend::outcome` and the scripted double. Verify: `backend.rs`'s outcome tests are extended for each
      `ChainFaces` arm, and the existing run tests pass.
- [x] 2.2 Make the choice part of `Wanted`, but only while the list holds a face recovery. Make `Run` observe `Faces`,
      and record a landed run's faces for its path and identity before applying the picture (design D4). Verify: GPUI
      tests with the scripted backend show that:
      - a landed face-recovery run records its faces;
      - recording them starts no run;
      - applying a different choice starts exactly one run, whose request carries it;
      - a choice changed on an image with only an upscale starts no run;
      - a displaced run's faces are not recorded;
      - a run that lands after its image was closed records nothing.
- [x] 2.3 Add `Backend::detect(path, identity, provider)` (design D5):
      - **native:** read through the decoded cache, refuse a changed identity, then
        `Opai::execute(Detection::for_face_recovery())` with no progress and no cancellation;
      - **scripted double:** records each request and answers on demand.

      Verify:
      - a scripted-backend unit test covers the request it records;
      - a test marked `#[ignore]` (it needs the detector on disk) runs the native backend on `fixtures/test.dat` and
        finds at least one face on CPU and on CoreML.

## 3. The row and the options panel (`gui`)

- [x] 3.1 Count faces in the row's info line: `Enhancement::info_in` takes `(found, chosen)`, and the row passes it for
      a face recovery once faces are known (design D6). Verify: unit and GPUI tests show:
      - `Athens, HD` before faces are known;
      - `Athens, 2 Faces, HD`;
      - `Athens, 1/2 Faces, HD`;
      - `Athens, 0/2 Faces, HD`;
      - `Athens, 1 Face, HD`;
      - `Athens, 0 Faces, HD` for a photograph with nobody in it;
      - the line follows an applied choice.
- [x] 3.2 Add the face-recovery body to `options.rs`: the tray, a separator, the *Faces* heading, the centred two-line
      help and the *Select faces (N)* secondary button, disabled while no faces are known or none were found
      (design D6). Verify: GPUI tests show that:
      - the block sits under a separator;
      - the button reads the chosen count;
      - the button is disabled before detection and for an empty answer, and enabled once faces are recorded;
      - opening and closing the panel writes nothing and starts no run.
- [x] 3.3 Ask for the picker's detection when a face recovery's panel opens over an image with unknown faces and none
      is in flight. Record `Ok`, log `Err` and leave the faces unknown, and clear `detecting` either way (design D5).
      Verify: GPUI tests with the scripted backend show that:
      - opening the panel asks once;
      - reopening it while the first is in flight asks nothing;
      - an answer enables the button with the panel still open;
      - a failure leaves it disabled and raises no notice;
      - an answer after the image was closed records nothing;
      - opening the panel when faces are already known asks nothing.

## 4. The Select faces dialog (`gui`)

- [x] 4.1 Add `Dismiss::{None, Escape, Anywhere}` to `ui::modal`. `Anywhere` closes on a backdrop press. Move the
      setup, TensorRT and Settings dialogs to `None`/`Escape` (design D8). Verify:
      - the existing dialog tests pass unchanged, including the backdrop press that does not close Settings;
      - a new test shows that an `Anywhere` dialog's callback runs on a backdrop press and on Escape.

      Recorded: the press is taken on the backdrop `ui::modal` draws, not through Kit's `close_on_backdrop_press` as
      design D8 says. Kit listens on its dialog host, which that backdrop occludes (the occlusion is what keeps a press
      from reaching the navbar), so Kit never sees it. An `Anywhere` card also occludes, so a press on the card is not
      one on the backdrop. The behaviour is D8's.
- [x] 4.2 Add `SelectFaces` (`faces/dialog.rs`) and `Modal::Faces` in `Shell`, opened by the panel's button after the
      panel is dismissed. The working copy is seeded from the stored choice at open, and `shown` is copied at open.
      Apply writes `after(...)` only when it is `Some`. Escape, the ✕ and a backdrop press discard (design D7).
      Verify: GPUI tests show that:
      - pressing the button closes the panel and opens the dialog;
      - toggling a box and applying writes the choice and starts one run;
      - toggling three boxes and applying starts one run;
      - opening and applying without a change starts no run;
      - each way of dismissing leaves the choice and starts no run;
      - a detection recorded while the dialog is open does not reset the working copy;
      - setup and TensorRT still take precedence.
- [x] 4.3 Draw the dialog (design D7):
      - the card 32px from the top and bottom, its width fitted by `pictureFit` from the viewport and floored at the
        footer's measured width;
      - the title bar with the ✕;
      - the 2px-padded picture from a 2048-bound rendition, drawn before its pixels arrive;
      - one box per face, as shares, `border_3`, 4px radius, `warning` when chosen and `foreground_dim` when skipped;
      - each box a tab stop with the focus ring and the name *Toggle face N*;
      - the 52px footer with the hint and *Apply to K of N faces*.

      Verify: GPUI tests show that:
      - for a 3:2 and a 2:3 photograph, the picture keeps the photograph's aspect and the card fits inside the window
        with 32px top and bottom;
      - a box lands at its face's share of the picture;
      - Tab reaches each box in detector order, and Space toggles it;
      - the Apply label follows the toggles;
      - no box is drawn on the canvas.

      Record whether Kit's base button exposes a pressed state.

      Recorded: it does. Kit's base `Button` implements `InteractiveElement`, whose `aria_toggled` each box sets
      (Radix's `aria-pressed`). Also: Kit's styled button sizes its label itself (`text-sm`), so a 13px label needs
      `ui::Button::label_size`, added for the panel's Select faces button and the dialog's Apply.

## 5. Strings (`gui`)

- [x] 5.1 Add to all fourteen `crates/gui/locales/*.yml`, copied from `gui_tauri`'s catalogues with `{{x}}` converted to
      `%{x}`, `<br/>` to `\n`, and every plural category the reference has kept (design D9):
      - `enhancements.infoFaces`;
      - `enhancements.faces_*` and `enhancements.faces_partial_*`;
      - `enhancements.faceSelector.{title, help, button}`;
      - `faces.{selectFaces, toggleFace, hint, apply_*}`.

      Verify: the `i18n.rs` key test, extended with the new keys, shows each one present in every locale file
      directly, not through the `en` fallback, and the plural test resolves `faces_partial` in English and Russian.

## 6. Verification

- [x] 6.1 Run `gui` and `gui_tauri` in turn on `fixtures/test.dat` at 1280×720 in the same state, and capture
      screenshots of both:
      - screen 14: a face recovery's panel with its faces known;
      - screen 14b: the dialog with one face skipped;
      - the row reading `1/2 Faces`, or the fixture's equivalent;
      - the button disabled while detecting;
      - the dialog for a tall, narrow photograph in a short window.

      Then apply a choice with the processor at CPU and at CoreML, and confirm from the log that the chain re-runs
      once and restores only the chosen faces. Verify: the panel block, dialog geometry, boxes, footer and row line
      match the reference. Fix any difference or record it here.

      Recorded (2026-12-03, macOS, apps run one at a time, Auto/CoreML):
      - **Matching:** screens 14 and 14b match `gui_tauri`: the panel block, button size, dialog size and position,
        box geometry and colours, footer, and the row reading `Athens, 2 Faces, HD` then `Athens, 1/2 Faces, HD`.
        The ✕ and a backdrop click discard; Apply re-ran the chain once, with one face box in the log.
      - **Not observed by hand:** Escape (the synthetic key reached neither app, the reference included). It is
        covered by the GPUI tests.
      - **Differences outside this slice:** the sidebar sits 1pt lower and the drawer buttons 1–1.5pt left; the
        reference has a crop button (crop is not ported).
      - **Small offsets:** the italic info line is 3pt narrower, and the Apply button's left edge differs by 1–3pt.
        Both follow the text's shaped width.
      - **CPU (2026-12-03, processor set to CPU):** adding the face recovery ran once, served from the run store, with
        both faces in its tag (`fr-athens-fp32-w1.000-f419.42,…;110.76,…;`), and the row read `Athens, 2 Faces, HD`.
        Skipping the right face and applying started exactly one more run (generation 2), tagged with the left face
        only (`-f110.76,44.44,185.74,149.47;`). That choice had never run before, so it was computed: Athens built on
        CPU, the backend reported `requested: Cpu, actual: [Cpu]`, and the run took 2.9s. The row then read
        `Athens, 1/2 Faces, HD`. The detection was served from the store; detection on CPU itself is covered by
        `the_picker_finds_a_face_in_the_fixture_on_the_cpu`, which passes.
- [x] 6.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`.
      Verify: all three are clean.
