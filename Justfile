[windows]
set shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# Host architecture, as spelled in the release asset names.
host_arch := if arch() == "aarch64" { "arm64" } else if arch() == "x86_64" { "x64" } else { error("unsupported host architecture: " + arch()) }

os_triple := if os() == "macos" { "apple-darwin" } else if os() == "linux" { "unknown-linux-gnu" } else if os() == "windows" { "pc-windows-msvc" } else { error("unsupported OS: " + os()) }

bundle_flags := if os() == "macos" { "--bundles app" } else if os() == "linux" { "--bundles deb,rpm" } else { "--no-bundle" }

build_dir := justfile_directory() / "build"

default:
    @just --list

# `gui` is staged as `build/OpenPhotoAI.app` on macOS, `build/OpenPhotoAI.{deb,rpm}` on Linux and
# `build/OpenPhotoAI.exe` on Windows; `gui_tauri` the same way as `build/OpenPhotoAITauri.*`.
# Build a component (`gui`, `gui_tauri` or `cli`) for this OS into build/. Pass `arm64` or `x64` to override the arch.
build target arch=host_arch: (_check-target target) (_check-tools target) (_compile (if arch == "arm64" { "aarch64" } else if arch == "x64" { "x86_64" } else { error("arch must be arm64 or x64, got: " + arch) }) + "-" + os_triple target)

# `gui` and `gui_tauri` are packaged as .deb and .rpm on Linux instead, unzipped; the CLI is a .zip everywhere.
# Build a component (`gui`, `gui_tauri` or `cli`) like `build`, then package it as build/opai-<target>_<os>_<arch>.zip.
package target arch=host_arch: (_check-packageable target) (build target arch)
    @just _package-{{ target }} "opai-{{ target }}_{{ os() }}_{{ arch }}"

# Delete build output and all generated build/dev artifacts (target, node_modules, dist, ...).
[unix]
clean:
    rm -rf "{{ build_dir }}" target crates/gui_tauri/dist crates/gui_tauri/gen/schemas
    find . -path ./.git -prune -o \( -name node_modules -o -name .vite -o -name coverage \) -type d -prune -exec rm -rf {} +
    find . -path ./.git -prune -o -name '*.tsbuildinfo' -type f -exec rm -f {} +

[windows]
clean:
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue "{{ build_dir }}", target, crates/gui_tauri/dist, crates/gui_tauri/gen/schemas
    Get-ChildItem -Recurse -Force -Directory -Include node_modules,.vite,coverage | Where-Object { $_.FullName -notmatch '\\node_modules\\.+' } | Remove-Item -Recurse -Force
    Get-ChildItem -Recurse -Force -File -Filter *.tsbuildinfo | Remove-Item -Force

# The Tauri frontend is built before the Rust tests because `tauri::generate_context!` embeds crates/gui_tauri/dist
# at compile time, and dist is not committed.
# Run the Rust and frontend tests. Pass `rust` or `node` to run only one of them.
test suite="all": (_check-suite suite)
    @just _pnpm install --frozen-lockfile
    {{ if suite != "node" { "just _pnpm build" } else { "" } }}
    {{ if suite != "node" { "cargo test --workspace" } else { "" } }}
    {{ if suite != "rust" { "just _pnpm test" } else { "" } }}

# Extra arguments are passed to the CLI, e.g. `just run cli --help`.
# Run a component (`gui`, `gui_tauri` or `cli`) in development mode, with a backtrace printed on any panic.
run target *args: (_check-target target)
    RUST_BACKTRACE=1 {{ if target == "gui" { "cargo run -p gui" } else if target == "gui_tauri" { "just _pnpm tauri dev" } else { "cargo run -p cli -- " + args } }}

# Runs pnpm from inside the Tauri GUI rather than with `--dir`: corepack picks the pnpm version from the
# `packageManager` field of the package.json in the *current* directory, and never sees `--dir`, so run from the root
# it starts whatever pnpm is installed globally, which then refuses the Tauri GUI's pinned version.
[working-directory: 'crates/gui_tauri']
_pnpm +args:
    pnpm {{ args }}

_check-suite suite:
    @{{ if suite =~ '^(all|rust|node)$' { "" } else { error("suite must be rust or node, got: " + suite) } }}

_check-target target:
    @{{ if target =~ '^(gui|gui_tauri|cli)$' { "" } else { error("target must be gui, gui_tauri or cli, got: " + target) } }}

_check-packageable target: (_check-target target) (_check-tools target)

