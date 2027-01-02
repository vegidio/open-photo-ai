## Why

The GUI is being rewritten from Tauri 2 + React to GPUI-Kit (with raw GPUI where Kit falls short), so the whole
application is Rust and the GUI shares memory with `opai` instead of talking to it across a webview. Before any
screen can be ported, the repository needs a place for the new GUI to live, a build that runs it, and project
context that tells every later change what the rewrite is and how it must be done.

## What Changes

- Rename `crates/gui` to `crates/gui_tauri` (package `gui_tauri`, lib `gui_tauri_lib`, binary `OpenPhotoAITauri`).
  This is the last edit `gui_tauri` ever receives: from here on it is a frozen reference implementation, never
  changed (not even for bug fixes), and deleted once the GPUI-Kit GUI reaches parity.
- Create a new `crates/gui` crate (package `gui`, binary `OpenPhotoAI`) on `gpui-kit 0.11.0`: an application that
  prepares the library path, initialises Kit, applies a dark theme carrying the Tauri version's colour tokens, and
  opens one window showing the application name and `opai`'s version. No screens are ported yet.
- Justfile: targets become `gui | gui_tauri | cli`. `just run gui` / `just build gui` run and build the GPUI-Kit
  GUI (`build` stages a bare release binary; `just package gui` reports that packaging is not supported yet).
  `just run|build|package gui_tauri` do what `gui` does today.
- **BREAKING (release assets)**: CI keeps releasing the Tauri GUI, the only one that can ship today, now packaged as
  `opai-gui_tauri_<os>_<arch>.*` instead of `opai-gui_<os>_<arch>.*`.
- Rewrite `openspec/config.yaml` so it states the GUI rewrite: `gui_tauri` frozen, exact look-and-feel parity with
  the Tauri version, the Claude Design project as the authority when the Tauri version leaves the design unclear,
  and the Rust-to-TypeScript workarounds redesigned for shared memory instead of ported.
- Fix every path the rename breaks: `.github/workflows/build.yml`, `.gitignore`, `CONTRIBUTING.md`, the project
  `CLAUDE.md`, the root `Cargo.toml` comment and two comments in `opai`.

## Capabilities

### New Capabilities

None. The scaffold window is not a user-facing capability yet.

### Modified Capabilities

None. The existing `gui-*` specs are unchanged: they describe behaviour, not the toolkit, and they are the parity
contract the GPUI-Kit GUI is ported against. This change sets `skip_specs: true`.

## Impact

- Crates: `gui_tauri` (rename only, plus the path references in its Rust and frontend comments), new `gui`, `opai`
  (two comments, plus one line in `deps/model/mod.rs` that `cargo fmt --check` required rewrapping; no behaviour
  change). `cli` is untouched. No logic is added to a front end: the scaffold only opens a window and reads `opai`'s
  version.
- `rust-sak`: nothing in it concerns GUI toolkits, windows or theming, so it offers nothing for this change and
  nothing here duplicates it.
- New dependency: `gpui-kit 0.11.0` (Apache-2.0), which pins `gpui-pre 0.3.14` (a snapshot of Zed's GPUI at
  zed@f126950). Linux builds need Vulkan, Wayland, xkbcommon and fontconfig development packages.
- Build and release: Justfile recipes, CI workflow, release asset names (see BREAKING above).
- Docs and agent context: `openspec/config.yaml`, `CONTRIBUTING.md`, `CLAUDE.md`.
