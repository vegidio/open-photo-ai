## Context

See proposal.md for why. What exists today:

- `just build gui` compiles `-p gui` for `<arch>-<os-triple>` and copies the bare `OpenPhotoAI[.exe]` into `build/`.
  `just package gui` is refused by `_check-packageable`. `gui_tauri` gets its bundles from `tauri build` (`--bundles
  app` on macOS, `deb,rpm` on Linux, `--no-bundle` on Windows, where the `.exe` itself is zipped), and the Justfile
  stages them as `OpenPhotoAITauri.*` and packages them as `opai-gui_tauri_<os>_<arch>.*`.
- `gui` embeds everything it draws (fonts, icons, images through `include_bytes!` in `assets.rs` and `fonts.rs`), so
  the bundle needs no runtime resources beyond the platform's own icon and metadata files.
- The version has one source, `[workspace.package].version` in the root `Cargo.toml`, which the release CI stamps from
  the tag. `gui` inherits it, so `CARGO_PKG_VERSION` and `cargo pkgid -p gui` both carry it.
- **GPUI already embeds a Windows manifest.** `gpui-kit 0.11.0` depends on `gpui-pre =0.3.14` with its default
  features, and those include `windows-manifest`. GPUI's build script compiles `resources/windows/gpui.rc` (an
  `RT_MANIFEST` with id 1 declaring Common Controls v6, `PerMonitorV2` DPI awareness, Windows 10 `supportedOS`,
  `asInvoker` and `SegmentHeap`) through `embed-resource`. Because `gpui-pre` has no binaries, `embed-resource` links
  the resource as a library, and it reaches every executable that links GPUI, including `OpenPhotoAI.exe` and `gui`'s
  test harnesses. The series plan said `build.rs` would embed a manifest; it must not (D4).
- **GPUI on Windows loads the window and taskbar icon from resource id 1** (`load_icon` in `gpui-pre-windows`:
  `LoadImageW(module, PCWSTR(1), IMAGE_ICON, …)`). Without an icon at that id the window falls back to the default
  icon.
- **GPUI on Linux takes the window's application id from `WindowOptions::app_id`**, and sets it as the Wayland `app_id`
  and the X11 `WM_CLASS` (instance and class). `gui` sets none today, so no desktop could match its window to a
  launcher entry.
- The icon set lives in `crates/gui_tauri/icons/`: `icon.icns`, `Assets.car` (the compiled Liquid Glass icon, whose
  icon is named `Icon`), `icon.ico`, and PNGs at 32, 64, 128 and 256 (`128x128@2x.png`) pixels. `gui_tauri` is frozen,
  so the files are copied rather than referenced.
- README states the shipped GUI's (Tauri's) requirements: Windows 10+, macOS 12+ on Apple Silicon, Ubuntu 24.04 /
  Fedora 40 / Debian 13.

## Goals / Non-Goals

**Goals:**

- `just build gui` and `just package gui` produce the bundles the `gui-packaging` spec describes on macOS, Linux and
  Windows, for both architectures where the platform has them.
- The bundles use nothing from `gui_tauri` at build time. Its icons are copied once, and no Tauri tooling runs.
- The packaging steps are written so slice 3 only has to call `just package gui` from CI.

**Non-Goals:**

- CI (`build.yml`), release asset globs, the install scripts (`docs/install.*`) and the README's requirements table.
  All of these describe what is released, and that remains `gui_tauri` until slice 3.
- Developer ID signing, notarisation, Authenticode and installers (`.dmg`, `.msi`). `gui_tauri` ships none of them
  either, and the README already explains the unidentified-developer warnings.
- An AppImage or Flatpak. `gui_tauri` ships `.deb` and `.rpm` only.
- File associations and "Open With" for image types. `gui_tauri` declares none, so this is parity and not a gap.

## Decisions

### D1. Where the packaging files live

All packaging inputs live under `crates/gui/packaging/`, split per platform:

