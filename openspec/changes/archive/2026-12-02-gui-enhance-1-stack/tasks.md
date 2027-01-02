## 1. The per-image list (`gui`)

- [x] 1.1 Add the `enhancements/` module: a global `Enhancements` entity mapping each open image's path to its list,
      with `init` and an accessor, pruned by an observer of `Files` (design D1). Verify: unit tests show that two
      images keep separate lists, that closing one leaves the other's, and that `close_all` and then reopening the
      same path give an empty list.
- [x] 1.2 Add the `Enhancement` entry, which carries family, `ModelChoice` and `Amount`, and its `operation()`, built
      through `VariantEntry::published` + `build` (design D2). Verify: a unit test builds every family's default
      entry into an `opai::Operation`, except face recovery, which builds with empty faces. A second test checks that
      an unpublished codename or precision is refused.
- [x] 1.3 Add `new_enhancement(family, record, settings)` with the starting values read from Settings, the catalogue
      and `opai::suggested_scale` (design D3). Verify: unit tests show that light adjustment and colour balance arrive
      at 50% bias, and denoise and sharpen at 100% strength. Colorization arrives with Delhi when nothing was chosen,
      and with a chosen default when one was. A smaller image's upscale arrives at a larger scale than a larger
      image's.
- [x] 1.4 Add insertion in catalogue apply order, one entry per family, and removal (design D4). Verify: unit tests
      cover these spec scenarios: "Added between the enhancements already there", "Colour balance / Denoise / Sharpen
      / Colorization in pipeline order", and "Removing one of several". Another test checks that the gui menu order
      agrees with the catalogue's apply order.

## 2. Strings (`gui`)

- [x] 2.1 Add `enhancements.info`, `enhancements.infoModel`, `enhancements.infoScale` and `enhancements.remove` to all
      fourteen `crates/gui/locales/*.yml`. Copy them from `gui_tauri`'s catalogues, converting `{{x}}` to `%{x}`.
      Verify: a new test in `i18n.rs`, modelled on `the_tensorrt_question_is_in_every_locale_with_balanced_emphasis`,
      checks that all four keys are present in every locale file, not just reached through the English fallback,
      and that none keeps a `{{x}}` placeholder.

## 3. The add menu (`gui`, screen 10)

- [x] 3.1 Add the add-menu view on Kit's base `PopoverState` + `Positioner`, with the geometry of design D5. It offers
      the seven entries in menu order, each with its glyph and name. Entries already in the list are drawn at 50%
      opacity and are inert. Verify: GPUI tests show the menu offers the seven entries in order, and that an entry
      already added cannot be chosen.
- [x] 3.2 Make the sidebar's *Add enhancement* button live while an image is open. It opens the menu, keeps the
      secondary background while the menu is open, and has keyboard navigation (Up/Down skip unavailable entries,
      Enter chooses, Escape returns focus). Choosing closes the menu, then adds to the current image's list and does
      not open options. Verify: GPUI tests show that choosing Upscale adds one row and closes the menu, that
      keyboard-only choosing works, and that with no image open the button is disabled.

## 4. The rows (`gui`, screen 15)

- [x] 4.1 Draw the current image's list under the Autopilot/Add block in apply order, laid out as in design D6, and
      follow the current image. Verify: a GPUI test checks that two images with different lists each show their own
      rows when made current.
- [x] 4.2 Compose each row's info line from the catalogue label, quality tier and amount (design D7): `infoScale` for
      upscale, `info` for denoise, sharpen, light adjustment and colour balance, and `infoModel` for colorization and
      face recovery. Verify: unit tests show the lines *Kyoto, 2x, HD*, *Gothenburg, 100%, HD*, *Paris, 50%, HD*,
      *São Paulo, 50%, HD*, *Delhi, HD* and *Athens, HD*, and an SD choice reads *SD*.
- [x] 4.3 Add the revealed ✕ remove button (design D6), shown on row hover or focus, reachable by Tab, operated by
      Enter or Space, and named "Remove enhancement". Verify: GPUI tests show that the button is absent until the row
      is hovered, that hovering reveals it and clicking removes only that row, and that tabbing to it and pressing
      Enter removes the row.

## 5. Verification

- [x] 5.1 Run `gui` and `gui_tauri` side by side on `fixtures/test.dat` in the same state and capture screenshots of
      both. The states to capture are: menu open with Colorization hovered and Face Recovery and Upscale already added
      (screen 10), and a list of four with the Sharpen row hovered (screen 15). Verify: menu placement, sizes,
      opacity, row layout, info lines and the ✕ match, and any difference is fixed or recorded.
- [x] 5.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`.
      Verify: all three are clean.
