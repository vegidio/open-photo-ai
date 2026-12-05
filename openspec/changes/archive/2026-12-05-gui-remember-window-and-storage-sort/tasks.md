## 1. Storage page order

- [x] 1.1 Add the stable newest-first ordering of `ModelEntry`s to `settings/storage/format.rs` (`Some` before `None`; newer `Some` first; ties and `None`s keep the input order, see design D4). Verify with unit tests covering today/yesterday/older, all-`None`, a mix, and equal timestamps.
- [x] 1.2 Apply the ordering where `settings/storage/mod.rs` builds `Measure::Ready` (every measure, including the one after a delete), and update the doc comment. Verify with a `gui` test that sets up three entries out of order, then checks the drawn rows' order before and after a delete.

## 2. Stored preference and placement record

- [x] 2.1 Add `remember_window: bool` to `Settings`: default `true`, lenient read like `analytics`. Make the General page reset in `settings/pages.rs` restore it. Verify with tests: a missing field reads as on, a non-boolean reads as on, it round-trips, and `resetting_general_restores_its_defaults_and_nothing_else` covers it.
- [x] 2.2 Add `window: Option<WindowPlacement>` (integer logical x, y, width, height and `maximized`) to `Stored`, beside `Settings`: written only while `Some`, malformed read as `None` with a warning (design D1). Verify with tests: round-trip; a file without it loads unchanged; a malformed record leaves the other fields intact; a Settings save does not touch it.

## 3. Window placement

- [x] 3.1 Write the pure `opening_bounds(remember, saved, displays, min)` (design D3). Verify with unit tests: off returns centred; no record returns centred; a record on a display gives `Windowed`; maximised gives `Maximized`; below-min size is raised to min; a record overlapping no display by 48x48 returns centred; a record on a secondary display is kept.
- [x] 3.2 Record placement: observe the window's bounds in the shell, map `Windowed`/`Maximized`/`Fullscreen` to a pending `WindowPlacement` (design D2), and commit it in the settings quit hook before the flush. Verify with a `gui` test that resizes a test window, quits, and reads the stored record, and one that a fullscreen state records its restore bounds unmaximised.
- [x] 3.3 Open the window in `lib.rs` with `opening_bounds(settings.remember_window, stored window, cx.displays() bounds, WINDOW_SIZE)`, falling back to today's centred bounds. Verify `cargo build -p gui` and, on macOS, that a fresh config opens centred at 1280x720 as before.

## 4. General page row

- [x] 4.1 Add the "Remember window size and position" row to `settings/general.rs` between Language and Analytics, built like `analytics_row` (`settings-remember-window` selector, draft edit only). Verify with a `gui` test that clicking the switch flips the draft and leaves the stored settings unchanged until Save.
- [x] 4.2 Add `settings.app.window.title` ("Remember window size and position") and `settings.app.window.description` ("Reopen the app where it was, at the size it was, when you last closed it.") to all fourteen `crates/gui/locales/*.yml`, translated. Verify that the locale-completeness test passes and that the keys are present in every file.

## 5. Verification

- [x] 5.1 Run `cargo fmt --all`, `cargo clippy -p gui --all-targets -- -D warnings` and `cargo test -p gui`. All three pass with no new warnings.
- [x] 5.2 On macOS, run `crates/gui` and check each case:
  - move and resize, quit, relaunch: the window comes back where it was;
  - maximise, quit, relaunch: it comes back maximised;
  - fullscreen, quit, relaunch: it comes back as a normal window at its pre-fullscreen bounds;
  - switch the setting off, save, move, quit, relaunch: it opens centred at the minimum;
  - switch it back on, save, relaunch: it comes back at the last quit placement;
  - Storage page: the most recently used model is at the top and never-used models are at the bottom.
- [x] 5.3 Screenshot the General page in `crates/gui`. Quit it, then run `gui_tauri` and screenshot its General page; never run the two at once. Compare every row except the new one side by side, and compare the new row against design screen 17.
