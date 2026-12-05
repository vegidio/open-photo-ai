## Context

`crates/gui` is the scaffold from `gui-gpui-scaffold`: one window, Kit's dark theme with four of `gui_tauri`'s colour
tokens, the application name and `opai`'s version centred on it. It has no fonts, no localisation, no persisted state,
and the default platform title bar. See proposal.md for why this slice comes first.

What the reference does, which is what this slice reproduces:

- `gui_tauri/frontend/style.css` defines 33 colour tokens, a 0.5rem base radius (`sm` 4px, `md` 6px, `lg` 8px,
  `xl` 12px), and Geist / Geist Mono (`@fontsource-variable`) as the sans and mono faces.
- `tauri.conf.json` uses `titleBarStyle: Overlay`, `hiddenTitle: true` and `trafficLightPosition: { x: 9, y: 26 }`
  on macOS. `Navbar.tsx` is `h-12` (48px) on `--card` with a `--border` bottom rule, `px-3`, `pl-[86px]` on macOS,
  and `data-tauri-drag-region`.
- `i18n/languages.ts` detects the language from `navigator.languages`, matched on the base tag, falling back to `en`.
  14 catalogues: de el en es fr hi id it ja nl pt ru sv zh.
- `stores/enhancements.ts` persists `autopilot` (default `true`) to `localStorage`, and `stores/settings.ts` persists
  the rest. Neither has a GPUI equivalent.

What Kit 0.11 offers: `Theme` with 137 colour fields plus `font_family`, `mono_font_family`, `radius` and
`radius_lg`; `rust-i18n` (4.x) with a process-wide locale that `gpui_kit::component::set_locale` sets; and a `TitleBar`
component. GPUI offers `TitlebarOptions { appears_transparent, traffic_light_position }`,
`TextSystem::add_fonts`, `Window::start_window_move` and `Window::titlebar_double_click`.

## Goals / Non-Goals

**Goals:**

- Every colour, radius and typeface the screen-01 regions need is available to `gui`'s views from one place, with
  `gui_tauri`'s values.
- Text in `gui` is localised. Adding a key means adding it to every locale, and a test enforces that.
- On macOS the window looks and moves as `gui_tauri`'s does: window controls inside a 48px navbar strip, which drags
  the window.
- Autopilot's value survives a restart and is on when nothing has been stored.

**Non-Goals:**

- The navbar's contents beyond the name and version (Settings, About, update check), and the canvas, drawer and
  sidebar. These are slice 2 and later.
- A way to change the language or the background. The settings file is laid out to take them, but only Autopilot is
  stored in this slice.
- Migrating anything from `gui_tauri`'s `localStorage`. The two applications share no storage (see Risks).
- Light theme. `gui_tauri` has none.

## Decisions

### D1. Tokens: Kit's fields where they exist, an app global for the rest

Each `gui_tauri` token that has a Kit counterpart is written onto Kit's `Theme` (`background`, `foreground`,
`popover`, `primary`, `primary_hover`, `secondary`, `muted`, `muted_foreground`, `accent`, `danger`, `border`,
`input`, `ring`, `success`, `warning`, `link`, `link_hover`, ..., plus each one's `*_foreground`), so Kit's own
components draw in the app's colours without per-call styling. Radii: `radius` = 6px (`md`, what Button and Input use)
and `radius_lg` = 8px.

The tokens Kit has no field for (`card`, `card-foreground`, `surface-dot`, `surface-thumbnail`, `foreground-dim`,
`foreground-faint`, `success-bright`, `activity`, `destructive-bright`) go in an `AppTheme` struct registered as a GPUI
`Global` and read by views as `cx.app_theme()`. The full table, Kit-backed or not, is defined once in `theme.rs` as
named constants carrying the CSS token name in their doc comment, so each is traceable to `style.css`.

*Alternative:* repurposing unused Kit fields (for example `chart_1` for `activity`). Rejected because Kit components
read those fields for their own purposes, and the mapping would be invisible at the call site.

