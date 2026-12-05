## Why

`just package gui` now produces installable bundles on every platform (slice 2), but a tagged release still builds and
publishes the frozen Tauri GUI. Users keep getting `gui_tauri` until CI builds `gui` instead. This slice makes the
GPUI-Kit GUI the GUI that ships: the release, the installers and the README all describe `gui` from here on.

This is slice 3, the last of the series that ships the GPUI-Kit GUI in place of `gui_tauri`. The estimate is 10 tasks,
so it fits in one change. Slices 1 (`gui-update-check`) and 2 (`gui-package-1-bundles`) are done.

## What Changes

- **Release assets come from `gui`.** The `build` job in `.github/workflows/build.yml` runs `just package gui <arch>`
  instead of `just package gui_tauri <arch>`, on the same five runners (Linux x64/arm64, macOS arm64, Windows
  x64/arm64). Windows is still built on Windows runners, so the `.exe` gets its icon and VERSIONINFO. The published
  names stay `opai-gui_<os>_<arch>.{zip,deb,rpm}`, the names 26.11.0 used for the Tauri GUI. The bundle inside also
  keeps its name (`OpenPhotoAI.app`, `OpenPhotoAI.exe`, package `open-photo-ai`), so existing installs are upgraded in
  place. The artifact upload excludes `opai-gui_tauri_*` explicitly, so a Tauri file can never be released by
  accident.
- **CI builds `gui`'s dependencies, not Tauri's.** The Linux build installs the GPUI development packages (Vulkan,
  Wayland, xkbcommon-x11, fontconfig) instead of WebKitGTK and the other Tauri packages. It also installs `cargo-deb` and
  `cargo-generate-rpm`. pnpm and the Tauri frontend leave the build job.
- **`gui_tauri` leaves the release gate.** `test-rust` runs `cargo test --workspace --exclude gui_tauri`, with no pnpm
  frontend build. The `test-node` job (gui_tauri's Vitest suite) is removed. `gui_tauri` stays in the workspace and is
  still built, run and tested locally through `just`.
- **A dry run that publishes nothing.** `build.yml` gains a manual `workflow_dispatch` trigger. It runs the tests and
  the build matrix and uploads the artifacts for inspection. The release job runs only for a tag. This lets the
  switch-over be checked before a real tag publishes anything.
- **Install scripts.** `docs/install.sh` and `docs/install.ps1` already download `opai-gui_<os>_<arch>.*` and look for
  `OpenPhotoAI.app` / `OpenPhotoAI.exe` / package `open-photo-ai`. Those names don't change, so the scripts need no
  functional change. Comments that describe the GUI are updated where needed. As decided, the scripts add no macOS
  version check: on macOS 12–14 the app installs, and macOS refuses to open it with its own "needs a newer version"
  message (`LSMinimumSystemVersion` 15.0).
- **README.** The system requirements table raises macOS to 15+ (Apple Silicon). The Linux GPU row says a Vulkan driver
  is required for the GUI. The build instructions drop Node.js/pnpm for the GUI, and list the Linux development
  packages plus `cargo-deb`/`cargo-generate-rpm`. The macOS troubleshooting entry is reworded for an ad-hoc-signed app,
  whose warning says the developer is unidentified rather than that the app is damaged.
- **BREAKING (users):** macOS 12–14 can no longer run the released GUI. The CLI is unaffected.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `gui-packaging`: adds a requirement that tagged releases publish this GUI's bundles under the `opai-gui_*` names
  (built natively per platform, gated by the tests), and a requirement that installing a release over the Tauri GUI
  replaces it in place, through the install scripts or the package managers.

## Impact

- Crates: none. No Rust code changes in `opai`, `gui`, `cli` or `gui_tauri`. The change is release tooling and docs.
- `rust-sak`: nothing in it applies. This is CI configuration and documentation, not runtime infrastructure.
- Files: `.github/workflows/build.yml`, `README.md`, and comments only in `docs/install.sh` / `docs/install.ps1`.
  `Justfile` is unchanged: slice 2 already made `just package gui` CI-ready. `crates/gui_tauri` is not edited.
- CI tools: `cargo-deb` and `cargo-generate-rpm` (cargo subcommands, not crate dependencies), installed in the Linux
  build through `taiki-e/install-action`, which the workflow already uses for `just`.
- The release job's changelog step still takes pnpm's version from `crates/gui_tauri/package.json`. It is left alone
  here, and it must move when `gui_tauri` is deleted (recorded in the design).
- Users: the next release replaces the Tauri GUI with the GPUI-Kit GUI on every platform, and macOS's floor rises from
  12 to 15.
