## 1. `rust-sak`: `Memo::clear`

- [x] 1.1 In `../rust-sak`, add `Memo::clear() -> Result<usize>` per D8. Each tier:
  - memory: `invalidate_all`, then run pending tasks;
  - disk: delete every `ENTRIES` row in one durable write, then compact under the exclusive lock, sharing the
    `sweeping` flag with `cleanup`, and skipping compaction when nothing was removed;
  - composite: both tiers.

  Add the README method row and a line under "Durability".

  Verify with `cargo test --features memo` in `rust-sak`:
  - a disk store's database file is smaller after `clear` than before;
  - every key misses afterwards, including after a reopen;
  - a write after `clear` is served;
  - a memory-only store clears;
  - `clear` on an empty store returns 0 without compacting.

  Also verify that `cargo clippy` and `cargo fmt --check` pass there.
- [x] 1.2 Release `rust-sak` 26.12.0: bump the version, then commit. `rust-sak` keeps no changelog file; the release
  is the bump commit and its tag.
  - **Ask the user before pushing the commit and the `26.12.0` tag**, since a tag is a release.
  - Verify with `git ls-remote --tags origin` showing `26.12.0`.
- [x] 1.3 Move `opai`'s `rust-sak` pin from `26.11.0` to `26.12.0` in `crates/opai/Cargo.toml`, and in any other crate
  that pins it.
  - That includes the frozen `crates/gui_tauri/Cargo.toml`. The one-line pin bump is the approved exception (D8):
    the four tags must move together, or `Cargo.lock` holds two copies of `rust-sak`.
  - Verify with `cargo build --workspace` and `cargo test -p opai` passing unchanged.

## 2. Measuring and grouping what is on disk

- [x] 2.1 Create the `storage` module (`mod.rs`, `size.rs`) and add `StorageError` to `error.rs` with the D1 variants.
  - `size::bytes_under(dir) -> io::Result<u64>` sums `metadata.len()` over `rust_sak::fs::list_path(dir, recursive,
    files)`, and a missing folder is 0.
  - Verify with pure tests: an empty folder, nested files, a missing folder, and a `.staging` partial counted.
- [x] 2.2 Add `storage/installed.rs` per D2.
  - Read the entries of `models/` and `engines/`, skipping names that start with `.` and anything that is not a
    folder.
  - Match each folder to a catalogue model by `"{prefix}_{codename}_"`, and sum the sizes.
  - Return the models in catalogue order, with the folders each one covers, for the delete to reuse.

  Verify with tests over a temporary config directory:
  - Kyoto at `4x_fp32`, `2x_fp32` and `4x_fp16` plus one engine folder is one entry with the exact byte sum;
  - Osaka's graph folders are one entry;
  - an engine-only model is listed;
  - an unknown folder, `models/<a>.lock`, `engines/.timing` and `engines/.version` are ignored and left in place;
  - an empty directory gives an empty list.

## 3. The last-used record

- [x] 3.1 Add `storage/usage.rs` per D3. `Usage` owns `<config_dir>/model-usage.json`:
  - the map is loaded lazily behind a `Mutex`;
  - the lenient read drops bad entries and clamps future times to now;
  - writes go to a temp file and are then persisted, through `rust_sak::fs`;
  - `touch(artifact)` writes only when the stored time is more than an hour old;
  - a failed write logs a `warn` with the path and rolls the stored time back in memory;
  - `seed`, `forget(artifacts)` and `last_used(artifacts) -> Option<SystemTime>` (the maximum).

  Verify with pure tests:
  - a round trip;
  - not an object, a string value, a negative value, and a future time;
  - two touches within an hour write once, and one over an hour later writes, using an injectable clock;
  - a write into a read-only folder warns and the next touch retries;
  - `forget` drops only the named artifacts.
- [x] 3.2 Share one `Arc<Usage>` between `Opai`'s `Inner` and `Sessions`, and call `usage.touch(artifact)` when
  `Sessions::session` returns `Ok`, resident hits included (D4).
  - The write goes to `task::spawn_blocking` and is never awaited by the run.

  Verify with `Sessions::serving` tests:
  - a successful acquisition records the artifact;
  - a resident hit within the hour does not write again;
  - a failed or stopped acquisition records nothing;
  - an unwritable record still returns the session.