```
crates/gui/packaging/
  icons/       icon.icns  Assets.car  icon.ico  32x32.png  128x128.png  256x256.png   (copied from gui_tauri/icons)
  macos/       Info.plist                                                              (template, version left as 0.0.0)
  linux/       io.vinicius.opai.desktop
  windows/     gui.rc
```

`gui`'s package `description` changes from "GPUI-Kit front end for Open Photo AI." to a description written for users,
because it now reaches users as the `.deb`/`.rpm` summary: "Enhance photos with AI: upscale, denoise, sharpen, restore
faces, balance colour and more."

### D2. macOS: a hand-assembled `.app`, not a bundler

`_stage-gui` on macOS lays out the bundle itself:

```
OpenPhotoAI.app/Contents/
  Info.plist                 from packaging/macos/Info.plist, version stamped with plutil
  MacOS/OpenPhotoAI          the release binary
  Resources/icon.icns        pre-Tahoe icon and the fallback
  Resources/Assets.car       Liquid Glass icon (macOS 26)
```

`Info.plist` keys: `CFBundleIdentifier` `io.vinicius.opai`, `CFBundleName` and `CFBundleDisplayName` "Open Photo AI",
`CFBundleExecutable` `OpenPhotoAI`, `CFBundlePackageType` `APPL`, `CFBundleIconFile` `icon`, `CFBundleIconName` `Icon`
(the name inside `Assets.car`), `CFBundleShortVersionString` and `CFBundleVersion`, `LSMinimumSystemVersion` `15.0`,
`LSApplicationCategoryType` `public.app-category.photography`, `NSHighResolutionCapable` true, and
`NSHumanReadableCopyright`. The version comes from `cargo pkgid -p gui` (the text after the last `@`) and is written
with `plutil -replace … -string`. `plutil` ships with macOS and edits the plist as a plist, which `sed` would not, and
BSD and GNU `sed -i` disagree anyway.

The bundle is then signed ad hoc as a whole: `codesign --force --sign - --timestamp=none OpenPhotoAI.app`. The linker
signs the arm64 binary ad hoc on its own, but that signature does not cover the `Info.plist` or the resources. A bundle
whose files no signature seals is the one that Gatekeeper reports as "damaged". `codesign --verify --deep --strict`
checks the result.

The `.zip` is made with `zip -9 -r -y`, as for `gui_tauri`, so any symbolic links stay links.

Alternatives considered:
- `cargo-bundle`: unmaintained, it cannot place an `Assets.car`, and it cannot set `CFBundleIconName`, so the Liquid
  Glass icon would be lost.
- `tauri-bundler` used as a library: it ties `gui` to Tauri's config schema and release train, which is what the
  rewrite moves away from.
- A hand-made layout is about ten lines of shell. Each of them is visible in the Justfile and none can drift.

### D3. Linux: `cargo-deb` and `cargo-generate-rpm`, configured in `Cargo.toml`

Both read `[package.metadata.*]` from `crates/gui/Cargo.toml`, run after `cargo build --release -p gui --target
<triple>` with `--no-build` / `--target <triple>` (both rewrite `target/release/` asset paths to the target directory),
and are pure Rust. No `dpkg-deb` or `rpmbuild` is needed, so one Ubuntu runner can build both.

Shared contents:

| Installed path | Source |
|---|---|
| `/usr/bin/OpenPhotoAI` | release binary |
| `/usr/share/applications/io.vinicius.opai.desktop` | `packaging/linux/io.vinicius.opai.desktop` |
| `/usr/share/icons/hicolor/{32x32,128x128,256x256}/apps/io.vinicius.opai.png` | `packaging/icons/*.png` |

