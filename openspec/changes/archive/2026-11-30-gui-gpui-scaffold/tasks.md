## 1. Rename the Tauri GUI

- [x] 1.1 `git mv crates/gui crates/gui_tauri`; set package `gui_tauri`, lib `gui_tauri_lib` (and its use in `src/main.rs`), binary `OpenPhotoAITauri` and `mainBinaryName` in `tauri.conf.json` (design D2); verify `git status` shows renames, not deletes and adds
- [x] 1.2 Update the path references inside `gui_tauri` (`build.rs` message, `serve.rs` test comment, `capabilities/default.json` description, `tsconfig.json` and `vite.config.ts` comments, and the comments in `frontend/` that name `crates/gui/` paths); verify `git grep -n 'crates/gui/' crates/gui_tauri` returns nothing
- [x] 1.3 Replace `crates/gui` with `crates/gui_tauri` in the workspace members and the version comment in the root `Cargo.toml`; verify `cargo metadata --no-deps` lists `gui_tauri`

## 2. Scaffold the GPUI-Kit GUI

- [x] 2.1 Create `crates/gui/Cargo.toml` (package `gui`, lib `gui_lib`, bin `OpenPhotoAI`, workspace lints, `gpui-kit = "=0.11.0"`, `opai` by path) and add it to the workspace; verify `cargo tree -p gui -i gpui-pre` shows a single `gpui-pre 0.3.14`
- [x] 2.2 Write `src/main.rs` calling `opai::prepare_library_path` as its first statement with the same SAFETY contract as `gui_tauri`, then `gui_lib::run`; verify `cargo build -p gui` succeeds
- [x] 2.3 Write `src/lib.rs` and `src/app.rs`: Kit `init`, assets, one window titled "Open Photo AI" at 1280x720 default and minimum, showing the app name and `opai`'s version (design D3); verify `cargo run -p gui` opens the window on macOS
- [x] 2.4 Write `src/theme.rs` applying the scaffold's colour tokens from `gui_tauri/frontend/style.css` on Kit's dark theme; verify the window background is `#09090b` and the text `#fafafa`

## 3. Justfile

- [x] 3.1 Accept `gui | gui_tauri | cli` targets; `run gui` runs `cargo run -p gui`, `run gui_tauri` runs `pnpm tauri dev` in `crates/gui_tauri`; point `_pnpm`, `clean` and `test` at `crates/gui_tauri`; verify `just run gui` and `just run gui_tauri` both open their windows
- [x] 3.2 `build gui` builds and stages the bare release binary as `build/OpenPhotoAI[.exe]`; `build`/`package gui_tauri` stage and package as `OpenPhotoAITauri.*` / `opai-gui_tauri_<os>_<arch>.*`; `package gui` fails with a clear message (design D4); verify `just build gui`, `just package gui_tauri` and the failing `just package gui` on macOS

## 4. Project context, CI and docs

- [x] 4.1 Rewrite `openspec/config.yaml` as design D6 describes and remove the empty `rules.specs` key; verify `openspec list` runs without the rules warning
- [x] 4.2 Update `.github/workflows/build.yml`: pnpm/Node paths to `crates/gui_tauri`, GPUI Linux packages in `test-rust`, build job packages `gui_tauri`, release globs `opai-gui_tauri_*` (design D5); verify with `actionlint` if available, otherwise by review of every changed line
- [x] 4.3 Update `.gitignore`, `CONTRIBUTING.md`, the project `CLAUDE.md` (locale rule and frontend section describe which GUI they apply to) and the comments at `crates/opai/src/image/mod.rs:50` and `crates/opai/src/models/catalogue.rs:797`; verify `git grep -n 'crates/gui/'` only returns references meant for the new crate

## 5. Verification

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets` and `just test`; verify all pass with no new warnings
