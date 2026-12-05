## Context

See proposal.md (Why) for the motivation, and the `model-storage` and `run-cache` delta specs for the required
behaviour. This section covers only what shapes the approach.

- **Where things live on disk.** Everything is under the application's configuration directory (`Opai::config_dir`):
  - `cache/`: the run cache. It is a `rust_sak::memo` disk store (one redb file), and `Memo::path()` returns its
    directory. Expired entries are reclaimed by the sweep `memo` runs when the store opens.
  - `models/<artifact>/`: one folder per installed artifact (`deps/model/paths.rs`). Inside are the selected
    `<artifact>.onnx*` files, `rust-sak`'s `.installed` record and possibly `.staging/` partials. Next to each folder
    is a `models/<artifact>.lock`, which `rust-sak` creates and never removes.
  - `engines/<artifact>/`: what a provider compiled from that artifact. Next to these are `engines/.timing/` (the
    shared TensorRT timing cache) and `engines/.version`.
  - `instance.lock`: the single-instance claim. It is held from `Opai::initialize` for the life of the handle. GUI and
    CLI both initialize under `APP_NAME`, so **at most one process is past initialization**. This claim is what makes
    this process the only writer of every file above.
- **Artifact names map back to models without ambiguity.** An artifact is `{prefix}_{codename}[_suffix]...`. Every
  family prefix is two letters, and no catalogue codename contains `_` (`saopaulo`, `newyork`, `petersburg`). So a
  folder belongs to model `(family, codename)` exactly when its name starts with `"{prefix}_{codename}_"`.
- **How sessions are held** (`sessions/resident.rs`, `sessions/flight.rs`).
  - `SessionCache.entries` maps keys to `Arc<Resident>`. A run's `SessionHandle` holds another `Arc`, so "in use" is
    `Arc::strong_count > 1`.
  - `SessionCache.flights` holds the single-flight install and build of a key.
  - A resident hit goes through `entries`. A miss creates or joins a flight under the `flights` lock, and the install
    runs inside the flight.
  - Idle sessions are swept after 15 minutes, and `release_sessions` clears them all.
- **`rust-sak` at the current pin (26.11.0)**:
  - `memo` has `path`, `cleanup`, `get_bytes`/`set_bytes`.
  - 26.11.1 adds `remove` and `retain`.
  - `cleanup` compacts only when its own pass deleted expired entries (`disk_store.rs`, `sweep`). So
    `retain(|_| false)` followed by `cleanup()` leaves the redb file at full size.
- **Usage today.** Nothing records it. The `Instant` on a resident session is lost when the process ends.

## Goals / Non-Goals

**Goals:**

- Give slice 5 everything its page needs from `opai`, as async methods on `Opai` with no I/O on the caller's thread:
  - the run cache's size and a clear;
  - the installed-model list;
  - delete;
  - the sweep.
- Record last use at the one point every run passes through, so GUI, CLI and `perf` all count without code of their
  own.
- Make delete safe against this process's own runs, with no race between the check and the removal.

**Non-Goals:**

- When the sweep runs, its age, and whether it is on at all. These are GUI preferences and belong to slice 5. `opai`
  never sweeps on its own.
- Any presentation: the Default badge, relative dates ("52 days ago"), confirmation dialogs.
- Removing folders that match no catalogue model, the shared NVIDIA and ONNX Runtime root (`io.vinicius.ai`), or
  `engines/.timing`.
- A size budget for the run cache.
- Coordinating with another process. The single-instance claim already rules one out.

## Decisions

### D1. A `storage` module in `opai`, with async methods on `Opai`

```
opai/src/storage/
  mod.rs        public types; the Opai methods; delete and sweep
  installed.rs  scanning models/ and engines/, grouping artifact folders into catalogue models
  usage.rs      the last-used record (model-usage.json)
  size.rs       bytes on disk under a folder, over rust_sak::fs::list_path
```

The public surface, re-exported from `lib.rs`:

```rust
pub struct CacheUsage { pub mode: CacheMode, pub bytes: Option<u64> }   // bytes: None unless mode is Disk
pub struct InstalledModel {
    pub family: Family, pub codename: &'static str, pub label: &'static str,
    pub bytes: u64, pub last_used: Option<SystemTime>,
}
pub struct Deleted { pub bytes: u64 }
pub struct Swept { pub deleted: Vec<(ModelRef, u64)>, pub skipped: Vec<(ModelRef, Skipped)> }
pub enum Skipped { InUse, Failed(StorageError) }
pub struct ModelRef { pub family: Family, pub codename: &'static str }

impl Opai {
    pub async fn cache_usage(&self) -> CacheUsage;
    pub async fn clear_cache(&self) -> Result<(), StorageError>;
    pub async fn installed_models(&self) -> Result<Vec<InstalledModel>, StorageError>;
    pub async fn delete_model(&self, model: ModelRef) -> Result<Deleted, StorageError>;
    pub async fn sweep_models(&self, max_age: Duration) -> Result<Swept, StorageError>;
}
```