The `.desktop` entry: `Name=Open Photo AI`, `Exec=OpenPhotoAI`, `Icon=io.vinicius.opai`,
`Categories=Graphics;Photography;`, `StartupWMClass=io.vinicius.opai`, `Terminal=false`, `Type=Application`. Its file
name, the icon name and the window's application id (D5) are all `io.vinicius.opai`. That one name is what lets GNOME
and KDE, on both Wayland and X11, attach the launcher's icon to the running window.

Package name `open-photo-ai`, the name Tauri derived from `productName` for `gui_tauri`'s `.deb`/`.rpm`, so the new
package upgrades the old one in place (the task that builds the `.deb` confirms the name against a `gui_tauri` package
built from the same tree). `.deb`: `maintainer = "Vinicius Egidio"`, `section = "graphics"`, `depends = "$auto,
libvulkan1, libxkbcommon-x11-0, libwayland-client0, libfontconfig1"`, `recommends = "mesa-vulkan-drivers"`. `$auto`
covers what the binary links. The explicit names cover what GPUI `dlopen`s at run time (the Vulkan loader, Wayland,
xkbcommon-x11), which `dpkg-shlibdeps` cannot see. `.rpm`: the same files, `auto-req` on, and `requires` for
`vulkan-loader`, `libxkbcommon-x11`, `libwayland-client` and `fontconfig`. RPM has no maintainer field; the packager is
set to "Vinicius Egidio".

The tools are cargo subcommands that developers install, not crate dependencies. `_check-packageable gui` on Linux checks
`cargo deb --version` and `cargo generate-rpm --version` and, when one is missing, fails with the `cargo install
--locked …` line that installs it, before anything compiles. Slice 3 installs them in CI.

Alternatives considered: `nfpm` (a Go binary and a separate YAML file, outside cargo), and `tauri-bundler` (see D2).
`cargo-deb` and `cargo-generate-rpm` are the standard pair for Rust binaries and keep the metadata next to the crate it
describes.

### D4. Windows: `build.rs` embeds the icon and VERSIONINFO, and no manifest

`crates/gui/build.rs`, which does nothing unless `CARGO_CFG_TARGET_OS` is `windows` (it reads the target from the
environment, not `cfg!`, because the build script is compiled for the host), compiles `packaging/windows/gui.rc` with
`embed_resource::compile_for(…, ["OpenPhotoAI"], …)`, so it links into the shipping binary only:

- `1 ICON "../icons/icon.ico"`. Id 1 is the one GPUI loads for the window and taskbar, and Explorer shows the lowest
  icon id for the file.
- `VS_VERSION_INFO VERSIONINFO`, with `FILEVERSION`/`PRODUCTVERSION` `major,minor,patch,0` and the strings
  `CompanyName` "Vinicius Egidio", `FileDescription` and `ProductName` "Open Photo AI", `FileVersion` and
  `ProductVersion` `major.minor.patch`, `InternalName` and `OriginalFilename` `OpenPhotoAI.exe`, and
  `LegalCopyright`. The numbers are passed as `/D` macros that `build.rs` reads from `CARGO_PKG_VERSION_*`, so the
  `.rc` never holds a version and CI's stamped `Cargo.toml` is what the binary reports.

No `RT_MANIFEST`. GPUI's `windows-manifest` feature already links one (see Context) carrying everything
`gui_tauri`'s `windows-app-manifest.xml` carried (Common Controls v6) and more (DPI awareness, `supportedOS`). A
second `RT_MANIFEST` with the same id is a duplicate-resource link error. Turning GPUI's off would need a feature
override on the GPUI that Kit pins, which config.yaml forbids. `gui_tauri` worked around a test-harness problem
(tests failing with `STATUS_ENTRYPOINT_NOT_FOUND` because the harness had no manifest). That workaround is not ported:
`gui` links no Tauri runtime, and GPUI's manifest is linked as a library, so it reaches test executables as well as the
binary. The icon and VERSIONINFO go to the binary only, because tests do not need them.

