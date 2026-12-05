## 1. Assets and strings

- [x] 1.1 Convert `crates/gui_tauri/frontend/assets/icon.avif` to `crates/gui/assets/images/app_icon.webp` (288x288, keeping transparency), leaving the Tauri file untouched. Expose it through `assets.rs`. Verify with a `gui` test that the asset loads from the embedded assets.
- [x] 1.2 Add `navbar.about_dialog.version` ("Version %{version}") and `navbar.about_dialog.iconAlt` to all fourteen `crates/gui/locales/*.yml`, copied from each `gui_tauri` locale with `{{version}}` converted to `%{version}`. Verify that the locale-completeness test passes and that `t!("navbar.about_dialog.version", version = "1.2.3")` renders in en and de.

## 2. Dialog

- [x] 2.1 Create `crates/gui/src/about.rs` with the closed `Link { Repository, Website }` (URL and label each) and the copyright constant (design D2, D5). Verify with unit tests that pin both URLs and labels.
- [x] 2.2 Draw the dialog card in `about.rs`: `modal::surface` at 384px, `closable_title_bar` "About", and a body of `pt-2.5 px-6 pb-7`, `gap-4`, centred, containing:
  - the 144px icon;
  - the name (20px bold) and version (13px muted, a selectable `TextView`), with `gap-1`;
  - an `mt-1.5 gap-1.5` group of the selectable copyright line and the two links, separated by a 1x12 `input` rule.

  Links are 13px in the `link` colour, underlined under the pointer, and call `cx.open_url`. Verify with a `gui` test that every element's debug selector is drawn and the version text equals `opai::version()`.
- [x] 2.3 Add the `OpenAbout` event to `navbar.rs`, emitted by `navbar-about`. In `app.rs`, subscribe to it and draw the dialog through `modal::overlay("about", .., Dismiss::Anywhere(..))` (design D1). Verify with `gui` tests that:
  - pressing About opens it with and without an image open;
  - Escape, a backdrop press and the close control each close it;
  - nothing else in the shell changes.
- [x] 2.4 Verify the version and copyright lines are selectable and the rest is not. Do this with a `gui` test that drags across the version line and checks the copied text, or, if the test harness cannot read the clipboard, by the manual check in 3.2. Record any fallback from Kit's styled `TextView` to its base primitive in design D3.

- [x] 2.5 Make Enter follow a focused link, as Space does, by answering Kit's `Confirm` on the link (design, Risks). Verify with a `gui` test that Space and Enter each open both links in turn, that Enter with no link focused opens nothing, and add the About cases to the `Modal::of` precedence test.
- [x] 2.6 Amend `gui-shell`'s "The About dialog's links open in the system browser" with a delta spec: log a failure to open only where the platform reports it back (design, Risks). Drop `skip_specs`. Verify with `openspec validate gui-about-dialog --strict`.

## 3. Verification

- [x] 3.1 Run `cargo fmt --all`, `cargo clippy -p gui --all-targets -- -D warnings` and `cargo test -p gui`. All three pass with no new warnings.
- [x] 3.2 On macOS, run `crates/gui`, open About, screenshot it, check both links open the browser, and copy the version line. Quit, then run `gui_tauri`, open About and screenshot it; never run the two at once. Compare the two side by side and against design screen 20, and fix any difference in layout, spacing, colour, typography or copy.