# The tools building a component needs beyond cargo, checked before anything compiles. On Linux `gui`'s .deb and .rpm
# are made by two cargo subcommands that are not crate dependencies, so they are installed once by hand.
[linux]
_check-tools target:
    #!/usr/bin/env bash
    set -euo pipefail
    [ "{{ target }}" = gui ] || exit 0
    missing=()
    cargo deb --version >/dev/null 2>&1 || missing+=("cargo-deb (makes the .deb): cargo install --locked cargo-deb")
    cargo generate-rpm --version >/dev/null 2>&1 || missing+=("cargo-generate-rpm (makes the .rpm): cargo install --locked cargo-generate-rpm")
    if [ ${#missing[@]} -gt 0 ]; then
        echo "error: building gui on Linux needs tools that are not installed:" >&2
        printf '  %s\n' "${missing[@]}" >&2
        exit 1
    fi

[macos]
[windows]
_check-tools target:

_compile triple target:
    rustup target add {{ triple }}
    @just _compile-{{ target }} {{ triple }}

_compile-cli triple:
    cargo build --release -p cli --target {{ triple }}
    @just _stage-cli {{ triple }}

# The GPUI-Kit GUI has no bundler: `_stage-gui` assembles the macOS .app itself, and on Linux the .deb and .rpm are
# made from the release binary by cargo-deb and cargo-generate-rpm, configured in crates/gui/Cargo.toml. On Windows the
# icon and version are already in the .exe, embedded by crates/gui/build.rs.
[macos]
[windows]
_compile-gui triple:
    cargo build --release -p gui --target {{ triple }}
    @just _stage-gui {{ triple }}

# Built stripped, so the .rpm ships the same small binary as the .deb: cargo-deb strips it, cargo-generate-rpm doesn't.
[linux]
_compile-gui triple:
    CARGO_PROFILE_RELEASE_STRIP=symbols cargo build --release -p gui --target {{ triple }}
    cargo deb -p gui --no-build --target {{ triple }}
    cargo generate-rpm -p crates/gui --target {{ triple }}
    @just _stage-gui {{ triple }}

_compile-gui_tauri triple:
    @just _pnpm install --frozen-lockfile
    @just _pnpm tauri build --target {{ triple }} {{ bundle_flags }}
    @just _stage-gui_tauri {{ triple }}

# Assembled by hand from crates/gui/packaging: the Info.plist template with the workspace version stamped into it (the
# text after `cargo pkgid`'s last `#` or `@`), the binary, and both icons - icon.icns, and Assets.car for the Liquid
# Glass icon on macOS 26. Then the whole bundle is signed ad hoc: the linker's signature covers only the binary, and a
# bundle whose Info.plist and resources no signature seals is the one Gatekeeper calls "damaged".
[macos]
_stage-gui triple:
    #!/usr/bin/env bash
    set -euo pipefail
    app="{{ build_dir }}/OpenPhotoAI.app"
    version="$(cargo pkgid -p gui | sed -E 's/.*[#@]//')"
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp crates/gui/packaging/macos/Info.plist "$app/Contents/Info.plist"
    plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
    plutil -replace CFBundleVersion -string "$version" "$app/Contents/Info.plist"
    cp "target/{{ triple }}/release/OpenPhotoAI" "$app/Contents/MacOS/OpenPhotoAI"
    cp crates/gui/packaging/icons/icon.icns crates/gui/packaging/icons/Assets.car "$app/Contents/Resources/"
    codesign --force --sign - --timestamp=none "$app"
    codesign --verify --deep --strict "$app"
    echo "Built $app ($version)"

[linux]
_stage-gui triple:
    rm -f "{{ build_dir }}/OpenPhotoAI.deb" "{{ build_dir }}/OpenPhotoAI.rpm"
    mkdir -p "{{ build_dir }}"
    cp "$(ls -t target/{{ triple }}/debian/*.deb | head -n 1)" "{{ build_dir }}/OpenPhotoAI.deb"
    cp "$(ls -t target/{{ triple }}/generate-rpm/*.rpm | head -n 1)" "{{ build_dir }}/OpenPhotoAI.rpm"
    @echo "Built {{ build_dir }}/OpenPhotoAI.deb"
    @echo "Built {{ build_dir }}/OpenPhotoAI.rpm"

[windows]
_stage-gui triple:
    New-Item -ItemType Directory -Force -Path "{{ build_dir }}" | Out-Null
    Copy-Item -Force "target/{{ triple }}/release/OpenPhotoAI.exe" "{{ build_dir }}/OpenPhotoAI.exe"
    @echo "Built {{ build_dir }}/OpenPhotoAI.exe"

# Staged as `OpenPhotoAITauri.*`, so the two GUIs' outputs never overwrite each other in build/.
[macos]
_stage-gui_tauri triple:
    rm -rf "{{ build_dir }}/OpenPhotoAITauri.app"
    mkdir -p "{{ build_dir }}"
    cp -R "target/{{ triple }}/release/bundle/macos/Open Photo AI.app" "{{ build_dir }}/OpenPhotoAITauri.app"
    @echo "Built {{ build_dir }}/OpenPhotoAITauri.app"

[linux]
_stage-gui_tauri triple:
    rm -f "{{ build_dir }}/OpenPhotoAITauri.deb" "{{ build_dir }}/OpenPhotoAITauri.rpm"
    mkdir -p "{{ build_dir }}"
    cp "$(ls -t target/{{ triple }}/release/bundle/deb/*.deb | head -n 1)" "{{ build_dir }}/OpenPhotoAITauri.deb"
    cp "$(ls -t target/{{ triple }}/release/bundle/rpm/*.rpm | head -n 1)" "{{ build_dir }}/OpenPhotoAITauri.rpm"
    @echo "Built {{ build_dir }}/OpenPhotoAITauri.deb"
    @echo "Built {{ build_dir }}/OpenPhotoAITauri.rpm"

[windows]
_stage-gui_tauri triple:
    New-Item -ItemType Directory -Force -Path "{{ build_dir }}" | Out-Null
    Copy-Item -Force "target/{{ triple }}/release/OpenPhotoAITauri.exe" "{{ build_dir }}/OpenPhotoAITauri.exe"
    @echo "Built {{ build_dir }}/OpenPhotoAITauri.exe"

[unix]
_stage-cli triple:
    mkdir -p "{{ build_dir }}"
    cp "target/{{ triple }}/release/opai" "{{ build_dir }}/opai"
    @echo "Built {{ build_dir }}/opai"

[windows]
_stage-cli triple:
    New-Item -ItemType Directory -Force -Path "{{ build_dir }}" | Out-Null
    Copy-Item -Force "target/{{ triple }}/release/opai.exe" "{{ build_dir }}/opai.exe"
    @echo "Built {{ build_dir }}/opai.exe"

[macos]
_package-gui base:
    cd "{{ build_dir }}" && rm -f "{{ base }}.zip" && zip -9 -r -y -q "{{ base }}.zip" OpenPhotoAI.app
    @echo "Packaged {{ build_dir }}/{{ base }}.zip"

# The .deb and .rpm are already compressed and are released as they are, so they're only renamed.
[linux]
_package-gui base:
    cp "{{ build_dir }}/OpenPhotoAI.deb" "{{ build_dir }}/{{ base }}.deb"
    cp "{{ build_dir }}/OpenPhotoAI.rpm" "{{ build_dir }}/{{ base }}.rpm"
    @echo "Packaged {{ build_dir }}/{{ base }}.deb"
    @echo "Packaged {{ build_dir }}/{{ base }}.rpm"

[windows]
_package-gui base:
    if (Test-Path "{{ build_dir }}/{{ base }}.zip") { Remove-Item -Force "{{ build_dir }}/{{ base }}.zip" }
    Compress-Archive -CompressionLevel Optimal -Path "{{ build_dir }}/OpenPhotoAI.exe" -DestinationPath "{{ build_dir }}/{{ base }}.zip"
    @echo "Packaged {{ build_dir }}/{{ base }}.zip"

[macos]
_package-gui_tauri base:
    cd "{{ build_dir }}" && rm -f "{{ base }}.zip" && zip -9 -r -y -q "{{ base }}.zip" OpenPhotoAITauri.app
    @echo "Packaged {{ build_dir }}/{{ base }}.zip"

# The .deb and .rpm are already compressed and are released as they are, so they're only renamed.
[linux]
_package-gui_tauri base:
    cp "{{ build_dir }}/OpenPhotoAITauri.deb" "{{ build_dir }}/{{ base }}.deb"
    cp "{{ build_dir }}/OpenPhotoAITauri.rpm" "{{ build_dir }}/{{ base }}.rpm"
    @echo "Packaged {{ build_dir }}/{{ base }}.deb"
    @echo "Packaged {{ build_dir }}/{{ base }}.rpm"

# Test-Path rather than -ErrorAction SilentlyContinue: a silenced error still leaves $? false, and
# `powershell -Command` turns that into exit code 1 when the zip doesn't exist yet.
[windows]
_package-gui_tauri base:
    if (Test-Path "{{ build_dir }}/{{ base }}.zip") { Remove-Item -Force "{{ build_dir }}/{{ base }}.zip" }
    Compress-Archive -CompressionLevel Optimal -Path "{{ build_dir }}/OpenPhotoAITauri.exe" -DestinationPath "{{ build_dir }}/{{ base }}.zip"
    @echo "Packaged {{ build_dir }}/{{ base }}.zip"

[unix]
_package-cli base:
    cd "{{ build_dir }}" && rm -f "{{ base }}.zip" && zip -9 -q "{{ base }}.zip" opai
    @echo "Packaged {{ build_dir }}/{{ base }}.zip"

[windows]
_package-cli base:
    if (Test-Path "{{ build_dir }}/{{ base }}.zip") { Remove-Item -Force "{{ build_dir }}/{{ base }}.zip" }
    Compress-Archive -CompressionLevel Optimal -Path "{{ build_dir }}/opai.exe" -DestinationPath "{{ build_dir }}/{{ base }}.zip"
    @echo "Packaged {{ build_dir }}/{{ base }}.zip"
