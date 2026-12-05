## 1. Packaging inputs

- [x] 1.1 Create `crates/gui/packaging/icons/` with byte-identical copies of `gui_tauri/icons/{icon.icns,Assets.car,icon.ico,32x32.png,128x128.png}`, and `128x128@2x.png` saved as `256x256.png`, plus a short `README.md` saying where they came from and that `Assets.car` is compiled by `actool` (design D1). Don't edit `gui_tauri`. Verify with `cmp` against each source file and `git status` showing nothing under `crates/gui_tauri`.
- [x] 1.2 Change `gui`'s package `description` to the user-facing one in design D1. Add `APP_ID = "io.vinicius.opai"` beside `TITLE` in `crates/gui/src/lib.rs`, and set `app_id: Some(APP_ID.into())` in the main window's `WindowOptions` (design D5). Verify with `cargo build -p gui` and `just run gui` (the app opens as before).

## 2. macOS bundle

- [x] 2.1 Write `crates/gui/packaging/macos/Info.plist` with every key in design D2 and version `0.0.0`. Verify that `plutil -lint` passes.
- [x] 2.2 Write the macOS `_stage-gui`: assemble `build/OpenPhotoAI.app` (binary, `Info.plist`, `icon.icns`, `Assets.car`), stamp both version keys from `cargo pkgid -p gui` with `plutil -replace`, and sign it with `codesign --force --sign - --timestamp=none` (design D2). Verify after `just build gui` that `codesign --verify --deep --strict build/OpenPhotoAI.app` passes, that `plutil -p` shows the workspace version and `io.vinicius.opai`, and that Finder and the Dock show the app's icon (Liquid Glass on macOS 26) when it is opened.

## 3. Linux packages

- [x] 3.1 Write `crates/gui/packaging/linux/io.vinicius.opai.desktop` (design D3), and add a unit test in `gui` that reads it and checks that its file stem and `StartupWMClass` both equal `APP_ID`. Verify that `desktop-file-validate` passes, if it is available, and that the test passes.
- [x] 3.2 Add `[package.metadata.deb]` and `[package.metadata.generate-rpm]` to `crates/gui/Cargo.toml`: package name `open-photo-ai`, the binary, the `.desktop` file and the hicolor icons, maintainer and packager "Vinicius Egidio", `section`, `depends`/`recommends` and `requires`, and RPM `auto-req` (design D3). Verify that `cargo metadata --no-deps` parses and `cargo build -p gui` is unaffected.
- [x] 3.3 Write the Linux `_compile-gui`/`_stage-gui`: `cargo deb -p gui --no-build --target T` and `cargo generate-rpm -p crates/gui --target T`, then copy the newest of each to `build/OpenPhotoAI.{deb,rpm}`. On Linux, `_check-packageable gui` checks for both tools and fails with their `cargo install --locked` commands when either is missing. On a Linux machine (Ubuntu 24.04 x64), verify that `dpkg-deb -I`/`-c` and `rpm -qip`/`-qlp` show the package name `open-photo-ai`, the workspace version, the dependencies and the installed paths. Also verify that `just build gui_tauri`'s `.deb` reports the same package name, and that running without `cargo-deb` gives the install hint before compiling.
- [x] 3.4 On Ubuntu 24.04, install the `.deb` with `apt install ./…deb`. Verify that its dependencies resolve, that "Open Photo AI" is listed under Graphics in the launcher, and that the running window shows the app icon on both a Wayland and an X11 session. Then remove it and confirm nothing is left behind. If no Linux desktop is available, report this task as not done.

## 4. Windows executable

- [x] 4.1 Write `crates/gui/packaging/windows/gui.rc` (icon id 1 and VERSIONINFO taking `/D` version macros, no manifest) and `crates/gui/build.rs`, which only acts for a Windows target and runs `embed_resource::compile_for` against the `OpenPhotoAI` binary with the version from `CARGO_PKG_VERSION_*`. Add `embed-resource = "3.0.11"` under `[target.'cfg(windows)'.build-dependencies]` (design D4). Verify that `cargo build -p gui` on macOS is unaffected and that `Cargo.lock` gains no new `embed-resource` version.
- [x] 4.2 Write the Windows `_stage-gui` and `_package-gui`. On Windows x64, verify after `just package gui` that the `.zip` holds `OpenPhotoAI.exe`. Check that Explorer's Details tab shows "Open Photo AI", the workspace version and "Vinicius Egidio", that the file and the taskbar button show the app icon, and that a resource dump (`llvm-rcdump`, Resource Hacker or `mt.exe -inputresource`) shows exactly one `RT_MANIFEST`, GPUI's. If it is missing, follow the fallback in design Risks and record it. Also verify that `cargo test -p gui` passes on Windows. If no Windows machine is available, report this task as not done.

## 5. Packaging recipe

- [x] 5.1 Remove the `gui` refusal from `_check-packageable`, and write the macOS and Linux `_package-gui` (`zip -9 -r -y` of the `.app`, and renaming the `.deb`/`.rpm`) (design D6). Update the Justfile comments that say `gui` is unpackaged or staged as a bare binary. Verify on macOS that `just package gui` writes `build/opai-gui_macos_arm64.zip`, that it unzips to an `.app` that still passes `codesign --verify --deep --strict`, and that a `build/opai-gui_tauri_*` file present beforehand is untouched.
- [x] 5.2 On a macOS 15+ machine, download-simulate the zip (`xattr -w com.apple.quarantine …` on the `.zip`, unzip, open). Verify that macOS shows the unidentified-developer prompt the README documents, not a "damaged" error, and that once the app is allowed it opens normally.

## 6. Verification

- [x] 6.1 Run `cargo fmt --check`, `cargo clippy -p gui --all-targets -- -D warnings` and `cargo test -p gui`. Verify that all three pass, and that `openspec validate gui-package-1-bundles --strict` passes.
