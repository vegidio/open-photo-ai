## Why

The GPUI-Kit GUI (`crates/gui`) is ready to replace `gui_tauri` in the release, but it can only be built as a bare
binary: `just package gui` refuses to run. A bare binary has no app icon and no version metadata, cannot be opened from
Finder or the Dock as an app, and is not installed into a Linux desktop's launcher. Before the release can switch to
`gui` (the next slice), `gui` needs to produce installable bundles on every platform. Until now `gui_tauri` got them
from Tauri's bundler.

This is slice 2 of the series that ships the GPUI-Kit GUI in place of `gui_tauri` (estimated at 13 tasks, so it fits in
one change). Slice 1, `gui-update-check`, is done. Slice 3, `gui-package-2-release`, switches the release over.

## What Changes

- `just build gui` stages a platform bundle in `build/` instead of the bare binary: `OpenPhotoAI.app` on macOS,
  `OpenPhotoAI.deb` + `OpenPhotoAI.rpm` on Linux, `OpenPhotoAI.exe` on Windows. This mirrors what `build gui_tauri`
  stages.
- `just package gui [arch]` stops refusing and writes `build/opai-gui_<os>_<arch>.*`, laid out like
  `opai-gui_tauri_*`: a `.zip` of the `.app` on macOS, the `.deb` and `.rpm` renamed on Linux, a `.zip` of the `.exe`
  on Windows.
- **macOS**: an `OpenPhotoAI.app` put together by the Justfile: an `Info.plist` template stamped with the workspace
  version (identifier `io.vinicius.opai`, name "Open Photo AI", `LSMinimumSystemVersion` 15.0, the photography
  category), `icon.icns` plus the Liquid Glass `Assets.car`, and an ad-hoc signature on the whole bundle.
- **Linux**: a `.deb` from `cargo-deb` and an `.rpm` from `cargo-generate-rpm`, configured in `crates/gui/Cargo.toml`.
  They install `/usr/bin/OpenPhotoAI`, a `io.vinicius.opai.desktop` launcher entry with `Graphics;Photography;`
  categories, and hicolor icons. They depend on the Vulkan loader, xkbcommon, Wayland and fontconfig runtime
  libraries. The package keeps `gui_tauri`'s package name, `open-photo-ai`, so installing it upgrades the Tauri
  package in place.
- **Linux**: the main window gets the application id `io.vinicius.opai` (the Wayland `app_id` and X11 `WM_CLASS`), so
  the desktop matches the window to the launcher entry and shows its icon.
- **Windows**: a new `crates/gui/build.rs` embeds the application icon (resource id 1, which GPUI loads for the window
  and taskbar) and a VERSIONINFO block carrying the workspace version, product name and company. It embeds no
  manifest: GPUI's own build script already embeds one (Common Controls v6, per-monitor DPI awareness), and a second
  `RT_MANIFEST` would fail the link.
- The application icons are copied into `crates/gui/packaging/` (read from `gui_tauri`, which is not edited).
- Metadata cleanup: `crates/gui`'s package `description` becomes a description for users rather than "GPUI-Kit front
  end for …". "Vinicius Egidio" is named as the company (VERSIONINFO), maintainer (`.deb`) and packager (`.rpm`).
- Supported OS versions for `gui` are stated: macOS 15+ on Apple Silicon, Windows 10+ (x64, arm64), and Linux with
  glibc and a Vulkan driver (Ubuntu 24.04, Fedora 40, Debian 13).
- Not in this slice: CI and the release (`build.yml`), the install scripts and the README's system requirements. They
  describe what is released, which stays `gui_tauri` until slice 3.

## Capabilities

### New Capabilities

- `gui-packaging`: how `gui` is built into installable, identifiable bundles on macOS, Linux and Windows: bundle
  identity and version, icons, desktop integration, runtime dependencies, signing, and the supported OS versions.

### Modified Capabilities

(none)

## Impact

- Crates: `gui` only: `Cargo.toml` (description, `[package.metadata.deb]`, `[package.metadata.generate-rpm]`, a Windows
  build-dependency), a new `build.rs`, `packaging/` (icons, `Info.plist`, `.desktop`, `.rc`), and the window's
  `app_id` in `src/lib.rs`. This is all GUI packaging, which `cli` will never need, so none of it belongs in `opai`. `opai`
  and `cli` are untouched; `gui_tauri` is read for its icons and never edited.
- `rust-sak`: nothing in it applies. It has no bundling, packaging or Windows-resource module, and these are
  build-time tools rather than runtime infrastructure.
- New build-dependency: `embed-resource` (Windows target only), already in the lock file at 3.0.11 through GPUI and
  `tauri-winres`.
- New developer tools (cargo subcommands, not crate dependencies): `cargo-deb` and `cargo-generate-rpm`, which are
  needed only to package on Linux. The Justfile names them when they are missing.
- `Justfile`: `_check-packageable` no longer refuses `gui`. `_compile-gui`, `_stage-gui` and the new `_package-gui`
  recipes produce the bundles.
- Side fixes made while validating on Windows and Linux, outside `gui`'s packaging:
  - `crates/gui/src/about.rs`: the version-copy test presses `ctrl-c` instead of `cmd-c` outside macOS, so
    `cargo test -p gui` passes on Windows and Linux.
  - A new root `.gitattributes` keeps `*.svg` at LF, so a Windows checkout with `core.autocrlf` does not turn the Lucide
    icon copies in `crates/gui/assets` into CRLF and fail the test that compares them with Kit's.
  - The root `Cargo.toml`'s `repository` now points to `vegidio/open-photo-ai` instead of the stale `opai-rust`, since
    the packages now carry the crate's metadata to users.
- Release assets: unchanged in this slice.
