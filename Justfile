[windows]
set shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# Host architecture, as spelled in the release asset names.
host_arch := if arch() == "aarch64" { "arm64" } else if arch() == "x86_64" { "x64" } else { error("unsupported host architecture: " + arch()) }

os_triple := if os() == "macos" { "apple-darwin" } else if os() == "linux" { "unknown-linux-gnu" } else if os() == "windows" { "pc-windows-msvc" } else { error("unsupported OS: " + os()) }

build_dir := justfile_directory() / "build"

default:
    @just --list

# `gui` is staged as `build/OpenPhotoAI.app` on macOS, `build/OpenPhotoAI.{deb,rpm}` on Linux and
# `build/OpenPhotoAI.exe` on Windows.
# Build a component (`gui` or `cli`) for this OS into build/. Pass `arm64` or `x64` to override the arch.
build target arch=host_arch: (_check-target target) (_check-tools target) (_compile (if arch == "arm64" { "aarch64" } else if arch == "x64" { "x86_64" } else { error("arch must be arm64 or x64, got: " + arch) }) + "-" + os_triple target)

# `gui` is packaged as .deb and .rpm on Linux instead, unzipped; the CLI is a .zip everywhere.
# Build a component (`gui` or `cli`) like `build`, then package it as build/opai-<target>_<os>_<arch>.zip.
package target arch=host_arch: (_check-packageable target) (build target arch)
    @just _package-{{ target }} "opai-{{ target }}_{{ os() }}_{{ arch }}"

# Delete build output and all generated build artifacts (build/ and target/).
[unix]
clean:
    rm -rf "{{ build_dir }}" target

[windows]
clean:
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue "{{ build_dir }}", target

# Run the test suite.
test:
    cargo test --workspace

# Extra arguments are passed to the CLI, e.g. `just run cli --help`.
# Run a component (`gui` or `cli`) in development mode, with a backtrace printed on any panic.
run target *args: (_check-target target)
    RUST_BACKTRACE=1 {{ if target == "gui" { "cargo run -p gui" } else { "cargo run -p cli -- " + args } }}

_check-target target:
    @{{ if target =~ '^(gui|cli)$' { "" } else { error("target must be gui or cli, got: " + target) } }}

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

# The GUI has no bundler: `_stage-gui` assembles the macOS .app itself, and on Linux the .deb and .rpm are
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
    cargo generate-rpm -p crates/gui --target {{ triple }} --set-metadata 'version = "26.12.2~beta.1"'
    @just _stage-gui {{ triple }}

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

# Test-Path rather than -ErrorAction SilentlyContinue: a silenced error still leaves $? false, and
# `powershell -Command` turns that into exit code 1 when the zip doesn't exist yet.
[windows]
_package-gui base:
    if (Test-Path "{{ build_dir }}/{{ base }}.zip") { Remove-Item -Force "{{ build_dir }}/{{ base }}.zip" }
    Compress-Archive -CompressionLevel Optimal -Path "{{ build_dir }}/OpenPhotoAI.exe" -DestinationPath "{{ build_dir }}/{{ base }}.zip"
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
