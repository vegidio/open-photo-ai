## Why

An image's Object Removal row opens the mask dialog directly, and the removal always runs on the model Settings gave as
the default when the image first got a mask: the user cannot pick Dubai or Abu Dhabi, HD or SD, for one image. The
design's screen 20a ("Object Removal options") gives the row the same options panel every other enhancement row has, a
model tray plus a Mask block whose Edit mask button opens the dialog.

## What Changes

- Operating an image's Object Removal row opens an options panel beside it, as every other row does, instead of the
  dialog. The panel is the same surface: header with the name and a close control, the AI Model tray, then a separator
  and a **Mask** block (heading, the two-line help "You can create silhouettes / indicating objects to be removed.", and
  a full-width **Edit mask** button).
- The tray offers every Object Removal model at every quality the catalogue publishes (Dubai HD/SD, Abu Dhabi HD/SD),
  with the image's current one shown as chosen. Choosing another switches that image's removal to it and re-runs; the
  panel stays open. Choosing the chosen one writes nothing.
- **Edit mask** closes the panel and opens the Object Removal dialog on the image's mask. The dialog itself is
  unchanged; Apply keeps the model the image's removal now carries.
- The add-enhancement menu is unchanged: choosing Object Removal still opens the dialog directly, and the first Apply
  takes Settings' default model and creates the row. Settings' default still seeds only an image's first mask.
- **BREAKING** (behaviour): the row no longer opens the dialog in one step; it takes the panel's Edit mask.
- No new analytics event: switching a model on any row sends none today.
- Two new i18n strings (the Mask block's help text and Edit mask) in every locale `gui` ships; the "Mask" heading
  reuses the existing string the dialog already shows.

## Capabilities

### New Capabilities

_None._

### Modified Capabilities

- `gui-object-removal`: "An image with a mask shows an Object Removal row" (operating the row opens its options, whose
  Edit mask opens the surface) and "A removal keeps the model it was first applied with" (the row's options can switch
  the model of that image's removal; Settings' default still only seeds the first mask).

## Impact

- **Crates**: `gui` only. The change is presentation and per-image state the GUI already owns (the mask store keeps each
  image's removal model); `opai` already builds a removal for any published model and needs nothing new. `cli` has no
  Object Removal surface.
- **rust-sak**: nothing needed; this is GPUI view code and in-memory state, no infrastructure.
- **Code**: `crates/gui/src/enhancements/row.rs` (the removal row gets a popover), `enhancements/options.rs` (the panel
  serves the removal row and gains the Mask block), `enhancements/model_tray.rs` (the tray reads and writes a removal's
  model as well as an enhancement's), `removal/store.rs` (switching an existing removal's model), the `gui` locale
  files.
- **Tests**: the row test "operating the row opens the dialog" becomes "opens the panel"; new tests for the Mask block,
  Edit mask and switching the model.
- Estimated at about 10 tasks: one change, not a series. It follows the finished `object-removal-1`..`7` series and is
  not a slice of it.
