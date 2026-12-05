## Why

The GPUI-Kit GUI is about to replace `gui_tauri` in the release, and it lacks one behaviour the `gui-shell` spec already
requires: telling the user when a newer release is published ("The navbar offers an update when a newer release is
published"). Without it, people running the new GUI have no way to find out that an update exists.

This change is the first of three in the series that ships the GPUI-Kit GUI, and the only one that is user-visible.
The other two package the GUI and switch the release over to it.

## What Changes

- Once per launch, `gui` asks GitHub whether the latest published release of `vegidio/open-photo-ai` is newer than
  `opai::version()`. The check runs on the GUI's tokio runtime and never blocks or delays the window. A check that
  cannot answer counts as "no newer release known" and is logged as a warning.
- When a newer release exists, the navbar shows an "Update Available" button after the version, pulsing as
  `gui_tauri`'s does (Tailwind `animate-pulse`). Pressing it opens the project's releases page in the system browser.
- The closed set of external links (today `about::Link`: repository, website) gains the releases page. It moves out
  of the About dialog into a module of its own, because the navbar now uses it too.
- New i18n key `navbar.updateAvailable` in all 14 `gui` locales, worded as `gui_tauri`'s catalogues word it.
- Not ported: `gui_tauri`'s `update_opened` analytics event. `gui` has no analytics yet, so that gap is left for the
  change that brings analytics over.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

(none) — `gui-shell` already specifies this behaviour, and this change implements it in `gui` without changing it.
The change therefore sets `skip_specs: true`.

## Impact

- **Crates**: `gui` only. The check is GUI-only logic: `cli` never checks for updates (neither did the Go/Wails
  reference), so it does not belong in `opai`. `opai` is used only for `opai::version()`. `gui_tauri` is not touched.
- **rust-sak**: `github::is_outdated_release` (tag 26.12.0) does the whole check. It fetches the latest published
  release, ignoring drafts and pre-releases, and compares versions with lenient semver. Nothing is missing, so
  `rust-sak` needs no changes. `gui`'s `rust-sak` dependency gains the `github` feature. That feature builds on
  `fetch`, which `opai` already compiles, and adds only `semver`, which is already in the dependency graph.
- **Network**: one unauthenticated GitHub API request per launch (GitHub allows 60 per hour per IP), development
  builds included.
- **Files**: `crates/gui/Cargo.toml`, `crates/gui/src/navbar.rs`, `crates/gui/src/about.rs`, a new links module and a
  new update-check module under `crates/gui/src/`, and `crates/gui/locales/*.yml`.
- **Estimated tasks**: about 8.
