## Context

See proposal.md for the motivation. Today `metadata` and `remove_location` are fields of `ExportChoices`, which the
export dialog writes immediately on each click. On Save the dialog copies them into the batch's `Snapshot`, and from
there they reach `opai::export::WriteOptions`.

`Settings` is the other store: the Settings dialog drafts a copy of it and merges the fields listed in `pages::Field`
on Save. Reset and the analytics `settings_saved` event are driven by the same list.

The design is screen 18d. In the Claude Design artifact it is the file `project/Screen-17d.dc.html`: board titles and
file names are offset by one. The metadata card is only in that file, not in `Main.dc.html`.

## Goals / Non-Goals

**Goals:**

- One place to edit the two choices, and one stored value for each.
- Leave everything after the `Snapshot` as it is.

**Non-Goals:**

- Changing what `opai` removes or keeps, or the CLI's flags and defaults.
- Writing specs for the `opai` and CLI metadata behaviour, which landed without any. That gap stays open.
- A hint or link in the export dialog pointing to the preferences: the design has none.

## Decisions

**Division of work.** All of it is in `gui`. `opai` already owns the vocabulary (`MetadataChoice`) and the removal, and
both front ends use them. Each front end's stored preference and default are its own. No `rust-sak` feature and no new
crate is involved.

**The fields move to `Settings`, as `metadata` and `remove_location`.** They get two `Field` variants on the Export
page, so Save, Cancel, Reset and merge work without special cases. Keeping them in `ExportChoices` and editing them
from Settings was rejected: that store applies immediately, so Cancel could not discard a change.

**The `Snapshot` reads them from `settings::get` when the batch starts**, as it already does for the qualities. The
batch and backend code does not change.

**The GUI default for `remove_location` is on.** This is the user's decision, following 18d. It is set in
`Settings::default` and as the fallback of the lenient reader. `opai`'s `WriteOptions` default and the CLI are left
alone, so the two front ends differ on purpose: a CLI user states the choice per command, and changing that default
would silently change existing scripts.

**Locked is a display state, not a value.** With Remove all, the switch draws on and disabled while the stored
`remove_location` keeps the user's choice. `opai` ignores that flag when nothing is kept.

**No migration.** `ExportChoices` drops the two fields, and serde ignores the leftover keys inside `export`. They
disappear the next time the file is written.

**Controls.**

- Metadata uses the existing `SegmentedControl` in its labelled form, which is built on Kit's base `ToggleGroup`. 18d's
  items are text only and 28px tall, while labelled items today have an icon and are 32px. The control gains a
  text-only form instead of the page drawing its own; the Object Removal dialog's use must not change.
- Remove location uses the settings pages' shared `switch` and `row`. The row's label dims while the switch is locked.
- The card sits below the quality card. The page's pane already scrolls if it outgrows the dialog.

**Copy.** 18d's text is used, with two corrections:

| String | 18d | Used |
|---|---|---|
| Page description | Only describes the qualities | Also says the page holds the metadata exported files keep |
| Remove location | "Strip GPS coordinates and place names, and keep everything else." | Also says the camera's maker note is removed, because it can contain the location |

The export dialog's metadata strings are deleted from every locale. Their existing translations of Metadata, Keep all,
Remove all and Remove location are reused under the settings keys.

**Analytics.** `settings_saved` names which preferences changed, never their values. The two are added as `metadata`
and `removeLocation`. The `gui-analytics` requirement already covers this.

## Risks / Trade-offs

- [With Allow overwriting on, a default export replaces the original and permanently loses its location] → Accepted
  with the default. The dialog already warns that the original is overwritten and that this cannot be undone; the
  warning does not mention the location.
- [Users do not notice that exports drop the location] → The preference and its description are on the Export page, and
  the README says where it is.
- [GUI and CLI defaults differ] → Intentional, as above.
- [A dev build's stored choices are lost] → Accepted. Those users get the defaults.

## Validation

On macOS, `cargo fmt --check` and the workspace's tests pass, and `cargo clippy` reports nothing in the code this change
touches. The visual check against 18d and the export of a photograph with a GPS position are task 4.3, which is marked
done in tasks.md; its screenshots and files are not kept with the change.

Nothing has been run on Windows or Linux. The change is platform-independent GUI code and touches no execution provider,
so those are covered only by the test suite, if it is run there.
