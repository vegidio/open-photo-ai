## Context

See proposal.md for why. What exists today:

- `.github/workflows/build.yml` runs only on a tag. `version` derives the version from the tag. `test-rust` installs
  pnpm/Node and both GUIs' Linux packages, then runs `just test rust`, which installs and builds the Tauri frontend
  before `cargo test --workspace` (`tauri::generate_context!` embeds `crates/gui_tauri/dist`). `test-node` runs the
  Tauri frontend's Vitest suite. `build` is a matrix of five runners (`ubuntu-latest` x64, `ubuntu-24.04-arm` arm64,
  `macos-latest` arm64, `windows-latest` x64, `windows-11-arm` arm64). It installs pnpm/Node and Tauri's Linux
  packages, stamps `[workspace.package].version` with a Node one-liner, and runs `just package gui_tauri <arch>` and
  `just package cli <arch>`. It uploads `build/opai-gui_tauri_*` and `build/opai-cli_*`. `release` uses pnpm (the
  version comes from `crates/gui_tauri/package.json`'s `packageManager`) to run `release-it` for the changelog, then
  publishes `binaries/*.{zip,deb,rpm}`.
- Slice 2 made `just package gui <arch>` write `build/opai-gui_<os>_<arch>.*`, and it was validated by hand on all three
  OSes. On Linux it needs `cargo-deb` and `cargo-generate-rpm`, and `_check-tools` fails early, naming them, when either
  is missing. Windows resources are only embedded when the build runs on Windows (gui-package-1-bundles D4).
- **26.11.0 (the latest release) shipped the Tauri GUI as `opai-gui_<os>_<arch>.*`**: the rename to
  `opai-gui_tauri_*` came with the rewrite scaffold, after it. Its zips hold `OpenPhotoAI.app` and `OpenPhotoAI.exe`,
  and its Linux package is `open-photo-ai`. Those are exactly the names `gui` now produces. `docs/install.sh` and
  `docs/install.ps1` already download `opai-gui_<os>_<arch>.*` and find the `.app` with `find -name '*.app'`, the
  `.exe` as `OpenPhotoAI.exe` and the package name from the package itself. Switching the release therefore needs no
  functional installer change.
- Outside `gui_tauri`, the workspace's only Linux system libraries are GPUI's (checked with `cargo tree -i` for
  `openssl-sys`, `alsa-sys`, `libudev-sys`, `dbus`: none). Telemetry endpoints (`OPAI_OTEL_*`) are read at compile time
  by `opai` and stay in the build job's environment. `VITE_FARO_URL` is used only by the Tauri frontend.
- `taiki-e/install-action` has a prebuilt manifest for `cargo-deb` but not for `cargo-generate-rpm`, which publishes no
  release binaries (v0.21.1). For a tool without a manifest the action falls back to `cargo-binstall`, which falls back
  to compiling from source.

## Goals / Non-Goals

**Goals:**

- The next tag publishes `gui`'s bundles under the existing `opai-gui_*` names, so the install scripts, the in-app
  update check and the package managers all move users to the GPUI GUI without anything new on their side.
- `gui_tauri` stops costing release time (its frontend build, its Vitest job, WebKitGTK in CI) while remaining buildable
  locally.
- The switch-over can be rehearsed in CI without publishing a release.

**Non-Goals:**

- Deleting `gui_tauri` or removing it from the workspace. That is its own change once parity is confirmed.
- Developer ID signing, notarisation, Authenticode, `.dmg`/`.msi`, AppImage/Flatpak (as in slice 2).
- A macOS version check in the install script (decided: the bundle's `LSMinimumSystemVersion` is the guard).
- Changing `Justfile` recipes. `just test` keeps building `gui_tauri` locally, and CI calls `cargo test` directly
  (D2).
- Moving the release job's changelog tooling off `crates/gui_tauri/package.json` (see Risks).

## Decisions

### D1. The build job packages `gui`

The matrix stays as it is: same five runners, Windows still on Windows, so `build.rs` embeds the icon and VERSIONINFO.
Step changes:

| Step | Before | After |
|---|---|---|
| pnpm / Node setup | pnpm + Node 24 with a pnpm cache | Node 24 only, still needed by the "Set app version" one-liner. No pnpm. |
| Linux dependencies | `build-essential pkg-config` + WebKitGTK, appindicator, rsvg, xdo, libssl | `build-essential pkg-config libxkbcommon-x11-dev libwayland-dev libfontconfig-dev libvulkan-dev` |
| Linux packagers | — | `taiki-e/install-action` with `tool: cargo-deb,cargo-generate-rpm`, Linux only |
| GUI | `just package gui_tauri <arch>` | `just package gui <arch>` |
| Upload | `build/opai-gui_tauri_*.{zip,deb,rpm}` | `build/opai-gui_*.{zip,deb,rpm}` |
| Env | `OPAI_OTEL_*`, `VITE_FARO_URL` | `OPAI_OTEL_*` |
| x64 Linux runner | `ubuntu-latest` | `ubuntu-24.04` |

No exclusion pattern for `opai-gui_tauri_*`: CI never builds `gui_tauri`, so no such file can be in `build/`.
`if-no-files-found: error` stays, so a run that produces no GUI asset fails.

The x64 Linux runner is pinned to `ubuntu-24.04`, matching the arm64 `ubuntu-24.04-arm`. A binary needs the glibc it
was linked against, so the runner's Ubuntu sets the oldest distro the packages install on. The first dry run found
that `ubuntu-latest` had become Ubuntu 26.04: its x64 `.deb` required `libc6 (>= 2.43)` and its `.rpm`
`GLIBC_2.43`, which Ubuntu 24.04 and Fedora 40 (2.39) and Debian 13 (2.41) don't have. The arm64 packages, built on
24.04, required 2.39. This also covers the x64 CLI zip, built on the same runner.

The packagers are installed through `taiki-e/install-action`, which the workflow already uses for `just`. Versions are
pinned (`cargo-deb@3`, `cargo-generate-rpm@0.21.1`, or the versions current when this is implemented, recorded in the
step's comment), so a new packager release cannot change the packages between two tags. Alternative: `cargo install
--locked` in a run step. It always compiles both, and it reads less clearly next to the existing `just` install.

### D2. `gui_tauri` leaves the release gate

- `test-rust`: drop pnpm/Node and the Tauri apt packages (keep `build-essential pkg-config` and the GPUI four), and
  replace `just test rust` with `cargo test --workspace --exclude gui_tauri`. The `gui` tests that read
  `../gui_tauri/frontend/i18n/locales` read checked-in files and need no build, so they still run.
- `test-node`: removed, and `build`'s `needs` loses it.

`Justfile`'s `test` recipe is left as it is: locally `just test` keeps covering `gui_tauri` while it exists. Alternative
considered: a `just test` suite that excludes `gui_tauri`. That adds a recipe whose only caller is CI, and it would be
deleted with `gui_tauri`.

### D3. A manual dry run

`on:` gains `workflow_dispatch`. Behaviour by trigger:

- `version`: for a tag, the tag without a leading `v`, as today. Otherwise it outputs nothing, and "Set app version" is
  skipped (`if: needs.version.outputs.VERSION != ''`), so the bundles carry the workspace version from `Cargo.toml`.
  Stamping a branch name would not be valid semver, and `cargo` would reject it.
- `test-rust`, `build`: run unchanged, and upload the artifacts, which can be downloaded from the run page.
- `release`: `if: startsWith(github.ref, 'refs/tags/')`, so a dispatch never creates or changes a release.

This is what makes the switch-over checkable before a tag publishes it to every user. Starting a dispatch needs the
branch on GitHub, so it is run only once the user has said to push (Validation).

### D4. Install scripts: comments only

No functional change (see Context). `install.sh`'s macOS branch already finds `*.app` and replaces it with
`rm -rf` + `mv`. The Linux branch upgrades `open-photo-ai` through apt/dnf/zypper and copies the package's own
`.desktop` (now `io.vinicius.opai.desktop`) to the user's desktop as `open-photo-ai.desktop`, overwriting the copy an
earlier run made from the Tauri entry. `install.ps1` replaces `OpenPhotoAI.exe` and rewrites the Start Menu `.lnk`. The
only edits are comments that would mislead a reader. As decided, no macOS version gate is added: on macOS 12–14 the
installed app is refused by macOS itself ("needs a newer version of macOS").

### D5. README

- System Requirements: macOS `15+, Apple Silicon only` (from 12+). Linux GPU row: a Vulkan driver is required to run
  the GUI (GPUI renders with Vulkan), while the GPU is still optional for inference. Windows and Linux OS rows are
  unchanged (slice 2 D7).
- Build → Dependencies: the GUI no longer needs Node.js/pnpm, so that list is removed. No Linux development packages
  or packagers are listed (decided after review).
- Troubleshooting "App Is Damaged/Blocked…": left as it is (decided after review).

### Division across crates

None of `opai`, `gui` or `cli` changes: this is CI, scripts and documentation. No `rust-sak` feature applies, and there is
no gap to fill: release tooling is not runtime infrastructure. No crate is added. The two CI tools are cargo
subcommands that slice 2 already introduced.

## Slices

This is slice 3 of the series that ships the GPUI-Kit GUI in place of `gui_tauri`:

| # | Change | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `gui-update-check` | The "Update Available" navbar button | — | done |
| 2 | `gui-package-1-bundles` | `just build|package gui`: an ad-hoc-signed `OpenPhotoAI.app` (Info.plist, `icon.icns` + `Assets.car`, macOS 15 floor); `.deb` + `.rpm` via `cargo-deb` / `cargo-generate-rpm` with runtime dependencies, a `.desktop` entry and the window's `app_id`; a Windows `.exe` with icon and VERSIONINFO; supported OS versions stated | — | done |
| 3 | `gui-package-2-release` | `build.yml` releases `gui` as `opai-gui_<os>_<arch>.*` (GPUI Linux packages and the two packagers in CI, `gui_tauri` out of the test gate, a `workflow_dispatch` dry run), install-script comments, the README's requirements (macOS 15+) and build instructions. `gui_tauri` stays buildable locally. | 2 | **current** |

## Risks / Trade-offs

- [`cargo-generate-rpm` has no prebuilt binary, so installing it may compile from source on each Linux run] →
  `cargo-binstall` tries its quickinstall mirror first. Even a source build takes about a minute against a build of
  several. If it proves slow, cache `~/.cargo/bin` with the Rust cache, which `Swatinem/rust-cache` already does for
  installed binaries.
- [The arm64 Linux and Windows runners never ran `just package gui`. Slice 2 validated x64 Windows and x64 Ubuntu by
  hand] → The dry run (D3) builds all five before any tag. The artifacts from the arm64 runs are inspected (package
  metadata, `.exe` details).
- [macOS 12–14 users of 26.11.0 see the in-app "Update Available" (Tauri), install the update, and then cannot open
  it] → Accepted, as decided. macOS shows its own message, and the README states the new floor. The CLI keeps
  working.
- [The release job still reads pnpm's version from `crates/gui_tauri/package.json`] → Unchanged here, because it does
  not build `gui_tauri`. The change that deletes `gui_tauri` must pin pnpm in the action (or move the changelog tool),
  and this is recorded in the archive notes.
- [Excluding `gui_tauri` from `cargo test` lets it rot unnoticed in CI] → It is frozen and never edited, so only a
  dependency bump could break it, and `just test` locally still covers it.

## Migration Plan

1. Merge with the workflow changes. Nothing runs until a tag or a dispatch.
2. Dry run: with the user's go-ahead, push the branch and start `build` by hand. Download the five artifacts and check
   them (Validation).
3. Tag the next version. The release publishes `gui`'s bundles under the old names, and existing users upgrade through
   the install scripts, their package manager or the update button.

Rollback: revert `build.yml` (back to `just package gui_tauri`) and tag a new patch version. Because the asset names are
identical, the install scripts follow either GUI.

## Validation

- To be validated: the dry run on all five runners (Linux x64/arm64, macOS arm64, Windows x64/arm64). Then the install
  scripts against a real release (or a pre-release the user publishes) on macOS arm64, Ubuntu 24.04 x64 and Windows
  x64, each over an installed 26.11.0. Windows arm64, Linux arm64 and Fedora installs are checked from package
  metadata only, unless a machine is available.
- Execution providers are not affected.
