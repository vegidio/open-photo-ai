## Why

Screen "01 · Empty state" is the first screen the GPUI-Kit GUI ports, and every screen after it is that frame with
something inside. Before the frame can be drawn to look identical to `gui_tauri`, the scaffold lacks the things all
of it stands on: the full colour token table (it sets 4 of 33), the Geist typeface, localised strings, the macOS
window whose controls sit inside the navbar, and a place to remember the user's Autopilot choice now that there is no
webview `localStorage`. This slice lays those down so the next one only draws regions.

## What Changes

- **The full theme.** Every colour token of `gui_tauri/frontend/style.css` (`--background` through `--link-hover`)
  and its radii, applied over Kit's dark theme. Tokens Kit has a field for are set on Kit's theme; the ones it has
  no field for (`surface-dot`, `foreground-dim`, `foreground-faint`, `success-bright`, `activity`, ...) are held by
  `gui` and read by its views.
- **Geist and Geist Mono**, embedded in the binary and made the default UI and monospace faces, so the GUI never
  falls back to a system font for Latin text.
- **Localisation through `rust-i18n`**, the library Kit already localises through, sharing its process-wide locale.
  The catalogues carry only the keys screen 01 needs (22 keys) in all 14 languages `gui_tauri` ships, copied from
  its catalogues. The language is detected from the system's preferred languages, matched on the base tag, with
  English as the fallback, as `gui_tauri` does on a first launch.
- **A GUI settings file**, owned by `gui`, in the application's configuration directory. This slice stores only
  Autopilot (on when absent). Later slices add the background, language and the rest of the settings dialog's fields.
- **The macOS title bar.** On macOS the window has no title bar of its own: the system's window controls are drawn
  over a 48px navbar strip that leaves them clear, and the strip moves the window. Windows and Linux keep their
  native decorations. The strip carries the application name and the localised version. This is the navbar's
  container, and the next slice fills it in.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. The behaviour this slice implements (the macOS title bar, Autopilot on by default and remembered, text in the
application's language) is already required by `gui-shell` and `gui-settings`. Those specs describe behaviour, not
the toolkit, and stay the parity contract. The change sets `skip_specs: true`.

## Impact

- **Crates.** `gui` (theme, fonts, i18n, settings file, window options, navbar strip). `opai` gains one public
  function that returns the application's configuration directory without initialising, wrapping the existing
  crate-private `config::app_dir`, so the GUI's settings file sits beside everything else `opai` installs and the
  directory is resolved in exactly one place. `cli` is untouched. No logic moves into the front end: a theme, a
  typeface, translated strings and a GUI preference are presentation, and the CLI would use none of them.
- **`rust-sak`.** `fs` provides the configuration directory (through `opai`) and the temp-file handle the settings
  file is written through atomically. Nothing else applies. It has no localisation, font or theming module, and
  none belongs there.
- **New dependencies in `gui`.** `rust-i18n` (the same major version as Kit's, required to share Kit's locale),
  `sys-locale` (already in the dependency graph through GPUI), `icu_plurals` (CLDR plural rules, since `rust-i18n` has
  none; ICU4X's core is already in the graph), and `serde` + `serde_json` (already used by `opai`).
  Vendored assets: the Geist and Geist Mono font files (SIL OFL 1.1) with their licence.
- **Deliberate gaps, closed by later slices.** The dot grid comes in slice 2. The particle background, the language
  choice in Settings, and the remaining settings fields come in later slices.
- **Task estimate: 13.** This is slice 1 of the `gui-shell` series. `design.md` lists the series.