`StorageError` (thiserror, in `error.rs`) has these variants:

- `UnknownModel { family, codename }`: not in the catalogue;
- `NotInstalled`;
- `InUse`;
- `Io { path, source }`;
- `Cache(String)`: `memo`'s error, carried as text, since `MemoError` is not part of the public API;
- `Cancelled`: the async runtime shut down before the work handed to a blocking thread could run. It mirrors
  `SessionError`'s conversion from the crate's `Cancelled`, which `task::spawn_blocking` returns.

Every filesystem walk and the cache clear run on `task::spawn_blocking`. The GUI calls these from its tokio runtime,
and a walk over several GB of models must not park a worker.

*Alternatives considered.*

- A free-standing `opai::storage::*` API that takes a path: it would bypass the claim and the session cache that make
  delete safe.
- Synchronous methods: the GUI would then have to remember to move every call off its executor.

### D2. Grouping: catalogue first, then folder names

`installed_models` reads the entries of `models/` and `engines/`. It skips names starting with `.` and anything that
is not a folder, which drops `*.lock`, `.timing` and `.version`. Each remaining folder is matched against
`"{family.prefix()}_{codename}_"` for every `VariantEntry` in `models::catalogue()`.

- A match adds the folder's size to that model.
- No match leaves the folder unlisted and untouched.
- A model is listed when it has at least one matching folder in either tree.
- The size of a folder is the sum of `metadata.len()` over every file `fs::list_path(dir, recursive, files)` returns.
  This includes `.staging/` partials and the `.installed` record.
- Output order follows the catalogue: families in catalogue order, then variants in their order.

*Why match from the catalogue, not parse the name.* Parsing would mean splitting on `_` and guessing where the
codename ends. Matching from the catalogue gives the label and family for free. A folder for a codename that no longer
exists is left out, as the spec requires.

### D3. The last-used record: one JSON file, written by the single owner, throttled

- **File:** `<config_dir>/model-usage.json`, holding `{"up_kyoto_4x_fp32": 1764672000, ...}` (Unix seconds, per
  artifact).
  - It is at the root of the config directory, not inside `models/`. The installer empties a model's folder of
    anything it did not put there, and keeping the file outside `models/` and `engines/` keeps the scan in D2 free of
    special cases.
  - Per artifact, not per model, so the record does not depend on the grouping. A model's last use is the maximum
    over its artifacts.
- **Owner:** `Usage`, one per `Opai` (shared between `Inner` and `Sessions` by `Arc`).
  - It holds the parsed map behind a `Mutex`, loaded on first use.
  - Writes are atomic: a temp file in the same folder, then `persist` (rename). This is the same pattern
    `gui-settings.json` uses.
  - The claim makes the in-memory map authoritative for the life of the process, so there is no read-modify-write
    race to handle.
- **Lenient read:**
  - a file that is missing or not a JSON object reads as empty;
  - an entry whose value is not a non-negative integer is dropped;
  - a time in the future reads as now.
- **Throttle:** `touch(artifact)` updates the map and schedules a write only when the stored time is more than an
  hour old. Runs that drag a slider re-acquire the same sessions dozens of times a minute, and a day-scale sweep and
  a "N days ago" label don't need finer resolution.
- **Failure:** a read or write error is logged as `warn` with the path, and the run continues.
  - A failed write rolls the stored time back in memory, so the next acquisition tries again rather than waiting out
    the hour.

*Alternatives considered.*

- File mtimes or atimes: atime is unreliable under `noatime`/`relatime`, and mtime changes only on install.
- A marker file inside each model folder: the installer deletes unknown entries there.
- A table in the run cache's `memo`: its entries expire and a clear wipes them.

### D4. Recording use at session acquisition

`Sessions::session` calls `usage.touch(artifact)` when it returns `Ok`. Every run, Autopilot pass and face detection
gets its sessions there (`Backend::acquire` → `Opai::session` → `Sessions::session`), so one call covers all front
ends. A resident hit counts, since it is a use. A failed or stopped acquisition does not. The write itself is handed
to `spawn_blocking` and never awaited by the run.

### D5. The delete gate in `SessionCache`: reserve, release, mark

