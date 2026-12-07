## Context

`crates/gui` today is the Tauri 2 application: a Rust crate (`gui_lib` + binary `OpenPhotoAI`) and a React frontend
built by pnpm, embedded at compile time by `tauri::generate_context!`. The Justfile, CI and docs all address it as
`gui`. See proposal.md for why it is being replaced.

GPUI-Kit (`gpui-kit` on crates.io, Longbridge, Apache-2.0) is one dependency layering `gpui-base` (behaviour) and
`gpui-component` (styled components, modelled on shadcn/ui) over a pinned GPUI snapshot (`gpui-pre`). It bundles
Lucide icons, themes through JSON colour tokens, localises through `rust-i18n`, and ships no bundler.

## Goals / Non-Goals

**Goals:**
- Both GUIs build side by side in one workspace without colliding.
- `just run gui` opens a GPUI-Kit window that proves the stack links against `opai` on every platform.
- `openspec/config.yaml` carries the rewrite's rules, so every later change is proposed and applied under them.

**Non-Goals:**
- Porting any screen, state, i18n strings or fonts.
- Packaging the GPUI-Kit GUI (`.app`, `.deb`, `.rpm`, installer).
- Any change to `gui_tauri` beyond what the rename requires.

## Decisions

### D1. `gui_tauri` is frozen after the rename

The rename's edits (package, lib and binary names, `mainBinaryName`, in-crate path references) are the last ones
`gui_tauri` receives. After this change it is never edited, not even for bug fixes, and is deleted once the
GPUI-Kit GUI reaches parity.

Consequence for the project's layering rule ("logic both front ends need belongs in `opai`"): `gui_tauri` does not
count as a front end for that rule. The new `gui` does not share code with it and does not move GUI-only state into
`opai` because `gui_tauri` also has it; it re-derives that state from the behaviour, using `gui_tauri` as reference.
Logic `cli` would also need still goes to `opai`.

Alternative considered: keep both GUIs live and move their shared state into `opai` or a `gui_core` crate. Rejected:
most of that state is shaped by the webview boundary (see D6), so sharing it would carry the workarounds into the
new GUI, and the effort would be spent on code slated for deletion.

### D2. Names: the new GUI keeps `OpenPhotoAI`

Two `[[bin]] name = "OpenPhotoAI"` targets in one workspace write the same `target/<profile>/OpenPhotoAI` and Cargo
overwrites one with the other; two `gui_lib` libraries collide the same way. The future GUI keeps the shipping
name:

| crate        | package      | lib            | binary             |
|--------------|--------------|----------------|--------------------|
| `gui`        | `gui`        | `gui_lib`      | `OpenPhotoAI`      |
| `gui_tauri`  | `gui_tauri`  | `gui_tauri_lib`| `OpenPhotoAITauri` |

`gui_tauri`'s `tauri.conf.json` `mainBinaryName` follows its binary; `productName` and `identifier` are unchanged.

### D3. Scaffold shape

```
crates/gui/
  Cargo.toml        gpui-kit 0.11.0, opai (path), tracing; workspace lints; lib gui_lib + bin OpenPhotoAI
  src/main.rs       opai::prepare_library_path FIRST (same SAFETY contract as gui_tauri's main), then gui_lib::run
  src/lib.rs        run(): application().with_assets(Assets).run(|cx| { init; theme::apply; open_window })
  src/app.rs        the root view: app name + opai version, centred, on the theme background
  src/theme.rs      dark theme tokens taken from gui_tauri/frontend/style.css
```

- `gpui-kit` with default features (component + assets, so Lucide icons are registered). Depend on Kit only, never on
  `gpui`/`gpui-pre` directly, and never override the GPUI version Kit pins.
- Window: title "Open Photo AI", 1280x720 default and minimum (matching `tauri.conf.json`), background `#09090b`.
  Overlay title bar and traffic-light placement are left for the shell port.
- Theme: only the tokens the scaffold draws are set (background `#09090b`, foreground `#fafafa`, primary `#009aff`,
  primary hover `#007eff`), applied on Kit's dark theme after `init`. The full token table and the Geist font are the
  shell port's.
- The root `Cargo.toml` already builds every dependency at `opt-level = 3` in dev, which covers Kit's own
  recommendation for `gpui-pre`, `taffy`, `rustybuzz` and friends; nothing is added.
- The lib/bin split mirrors `gui_tauri`, so later views can be tested from `#[cfg(test)]`.

### D4. Justfile targets

