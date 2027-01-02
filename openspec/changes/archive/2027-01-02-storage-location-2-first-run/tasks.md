## 1. `opai`: what the screen needs

- [x] 1.1 Add `default_location()` (D1). Verify with tests that it answers with no record, with a custom record and with an
  unavailable one, and that it creates nothing.
- [x] 1.2 Add `download_size()` (D1), sharing the plan that `initialize` builds, with the GPU probe's answer and the sizing
  passed in so that tests need no network. Verify with tests: the total covers every selected component, installed ones
  included; a listing failure is an error and not zero; and nothing is created or claimed. Then run it once for real on
  macOS and check the result against the published archive (about 9 MB).
- [x] 1.3 Add `LibraryPath` and `follow_library_path()` (D2), sharing one pure comparison with `guard_is_stale`. Verify the
  comparison on every platform: this location's path, another's, none, and a folder that no search path can hold. Verify
  that macOS answers `Ready` and creates nothing. Extend `crates/opai/tests/public_api.rs` with the three additions.

## 2. `gui`: the start-up state

- [x] 2.1 Add `setup/location.rs` with the seam, its real implementation and a scripted one for tests (D4), installed in
  `lib.rs` and in the tests' set-up. Verify that the existing `gui` suite passes and no test reads the real
  configuration directory.
- [x] 2.2 Add the `Locating` and `Choosing` phases and `Status::Choosing` (D3). Verify with tests: an available location
  initializes without a dialog; a new user and an unavailable location reach `Choosing` with nothing begun; a failed state
  read goes on to initialize; and `LocationUnavailable` from an attempt or a retry reaches `Choosing`.
- [x] 2.3 Add selecting: picking, checking, going back to the default, free space and the download size. Verify with tests:
  a refused folder keeps the earlier selection and sets the message; a cancelled picker changes nothing; a late answer for
  another folder is dropped; and a missing size is not an error.
- [x] 2.4 Add Continue: record, follow the search path, then initialize, staying busy until the first work or ready.
  Verify with tests: a failed record keeps the screen usable with its message; a second Continue while busy does nothing;
  the first transfer moves to `Running`; and a folder with everything installed goes straight to `Ready`.
- [x] 2.5 Add the restart and its 5-second fallback (D5). Verify with tests through the seam: `RestartNeeded` restarts once
  and begins no install, `Ready` never restarts, and a restart that does not happen goes on to initialize.

## 3. `gui`: the screen

- [x] 3.1 Add the strings for both cases, the messages and the free space to all 14 files in `crates/gui/locales`, with and
  without the size. Verify with a test, like the existing ones in `i18n.rs`, that every key is in every language with its
  placeholders.
- [x] 3.2 Draw screen 02a on the setup dialog's card, header and footer (D6), with the free-space format. Verify with tests:
  the default mark and "Use default location" are never both shown; Escape and a click outside leave it up; the controls
  are unavailable while busy; a long path is cut with an ellipsis; and the format's boundaries.
- [x] 3.3 Add the `location-new` and `location-missing` debug scripts (D4), and document them in `script.rs`. Verify that
  running each shows its screen and that Continue records nothing.

## 4. Checking it on screen

- [x] 4.1 Run the application with each script and compare screenshots with screen 02a of the Claude Design artifact, in
  English and in the longest translation. Check the default, a custom folder, a refused folder and the unavailable case.
  Verify that the only differences are those listed in D6.

## 5. Checks

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and
  `openspec validate storage-location-2-first-run --strict`, and fix what they report.
- [x] 5.2 On macOS, run the real first launch end to end with a temporary home folder, so the user's own files are not
  touched: continue with a custom folder, relaunch, then rename that folder and relaunch. Verify that the components are
  in the custom folder, that the second launch does not ask, and that the third shows the unavailable case. Record here
  which platforms ran.
  - Ran on macOS (Apple silicon) only, with a temporary home folder: the components went to the custom folder, the second
    launch did not ask, the third named the missing folder and kept the record, and putting the folder back initialized
    there again.
  - Not run, for want of a machine: the Linux restart, the Windows `PATH` update, and the size with an NVIDIA card.