**Ownership and lifetime.**

- `SessionCache` gains `deleting: Mutex<HashSet<String>>` and a `tokio::sync::Notify`.
- The gate is keyed **by model, not by artifact**. The key is the model's folder prefix `P = "{prefix}_{codename}_"`
  (D2), and an artifact belongs to the model exactly when its name starts with `P`.
  - Keying by an artifact set would let a request for an artifact of the model that is not on disk (another scale or
    precision) pass the gate. It would then start installing beside folders that are being removed.
  - The prefix covers every artifact of the model, on disk or not, with nothing to enumerate.
- A delete of model `M` calls `reserve(P) -> Result<Reservation, InUse>`.
- `reserve` takes the `flights` lock and then the `entries` lock, in that order, everywhere they are both held. While
  holding both, it:
  1. refuses if any flight whose key's artifact starts with `P` is not `spent()`, meaning an install or build is
     running;
  2. refuses if any entry whose artifact starts with `P` has `Arc::strong_count > 1`, meaning a run holds it;
  3. otherwise removes every entry whose artifact starts with `P`, dropping the cache's `Arc`. Each session is now
     unreferenced, so its native resources free here, before any file is touched. That matters on Windows, where an
     open model file cannot be deleted;
  4. inserts `P` into `deleting`.
- `Reservation` is an RAII guard. Its `Drop` removes `P` from `deleting` and calls `notify_waiters`, so the gate opens
  even when the delete fails or panics.
- `get_or_build`, on a resident miss, checks whether the artifact starts with any prefix in `deleting`. It checks
  **while holding the `flights` lock**. If it does:
  1. it registers on the `Notify` before checking, so a reservation that ends in between still wakes it;
  2. it releases the lock and waits;
  3. it serves a session that another waiter rebuilt meanwhile, or otherwise starts again from the top.

  Waiting for a delete is the outcome the spec requires: the model installs again afterwards.

**Why this is atomic.**

- A resident hit before the reservation holds an `Arc`, so step 2 refuses.
- A hit after it finds no entry, because step 3 removed them under the same `entries` lock.
- A flight created before the reservation is not spent, so step 1 refuses.
- A flight requested after it sees `deleting` under the same `flights` lock.

There is no window in which a run can get a session of `M`, or start an install of any of `M`'s artifacts, between
the check and the file removal.

The `declined` set is left alone, since a declined provider for an artifact stays declined until a release.

*Alternatives considered.*

- A process-wide `RwLock` for installs versus deletes: a delete of Kyoto would be refused while Stockholm downloads.
- Refusing while any session of the model is resident: you rejected this, because it reports "in use" for 15 minutes
  after every run.
- Evicting without marking: a run arriving mid-delete would install into a folder being removed.

### D6. Delete and sweep

`delete_model(m)`:

1. Resolve `m` in the catalogue (`UnknownModel` otherwise).
2. Scan with D2. No folders means `NotInstalled`.
3. `reserve`. A refusal is `InUse`.
4. On a blocking thread, **scan the model again under the reservation**, then measure and `remove_dir_all` each of
   `models/<a>/` and `engines/<a>/` found by that second scan.
   - An artifact of `M` can finish installing between step 2 and step 3. The second scan removes it with the rest,
     rather than leaving it on disk with the model still listed.
   - Once the reservation is held, nothing of `M` can appear on disk.
   - If the second scan finds nothing, the result is `NotInstalled`.

   The
   `models/<a>.lock` files stay: they are zero bytes, `rust-sak` documents them as never removed, and the installer
   reuses them.
5. On success, drop `m`'s artifacts from the usage record. On a removal error, return `Io` naming the path and keep
   the usage entries, so a partly deleted model still reports its last use.
6. Drop the reservation.
7. Log at `info` with the model, the artifacts and the bytes freed.

`sweep_models(max_age)`:

1. Scan once.
2. For each listed model with no recorded use, touch all its artifacts with now and write once.
3. For each model whose last use is older than `now - max_age`, run the same steps as `delete_model` from step 3,
   with `InUse` → `Skipped::InUse` and any other error → `Skipped::Failed`, then continue.
4. One `info` summary at the end (deleted, skipped, bytes), and a `warn` per failure.

There is no "once per process" guard. Calling it once is the caller's choice (slice 5 does it after setup), and a
second call is harmless.

### D7. Cache size and clear

- `Store::usage()`:
  - `Disk`: the D2 size helper over `memo.path()`;
  - `Memory` and `None`: `bytes: None`. `memo` exposes no in-memory size, and the spec reports "no disk used" instead.
