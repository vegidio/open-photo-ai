## 1. Dependencies and the configuration directory

- [x] 1.1 Add `rust-i18n` (the major version `gpui-component` 0.11 uses), `sys-locale`, `icu_plurals` (2.x, the ICU4X
      version already in `Cargo.lock`), `serde` and `serde_json` to `crates/gui/Cargo.toml`, each with a comment on why
      it is there. Verify with `cargo tree -p gui -d` that no second `rust-i18n` or `icu_*` major version appears.
- [x] 1.2 Expose `opai::app_dir()`, which returns `config::app_dir(APP_NAME)` without initialising `Opai`, with a doc
      comment and a unit test that it returns the same directory as `Opai::config_dir()` resolves to. Verify with
      `cargo test -p opai app_dir`.

## 2. Theme and typeface

- [x] 2.1 Rewrite `crates/gui/src/theme.rs` to carry all 33 `style.css` colour tokens and the radii (D1): Kit-backed
      tokens set on `Theme`, and the rest in an `AppTheme` GPUI global with a `cx.app_theme()` accessor. Verify with a
      unit test that compares every constant against the hex values parsed from
      `crates/gui_tauri/frontend/style.css`, so a drifted value fails.
- [x] 2.2 Vendor Geist Regular/Medium/SemiBold and Geist Mono Regular TTFs with `OFL.txt` under
      `crates/gui/assets/fonts/`, register them with `add_fonts` before the window opens, and set Kit's `font_family`
      and `mono_font_family` (D2). Verify by running `just run gui` on macOS: the navbar text renders in Geist (compare
      with `gui_tauri`), and with the locale forced to `hi`, `ja` and `zh`, the version line renders with no missing
      glyphs.

## 3. Localisation (GUI)

- [x] 3.1 Add `crates/gui/locales/<lang>.yml` for all 14 languages with the 22 screen-01 keys from D3, copied from
      `crates/gui_tauri/frontend/i18n/locales/*.json` (`{{x}}` -> `%{x}`, `<br/>` -> `\n`, plural suffixes kept as
      they are), and call `rust_i18n::i18n!("locales", fallback = "en")` in `gui_lib`. Verify with a test that
      `t!("preview.empty.browse")` returns the `en` and `de` values when each locale is set.
- [x] 3.2 Add the locale-completeness test (D3): non-plural keys match `en`'s in every locale, every plural key has
      `_other` plus each cardinal category `icu_plurals` reports for that locale, and placeholders agree. Verify that
      `cargo test -p gui locales` passes, and that it fails when a key is removed from one file during a check run.
- [x] 3.3 Implement `t_plural(key, count)` on `icu_plurals` with the `_other` fallback (D3). Verify with unit tests
      for `sidebar.exportImage` at counts 1, 2, 5 and 21 in `en`, `ru`, `fr` and `ja`, against the strings
      `gui_tauri`'s i18next produces for the same inputs.
- [x] 3.4 Implement language detection: walk `sys_locale::get_locales()` in order, match the base language with
      `icu_locale_core` against the 14 shipped languages, fall back to `en`, and call `gpui_kit::component::set_locale`
      once at startup before the window opens. Verify with unit tests over injected preference lists: `["pt-BR"]` ->
      `pt`, `["xx", "de-AT"]` -> `de`, `["xx"]` -> `en`, `[]` -> `en`.

## 4. Settings file

- [x] 4.1 Add `crates/gui/src/settings.rs` (D4): `Settings { autopilot }` with serde defaults, loaded from
      `gui-settings.json` in `opai::app_dir()` into a GPUI global before the window opens, and an update method that
      writes atomically through a `rust_sak::fs` temp file on a background task. Verify with unit tests over a temp
      directory: a missing file means Autopilot is on; an `{"autopilot": false}` round trip; a malformed file gives
      the defaults and logs a warning; unknown fields are ignored; no partial file is left after a write.

## 5. Window and navbar strip (GUI)

- [x] 5.1 Set the window options per platform (D5): on macOS, a transparent title bar with no title and the
      traffic-light position tuned so the controls sit vertically centred in the 48px strip; elsewhere, the default
      decorations with the title. Verify on macOS with a side-by-side screenshot against `gui_tauri` that the window
      controls are in the same place.
- [x] 5.2 Add `crates/gui/src/navbar.rs`: a 48px strip on `card` with a `border` bottom rule, 12px padding and 86px
      left padding on macOS, the app name, and `t!("navbar.version", version = opai::version())` in mono `xs`
      `foreground-faint`. It moves the window on press-then-move, handles double-click on macOS, and sets
      `WindowControlArea::Drag`. Replace the scaffold view with this strip over the background (D6). Verify on macOS
      that dragging the strip moves the window, a double-click zooms it, and the screenshot matches `gui_tauri`'s
      navbar metrics.

## 6. Verification

- [x] 6.1 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace`, and verify that all three pass.
- [x] 6.2 Run `just run gui` on macOS and verify the whole slice: Geist, colours and the navbar strip match
      `gui_tauri` side by side; with the system language set to German the version line reads from `de.yml`; and
      `gui-settings.json` is absent until the first write, with Autopilot treated as on.
