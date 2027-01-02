## 1. Closing images

- [x] 1.1 Add `Files::close(path)` and `Files::close_all()` per D4, with a pure `current_after_closing(removed, current, remaining)`.
  Verify with unit tests in `files.rs`:
  - each row of D4's table;
  - closing a picked image unpicks only it;
  - closing an unknown path changes nothing;
  - `close_all` leaves no records, nothing picked and current 0;
  - a closed path is no longer filtered out by `unopened`.
- [x] 1.2 Check that reaching zero through `close_all` and through closing the last image folds the drawer and resets
  the divider, with no new wiring. Verify with GPUI tests through both routes.

## 2. Reveal

- [x] 2.1 Add the guarded reveal per D5 and D6:
  - a pure `reveal_target(files, path)`;
  - the `cfg!`-chosen label key;
  - a `reveal` that calls `cx.reveal_path` or logs and shows `errors.revealFileFailed` through `notify_failure`.

  Verify:
  - unit tests check `reveal_target` for an open file, an unopened path, a deleted file and a record without
    dimensions;
  - a GPUI test with an injected reveal, as in `show_logs_at`'s tests, checks a deleted file shows the notice and
    reveals nothing.

## 3. The menu

- [x] 3.1 Try Kit's styled `DropdownMenu` and `PopupMenu` against both placements (D1). Record in the module's doc
  comment what each could not reproduce. Then build the menu on the base `PopoverState` and `Positioner` with
  application-drawn items, separator and colours. Verify: the module doc names the component and the primitive
  tried, and what they lacked.
- [x] 3.2 Add the single `file_menu(id, record, anchor)` with `MenuAnchor::{Navbar, Thumbnail}` per D2:
  - the three items in order, with the separator before the reveal;
  - each handler closes the menu before acting (D3);
  - the path is captured at open.

  Verify with GPUI tests:
  - the menu shows *Close image*, *Close all images*, a separator, then the platform's reveal label;
  - each item closes the menu.
- [x] 3.3 Place the two anchors per D1:
  - Navbar is below the trigger, centred, offset `FILE_MENU_GAP * 2`;
  - Thumbnail has its bottom-left corner at the trigger's top-right plus `FILE_MENU_GAP` in each axis, kept inside
    the window.

  Verify with GPUI tests using `debug_bounds`:
  - the navbar menu's horizontal centre equals the trigger's;
  - the thumbnail menu's left equals trigger right + 16 and its bottom equals trigger top - 16;
  - a thumbnail at the strip's right end keeps its menu inside the window.

## 4. Wiring

- [x] 4.1 Make the navbar trigger live: the current image's `file_menu` with `MenuAnchor::Navbar`, replacing the
  disabled `file_options_button`. Verify with GPUI tests:
  - the trigger is enabled with an image open;
  - *Close image* closes the current image and the next becomes current;
  - no trigger is drawn with no image open.
- [x] 4.2 Make each thumbnail's trigger live with `MenuAnchor::Thumbnail`, keeping its `block_mouse_except_scroll`
  wrapper. Apply D7 (a press inside the open menu does not fold the drawer) and D8 (a second trigger replaces the
  open menu in one press). Close the menu when the strip scrolls. Verify with GPUI tests:
  - pressing the trigger does not change the current image;
  - closing a non-current thumbnail's image leaves the current image alone;
  - choosing an item does not fold the drawer;
  - a press on the canvas closes the menu and folds the drawer;
  - pressing a second thumbnail's trigger opens its menu in one press.

## 5. Strings

- [x] 5.1 Add `menu.file.close`, `menu.file.closeAll`, `menu.file.showIn`, `menu.file.showIn_darwin`,
  `menu.file.showIn_windows` and `errors.revealFileFailed` to all fourteen `crates/gui/locales/*.yml`. Copy each from
  `gui_tauri`'s catalogue for that language. Verify: the locale-completeness test passes.

## 6. Verification

- [x] 6.1 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`, then
  run a release build manually on macOS. Verify:
  - all three commands are clean;
  - both menus are screenshotted against `gui_tauri` and screens 09 and 09b, and match in placement, size, colours
    and copy;
  - *Show in Finder* selects the file in Finder;
  - revealing a file deleted after opening shows the notice;
  - closing images down to zero folds the drawer and shows the empty canvas.
