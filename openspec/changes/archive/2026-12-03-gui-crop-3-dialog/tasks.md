## 1. The model's new operations (`gui`, `crop/geometry.rs`, `crop/cropper.rs`)

- [x] 1.1 Add `Model::seed(Crop)` (design D1): set the flips, split the signed turn into quarters and a fine rotation
      by truncating toward zero, and set the rectangle, clamped to the extent. Leave the ratio free. Verify with unit
      tests:
      - a seeded -45 000 reads a fine rotation of -45 with zero quarters;
      - a seeded 135 000 reads 1 quarter and +45;
      - three quarters plus -10° round-trips;
      - `crop()` of a model seeded with any `Crop` equals that `Crop`, including under each mirror and at the extent's
        edge.
- [x] 1.2 Add `Model::swap(Option<f64>)` and `Model::reset()` (design D1):
      - a swap transposes, keeps the top-left, takes the given ratio, then shrinks and moves the rectangle inside;
      - reset returns every default, and answers `false` when the model is already there.

      Verify with unit tests:
      - a swap under 16:9 yields a 9:16 rectangle with the lock still on;
      - a free swap exchanges width and height exactly;
      - a swap that would pass the extent is shrunk, keeping its new proportions;
      - reset after a turn, a mirror, a ratio and a drag gives `crop()` that `Framings::set` normalises to `None`.
- [x] 1.3 Add `Model::set_width` and `Model::set_height` (design D1): clamp the typed edge to `[min_edge, extent]`.
      Under a lock, derive the other edge, and shrink both together where it would pass the extent. Keep the
      top-left, then move the rectangle inside. Verify with unit tests:
      - typing 2560 on a 6000-wide photograph gives exactly 2560;
      - a width larger than the photograph is clamped to it;
      - 16:9 typed at 1920 gives 1080;
      - a 16:9 width whose derived height passes the extent shrinks both edges and stays 16:9 within a pixel;
      - a free width leaves the height unchanged.
- [x] 1.4 Forward `seed`, `swap`, `set_width`, `set_height` and `reset` through `Cropper`, and add the `ratio()` and
      `flips()` readers. `seed` and `reset` request a new turned image when the turn or a flip changed, and `reset`
      returns the zoom to fitted. Verify with GPUI tests on the scripted backend:
      - each operation emits `CropperChanged` once, and a no-op emits none;
      - a seed with a turn requests one turned image;
      - a reset from a magnified view leaves the zoom at scale 1.

## 2. Assets and strings (`gui`)

- [x] 2.1 Add the Lucide `crop`, `rotate-cw`, `flip-horizontal`, `flip-vertical` and `arrow-left-right` SVGs to
      `crates/gui/assets/icons`, and register them in `assets.rs` (design D5). Verify with a test that loads each icon
      through the asset source.
- [x] 2.2 Add the i18n keys from design D7 (`crop.*`, `common.apply` and `common.reset`) to all fourteen
      `crates/gui/locales/*.yml`. Copy the wording from the matching `gui_tauri` JSON catalogues and edit none of them.
      Verify:
      - `locales_are_complete` passes;
      - a new `the_crop_strings_are_in_every_locale` test checks each key in every locale against the `gui_tauri`
        catalogue's value.

## 3. The Crop/Rotate dialog (`gui`, `crop/ratios.rs`, `crop/dialog.rs`)

- [x] 3.1 Add `crop/ratios.rs` (design D2): the ten options in the design's order, each with its label (a catalogue key
      or a literal), its value, its declared inverse and its `boxed` proportions. Verify with unit tests:
      - every option's inverse is in the table;
      - each option is its inverse's inverse;
      - Free and Square are their own;
      - every numeric value times its inverse's value is 1 within 1e-12.
- [x] 3.2 Add `CropDialog` with its layout (design D3, D4; screen 19, `CropRotate.tsx`). It sits inset 32px, with a
      closable title bar and the dotted surface under the body. The left pane holds the cropper. The 256px right column
      holds, in order:
      - "Aspect Ratio", the grid placeholder, a rule, and "Dimensions";
      - the `w`/`h` fields with the swap button;
      - the zoom hint;
      - Cancel and Apply.

      The fields follow D4: committed on each parsed keystroke, blurred on Enter, the minimum on an empty blur, and
      rewritten from the cropper only while unfocused. Verify with GPUI tests:
      - the card's bounds are the window inset by 32px;
      - `debug_selector`s show the dotted surface under the pane even with the canvas set to the animated background;
      - typing `2560` into `w` resizes the rectangle while the field keeps `2560`;
      - an emptied `w` that is blurred commits the minimum;
      - the swap button transposes the fields.
