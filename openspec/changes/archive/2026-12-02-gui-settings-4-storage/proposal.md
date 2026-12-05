## Why

`opai` can now report and reclaim the disk the application uses (`storage-1-opai`): the run cache's size and a clear,
the installed models one entry per catalogue model with their size and last use, deleting one model, and sweeping the
unused ones. Nothing in the GUI calls any of it, so a user still cannot see that the models take several GB, cannot get
any of that space back, and no model is ever deleted for going unused.

This is **slice 5, the last of the `gui-settings` series**. It adds the Storage page (screen 17e) and the delete
confirmation (screen 17f), which are new: `gui_tauri` has neither. It also adds the two auto-delete preferences and the
sweep that reads them once after setup.

## What Changes

- **A fifth page in the page table**, after Export: Storage, with the Lucide `hard-drive` icon, its title and its
  description ("Disk space used by downloaded models and by the image cache.").
- **The image cache card.**
  - "Image cache" with its size on disk, and the line "Previews and intermediate results of opened images. Models are
    not affected."
  - A **Free cache** button empties the run cache **at once, without a confirmation**. The cache rebuilds itself on the
    next run, so nothing is lost that cannot come back.
  - After a successful free, the size is measured again and the button reads "Cache is empty", disabled, until the
    dialog is next opened.
  - A cache kept in memory (the disk store could not be opened) has no size on disk: the size reads as a dash, and Free
    cache still empties it.
- **The models card.**
  - Header: "Models" with the total size and the count ("4.2 GB · 11 downloaded"), and the line "Deleted models
    download again the next time they are used."
  - **The auto-delete row**: "Delete models not used for [ 30 ] days" and a switch.
    - The number box commits the way the Export boxes do: on Enter or blur, rounded and brought into 1 to 365. Empty
      or non-numeric text goes back to the value it held.
    - The box and its label are dimmed and disabled while the switch is off.
  - **The table**: Model, Enhancement, Size, Last used, and a trash button per row, in catalogue order, scrolling
    inside the card.
    - **Default badge** on the model each enhancement starts with, resolved from the draft's choices on the
      Enhancements page. The face-detection model (New York) has no badge, since it is not a choice.
    - **Last used**: "Today", "Yesterday" or "N days ago". A model with no recorded use shows a dash.
    - **Amber when the sweep would take it**: while auto-delete is on, a last use older than the box's number of days
      is drawn amber, so the user sees what the next launch will delete.
- **Deleting a model asks first (screen 17f).**
  - The trash button opens a 440px alert dialog over the Settings dialog: "Delete Kyoto?", "The model is removed from
    this computer, freeing 684 MB. It downloads again the next time an enhancement uses it.", a summary strip (name,
    Default badge, enhancement, size, "Used 3 days ago"), and Cancel / **Delete model** (destructive).
  - The row being asked about is tinted red while the dialog is up.
  - For a default model, an amber line adds: "This is the default Upscale model, so adding Upscale will download it
    again before it runs."
  - Cancel and Escape close only the confirmation. The Settings dialog stays open with its draft.
  - **Delete model acts at once.** The model is deleted and the table is read again.
  - If a run is using the model, the delete is refused: an error notice says so, and the row stays.
- **Storage's actions are not drafts.** Free cache and Delete model change the disk the moment they are confirmed.
  Cancel cannot undo them. Only the two auto-delete preferences are drafts, saved by Save and restored by Cancel.
- **Stored preferences.** `gui-settings.json` gains `auto_delete` (default `true`) and `auto_delete_days` (default
  `30`, range 1 to 365). Both are read leniently: a value of the wrong type or out of range reads as its default and
  costs the file nothing else. **Reset to defaults** on Storage puts back exactly these two, in the draft.
- **The sweep, once per launch.** When setup succeeds, if the saved `auto_delete` is on, the GUI asks `opai` to delete
  every model unused for longer than `auto_delete_days`. The sweep runs in the background, shows nothing, and logs
  what it deleted and skipped. A change saved in Settings applies from the next launch.
- **Control extension.** `ui::Input` gains a disabled state.
- **Not in this slice:**
  - a size budget for the run cache;
  - the `settings_*` analytics events. As in slices 1 to 3, the new keys are named in the Save comment for the
    `gui-analytics` port.

## Capabilities

### New Capabilities

None. `model-storage` and `run-cache` already hold the behaviour `opai` provides. This slice only calls it.

### Modified Capabilities

- `gui-settings`:
  - **modified** "The settings surface is divided into pages" from four pages to five;
  - **modified** "A setting is a draft until it is saved", to exempt the Storage page's actions, which act on disk
    and cannot be undone by cancelling;
  - **modified** "A page's settings can be reset to their defaults", adding the auto-delete defaults;
  - **added** requirements for the image cache row, the installed-models table with its confirmed delete, and the
    auto-delete preference with the sweep after setup.

## Impact

**Crates: `gui` only.** `opai`, `cli` and `gui_tauri` are untouched.

- Everything that touches disk, measures sizes, records last use, guards a delete against runs or decides what is old
  enough is already in `opai` (`Opai::cache_usage`, `clear_cache`, `installed_models`, `delete_model`,
  `sweep_models`). The CLI records last use through `opai` without any code of its own.
- What `gui` adds is presentation and GUI preferences:
  - the page and the confirmation dialog;
  - formatting sizes and relative dates;
  - the amber hint;
  - the two preferences and the choice to sweep once after setup.

  The CLI never sweeps, and stores no preferences, so none of this is shared logic.

**`rust-sak`:** nothing needed. `storage-1-opai` already added `Memo::clear` (26.12.0), which `opai` uses. The
settings file already writes through `rust-sak::fs`. Formatting a byte count for a label is presentation, not
infrastructure.

**Kit:**

- The page is built from the same pieces as slices 1 to 3: `settings::rows`, `ui::Switch`, `ui::Input`, `ui::Button`
  and Kit's base `Scrollbar`.
- The confirmation is drawn on `ui::modal` (Kit's base `Dialog`, controlled), stacked above the Settings dialog.
- No raw GPUI is planned.

**New dependencies:** none.

**i18n:** new strings, written in English from the design and translated into all fourteen `gui` locales, since
`gui_tauri` has no Storage page to copy from:

- `settings.pages.storage.*`;
- `settings.storage.*`: cache, models, auto-delete, the columns, Default, the relative dates as plurals, and the
  notices;
- `dialogs.deleteModel.*`.

**Assets:** Lucide `hard-drive` and `trash-2`, added to `assets/icons`.

**Estimated size:** 14 tasks.