*Alternative:* skipping Kit's theme and styling every component by hand. Rejected because it fights the toolkit on
every component, which is exactly what the theme exists to avoid.

### D2. Geist as static TTFs, embedded and registered at startup

GPUI loads fonts from bytes (`TextSystem::add_fonts`). `@fontsource-variable` ships WOFF2 only, so the files come
from Vercel's `geist-font` release as static TTFs: Geist Regular, Medium and SemiBold (400/500/600, the weights
`gui_tauri` uses) and Geist Mono Regular. They are vendored under `crates/gui/assets/fonts/` with `OFL.txt`, included
with `include_bytes!`, registered before the first window opens, and set as Kit's `font_family` /
`mono_font_family`.

*Why static over the variable font:* GPUI's text stacks differ by platform (Core Text, DirectWrite, cosmic-text), and
named-instance selection from a variable font is not guaranteed on all three. Static files select by weight
everywhere. This costs a few hundred KB of binary size.

*Fallback:* scripts Geist does not cover (for example Devanagari for `hi` and CJK for `ja`/`zh`) fall back to the
platform's fonts, as `style.css`'s fallback stack does in the webview. Task 2.2 checks that GPUI does this on macOS
by rendering those three catalogues.

### D3. `rust-i18n`, one YAML file per locale, base-tag detection

`gui` depends on `rust-i18n` at the same major version Kit uses, and calls `rust_i18n::i18n!("locales", fallback =
"en")` in `gui_lib`. The locale is process-wide and shared with Kit, so one `set_locale` call switches both. A second
library such as Fluent would have its own locale that could disagree with Kit's.

- **Files:** `crates/gui/locales/<lang>.yml`, one per language. Kit's own catalogue is YAML, and per-language files
  keep each translator to one file. Keys keep `gui_tauri`'s dotted paths (`preview.empty.title`) so the two can be
  compared line by line.
- **Conversion from i18next:** `{{name}}` becomes `%{name}`. The `<br/>` in `preview.empty.title` becomes `\n`, and
  the view draws it as two centred lines, so a translator can still move or drop the break.
- **Plurals:** `rust-i18n` 4.2.4 has no plural selection: `count` is only an interpolation argument. i18next picks
  the key suffix by the locale's CLDR cardinal category, and the catalogues depend on that. `sidebar.exportImage`
  has `one`/`few`/`many`/`other` in `ru`, `one`/`many`/`other` in `fr` and `it`, only `other` in `ja`, `zh` and
  `id`, and `one`/`other` elsewhere. So `gui` has one `t_plural(key, count)` helper. It asks `icu_plurals` for the
  current locale's cardinal category of `count` and looks up `<key>_<category>`, falling back to `<key>_other`.
  Suffixes stay exactly as in `gui_tauri`, so catalogues are copied, not restructured.
- **Keys in this slice (22):** `navbar.about`, `navbar.version`, `settings.title`, `preview.empty.title`,
  `preview.empty.browse`, `common.or`, `drawer.addImages`, `drawer.selectAll`, `drawer.showImages`,
  `drawer.hideImages`, `drawer.preview.{full,sideBySide,split}`, `drawer.zoom`, `drawer.zoomIn`, `drawer.zoomOut`,
  `drawer.zoomScale`, `sidebar.autopilot`, `sidebar.noPreview`, `sidebar.exportImage_{one,other}`,
  `enhancements.add`. Values are copied from `gui_tauri`'s 14 catalogues, never retranslated. This slice draws only
  `navbar.version`. The rest are for slice 2 and are brought now so the locale structure and completeness test are
  settled in one place.
- **Detection:** `sys-locale::get_locales()` returns the system's ordered preference list. The first entry whose base
  tag (`pt-BR` -> `pt`) is a shipped language wins, and the fallback is `en`. This mirrors `detectLanguage`. Once
  Settings lets the user choose a language, a stored choice will take precedence. In this slice nothing is stored, so
  detection runs on every launch.
