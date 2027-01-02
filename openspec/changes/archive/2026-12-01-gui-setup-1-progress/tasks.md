## 1. Runtime, state and bridge

- [x] 1.1 Add `tokio` (`rt-multi-thread`, `time`) and `async-channel` to `crates/gui/Cargo.toml`, at the versions
      already in `Cargo.lock`, with a comment giving each one's reason (D1, D2). Build the multi-thread runtime in
      `run()`, after the log sink is installed and before `application()`.
      - Store it as the `Runtime` global.
      - Shut it down with `shutdown_background()` in `cx.on_app_quit`.
      - If the runtime fails to build, log it and keep opening the window.

      Verify that `cargo tree -p gui -d` shows no second version of either crate, that `cargo build -p gui`
      succeeds, and that the app launches and quits cleanly.
- [x] 1.2 Add `setup/state.rs` (D3) with the following, all free of GPUI types:
      - `SetupRow` and `RowState` (Installed, Downloading, Extracting, Queued);
      - `Status`;
      - `overall`, `installed_count`, `settled`, `live`, `is_working` and `format_size`.

      Verify with unit tests on synthetic four-row plans:
      - the overall figure is weighted by size;
      - the count includes rows that were already installed;
      - the hand-off: a finished row keeps its reported state while every later row is queued, and becomes
        `Installed` on the report that starts the next row;
      - `settled` marks a finished row `Installed` whatever phase it last reported;
      - `format_size` outputs match `size.ts` for KB, MB and GB.
- [x] 1.3 Add the `Setup` entity and the bridge (D2, D3):
      - `Report::{Plan, Progress}`, with `PlanRow` and `ProgressRow` keyed by `Dependency::as_str()`;
      - `RowState::of(Phase)`, which maps an unknown phase to `Downloading`;
      - the drain loop, which applies a batch and then notifies once;
      - the status transitions: Idle to Running on the first report that is not installed, then Ready, or Failed
        with the message;
      - the guard: `start` does nothing while Running or Ready.

      Verify with GPUI tests that feed `Report`s through a channel:
      - a plan followed by reports that are all already installed leaves the status Idle;
      - the first report that is a download moves it to Running;
      - repeated reports for one component occupy one row;
      - a second `start` while Running begins nothing;
      - a failure is kept and allows a new `start`.
- [x] 1.4 Wire the real initialization (D1, D8):
      - `start` spawns `Opai::initialize(opai::APP_NAME, ..)` on the `Runtime`, with `app: opai::GUI` and the
        `on_plan` and `on_progress` closures sending into the channel. A send error is logged at debug level and
        ignored.
      - The `JoinHandle` is awaited from `cx.spawn`.
      - On success, the `Ready { opai, providers }` global is stored. On failure, it is logged and the status
        becomes Failed.
      - `Shell::new` creates the entity and calls `start` once, so the application starts itself.

      Verify with a launch on macOS on a machine with the runtime already installed: the log shows initialization
      succeeding, no dialog appears at any point, and `Ready` is set (a debug log line on success).
