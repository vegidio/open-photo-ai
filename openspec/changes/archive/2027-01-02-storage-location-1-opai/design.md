## Context

See proposal.md for the motivation and the `storage-location` spec for the behaviour. What shapes the approach:

- **Two roots, one parent.** `setup::dependency_root()` resolves `io.vinicius.ai`, and `config::app_dir(name)` resolves
  `io.vinicius.opai`. Both are under `rust-sak`'s platform configuration root. MediaCat hardcodes the first one too.
- **One directory does two jobs.** `Inner::config_dir` is passed to the cache, sessions, model installs, engines and
  `storage`, and also holds the claim. The GUI separately puts its settings there through `opai::app_dir()`.
- **The location is needed very early.** `prepare_library_path` is the first statement of `main`, before logging and
  any thread. On Linux it re-executes the process once, guarded by `OPAI_REEXEC=1`.
- **A GPUI restart inherits the environment.** On Linux the new process would see the guard already set, skip the
  re-execution, and keep the old location's `LD_LIBRARY_PATH`.
- **Windows cannot delete a loaded DLL**, nor the run cache's open database.
- **The claim is per configuration directory.** A custom location can be shared by two users, whose claims are then on
  different directories. Nothing would protect the cache database and models they share.

## Goals / Non-Goals

**Goals:**

- One place that resolves every path, used by all front ends and by `prepare_library_path`.
- Every step of a change leaves a state the next launch can continue from.
- No behaviour change for a user who never chooses a location.

**Non-Goals:**

- Screens, folder pickers, strings and restarting: slices 2 and 3.
- Moving files instead of deleting them.
- Making MediaCat read the location.
- Separate locations for the libraries, the models and the cache.

## Slices

| # | Change | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `storage-location-1-opai` | The location in `opai`: paths, record, check, state, change with deletion, CLI behaviour, and the `rust-sak` free-space probe | none | **current** |
| 2 | `storage-location-2-first-run` | Screen 02a for a new user and for an unavailable location, then 02b/02c; on Linux, the restart that a custom location needs before downloading | 1 | pending |
| 3 | `storage-location-3-settings` | Screens 19a-c: the Location card, the confirmation, the deletion progress and the automatic restart | 1, 2 | pending |

Agreed for the later slices:

- For an unavailable location, slice 2 shows 02a again with the default selected. The old record stays until Continue.
- 02a and 19a-c show the selected parent folder (`D:\`), not a path ending in `OpenPhotoAI`.
- 02a's "You can move these files later" is reworded, since files are deleted and downloaded again.
- 19b also warns that open images and unsaved edits are lost, and that other applications sharing the components will
  download them again. "Change..." is disabled during an export.

## How the work divides

- `opai`: everything.
- `cli`, `perf`: tests only. The new `InitError`'s message is what they print.
- `gui`: nothing. `Failure::of` already maps an unknown `InitError` to a failure that offers Try again, which is right
  for a drive that can be reconnected.

## Decisions

### D1. A `location` module resolves every path

```rust
pub struct Location { /* parent, is_default */ }        // parent(), is_default()
pub enum LocationState { NotChosen, Available(Location), Unavailable { path: Option<PathBuf> } }

pub fn location_state() -> Result<LocationState, LocationError>;
pub fn check_location(parent: &Path) -> Result<Location, LocationError>;
pub fn choose_location(parent: Option<&Path>) -> Result<Location, LocationError>;   // None: the default
pub fn free_space(path: &Path) -> Result<u64, LocationError>;

impl Opai {
    pub fn location(&self) -> &Location;
    pub async fn stored_bytes(&self) -> Result<u64, LocationError>;
    pub async fn change_location(&self, parent: Option<&Path>, on_progress: Option<OnDeleted>)
        -> Result<(), LocationError>;
}
```

Internally, `Dirs { home, data, root }` replaces the single `app_dir`:

| Field | Path | Holds |
|---|---|---|
| `home` | `<default>/io.vinicius.opai` | settings, logs, analytics, claim, `storage-location.json` |
| `data` | `<location>/io.vinicius.opai` | `models/`, `engines/`, `cache/`, `model-usage.json` |
| `root` | `<location>/io.vinicius.ai` | `onnx/`, `cuda/`, `cudnn/`, `tensorrt/` |

`home == data` in the default location. `opai::app_dir()` and `Opai::config_dir()` keep meaning `home`, so the GUI's
settings and the log do not move. The cache, sessions, `storage` and model installs receive `data`.

`model-usage.json` goes with `data` because it describes the models there. This also keeps its path unchanged for
existing users.

*Alternative:* move everything, leaving only a pointer. Rejected: settings and logs would vanish with an unplugged
drive, exactly when a log is needed.

### D2. The record is `storage-location.json` in `home`

```json
{ "location": "D:\\", "pending": [{ "parent": "C:\\Users\\me\\AppData\\Local", "shared_attempted": false }] }
```

- A missing or null `location` is the default, so the record stays right if the home folder moves.
- It is written to a temporary file and renamed.
- Unknown fields are ignored. Malformed content is `Unavailable { path: None }`, never the default: falling back would
  silently download gigabytes to the drive the user avoided.
- It is not in `gui-settings.json`, because that file is the GUI's and the CLI needs the location too.

### D3. "Available" means `io.vinicius.opai` exists there

Choosing a location creates both folders, so a missing one means the drive is absent or the folder was removed.
Checking only the parent is not enough: an unmounted Linux volume often leaves an empty mount point, and installing
there would fill the system drive.

"Never chosen" is no record and no `instance.lock` in `home`. Every release creates that file at initialization and
never removes it, while settings and logs already exist before a first initialization.

### D4. Checking writes a temporary folder

Permission bits do not predict Windows ACLs or read-only mounts, so the check creates a folder in the parent with
`rust-sak`'s `mk_temp_dir` and lets it delete itself. It uses a folder because a standard Windows user may create
folders in `C:\` but not files. Existing application folders are probed the same way. Paths are canonicalized before
being compared.

### D5. The claim covers `home` and then `data`

`Opai::initialize` claims `home`, then resolves the location, then also claims `data` when it is another folder. Both
use `instance::claim`, always in that order, and live as long as the handle. Resolving after the first claim means a
change made by the process that just ended is seen. `choose_location` holds the `home` claim while it writes,
and removes the claim's files if it created them and then failed, so a new user is still "never chosen".

### D6. Changing: reserve, record, delete

```
check new --> reserve every model --> create folders --> write record --> delete old --> clear pending
                    |                                    (new + pending)       |
                 InUse: stop, nothing changed                    killed: next launch finishes
```

- `SessionCache::reserve("")` already expresses "every model": it refuses while anything is in use, releases idle
  sessions, and holds later requests at the door. A run holds no session before its first model, or between finding the
  faces and the chain, so the handle also counts the runs under way, and `reserve_all` refuses while there are any. If the record cannot be written, it is dropped and work continues.
  Once the record is written it is deliberately leaked, so no later request can reinstall into the old folder.
- Queued run-cache writes are settled first, for a bounded time, and the last-use record is closed, so a use recorded
  on its own thread cannot bring the file back.
- Deletion runs on a blocking thread, file by file, for progress. The total is measured first. Links are removed, not
  followed.
- A file that fails is logged and skipped, and its `pending` entry stays.
- Only these are deleted: `io.vinicius.ai`; `models`, `engines`, `cache` and `model-usage.json`; and in a custom location
  the claim files and then the folder itself, if empty.

**Ownership.** The handle keeps its claims, its loaded runtime and its cache store. On macOS and Linux an unlinked file
stays usable while open, and on Windows its deletion fails and becomes pending. Nothing is unloaded in-process, because
the runtime's environment lives as long as the process.

*Alternative:* delete everything at the next launch. Rejected: 19c shows the deletion before the restart, and it would
only move the wait. *Alternative:* delete before recording. Rejected: a crash would leave the record pointing at a
half-deleted location.

### D7. Pending deletions run once the claim is held

`initialize` finishes `pending` after both claims and before the install and `runtime::start`. An entry for the location
in use is dropped. The application's own files are retried at every launch until they are gone. The default location's
`io.vinicius.ai` is tried once, marked by `shared_attempted` *before* the attempt, because MediaCat may have
reinstalled into it since.

### D8. A stale Linux guard is cleared

Before calling `rust-sak`'s `prepare`, `prepare_library_path` compares the first entry of `LD_LIBRARY_PATH` with the
first folder it is about to add. If `OPAI_REEXEC` is set but they differ, the guard was inherited from a process that
used another location, and it is removed so `prepare` re-executes. After that they match, so there is no loop. If the
re-execution fails, startup continues as today.

An unavailable location returns `InitError::LocationUnavailable` before `prepare`, which would otherwise create the
library folders at a missing mount point.

*Alternative:* have the GUI clear the guard when it restarts. Rejected: every way of restarting would have to remember.

### D9. Free space comes from `rust-sak`'s `sysinfo`

`sysinfo::free_space(path)` uses `statvfs` on Linux and the BSDs, `statfs` on macOS and `GetDiskFreeSpaceExW` on Windows, through the `libc` and
`windows` dependencies that feature already has. Both report what this user may use, which respects quotas. Listing
disks and matching mount points would not. `opai` adds the nearest-existing-parent rule. No new crate.

It returns a plain `io::Result`. `SysinfoError` can be matched exhaustively, so a new variant would break consumers
under an unchanged version.

The change is released under the existing version: the `27.1.0` tag moves to the new commit, and `Cargo.toml` keeps
`27.1.0`. The tag is already on GitHub, so this needs a forced tag push. The pins here keep their text, but `Cargo.lock`
records the commit, so it has to be updated to pick the new one up.

## Risks / Trade-offs

- [MediaCat loses its runtime when the user leaves the default location, and may fail if it is running] -> Accepted by
  the user, since leaving it would keep gigabytes on the old drive. Slice 3 says so in the confirmation.
- [If MediaCat holds the DLLs at both attempts on Windows, the shared files stay] -> Logged with the path. Retrying
  forever could delete a fresh install.
- [A custom location on a network drive, where file locks are unreliable] -> The existing, documented limit of the
  claim. Not refused, because a location may work well for a single user.
- [Moving a published tag changes what `27.1.0` means for anyone who already fetched it] -> Chosen by the user. The new
  commit only adds to the old one, and a consumer with a `Cargo.lock` keeps its recorded commit until it updates.
- [A removable drive is unplugged while running] -> Runs fail with I/O errors as for any lost disk. The next launch
  reports the location as unavailable.
- [Files on a drive that was missing when the user chose another location are never deleted] -> Accepted. They are
  reused if the user chooses that location again.

## Validation

- To run here: macOS on Apple silicon, with the CPU and CoreML providers.
- Not tested by this change unless a machine is available: Windows deletion of loaded DLLs, and the Linux re-execution
  with CUDA and TensorRT. Their decisions are pure functions with tests on every platform. Task 5.1 reports which platforms ran.

## Migration Plan

- There is nothing to migrate: no record means the default location, with the same paths as today.
- Rollback: an earlier release ignores the record and uses the default location, downloading again what a custom
  location holds. Nothing is lost.