- **Completeness test:** a unit test parses every `locales/*.yml` and asserts three things. Every locale has `en`'s
  non-plural keys. For each plural key, every locale has `<key>_other` and a form for each cardinal category
  `icu_plurals` can return for that locale. Every form carries the same `%{...}` placeholders. Missing keys are caught
  by tests rather than by the runtime fallback to English.

*`sys-locale`* is chosen because GPUI already depends on it (it is in `Cargo.lock`), so it adds no new code to the
build. `rust-sak` has no locale probe, and one does not belong in it: it would only wrap this crate.

*`icu_plurals`* (ICU4X 2.x, compiled data) is chosen over `intl_pluralrules` because ICU4X 2.4's core crates
(`icu_locale_core`, `icu_provider`, ...) are already in the graph through `url`/`idna`, so it adds only
`icu_plurals` and its data crate. `intl_pluralrules` would bring a second locale-identifier stack (`unic-langid`).
`icu_locale_core` also parses the system's language tags for detection, so the base-tag match does not rely on
string splitting.

### D4. The settings file: `gui`-owned JSON, written atomically, tolerant on read

`settings.rs` in `gui` defines `Settings { autopilot: bool }` (serde, `#[serde(default)]` at struct level, with
`autopilot` defaulting to `true`), stored as `gui-settings.json` in the application's configuration directory.

- **Where the directory comes from:** a new public `opai::app_dir()` that wraps the crate-private `config::app_dir(APP_NAME)`.
  `Opai::config_dir()` cannot be used because it needs an initialised `Opai`, and initialisation (the setup flow) is
  a later slice. Settings must be readable before the first frame. Going through `opai` keeps directory resolution in
  one place (name validation, the Windows `%LOCALAPPDATA%` move) instead of `gui` also depending on `rust-sak::fs`.
- **Why `gui` and not `opai`:** Autopilot-as-a-toggle, the background and the UI language are GUI preferences. The
  CLI takes `--autopilot` per invocation and stores nothing. By config.yaml's rule, `opai` would hold them only if
  both front ends needed them.
- **Read:** a missing file gives the defaults. An unreadable or malformed file is logged at `warn` and gives the
  defaults. The file is not rewritten until the user next changes a setting. Unknown fields are ignored, so a file
  written by a newer build still loads.
- **Write:** on every change, serialised to a `rust_sak::fs` temp file in the same directory and renamed over the
  target, so a crash mid-write cannot leave a truncated file. Writes are off the UI thread
  (`cx.background_spawn`), and the in-memory value is authoritative, so a failed write is logged and the session
  continues with the new value.
- **Access:** the loaded `Settings` lives in a GPUI `Global`, and views read and update it through one method that
  persists. Slice 2's Autopilot switch is its first writer.

*Alternative:* TOML. Rejected because JSON matches `gui_tauri`'s persisted shape and `serde_json` is already in the
workspace.

### D5. Title bar: GPUI's window options plus our own navbar, not Kit's `TitleBar`

Kit's `TitleBar` is a fixed 34px high, and on Windows and Linux it draws client-side window controls. Both contradict
`gui-shell`, which requires a 48px navbar, and requires that Windows and Linux keep the system's own decorations. So:

- **macOS:** `TitlebarOptions { appears_transparent: true, title: None, traffic_light_position: Some(..) }`. The
  starting point is Tauri's `(9, 26)`, but Tauri and GPUI may not measure that position from the same reference
  point, so the value is set visually: the controls are vertically centred in the 48px strip and match a screenshot
  of `gui_tauri` side by side.
- **Windows / Linux:** the default `TitlebarOptions` with the title text, so the system draws its own decorations.
  The navbar has no inset.
- **The navbar strip** (`navbar.rs`): 48px, `card` background, a `border` bottom rule, 12px horizontal padding, and
  86px left padding on macOS (the `cfg!(target_os = "macos")` constant). Holding the mouse button down and moving
  calls `window.start_window_move()`, and a double-click calls `window.titlebar_double_click()` on macOS. This is the
  same press-then-move pattern Kit's `TitleBar` uses, so a click on a child control does not start a move. It also
  sets `window_control_area(WindowControlArea::Drag)` for Windows' hit-testing. This slice puts the app name
  (`text-base`, medium) and the version (`navbar.version`, mono `xs`, `foreground-faint`) in it. Slice 2 adds the
  rest of the navbar.

