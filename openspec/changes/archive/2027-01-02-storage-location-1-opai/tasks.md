## 1. `rust-sak`: free disk space

- [x] 1.1 In `../rust-sak`, add `sysinfo::free_space(path) -> io::Result<u64>` per D9, with a README row. Verify with
  `cargo test --features sysinfo`: an existing folder reports more than zero, and a missing path is an error. Verify
  that `cargo clippy` and `cargo fmt --check` pass there.
- [x] 1.2 Commit the change and move the annotated `27.1.0` tag to it, leaving the version at `27.1.0`. **Ask the user
  before pushing the commit and force-pushing the tag**, since the tag is already published. Verify that
  `git ls-remote --tags origin '27.1.0^{}'` shows the new commit.
- [x] 1.3 Pick up the moved tag with `cargo update -p rust-sak`. The pins in `opai`, `gui`, `cli` and `perf` stay at
  `27.1.0`. Verify that `Cargo.lock` holds one `rust-sak`, at the new commit, and that `cargo test --workspace` passes.

## 2. Resolving the location

- [x] 2.1 Add `opai/src/location/` with `Location`, `Dirs` and the record (D1, D2), and `LocationError` in `error.rs`.
  Verify with tests over temporary folders: a round trip; missing, null and malformed records; unknown fields ignored;
  and a failed write leaving the earlier record.
- [x] 2.2 Replace the single `app_dir` in `Inner`, `setup`, `Sessions`, `cache`, `storage` and model installs with `home`
  and `data`, and take the dependency root from `Dirs` (D1). Verify that the existing suites pass, that default paths
  are unchanged, and that with a separate `data` nothing but the claim is written in `home`.
- [x] 2.3 Add `location_state()` (D3). Verify the spec's four state scenarios plus a malformed record, and that reading
  the state creates nothing.
- [x] 2.4 Add `check_location()` and `free_space()` (D4, D9). Verify a case for each refusal in the spec, a symbolic link
  to the current location, a read-only folder on Unix, free space for a path that does not exist yet, and that the
  folder's listing is identical afterwards.

## 3. Using the location at startup

- [x] 3.1 Make `Opai::initialize` claim `home`, resolve the location, and claim a separate `data` (D5). Add
  `InitError::LocationUnavailable`, whose message names the path and both remedies. Verify that an unavailable location
  downloads and creates nothing, that it succeeds once the folder is back, and that two different homes sharing one
  `data` refuse the second as `AlreadyRunning`.
- [x] 3.2 Add `choose_location()`, holding the `home` claim while it writes. Verify that the choice is used by the next
  initialization, that choosing the default records no path, that it is refused while another process holds the claim,
  and that a runtime already in the folder is not downloaded again.
- [x] 3.3 Make `prepare_library_path` use the location and clear a stale guard (D8), with the guard decision as a pure
  function. Verify it on every platform: guard unset, matching path, another location's path, and no path. Extend
  `tests/prepare_library_path.rs` to check that an unavailable location creates nothing.

## 4. Changing the location

- [x] 4.1 Add the deletion walk over one old location (D6), with measuring, byte progress and a list of what was left.
  Verify that a neighbouring folder and the settings, logs and claim in `home` survive; that a link's target survives;
  that progress ends at the total; that one file that cannot be deleted does not stop the rest; and that an emptied
  custom `io.vinicius.opai` is removed.
- [x] 4.2 Add `Opai::location()`, `stored_bytes()` and `change_location()` (D6). Verify that it is refused with nothing
  changed while a session is held or being built, and after a failed check; that the record names the new location
  before the first deletion; and that a later session request does not install into the old folder.
- [x] 4.3 Finish pending deletions in `initialize` (D7). Verify that a deletion stopped part-way is finished before the
  runtime loads; that the shared folder is attempted once and a later install in it survives; that the application's
  own files are retried; and that an entry for the location in use is dropped.

## 5. Front ends and checks

- [x] 5.1 Extend `crates/opai/tests/public_api.rs` with the new API, and add a `cli` test that the unavailable-location
  error names the path and both remedies. Verify with `cargo test -p opai --test public_api` and the `cli` suite. Then
  run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and
  `openspec validate storage-location-1-opai --strict`, and fix what they report.
  - Platforms: run on macOS (Apple silicon) only. Not run: Windows, including the deletion of loaded DLLs, and Linux,
    including the re-execution with CUDA and TensorRT. Their decisions are covered by pure-function tests.