- [x] 3.3 Add the ratio grid and the rotate row (design D5):
      - the grid has ten Kit base `Button`s with `aria_toggled`, a 45px well with a 2px ring, the ratio's shape in
        1.5px strokes (dashed for Free), and the marked option's colours;
      - the row holds the quarter turn and the two mirrors (icon buttons with accessible names), the -90..90 slider
        with `fill(false)`, a `N°` bubble, 13 marks and a `0°` label, and an `outline` Reset.

      Each control calls its `Cropper` operation, and choosing a ratio, swapping and resetting keep the marked key and
      the model's ratio together. Verify with GPUI tests:
      - choosing 16:9 marks it and gives the largest 16:9;
      - swapping marks 9:16;
      - the quarter turn after +7° leaves the slider at 0;
      - Reset marks Free and puts the slider at 0;
      - marks 0 and 12 sit at the thumb's centre at -90 and +90.

      Note (task 5.1): the side-by-side showed the reference's ruler spans the whole track, so marks 0 and 12 sit 8px
      outside the thumb's centre at the ends. The ruler follows the reference, and the test pins it to the track's
      ends; see design.md D8, gap 7.

## 4. Opening, applying and dismissing (`gui`, `app.rs`, `sidebar.rs`)

- [x] 4.1 Add `crop::open(path, cx)`, the `OpenCrop` event and `Modal::Crop`, ordered after `Faces` (design D3). The
      shell opens the dialog only with no modal up and a record with dimensions, and seeds it from `framings::get`. It
      closes the dialog without writing if the image is closed while the dialog is up. Verify with GPUI tests:
      - opening over a framed image seeds the cropper with that framing;
      - opening while Settings is up does nothing;
      - Settings from the menu does nothing while the dialog is up;
      - closing the image closes the dialog with nothing recorded.
- [x] 4.2 Wire the ways out (design D3):
      - Escape, the close control and Cancel each emit `Closed` and write nothing;
      - a backdrop press does nothing;
      - Apply calls `framings::set` with `cropper.crop()`, then closes;
      - the Apply call site carries the comment for the deferred `crop_applied` event.

      Remove the `expect(dead_code)` markers on `Crop::new`, `Framings::set`, `framings::set` and `mod crop;`. Verify
      with GPUI tests:
      - applying a dragged rectangle emits `Reframed` once, and the navbar shows the framed dimensions;
      - opening and applying without a change, on an unframed image and on a framed one, emits no `Reframed`;
      - reset then Apply on a framed image records none;
      - turning then Cancel, or Escape, leaves the framing as it was;
      - a backdrop click leaves the dialog open.
- [x] 4.3 Add the miniature's Crop/Rotate button (design D6): an `outline` `icon-sm` button with the `crop` icon and
      `bg-secondary`, 12px from the area's bottom-right, drawn only with the miniature, labelled `crop.open`, and
      opening the dialog for the current image. Verify with GPUI tests:
      - the button is absent with no image open and present with one;
      - clicking it brings up `Modal::Crop` for the current path.

## 5. Parity and housekeeping

- [x] 5.1 Compare the dialog side by side with the running `gui_tauri` (design D8). Run one application at a time, with
      `fixtures/test.dat` and the same window size, in the five states D8 lists. Include slice 2's deferred items:
      - (a) the stencil's colours;
      - (b) the confinement while magnified;
      - (c) panning outside the rectangle;
      - (d) the body's cursor.

      Fix what differs in the dialog, and fix the cropper only where it differs from slice 2's design. Verify: the
      screenshots are taken, and design.md D8 records the findings and any accepted gaps.
- [x] 5.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
      Verify:
      - all three are clean;
      - no `gui-crop-3` dead-code marker remains (`grep -rn "gui-crop-3" crates/gui/src` finds no `expect`);
      - in the running `gui`, a photograph can be framed, re-opened on its framing, reset and applied back to whole.