### D6. What the slice-1 window shows

The navbar strip (D5) over the theme background, and nothing else. The centred name and version of the scaffold go,
because the strip now carries both. That leaves a window that can be run and checked for the title bar, the
typeface, the colours and the detected language, and slice 2 only adds regions below the strip.

## Work across crates

- `opai`: one public function, `app_dir()`, which exposes existing logic. No behaviour change.
- `gui`: everything else, all of it presentation or GUI-only preference.
- `cli`: untouched.

## `rust-sak` and other crates

- `rust-sak::fs`: the configuration directory (through `opai`) and the temp-file handle used for the atomic write.
  `gui` depends on `rust-sak` directly with the `fs` feature only, pinned to the tag `opai` uses so both resolve to
  one copy; the directory itself is still resolved only through `opai::app_dir()`. Nothing in `rust-sak` covers localisation, fonts or theming, and none of those belong there.
- `rust-i18n` (new to `gui`): required in order to share Kit's locale (D3).
- `sys-locale` (new to `gui`, already in the graph): preferred-language list (D3).
- `icu_plurals` (new to `gui`, ICU4X core already in the graph): CLDR plural categories, which `rust-i18n` lacks (D3).
- `serde`, `serde_json` (new to `gui`, already in the workspace): the settings file (D4).
- `serde-saphyr` (dev-dependency of `gui`, already in the graph through `rust-i18n`): the locale-completeness test
  reads `locales/*.yml` from disk with the same YAML parser the runtime uses, so a missing key is seen as missing
  rather than filled in by the fallback to `en` (D3).
- Geist / Geist Mono TTFs (vendored asset, OFL 1.1).

## Slices

The `gui-shell` series ports screen "01 · Empty state" to `crates/gui`.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-shell-1-foundation` | Full token table, Geist, `rust-i18n` with screen-01 keys x 14 locales, language detection, GUI settings file (Autopilot), macOS overlay title bar and the 48px navbar strip | `gui-gpui-scaffold` (done) | **current** |
| 2 | `gui-shell-2-empty` | The empty frame: navbar contents (Settings/About drawn but inert), dotted canvas with the invitation (Browse inert), folded drawer header with every control disabled (including the custom segmented preview-mode control and its three icons), sidebar ("No preview available", live Autopilot switch, disabled Add enhancement and Export) | 1 | pending |

Planned as separate, later changes: the particle background with the background setting, the update check, the
About dialog, the Settings dialog, the setup dialog, and opening images (picker and drop).

## Validation

This slice is verified on macOS (Apple Silicon): it is run, and screenshots are compared side by side with
`gui_tauri`. Windows and Linux are only built in CI. Native decorations, Geist rendering under DirectWrite and
cosmic-text, and the navbar's drag behaviour there are untested. No execution provider is involved.

## Risks / Trade-offs

- [GPUI's text rendering differs from WebKit's, so Geist at the same size may not be pixel-identical] -> Parity is
  judged on metrics and colours plus a side-by-side screenshot against `gui_tauri`. Sub-pixel differences in glyph
  rasterisation are accepted.
- [The traffic-light position may need different values per macOS version] -> Use one constant set visually on the
  development machine. A regression shows up immediately in any screenshot.
- [A settings file and `gui_tauri`'s `localStorage` both exist, so a user of both sees independent Autopilot values]
  -> Accepted. `gui_tauri` is frozen and is deleted at parity, and a one-time migration would mean reading a WebKit
  store from Rust for a value that defaults correctly anyway.
- [The `rust-i18n` major version must match Kit's, so a Kit upgrade that bumps it forces ours] -> Accepted. A Kit
  upgrade is already its own change, per config.yaml.
- [22 keys are brought in before their views exist] -> They are used by slice 2, the next change. The completeness
  test keeps them consistent until then.
