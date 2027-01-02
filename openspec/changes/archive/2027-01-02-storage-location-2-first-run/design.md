## Context

See proposal.md for the motivation and the specs for the behaviour. What shapes the approach:

- **`opai` already has** `location_state`, `check_location`, `choose_location` and `free_space` from slice 1. All of them
  block on the disk, and all use the real configuration directory, so GUI tests need a seam in front of them.
- **`Setup` is a phase machine.** `Shell::new` calls `Setup::start`, which spawns `Opai::initialize` at once. The shell
  draws the setup dialog while `Status::shows_dialog()`. Try again calls `start` too.
- **`prepare_library_path` runs first in `main`**, before a choice can be made. For a new user it prepares the default
  location. For an unavailable one it returns an error and prepares nothing.
- **glibc reads `LD_LIBRARY_PATH` at process start.** Windows reads `PATH` at each `LoadLibrary`.
- **The real sizes** come from a Hugging Face listing, which `rust_sak::ai::plan` already makes before an install.

## Goals / Non-Goals

**Goals:**

- One owner of the start-up state: the location screen is a phase of `Setup`, not a dialog beside it.
- Each failure leaves the user on a screen they can act on.
- No extra step, and no visible delay, for a user who has a location.

**Non-Goals:**

- Warning about or refusing a location with little free space. The free space and the download size are both shown.
- Noticing a reconnected drive while the screen is up. The user relaunches, or browses to the folder.
- Correcting the setup dialog's throttling text, which names GitHub although the files are on Hugging Face.

## Slices

| # | Change | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `storage-location-1-opai` | The location in `opai`: paths, record, check, state, change with deletion, CLI behaviour, and the `rust-sak` free-space probe | none | done |
| 2 | `storage-location-2-first-run` | Screen 02a for a new user and for an unavailable location, then 02b/02c; on Linux, the restart that a custom location needs before downloading | 1 | **current** |
| 3 | `storage-location-3-settings` | Screens 19a-c: the Location card, the confirmation, the deletion progress and the automatic restart; and 02a's note about Settings | 1, 2 | pending |

Agreed for slice 3:

- 19a-c show the selected parent folder (`D:\`), not a path ending in `OpenPhotoAI`.
- 19b also warns that open images and unsaved edits are lost, and that other applications sharing the components will
  download them again. "Change..." is disabled during an export.
- It adds 02a's note, in all languages: "You can change this location later in Settings › Storage. The files are then
  downloaded again." The design's "You can move these files later" is wrong, since files are deleted rather than moved.
- It reuses the restart of D5.

## How the work divides

- `opai`: the default location, the download size, and the search path for a chosen location.
- `gui`: the phase, the screen, the seam, the restart and the strings. Restarting is GUI work because the windowing
  framework has to close the window and end the process.
- `cli`, `perf`: nothing. They never ask for a location.

`rust-sak` features used: `ai` (`plan`, `libpath`) and `sysinfo`, both already enabled. There is no gap to fill and no new
crate.

## Decisions

### D1. Three additions to `opai`

```rust
pub fn default_location() -> Result<Location, LocationError>;
pub async fn download_size() -> Result<u64, InitError>;
pub enum LibraryPath { Ready, RestartNeeded }
pub fn follow_library_path(name: &str) -> Result<LibraryPath, InitError>;
```

`download_size` probes the GPU on a blocking thread, builds the same `Plan` as `initialize`, passes it to `ai::plan` with
the default location's root, and adds up the sizes. `ai::plan` only reads. An installed component answers from its marker,
so the total does not depend on what is installed.

*Alternative:* sizes written in the code beside the folder URLs. Rejected: they would go stale at the next version bump.

### D2. `follow_library_path` reports, and does not restart

It resolves the recorded location as `prepare_library_path` does, then:

| Platform | Action | Answer |
|---|---|---|
| macOS | none | `Ready` |
| Windows | `rust-sak`'s `prepare`, which creates the folders and prepends them to `PATH` | `Ready` |
| Linux | compares the first entry of `LD_LIBRARY_PATH` with the location's first folder | `Ready` if equal, or if the folder cannot be on a search path; otherwise `RestartNeeded` |

The Linux comparison is the one `guard_is_stale` makes, so both use one pure function. The restarted process then finds
the inherited guard stale and re-executes under the right path, which slice 1 built (its D8).

`prepare` is `unsafe` because of threads reading the environment. That is a Unix hazard: `std::env::set_var` is
documented as safe on Windows at any time. The Linux branch never calls `prepare`.

The comparison does not ask whether the machine has an NVIDIA card. Without one the restart is unnecessary but takes a
second, happens once, and keeps one rule.

### D3. The location screen is a phase of `Setup`

```
start --> Locating --> available ----------------------> Checking --> Running --> Ready / Failed
             |                                              ^  |
             +--> not chosen / unavailable --> Choosing     |  +--> LocationUnavailable --> Choosing
                                                  |         |
                                              Continue --> choose --> follow path --> initialize
                                                              |            |
                                                         error: stay   RestartNeeded: restart
```

- `Locating` reads `location_state` on a background thread, since a dead network drive can block. Nothing is drawn.
- `Choosing` holds why it is up (new, or missing with its path), the selection, its free space, the message, the download
  size, and whether it is busy. `Status` gains `Choosing`, which shows the dialog.
- After Continue the phase stays `Choosing` and busy while `initialize` runs. The first report of work moves it to
  `Running`, and success to `Ready`. Moving to `Running` at once would show "0 of 0 components installed" while the
  listing loads, and hiding the dialog would show an application that looks usable.
- An `InitError::LocationUnavailable` from any attempt becomes `Choosing` instead of `Failed`. Any other failure is 02c.
- A `location_state` error goes on to `initialize`, which reports the same cause in 02c.

*Alternative:* ask in `main`, before the window. Rejected: no native dialog can show this screen.

### D4. A seam in front of `opai`'s location functions

`setup/location.rs` holds a small trait with the state, default, check, choose, free space, size, search path and restart.
The application installs the real one as a global, and tests install a scripted one, as `images::backend` does. This also
keeps GUI tests away from the developer's real configuration directory. The folder picker stays the existing
`Backend::pick_folder`.

Each call runs off the main thread: the disk calls on GPUI's background executor, the size on the tokio runtime. An answer
for a folder that is no longer selected is dropped.

Debug builds gain two values of `OPAI_GUI_SETUP_SCRIPT`, `location-new` and `location-missing`, which show the screen
without recording anything. The other scripts skip the location step.

### D5. Restarting uses GPUI's `restart`

On Linux it starts a small shell process that waits for this one to end and then runs the executable. Waiting matters,
because both processes would otherwise contend for the instance claim.

It returns nothing, and only logs when the shell cannot be started. So a timer of 5 seconds follows it: if the process is
still running, it initializes anyway and logs a warning.

*Alternative:* replace the process image, as `prepare` does. Rejected: that is only sound before other threads exist, and
would drop the analytics and settings still to be written.

### D6. What the screen is built from

Drawn on `ui::modal` with the setup dialog's card, header and footer, 560px wide, and the existing `Button`. Nothing is
drawn raw that Kit provides. Where the design is silent or changed:

- **The path** is the parent folder: `C:\Users\me\AppData\Local`.
- **Free space** reads "312 GB free", with the drive first on Windows ("C: · 312 GB free"). Whole GB from 10 GB, one
  decimal below that and for TB.
- **The message** replaces the free-space line, in the failure dialog's red. `gui` maps each `LocationError` to a
  translated sentence, and an error it does not know to a general one. The details go to the log.
- **The unavailable case** keeps the layout. English: "Open Photo AI can't find its files" and "They are kept in
  %{path}, which isn't available. Reconnect the drive and open the app again, or choose where to download them again."
- **The note** is left out until slice 3.

No analytics event is added. The set is fixed by `gui-analytics`, and a folder must never be in one.

## Risks / Trade-offs

- [Empty library folders stay in the default location after a new Linux or Windows user picks another one, because
  `prepare_library_path` runs before the choice] -> Accepted. They hold nothing, and not creating them would cost every
  new Linux user a restart.
- [The restart needs `bash` and cannot be tested on macOS] -> The timer covers a missing `bash`. The decision is a pure
  function, tested everywhere, and the flow is tested through the seam.
- [The size request reaches Hugging Face before the user agrees to a download] -> It is a listing with no user data, and
  the same one setup makes moments later.
- [The download size is smaller than the space used once expanded] -> The text says what is downloaded, not what is
  needed.
- [A removable drive gets another letter or mount point] -> Reported as unavailable. The user browses to it, and the
  installed files are reused.

## Validation

- To run here: macOS on Apple silicon, including screenshots against screen 02a.
- Not tested unless a machine is available: the Linux restart, the Windows `PATH` update, and the size on a machine with
  an NVIDIA card. Task 5.2 reports which platforms ran.

## Migration Plan

- Nothing to migrate. Existing users are reported as available and never see the screen.
- Rollback: the previous release follows the recorded location, since slice 1 is in it. An unavailable one shows the
  generic failure again.
