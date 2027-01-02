## Why

`opai` can keep its large files in a folder the user chooses, but the graphical application never asks. A new user gets
gigabytes on the system drive before seeing any choice, and a user whose drive is unplugged gets a generic failure.

This is **slice 2 of the `storage-location` series**. Slice 1 gave `opai` the location. Slice 3 adds changing it in
Settings (19a-c).

## What Changes

- **Screen 02a, for a new user.** Before anything is downloaded, the application asks where to keep its files. The
  default location is selected, so Continue is enough. Browse… picks another folder, and "Use default location" goes back.
  - A folder that cannot be used is refused on the screen, with the reason. The earlier selection stays.
  - The free space of the selected folder is shown.
- **The same screen for an unavailable location**, with its own title and text. The default is selected, and the old
  record stays until Continue.
- **The real download size.** The design says "about 1.2 GB", but the download is about 9 MB on a Mac, 150-190 MB on a PC
  without an NVIDIA card and 2.5-3 GB with one. The application looks it up, and shows no figure until it is known.
- **Then setup runs as today** (02b, 02c).
  - On Linux, a location the process was not started for needs one automatic restart before downloading.
  - On Windows, the library search path is updated in place.
- **Nobody else sees the screen.** A user who already initialized, from any release or the CLI, starts as before.
- **Left out of the design:** the note about changing the location later in Settings. That setting arrives in slice 3,
  which adds the note with corrected text.
- **Not in this slice:** the Settings card, deleting files, and any change to the CLI.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-setup`: the application starts itself only once it has a location. Adds the location screen, its refusals, the
  unavailable case and the restart.
- `initialization`: the library search path can follow a location chosen while the process runs, and the download size
  can be read before initializing.
- `storage-location`: the default location can be read before one is chosen.

## Impact

- **Crates.**
  - `opai`: three additions, because they concern the location, the install plan and the loader rather than a screen:
    the default location, the download size, and making the search path follow a chosen location.
  - `gui`: the screen, its state, the restart, and strings in all 14 languages.
  - `cli`, `perf`: nothing.
- **`rust-sak`**, with no change needed:
  - `ai::plan` already sizes what a machine needs, without writing to disk.
  - `ai::libpath` already composes the search path and updates `PATH` on Windows.
  - Nothing there restarts a graphical application. GPUI does, and it is already a dependency.
- **New crates:** none. The folder picker is the one the export dialog uses.
- **Network:** the screen asks Hugging Face for the component sizes, the same request an install makes.
- **Task estimate:** 14, within the limit of 15.
