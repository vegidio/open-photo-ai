## Why

The Settings dialog's fifth page, Storage (screen 17e), shows how much disk the application uses and lets the user get
it back. It is new: `gui_tauri` has no equivalent. `opai` has none of what the page needs.

- **The run cache has no size and no clear.** It can grow to several gigabytes in one session, and today the only way
  to reclaim that space is to wait a day for entries to expire.
- **Models are installed per artifact, and nothing groups them.** One model, such as Kyoto, is installed as
  `models/up_kyoto_4x_fp32`, `models/up_kyoto_2x_fp16` and others, plus `engines/<artifact>` for each. Nothing adds
  these up into one model or reports its size.
- **Nothing records when a model was last used.** The only record is the in-memory `Instant` of a resident session,
  which is lost when the process ends. File access times are not reliable either: `noatime` and `relatime` mounts
  don't update them.
- **No model can be deleted, and nothing deletes unused models.**

All of this logic is shared. The CLI uses the same `models/` folder, so if only the GUI recorded "last used", an
auto-delete would remove a model the CLI runs every day. It therefore belongs in `opai`.

This is **slice 4 of the `gui-settings` series** (`storage-1-opai`). Slice 5 (`gui-settings-4-storage`) builds the
page on top of it.

## What Changes

- **Run cache size and clear.**
  - `Opai` reports how many bytes the run cache holds on disk, beside the cache mode it already reports.
  - `Opai` can empty the run cache on request, and the disk space comes back right away.
  - A run in progress still finishes. A result it stores after the clear stays in the cache.
- **Installed models, one entry per model.**
  - `Opai` lists the installed models. Each entry covers one model of the catalogue (a family and a codename, such as
    Upscale/Kyoto), not one artifact.
  - An entry includes every installed artifact of that model, at every scale and precision and for every graph, plus
    what each execution provider compiled from them.
  - Each entry reports the model's total size on disk and when it was last used.
  - A folder that matches no model in the catalogue is not listed and is left alone.
- **A last-used record, written by every run.**
  - Each successful session acquisition records the time against its artifact, whether the GUI or the CLI ran it.
    This covers enhancements, Autopilot analysis and face detection.
  - The record is kept in one file in the application's directory. The single-instance claim makes this process its
    only writer.
  - Writes are limited to one per artifact per hour.
  - A write that fails never fails the run.
  - A model's last use is the latest among its artifacts.
- **Delete a model.**
  - `Opai` deletes every artifact folder and compiled-engine folder of one model, and that model's usage entries. It
    reports how many bytes were freed.
  - **Refused while the model is in use**: a run holds one of its sessions, or one of its artifacts is being installed
    or built.
  - A session that is resident but idle is released first, and the delete then goes ahead.
  - A request for the model that arrives during the delete waits for it to finish, then installs the model again.
- **The auto-delete sweep.**
  - `Opai` deletes every installed model not used within a maximum age the caller gives. It skips models in use and
    reports what it deleted and what it skipped.
  - A model with no usage record gets one dated now, so the first launch after this release deletes nothing.
  - Default models are not protected. A deleted model downloads again the next time it is used.
  - `opai` does not decide when the sweep runs or what the age is. Slice 5's GUI calls it once after setup, with the
    user's setting. The CLI never calls it.
- **`rust-sak` gains `Memo::clear`**, which removes every entry and compacts the store so its disk space is returned.
  `memo` has `retain` and `cleanup` today, but `cleanup` compacts only when it found expired entries to remove. After
  a `retain` that removed everything, the database file therefore stays its full size.
  - Released as `rust-sak` 26.12.0 and adopted here, moving the pin from 26.11.0.
  - The push to `rust-sak` is confirmed with you first.
- **Not in this slice:**
  - the Storage page, the Default badge, the confirmation dialog and the auto-delete preferences, which are slice 5;
  - the `gui-settings` delta that makes the pages five;
  - a size budget for the run cache. The `run-cache` spec still states that none exists.

## Capabilities

### New Capabilities

- `model-storage`: the models installed on disk, grouped by catalogue model, with their size and last use; the
  last-used record and who writes it; deleting a model and what refuses it; and the age-based sweep.

### Modified Capabilities

- `run-cache`: adds a requirement that the cache's disk size can be read and that the cache can be emptied on
  request, with its space returned. The existing requirements, including "Nothing SHALL bound the store by size", are
  unchanged.

## Impact

- **Crates.**
  - `opai` only. It gets a new `storage` module, a usage-recording hook in `sessions/`, a delete gate in the session
    cache, a new `StorageError`, and public methods and types on `Opai`.
  - `gui` and `cli` don't change. The CLI records last use through `opai` without any code of its own.
  - `gui_tauri` is untouched.
- **`rust-sak`.**
  - `memo`: a new `Memo::clear`. This is new work in `../rust-sak`, released as 26.12.0.
  - `fs`: `list_path` is reused to measure folder sizes. Nothing is added to `fs`.
  - `ai`: nothing. Its per-folder install lock does not need to be taken for a delete. Only one process can be past
    initialization at a time, and a delete is refused while this process is installing that model.
- **New crates:** none.
- **On disk:** a new `model-usage.json` in the application's configuration directory, next to `instance.lock`.
- **Task estimate:** 14, within the limit of 15.