`embed-resource` 3.0.11 is the crate, a `[target.'cfg(windows)'.build-dependencies]` entry. It is already in the lock
file through GPUI and `tauri-winres`, it is what GPUI itself uses, and it drives the Windows SDK's `rc.exe` on the
MSVC runners. Alternative considered: `winresource`, which builds the `.rc` from Cargo metadata. It would add a second
resource-compiler wrapper to the graph and hides the resource ids, while id 1 matters here.

`embed-resource` is a Windows-host build-dependency, so a Windows target cross-built from macOS or Linux links no
resources: `build.rs` only prints a `cargo:warning`, and the `.exe` has neither icon nor VERSIONINFO. The release
builds Windows on Windows runners, and slice 3 must keep it that way.

The Windows package stays a `.zip` of the `.exe`, as `gui_tauri`'s is.

### D5. The window's application id

`lib.rs` sets `app_id: Some("io.vinicius.opai".into())` in the main window's `WindowOptions`, beside an `APP_ID`
constant next to `TITLE`. GPUI ignores it on macOS and Windows. On Linux it becomes the Wayland `app_id` and the X11
`WM_CLASS`, matching the `.desktop` file (D3). This is the one line of `gui` application source the change touches. A unit test
checks that the constant equals the `.desktop` file's stem and its `StartupWMClass`, so the two cannot drift apart.

### D6. Justfile shape

`build gui` stages the bundle and `package gui` archives it, as for `gui_tauri`:

| Recipe | macOS | Linux | Windows |
|---|---|---|---|
| `_compile-gui` | `cargo build --release -p gui --target T` | same, built stripped (`CARGO_PROFILE_RELEASE_STRIP=symbols`), then `cargo deb --no-build` and `cargo generate-rpm` | same |
| `_stage-gui` | assemble, stamp and sign `build/OpenPhotoAI.app` (D2) | copy the newest `.deb`/`.rpm` to `build/OpenPhotoAI.{deb,rpm}` | copy `build/OpenPhotoAI.exe` |
| `_package-gui` | `zip -9 -r -y opai-gui_macos_A.zip OpenPhotoAI.app` | rename to `opai-gui_linux_A.{deb,rpm}` | `Compress-Archive` the `.exe` |

On Linux the release build is stripped through `CARGO_PROFILE_RELEASE_STRIP=symbols`: `cargo-deb` strips the binary it
packages but `cargo-generate-rpm` does not, and stripping at build time gives both packages the same small binary.

`_check-packageable` stops refusing `gui` and, on Linux, checks the two tools (D3). `build gui` on Linux needs them
too, because staging is what makes the packages. That matches `build gui_tauri`, which runs Tauri's bundler.

### D7. Supported OS versions

| Platform | Supported | Why |
|---|---|---|
| macOS | 15+ on Apple Silicon | GPUI-Kit's documented floor. Enforced by `LSMinimumSystemVersion`. Intel is not built, as with `gui_tauri`. |
| Windows | 10+ on x64 and arm64 | GPUI's manifest declares Windows 10 as its `supportedOS`, and GPUI renders through Direct3D 11 / DirectComposition. |
| Linux | Ubuntu 24.04, Fedora 40, Debian 13 or newer, x64 and arm64, with a Vulkan driver | The glibc of the build runners, as for `gui_tauri`, plus GPUI's Vulkan renderer. |

This raises macOS from `gui_tauri`'s 12+ to 15+. The README table changes in slice 3, when this GUI becomes the one it
describes.

### Division across crates

All of it is in `gui` and the Justfile. `opai` and `cli` gain nothing, because packaging a GUI application is not
logic the CLI could share. No `rust-sak` feature applies: it has no bundling or resource module, and this is build-time
tooling rather than runtime infrastructure, so there is no gap to fill there.

## Slices

This is slice 2 of the series that ships the GPUI-Kit GUI in place of `gui_tauri`:

