## Why

The metadata choices (keep or remove all, and remove the location) were added to the export dialog, where they have to
be checked on each export. They are a standing privacy preference, not a per-batch decision, and the design places them
on the Settings dialog's Export page (screen 18d).

## What Changes

- The Settings dialog's Export page gains a card with two preferences: **Metadata** (Keep all / Remove all) and
  **Remove location**. Like every other preference there, they are a draft until Save, and Reset covers them.
- The export dialog loses its metadata card. Every file the GUI exports follows the saved preferences.
- **Remove location defaults to on.** Today it defaults to off, so a user who never chose will now export without the
  location. Metadata still defaults to Keep all.
- While Remove all is chosen, Remove location is shown on and unavailable, where the export dialog showed it unchecked.
  The user's own choice is kept for when metadata is kept again.
- Choices stored by the export dialog are ignored, not migrated: no local release tag contains them.
- New and changed strings in all 14 languages.

The CLI is unchanged: `--metadata` and `--no-location` keep their defaults, so it keeps the location unless told not to.

Estimated size: 11 tasks, one change, not part of a series.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-settings`: the settings surface holds the export metadata preferences, with their defaults, and the Export
  page's reset restores them.
- `gui-export`: exports follow the saved metadata preferences, and the export dialog does not offer them.

## Impact

- **Crates:** `gui` only. `opai` already takes both choices as write options, and `cli` already sets them from its
  flags. What moves is where the GUI stores and edits them, which no other front end shares.
- **`gui` code:** settings model and pages, the Export page, the segmented control, analytics setting names, export
  choices, the export dialog, the locale files and their tests.
- **Settings file:** two new top-level keys, `metadata` and `remove_location`. The same keys inside `export` are no
  longer read or written.
- **Docs:** the README's export step, which says the metadata is chosen while exporting.
- **`rust-sak`:** nothing needed. The change adds no infrastructure.
- **Dependencies:** none added.
