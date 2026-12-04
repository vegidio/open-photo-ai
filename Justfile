[windows]
set shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# Host architecture, as spelled in the release asset names.
host_arch := if arch() == "aarch64" { "arm64" } else if arch() == "x86_64" { "x64" } else { error("unsupported host architecture: " + arch()) }

os_triple := if os() == "macos" { "apple-darwin" } else if os() == "linux" { "unknown-linux-gnu" } else if os() == "windows" { "pc-windows-msvc" } else { error("unsupported OS: " + os()) }

bundle_flags := if os() == "macos" { "--bundles app" } else if os() == "linux" { "--bundles deb,rpm" } else { "--no-bundle" }

build_dir := justfile_directory() / "build"

default:
    @just --list

# `gui` is staged as a bare binary, `build/OpenPhotoAI[.exe]`; `gui_tauri` as `build/OpenPhotoAITauri.*`.
# Build a component (`gui`, `gui_tauri` or `cli`) for this OS into build/. Pass `arm64` or `x64` to override the arch.
build target arch=host_arch: (_check-target target) (_compile (if arch == "arm64" { "aarch64" } else if arch == "x64" { "x86_64" } else { error("arch must be arm64 or x64, got: " + arch) }) + "-" + os_triple target)

# `gui_tauri` is packaged as .deb and .rpm on Linux instead, unzipped; the CLI is a .zip everywhere. Packaging `gui` is
# not supported yet, and is refused before anything is built.
# Build a component (`gui_tauri` or `cli`) like `build`, then package it as build/opai-<target>_<os>_<arch>.zip.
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

_check-packageable target: (_check-target target)
    @{{ if target == "gui" { error("packaging gui is not supported yet; use `just build gui` for a bare binary, or `just package gui_tauri`") } else { "" } }}

_compile triple target:
    rustup target add {{ triple }}
    @just _compile-{{ target }} {{ triple }}

_compile-cli triple:
    cargo build --release -p cli --target {{ triple }}
    @just _stage-cli {{ triple }}

# The GPUI-Kit GUI is staged as the bare release binary: it has no bundle yet.
_compile-gui triple:
    cargo build --release -p gui --target {{ triple }}
    @just _stage-gui {{ triple }}

_compile-gui_tauri triple:
    @just _pnpm install --frozen-lockfile
    @just _pnpm tauri build --target {{ triple }} {{ bundle_flags }}
    @just _stage-gui_tauri {{ triple }}

[unix]
_stage-gui triple:
    mkdir -p "{{ build_dir }}"
    cp "target/{{ triple }}/release/OpenPhotoAI" "{{ build_dir }}/OpenPhotoAI"
    @echo "Built {{ build_dir }}/OpenPhotoAI"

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
