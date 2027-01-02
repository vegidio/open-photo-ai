## 1. Preferences

- [x] 1.1 Add `language: Option<Language>`, `background: Background` and `analytics: bool` to `Settings`, per D1:
  - `Language` is a `Copy` newtype over a tag from `i18n::LANGUAGES`;
  - `Background { Particles, Dotted }` is stored lowercase;
  - each field has a lenient `deserialize_with` that logs a warning and falls back to its default.

  Verify with pure tests in `settings.rs`:
  - missing, unknown and wrongly typed values each read as their defaults;
  - each such value leaves `autopilot`, `processor`, `preview_mode` and `tensorrt_asked` as written;
  - a round trip writes `"pt"`, `"particles"` / `"dotted"` and `true` / `false`.
- [x] 1.2 Make the stored language win at startup, per D2:
  - run `settings::init` before `i18n::init`;
  - `i18n::init` takes the stored choice and falls back to `detect`;
  - add `i18n::apply(language)` as the one `set_locale` call;
  - add `i18n::ENDONYMS`, copied from the reference's `LANGUAGE_NAMES`.

  Verify with unit tests:
  - a stored `"de"` starts in German whatever the system asks for;
  - `None` follows `detect`;
  - an unshipped tag reads as `None`;
  - `ENDONYMS` covers every entry of `LANGUAGES`.

## 2. The draft and the page table

- [x] 2.1 Add `settings/pages.rs` with `PAGES`, holding the General row, and the `Field` enum with `reset` and
  `copy`, per D4.

  Verify with pure tests:
  - every `Field` is on exactly one page;
  - resetting General restores language `None`, Particles and analytics on, and leaves every other field alone;
  - `merge` copies only surface fields.
- [x] 2.2 Add the `SettingsDialog` view holding the `draft` and `page`, per D3:
  - Save merges into the store through `settings::update`, then calls `i18n::apply` and refreshes the windows when the
    language changed;
  - Cancel, Escape and the close control close without writing;
  - leave the D9 comment naming the deferred analytics events in Save.

  Verify with GPUI tests:
  - Cancel after changing all three preferences leaves `settings::get` and the file unchanged;
  - Save writes them;
  - Save with a new language switches `t!` output.

## 3. The frame

- [x] 3.1 Extend `ui::modal::overlay` with the `Dismiss` option, per D5:
  - Escape is routed to a callback;
  - a backdrop press is still ignored;
  - the setup and TensorRT dialogs are unchanged.

  Verify:
  - the existing setup and TensorRT dialog tests pass;
  - a GPUI test checks that Escape calls the callback only for a dismissible overlay;
  - a GPUI test checks that a backdrop press never does.
- [x] 3.2 Draw the settings card per D5:
  - the title bar with the close control (add Lucide `x` and `sliders-horizontal` at stroke 1.5);
  - the 184px nav column drawn from `PAGES`, with the current item marked;
  - the scrolling pane with the page header;
  - the footer with Reset to defaults, Cancel and Save.

  Wire the navbar's Settings button to open it, and join it to `App::follow_modal` below setup and the TensorRT
  question.

  Verify with GPUI tests:
  - the button opens the dialog on General with its title and description;
  - a page change through a test-only second table row keeps the draft;
  - Reset changes only the current page's fields;
  - the dialog does not open while setup or the TensorRT question is up;
  - the asset test lists the new icons.

## 4. General page controls

- [x] 4.1 Add `ui::Select` on Kit's base `Select`, generic over its items, per D6:
  - 180x34 at 13px;
  - the trigger and the menu on `background` in every state;
  - the accessible label given by the caller.

  Verify with GPUI tests:
  - opening it lists its items;
  - choosing one reports it;
  - Escape closes the menu without closing the dialog.
- [x] 4.2 Add `ui::RadioGroup` on Kit's base `RadioGroup` / `Radio`, per D6:
  - a 16px ring on `foreground-faint`, turning `primary` with an 8px dot when chosen;
  - an optional tile slot that is also a hit target;
  - a group label.

  Verify with GPUI tests:
  - a press on the tile or on the label chooses that option;
  - arrow keys move the choice.
- [x] 4.3 Add `settings/rows.rs` (`card`, `row`, `CONTROL`) and the General page's first card, per D6:
  - the Language row with the select of endonyms, sorted by endonym;
  - the Analytics row with `ui::Switch`, its off track on `input` and its thumb on `foreground`.

  Verify with GPUI tests:
  - the select shows the stored language, or the detected one when `None`, and lists all fourteen in endonym order;
  - toggling the switch changes only the draft.

## 5. Background

- [x] 5.1 Add `ui::particles::Particles` as a raw GPUI element, per D7:
  - port the reference's spawn, `targetAlpha`, edge fade, respawn and speed;
  - no mouse attraction;
  - respawn on a bounds change;
  - request animation frames only while the window is active.

  Verify:
  - pure tests cover respawn on leaving the box and the edge fade;
  - a GPUI test checks that no frame is requested while the window is inactive.
- [x] 5.2 Draw the saved background on the canvas: 120 particles for `Particles`, and `surface::dotted` at 48px
  otherwise. Give `surface::dotted` a `pitch` argument, and remove `preview.rs`'s "always dotted" comment.

  Verify with GPUI tests:
  - the default draws the particle field;
  - Dotted draws dots;
  - a choice changed in the draft does not change the canvas until Save.
- [x] 5.3 Add the General page's Preview background card, per D6: two tiles on `ui::RadioGroup`, Particles with 40
  particles at size 0.4, and Dotted at a 16px pitch, outlined in `primary` when chosen.

  Verify with GPUI tests:
  - both samples are drawn;
  - the stored choice is selected on open;
  - choosing the other changes only the draft.

## 6. Logs

- [x] 6.1 Add the Logs card, per D6:
  - Show logs resolves `opai::log_path`, checks that the file exists and calls `cx.reveal_path` on the main thread;
  - a failure is logged with its reason and shown as a `Root` error notification with `errors.showLogsFailed`.

  Verify:
  - a GPUI test with a missing log file shows the notification and calls no reveal;
  - by hand, Finder opens with the log selected.

## 7. Strings and verification

- [x] 7.1 Add the new keys to all fourteen `crates/gui/locales/*.yml`, copied from `gui_tauri`'s catalogue for each
  language:
  - `settings.reset`;
  - `settings.pages.general.{title,description}`;
  - `settings.app.{language,analytics,background,logs}.*`;
  - `errors.showLogsFailed`;
  - `common.cancel` and `common.save` where they are missing.

  Verify: the locale-completeness test passes.
- [x] 7.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`, then
  do a manual macOS run of a release build. Verify:
  - all three commands are clean;
  - screen 17 is screenshotted against `gui_tauri` and the design and matches, apart from the parity gaps named in
    the proposal;
  - a saved language, background and analytics choice survive a restart;
  - Cancel after changing each leaves the application as it was.