- `Store::clear()`:
  - `Memo::clear()` on a blocking thread;
  - for mode `None`, `Ok(())`.
- **Queued writes:** `RunCache::put_later` queues encodes on a writer thread. Clear does not wait for that queue. A
  write landing after the clear is an ordinary new entry, as the spec states.

### D8. `rust-sak`: add `Memo::clear`, release 26.12.0, adopt

```rust
/// Removes every entry from every tier and returns the space they held to the filesystem.
/// Returns how many live entries were removed.
pub fn clear(&self) -> Result<usize>
```

- **Memory store:** `invalidate_all`, then run pending tasks so the weighted size drops at once.
- **Disk store:** delete every row of `ENTRIES` in one durable write, then compact under the exclusive lock, unless
  the table was already empty. It shares the `sweeping` flag with `cleanup`, so the two never compact at once.
- **Composite store:** both tiers.
- **Tests in `rust-sak`:**
  - a disk store's file shrinks after `clear`;
  - reads miss afterwards;
  - a reopen serves nothing;
  - a write after `clear` is served;
  - a memory-only store works;
  - `clear` on an empty store does not compact.
- **README:** the method row and a line under "Durability".

*Why `rust-sak`.* It is general-purpose: any `memo` user wants "empty and give the space back". Doing it here would
mean `opai` reaching into the redb file the store holds open. `cleanup` is not changed to compact unconditionally,
since that would make every open of a healthy cache rewrite its whole file, which is exactly what its doc warns
against.

Release:

- bump to 26.12.0 and tag;
- the push is confirmed with you first, since a tag is a release;
- then move `opai`'s pin from 26.11.0 to 26.12.0. This also picks up 26.11.1's `remove`/`retain`, which only add API.

`rust-sak` keeps no changelog file. A release is the version-bump commit and its tag.

**The one edit to `gui_tauri`, accepted as an exception to the freeze.** `cli`, `gui`, `perf` and `gui_tauri` pin
the same `rust-sak` git source, and their tags must move together. Two tags of one git source resolve to two entries
in `Cargo.lock`. `rust-sak`'s `image` module and `opai`'s would then be built against two copies of the `image`
crate, which makes `DynamicImage` two unrelated types.

- So `crates/gui_tauri/Cargo.toml` moves its `rust-sak` tag from 26.11.0 to 26.12.0 along with the others.
- This one-line pin bump is the only edit to `gui_tauri`, and it was approved for this slice.
- It changes no code or behaviour there; the freeze otherwise stands.

### D9. Division of work and dependencies

- **`opai`:** everything above.
- **`gui`:** nothing in this slice. Slice 5 adds the page, the confirmation dialog, the Default badge (from
  `settings::ModelChoices`), the two auto-delete preferences, and the call to `sweep_models` after setup.
- **`cli`:** nothing. It records use through D4 without knowing it.
- **`rust-sak`:**
  - `memo`: the new `clear` (D8) plus the existing `path`;
  - `fs`: `list_path` (D2) and the temp-file write (D3), both existing.
- **New third-party crates:** none. `serde_json` and `tokio` are already dependencies of `opai`.

## Slices