- [x] 1.5 Add the debug-only scripted setup (D7). Under `#[cfg(debug_assertions)]`, `OPAI_GUI_SETUP_SCRIPT` selects
      a fake initializer instead of the real one.
      - `progress`: a four-row plan with the real names and sizes, the runtime already installed, CUDA downloading
        then extracting, the hand-off, cuDNN downloading, and then a hold.
      - `failure`: the same script, which fails during CUDA's download with a transfer-style message.
      - An unknown value is logged and the real initialization runs.

      Verify that a debug build with `OPAI_GUI_SETUP_SCRIPT=progress` plays the script, that `failure` ends with
      the status Failed and the message logged, and that `cargo build -p gui --release` compiles no script code
      (the fake's module is behind the cfg).

## 2. Assets and strings (GUI)

- [x] 2.1 Vendor the setup icons under `crates/gui/assets/icons/` (D6):
      - `download.svg` and `info.svg` at stroke 1.5;
      - `download-row.svg`, `check.svg`, `clock.svg` and `package-open.svg` at 1.75;
      - each copied from `gpui-kit-assets` 0.11 and registered in `AppAssets`.

      Verify by extending the existing asset tests: each new file loads and parses, `list("icons/app/")` includes
      them, and each differs from Kit's file only in `stroke-width`.
- [x] 2.2 Add the screen-02 `setup.*` keys to all 14 `crates/gui/locales/*.yml`, copied from `gui_tauri`'s catalogues
      with `{{x}}` turned into `%{x}` (D6):
      - `title` and `components`;
      - `cached`;
      - `installed_one`/`installed_other` and the plural forms other locales use;
      - the four `state.*` keys;
      - `throttling`, `footer` and `quit`.

      Add a `t_plural` variant that takes extra named arguments, for `%{installed}`. Verify that the
      locale-completeness test passes, and that a unit test renders `setup.installed` as "1 of 3 components
      installed" and "1 of 1 component installed" in `en`, with a plural form taken from another locale's rules
      (`ru`).

## 3. The setup dialog (GUI)

- [x] 3.1 Build the dialog surface (D4). Try Kit's `Dialog` with:
      - `keyboard(false)`, `overlay_closable(false)` and `close_button(false)`;
      - a width of 560px;
      - no padding, the `rounded-xl` radius, the `border`, the `card` background, and the shadow
        `0 24px 60px black/70` over a `black/50` overlay.

      Compare a screenshot of an empty card against `gui_tauri`'s. If Kit's padding, header or motion cannot be
      removed, use the fallback instead: an occluding overlay drawn by `Shell` that holds focus. Record in this
      task which approach was used.

      **Used: the fallback** (`setup/dialog.rs`, drawn last by `Shell`). Decided from Kit 0.11's source, without a
      screenshot of Kit's version. Kit's `Dialog` is opened and closed imperatively (`open_dialog`/`close_dialog`),
      which is an "is open" flag beside the status. It has no fade-and-zoom entrance, and it wraps the body in its
      own scroll area with gaps between slots. Its backdrop is also a window drag region. Known gaps in the
      fallback: the entrance is a 200ms fade with no zoom-in-95 (GPUI cannot scale a div), and there is no
      `tracking-[-0.01em]` on the title (GPUI has no letter spacing). The GPUI tests for Escape, an outside click
      and the switch behind the dialog pass. Screenshot against `gui_tauri`'s real one-row dialog (macOS, Swedish UI): the card width (560pt), radius,
      border, shadow, header, overall row, component row, note and footer line up to within a pixel. Remaining
      differences: `gui_tauri` balances line breaks in the description and the note (`text-pretty`), which GPUI
      cannot do. Both still take two lines, so nothing moves. Our glyphs also render slightly heavier, which is the
      shell's general text rendering and not this dialog's.

      The dialog is shown while the status is Running or Failed. Verify with a GPUI test that Escape and a click
      outside the card leave the status and the dialog unchanged, and that a click on the Autopilot switch behind
      it does not toggle the setting.
- [x] 3.2 Add `ui::Progress` (D5): a `rounded-full` track with a `primary` indicator, where the caller sets the height
      and the track colour. Verify with a GPUI test that the indicator's width is 0, half and the full track at
      values 0, 0.5 and 1.
- [x] 3.3 Draw the regions that do not depend on any one row:
      - the header: a tinted 40px tile with the stroke-1.5 Download icon, the title with `%{app}`, and the two
        sentences in a box held at two lines;
      - the overall row: the count from `t_plural`, the mono percentage, and a `h-1.5` bar;
      - the note: Info and the throttling text in a bordered `background` box;
      - the footer: the `border-t` strip with the footer sentence and a secondary Quit button that calls
        `cx.quit()`.

      Verify on macOS with `OPAI_GUI_SETUP_SCRIPT=progress`, by screenshot against `gui_tauri`'s dialog: spacing,
      sizes, colours and the two-line header. Check that Quit exits the application.
- [x] 3.4 Draw the component rows (D4):
      - the bordered `rounded-lg` list, with one row per plan entry, keyed by name;
      - each row shows the presentation of its `live` state (icon, accent, name colour, tint), the mono name
        truncated, the mono size, and the state in the 104px right-aligned column;
      - a working row has a 14px slot indented 25px, holding an `h-1` track at its bottom.

      Verify on macOS with `OPAI_GUI_SETUP_SCRIPT=progress` across the script:
      - queued, installed, downloading and extracting rows;
      - the hand-off, where one row becomes installed in the same frame the next starts;
      - no row ever has a track unless it is working;
      - working rows are 54px tall and the others 40px.

      Compare by screenshot against `gui_tauri`'s one-row real dialog and its `ComponentRow`/`PRESENTATION`.

## 4. Verification

- [x] 4.1 Do a real first launch on macOS:
      1. Quit the app.
      2. Move the installed ONNX Runtime directory under `opai`'s data directory aside.
      3. Launch a release build.

      Verify that the dialog opens on the first transfer (not before), shows one row going from downloading to
      extracting, and goes away when initialization succeeds. A second launch shows no dialog at any point. Put
      the directory back afterwards, or let the install stand. Record the result in this task.

      **Result (2026-12-01, macOS, Apple M2 Max, release build).** `onnx/1.30.0` was deleted and reinstalled (the
      install was left in place). The dialog opened on the first transfer, the row downloaded from 0 to 100%, and
      it showed Installed while the runtime loaded (5.9s in total). Then it went away. Extracting reaches the GUI
      (`opai::setup` maps `ai::Phase::Extract`), but the 10 MB archive expands in milliseconds and no frame captured
      it. Extracting under a later row is covered by `OPAI_GUI_SETUP_SCRIPT=progress` and the GPUI tests. A second
      launch showed no dialog at any point (initialized in 105ms). Quit, clicked during the scripted setup,
      exited the process within 2s.
- [x] 4.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`,
      and verify that all three pass with no new warnings.
