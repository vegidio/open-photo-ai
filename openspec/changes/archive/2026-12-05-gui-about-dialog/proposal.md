## Why

The GPUI `gui` draws the navbar's About button but nothing happens when it is pressed. The `gui-shell` requirements
"The navbar's About control opens a dialog identifying the application" and "The About dialog's links open in the
system browser" are still met only by the frozen `gui_tauri`. This change ports the dialog: design screen **20**,
`gui_tauri`'s `features/navbar/AboutDialog.tsx`.

## What Changes

- **The About button opens the About dialog**, whether or not an image is open.
- **The dialog**, 384px wide, matching `gui_tauri` and screen 20:
  - a title bar reading "About", with a close control;
  - the application icon at 144px;
  - "Open Photo AI" in 20px bold;
  - "Version X" in 13px muted, where X is the same value the navbar shows;
  - the copyright line "© 2025—2026, Vinicius Egidio";
  - two links, "Github" and "vinicius.io", with a rule between them.
- **Selectable text.** The version and copyright lines can be selected and copied. Nothing else in the dialog can.
- **Dismissal.** The dialog closes on its close control, Escape, and a press on the backdrop, and changes nothing else.
- **Links.** Each link opens its page in the system's default browser, and the dialog stays open. Which address
  a link opens is fixed in `gui` by a closed set of pages, so nothing can ask for an arbitrary address. Space and
  Enter each follow the focused link, as they do the reference's `<button>`.
- **Assets.** A WebP of the application icon, rendered from `gui_tauri`'s `icon.avif`, is added to `crates/gui/assets`.
- **i18n.** `navbar.about_dialog.version` and `navbar.about_dialog.iconAlt` are added to all fourteen `gui` locales,
  copied from `gui_tauri`'s catalogue.
- **Not in this change:**
  - the navbar's "Update Available" control and the releases link it opens (the update port);
  - an "About" item in the macOS application menu;
  - the window placement and storage order work (`gui-remember-window-and-storage-sort`).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-shell`: "The About dialog's links open in the system browser" no longer requires an unopenable page to be logged
  unconditionally, only where the platform reports the failure back. GPUI's `open_url`, which `gui` opens links
  through, reports nothing, so the unconditional form could not be met (design, Risks). The dialog still stays open
  and unchanged either way. The other About requirement is implemented unchanged.

## Impact

- **Crates.** `gui` only. The dialog, its links and its copy are presentation, and the CLI has no use for them.
  `opai::version()` already supplies the version. `opai` and `cli` are untouched.
- **Code.**
  - New `crates/gui/src/about.rs`: the dialog and the closed link set.
  - `crates/gui/src/navbar.rs`: an `OpenAbout` event.
  - `crates/gui/src/app.rs`: the shell opens and draws the dialog, as it does for Settings.
  - `crates/gui/src/assets.rs`: the icon.
  - `crates/gui/locales/*.yml`: the new strings.
- **rust-sak.** Nothing in it applies: opening a URL is GPUI's `App::open_url`, and showing a WebP is GPUI's `img`.
- **Dependencies.** None added.
- **Size.** About 8 tasks: a single change, not a series.