- [x] 3.3 Add `Opai::installed_models()` (blocking walk via `task::spawn_blocking`), combining 2.2 and 3.1 into
  `InstalledModel { family, codename, label, bytes, last_used }`.
  - Re-export the new types from `lib.rs` with doc comments.
  - Verify with an `Opai` test over a temporary config directory: the sizes and the latest last use per model are
    right, and a reinstall that replaces a model folder leaves its last use unchanged.

## 4. Deleting models

- [x] 4.1 Add the D5 gate to `SessionCache`:
  - `deleting: Mutex<HashSet<String>>`, keyed by the model's folder prefix (`up_kyoto_`), and a `Notify`;
  - `reserve(prefix) -> Result<Reservation, InUse>`, taking `flights` then `entries`:
    - it refuses when a flight for an artifact of the model is not spent, or when a run holds a handle;
    - otherwise it removes the model's idle entries and marks the prefix;
  - a `Reservation` whose `Drop` unmarks and calls `notify_waiters`;
  - `get_or_build`, on a resident miss, checks under the `flights` lock whether the artifact starts with a marked
    prefix. If it does, it waits and then retries. This covers artifacts of the model that are not on disk.

  Verify with the fake builder:
  - refused while a handle is held;
  - refused while a build is pending;
  - an idle resident is released, and its session dropped, before `reserve` returns;
  - a request made during a reservation completes only after the reservation drops, with a fresh build;
  - a reservation dropped on an error path still wakes waiters;
  - a reservation of one model does not block another model's request;
  - a request for an artifact of the model that is not on disk waits too.
- [x] 4.2 Add `Opai::delete_model(ModelRef) -> Result<Deleted, StorageError>` per D6:
  - resolve the model, scan, `reserve`;
  - on a blocking thread, re-scan the model under the reservation, then measure and `remove_dir_all` the model and
    engine folders that scan found, leaving the `*.lock` files;
  - `forget` the usage entries only on success;
  - log at `info` with the model, the artifacts and the bytes.

  Verify with integration tests:
  - both trees are gone and the bytes match;
  - `NotInstalled` and `UnknownModel`;
  - `InUse` while a handle is held, with every file still present;
  - a read-only model folder on Unix fails as `Io` naming the path and keeps the usage entries;
  - a later acquisition of the deleted model installs it again through the test model folder;
  - an artifact that appears between the scan and the reservation is deleted with the rest, and a model gone since
    the scan is `NotInstalled`.
- [x] 4.3 Add `Opai::sweep_models(max_age) -> Result<Swept, StorageError>` per D6:
  - seed unrecorded models with now;
  - delete those older than `max_age` through the 4.2 path;
  - map `InUse` → `Skipped::InUse` and other errors → `Skipped::Failed`, and continue;
  - write one `info` summary.

  Verify with integration tests and an injectable clock:
  - a model 45 days old is deleted and one 3 days old is kept, with a 30-day age;
  - a first sweep over unrecorded models deletes none of them and records now for each;
  - a model in use is skipped and intact;
  - one failing model does not stop the next.

## 5. Run cache size and clear

- [x] 5.1 Add `Store::usage()` and `Store::clear()` in `cache.rs`, and `Opai::cache_usage() -> CacheUsage` and
  `Opai::clear_cache()` per D7, on blocking threads. In `Disk` mode the bytes are measured over `memo.path()`; they
  are `None` in `Memory` and `None` modes.

  Verify with tests:
  - the size grows after `put`s;
  - after `clear` a stored key misses, and the measured size is below the size before;
  - a `put_later` queued before `clear` and landing after it is served;
  - memory mode reports `bytes: None` and a cleared key misses;
  - mode `None` clears as a no-op.

## 6. Public API and checks

- [x] 6.1 Extend `crates/opai/tests/public_api.rs` with the new methods and types (`CacheUsage`, `InstalledModel`,
  `ModelRef`, `Deleted`, `Swept`, `Skipped`, `StorageError`).
  - Name the module and its record in the `single-instance` comment in `instance.rs` that lists what the claim
    protects.
  - Verify with `cargo test -p opai --test public_api`.
- [x] 6.2 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`,
  and fix anything they report.
  - Verify that all three pass, and that `openspec validate storage-1-opai` passes.