| # | Change | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `gui-update-check` | The "Update Available" navbar button | — | done |
| 2 | `gui-package-1-bundles` | `just build|package gui`: a hand-assembled, ad-hoc-signed `OpenPhotoAI.app` (Info.plist with `io.vinicius.opai`, the version, `icon.icns` + `Assets.car`, `LSMinimumSystemVersion` 15.0); `.deb` + `.rpm` via `cargo-deb` / `cargo-generate-rpm` with the Vulkan/xkbcommon/Wayland/fontconfig dependencies, a `.desktop` entry and the window's `app_id`; a Windows `.exe` with its icon and VERSIONINFO embedded by `build.rs` (the manifest is GPUI's). Icons copied into `crates/gui`, metadata cleaned up, supported OS versions stated. | — | **current** |
| 3 | `gui-package-2-release` | `build.yml` releases the GPUI GUI as `opai-gui_<os>_<arch>.*` instead of `opai-gui_tauri_*`, installs the GPUI Linux build dependencies and `cargo-deb`/`cargo-generate-rpm`, and the install scripts and README's system requirements (macOS 15+) follow. `gui_tauri` remains buildable locally. | 2 | pending |

## Risks / Trade-offs

- [GPUI's manifest might not reach the executable on some toolchain, leaving it without Common Controls v6 or DPI
  awareness] → A Windows task dumps the built `.exe`'s resources and checks that exactly one `RT_MANIFEST` (GPUI's) and
  the icon and VERSIONINFO are present. If the manifest is missing, `gui.rc` gains one (a copy of GPUI's), and that is
  recorded in this design before going on.
- [Windows validation needs a Windows machine, which this repository's development host is not] → The Windows tasks are
  explicit about being run on Windows (x64 at least). If none is available, the change says so and leaves those tasks
  open instead of ticking them.
- [The Windows 10 floor is taken from GPUI's manifest, not from a documented GPUI-Kit floor] → It is stated as such. If
  GPUI-Kit documents a higher one, the table in D7 follows it.
- [`depends` names are Debian/Ubuntu's and `requires` names are Fedora's, and other RPM distributions (openSUSE) name
  the libraries differently] → `auto-req` covers the linked libraries everywhere. The `dlopen`ed ones are the
  Fedora/RHEL names, which are the ones the README promises.
- [Ad-hoc signing does not remove Gatekeeper's quarantine prompt] → It is not meant to. It prevents the "damaged"
  error caused by an unsealed bundle. The quarantine prompt is the one the README already documents.
- [`Assets.car` is a compiled artefact copied from `gui_tauri`, so a new icon means recompiling it with Xcode's
  `actool`] → The same is true for `gui_tauri` today. The copy is byte-identical and noted in `packaging/icons`.

## Migration Plan

Nothing is released by this slice, so there is nothing to roll back in production. Developers packaging on Linux install
`cargo-deb` and `cargo-generate-rpm` once (the Justfile names the command). Reverting the change restores the refusal in
`_check-packageable`.

## Validation

- Validated on macOS (arm64): the `.app`, its `Info.plist`, its signature, the Dock icon and the `.zip`.
- Validated on Linux (Ubuntu 24.04 x64), by tasks 3.3 and 3.4: the `.deb` and `.rpm` metadata and contents (package
  name `open-photo-ai`, the workspace version, the dependencies, the installed paths), the same package name for
  `gui_tauri`'s `.deb`, the missing-tool hint before compiling, `apt install` resolving the dependencies, the launcher
  entry under Graphics, the window's icon on both Wayland and X11, and a clean removal.
- Validated on Windows (x64), by task 4.2: the `.zip` holding `OpenPhotoAI.exe`, Explorer's Details tab (name, version,
  company), the icon on the file and the taskbar button, and `cargo test -p gui`. The resource dump shows exactly one
  `RT_MANIFEST`, GPUI's, so the fallback in Risks was not needed and `gui.rc` embeds no manifest.
- Execution providers are not affected.
