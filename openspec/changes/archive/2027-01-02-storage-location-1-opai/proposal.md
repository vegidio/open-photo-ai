## Why

The runtime libraries, models, compiled engines and run cache take many gigabytes, and they always go to the
platform's configuration directory. A user whose system drive is small cannot put them anywhere else.

This is **slice 1 of the `storage-location` series**. It gives `opai` a location that can be chosen, recorded and
changed. Slice 2 adds the first-run screen (02a), and slice 3 adds the Settings change and restart (19a-c).

## What Changes

- **A storage location.** It is a parent folder. `opai` creates `io.vinicius.ai` and `io.vinicius.opai` inside it, with
  the names and layout they have today.
  - The default is the platform's configuration directory, so nothing moves for anyone who never chooses:
    `~/Library/Application Support/`, `%LOCALAPPDATA%\` or `~/.config/`.
  - The runtime libraries, models, engines, run cache and the models' last-use record follow the location.
  - Settings, logs, analytics and the instance claim stay in the default location's `io.vinicius.opai`, where the
    choice itself is recorded.
- **Checking a location** before it is accepted: a real folder that can be written to, and not inside the folders the
  application is using. Free space can be read for any path.
- **Knowing where things stand at launch**: never chosen, available, or unavailable, such as an unplugged drive. An
  unavailable location fails initialization instead of installing somewhere else.
- **Changing the location** deletes what the old one held, with byte progress, and records the new one.
  - From the default location this includes the `io.vinicius.ai` folder shared with other applications.
  - Files that cannot be deleted while the application runs, such as loaded DLLs on Windows, are deleted at the next
    launch before the runtime is loaded.
- **The Linux library path is re-established** when a restarted process inherits one for another location.
- **The CLI and `perf` follow the recorded location.** They never ask for one.
- **Two users who choose the same folder** are kept from using it at the same time.
- **`rust-sak` gains a free-disk-space probe**, released by moving its existing `27.1.0` tag to the new commit. The
  version does not change. You confirm the push first.
- **Not in this slice:** any GUI screen, any restart, and any automatic move of files between locations.

## Capabilities

### New Capabilities

- `storage-location`: where the large files are kept, how a location is checked, chosen and recorded, what happens when
  it is unavailable, and what changing it deletes.

### Modified Capabilities

- `initialization`: the dependency root is inside the storage location rather than always in the user's configuration
  directory, and the library search path follows it, including in a process that inherited a path for another location.
- `model-install`: models install under the application's folder in the storage location.
- `single-instance`: the claim also covers a storage location outside the configuration directory.
- `cli-enhance`: the command uses the recorded location, and refuses to run when it is unavailable.

## Impact

- **Crates.**
  - `opai`: a new `location` module, a `LocationError`, a new `InitError` variant, and changes to `setup`, `libpath`,
    `instance` and the handle's directories. All the logic is here because every front end installs into the same place.
  - `cli`, `perf`: no logic. They get the behaviour through `Opai::initialize`.
  - `gui`: nothing in this slice. An unavailable location shows in the existing failure dialog until slice 2.
- **`rust-sak`.**
  - `fs`: `list_path` for measuring and `mk_temp_dir` for the write check are reused. `user_config_dir` still gives the
    default.
  - `ai`: already takes any root, so nothing changes.
  - `sysinfo`: reports memory but not disk space. The gap is general-purpose, so it is filled there.
- **New crates:** none.
- **Other applications:** MediaCat shares `io.vinicius.ai` in the default location. Moving away from the default deletes
  it, and MediaCat has to download its runtime again. MediaCat does not look in a custom location.
- **On disk:** a new `storage-location.json` in the default `io.vinicius.opai`.
- **Task estimate:** 14, within the limit of 15.