`_check-target` accepts `gui | gui_tauri | cli`.

| recipe            | `gui`                                    | `gui_tauri`                                 |
|-------------------|------------------------------------------|---------------------------------------------|
| `run`             | `cargo run -p gui`                       | `pnpm tauri dev` in `crates/gui_tauri`      |
| `build`           | `cargo build --release -p gui --target`, | today's `tauri build`, staged as            |
|                   | staged as `build/OpenPhotoAI[.exe]`      | `build/OpenPhotoAITauri.{app,deb,rpm,exe}`  |
| `package`         | fails: "packaging gui is not supported   | today's packaging, as                       |
|                   | yet"                                     | `opai-gui_tauri_<os>_<arch>.{zip,deb,rpm}`  |

`_pnpm` runs in `crates/gui_tauri`; `clean` and `test` use the new paths. `just test rust` still builds the Tauri
frontend first, because `cargo test --workspace` compiles `gui_tauri` and `generate_context!` embeds its `dist`.

Staging the Tauri outputs under `OpenPhotoAITauri.*` keeps both GUIs' outputs apart in `build/` on every platform
(on Windows both would otherwise be `OpenPhotoAI.exe`).

### D5. CI keeps releasing the Tauri GUI

The build job runs `just package gui_tauri` and the release uploads `opai-gui_tauri_*`. The `test-rust` job installs
the GPUI Linux packages (`libxkbcommon-x11-dev libwayland-dev libfontconfig-dev libvulkan-dev`) alongside the Tauri
ones, since `cargo test --workspace` now compiles `gui`. pnpm/Node steps point at `crates/gui_tauri`. Switching the
release to the GPUI-Kit GUI belongs to the change that packages it.

### D6. What `config.yaml` will say

In substance (wording is written at apply time, following the file's existing style):

- **Project**: the GUI is being rewritten from Tauri to GPUI-Kit; raw GPUI only where Kit does not cover a need.
- **Architecture**: `gui` is the GPUI-Kit application; `gui_tauri` is a frozen reference, never edited, deleted at
  parity, and not a front end for the layering rule (D1).
- **GUI rewrite** (new section):
  - Look and feel MUST be identical to `gui_tauri`: layout, spacing, colours, typography, icons, motion, copy.
  - Source order for design: the running `gui_tauri` and its frontend code first; where that leaves the design
    unclear, the project's Claude Design file (the URL already in the stack section) is the authority.
  - The `gui-*` specs remain the behaviour contract. Port behaviour, not mechanism.
  - The workarounds built for the webview boundary are redesigned for shared memory, not ported. Named examples:
    the `opai://` scheme and its re-encoded rendition cache (hand GPUI decoded pixels), operations "named, not
    spelled" with a TypeScript catalogue mirror (pass `opai` types), IPC progress thinning, stopping jobs by string
    name (hold the handle), traceparent stitching and the window-error log bridge, the analytics choice mirrored to a
    file, the hidden-until-the-frontend-commits window, and plugin-based platform reads.
- **Stack**: the frontend line describes GPUI-Kit (`gpui-kit`, which pins GPUI; never depend on GPUI directly) and
  `rust-i18n`; the React/TypeScript stack is described as `gui_tauri`'s, frozen.
- **Rules / operations**: "frontend tasks" mean GPUI views and i18n keys, not Tauri command bindings; apply guidance
  reads `gui_tauri` (as well as the Go app) before reproducing a behaviour, and no longer asks for the pnpm lint,
  typecheck and test scripts. The empty `rules.specs` key, which the CLI warns about on every command, is removed.

## Risks / Trade-offs

- [GPUI-Kit's documented floor is macOS 15 and a Vulkan driver on Linux, which may be higher than the Tauri app's]
  -> recorded in `config.yaml`; packaging change states the supported OS versions.
- [Kit is young (0.x) and pins a GPUI snapshot; upgrades may break the API] -> pin `0.11.0` exactly in this change;
  upgrades are their own changes.
- [Release asset names change to `opai-gui_tauri_*`] -> called out as BREAKING in the proposal; anyone linking to the
  old asset names must update.
- [Both GUIs take `opai`'s single-instance lock, so they cannot run at the same time] -> expected; close one to run
  the other.
- [`cargo test --workspace` gets slower and heavier: two GUI stacks compile] -> accepted until `gui_tauri` is deleted.
- [The Claude Design project might not be reachable by every agent] -> `config.yaml` names it as the authority; an
  agent that cannot open it says so instead of guessing.