The `gui-settings` series ports the Settings dialog. Screens 17 to 17d already exist in `gui_tauri`. Screen 17e
(Storage) is new.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-settings-1-frame` | The dialog (dismissible modal, nav, scrolling pane, footer); the draft with Save, Cancel and per-page Reset; the page table; General: language select with stored language at startup, analytics switch, background radio tiles, Show logs; the particle field on the canvas and in the tile; `ui::Select`, `ui::RadioGroup`; i18n | `gui-images` series (done) | done |
| 2 | `gui-settings-2-processing` | Performance (17b): processor cards built from the providers setup reported, Auto recommended, an unoffered provider shown as Auto, an unknown one read leniently. Enhancements (17c): per-enhancement default model and precision from the `opai` catalogue, and the Autopilot exclusions in `gui-settings.json`. `ui::Select` separators and size; `ui::RadioGroup` cards | 1 | done |
| 3 | `gui-settings-3-export` | Export (17d): one row per format `opai` publishes a quality range for, each a slider and a typed box with commit-on-blur clamping; per-format record in `gui-settings.json`, read leniently, defaults from `opai` (AVIF 60, HEIC 60, JPEG 90, WEBP 75); `ui::Slider` track colour and focus; `ui::Input` | 1 | done |
| 4 | `storage-1-opai` | In `opai`: run-cache size and clear (with `rust-sak` `Memo::clear`, 26.12.0); installed models grouped by catalogue model (every artifact and its compiled engines) with sizes; a last-used record written by every session acquisition, from GUI or CLI; delete a model, refused while a run holds it or it is installing/building, idle sessions released first; the age-based sweep, skipping models in use and starting the clock for unrecorded ones | none | **current** |
| 5 | `gui-settings-4-storage` | Storage (17e): image cache row with Free cache; models table with Default badge, size, last used and delete, which happen at once with a confirmation; auto-delete switch and days as drafted preferences (default on, 30 days), with the sweep called once after setup; the `gui-settings` delta that makes the pages five and exempts Storage's actions from the draft | 1, 4 | pending |

Outside this series:

- the `gui-analytics` port;
- the ports of the enhancement run, the add menu and the Autopilot analysis;
- the `gui-export` port.

## Validation

Verified on macOS (Apple Silicon) only.

- **Execution providers:** no test runs a real provider.
  - Engine folders are synthetic `engines/<artifact>/` trees, shaped like CoreML's compiled output.
  - The size and grouping logic is the same for every provider, so CoreML, TensorRT and CUDA engine folders are all
    covered by it in the same way.
  - Acquisitions use the fake session builder.
- **Windows and Linux:** untested, built in CI only. The Windows-specific point is D5 step 3: sessions are released
  before any file is removed, because Windows refuses to delete an open file. A remaining handle there would make the
  delete fail as `Io`, not corrupt anything.

**Pure tests:**

- **Grouping (D2):**
  - Kyoto at three artifacts plus an engine gives one entry with the right sum;
  - Osaka's graphs give one entry;
  - an engine-only model is listed;
  - an unknown folder, `*.lock`, `.timing` and `.version` are ignored;
  - an empty config directory gives an empty list;
  - output follows catalogue order.
- **Usage (D3):**
  - a round trip;
  - lenient reads: not an object, a string value, a negative value, a future time;
  - the throttle: two touches within an hour write once, and a touch over an hour later writes;
  - a failed write keeps the run's result and retries on the next touch;
  - the file sits outside `models/`, so a reinstall leaves it alone.
- **Gate (D5)**, with the fake builder `Sessions::serving` already provides:
  - refused while a handle is held;
  - refused while a flight is pending;
  - an idle resident is released and then reserved;
  - a request during a reservation waits and then rebuilds;
  - dropping the reservation wakes waiters, including on an error path.

**Integration tests (temporary config directory, fake builder or test model folder):**

- **delete:**
  - removes both trees and the usage entries, and reports the bytes;
  - `NotInstalled`;
  - `UnknownModel`;
  - `InUse`, after which the files are all still present;
  - an `Io` failure (a read-only folder, on Unix) keeps the usage entries.
- **sweep:**
  - deletes an old model and keeps a recent one;
  - seeds unrecorded models and deletes none of them;
  - skips one in use;
  - continues after one failure.
- **cache:**
  - the size grows after runs;
  - `clear` makes the next identical run compute, and the file size drops to an empty store's size;
  - a run in flight during `clear` completes, and what it writes afterwards is served;
  - memory mode reports `bytes: None` and clears.
- **Real models:** the existing `#[ignore]` tests that run real models are not needed. No inference output is
  asserted, and nothing is stubbed in its place.

## Risks / Trade-offs

- [A delete that partly fails leaves a model half on disk.] → The model's `.installed` record is either gone, so the
  next use reinstalls it and the installer adopts any intact files, or it is still present with its files, so the
  next use is `Current`. The error names the path, and the usage entries are kept.
- [The hourly throttle means "last used" can be an hour stale.] → It only affects the label and day-scale sweep
  decisions. The spec states the bound.
- [A user clock jump backwards makes recent uses look older.] → Future times are clamped to now when read, so a
  forward jump cannot make a model immortal. A backward jump at most delays a deletion by the size of the jump.
- [The sweep can delete a default model, which then downloads again on the next run, possibly over a metered
  connection.] → This was agreed in the series. Slice 5 shows the Default badge so the user can see it.
- [Compacting a large run cache blocks cache readers for the duration.] → It happens only on an explicit Free cache.
  A read that waits is still a read, so no run fails.
- [The `rust-sak` release is on the critical path.] → It comes first in the tasks. Until it lands, `opai` still builds
  against 26.11.0, and only the cache-clear task waits for it.

## Migration Plan

- **No migration step.** The first launch after this release has no `model-usage.json`. The listing reports no
  recorded use, and the first sweep starts the clock (D6), so nothing is deleted.
- **Rollback.** Revert the commit and move the `rust-sak` pin back. An older release ignores `model-usage.json`,
  since nothing reads it.
