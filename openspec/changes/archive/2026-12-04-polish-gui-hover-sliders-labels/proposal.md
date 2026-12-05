## Why

Using the GPUI-Kit GUI (`crates/gui`) side by side with `gui_tauri` turned up six rough edges. Three are places where
the port draws something differently from the reference: the Dimensions comparison's spacing, the sliders' square left
end, and a Select all label that does not toggle its checkbox. Three are behaviours the reference has too, which the
user has decided to improve on: the order of the last two settings pages, the remove control's inverted hover, and pane
labels that jump instead of sliding with the drawer. These three are deliberate departures from `gui_tauri`, so they
are recorded in the specs, where a later parity pass will see them and not "fix" them back.

Three more items joined the change while it was implemented: the Storage page's name for the face-finding model's
family, a crash with the Settings dialog open that verification turned up, and backtraces on panics in development.

## What Changes

- **Settings page order.** The settings nav lists Storage before Export: General, Performance, Enhancements, Storage,
  Export. `gui_tauri` has no Storage page, so it does not decide this order.
- **Dimensions comparison spacing.** In the navbar's hover card, the label column is only as wide as its labels (at
  least 56px), as `gui_tauri` draws it. Today both columns are as wide as the widest value, which leaves a wide gap
  between Original/Cropped/Output and their sizes.
- **Enhancement row remove control (✕).** The control's own background is lighter only while the pointer is over the
  control itself. At rest on a hovered row it blends into the row, so only the glyph shows. This inverts today's look
  (lighter at rest, darker under the pointer), which `gui_tauri` shares. It applies to this control only. Every other
  close/✕ control in the application is unchanged.
- **Slider ends.** The range fill is rounded at its start, so the left end of every slider is as round as the right.
  This covers the drawer's Zoom, the Export page's quality and every other use of the shared slider.
- **Select all label.** Pressing the "Select all"/"Unselect all" label toggles the selection just as the checkbox
  does, as `gui_tauri`'s `<label>` does.
- **Pane labels follow the drawer.** The Original/Enhanced labels slide up and down with the drawer, at the drawer's
  own duration and easing. Today they jump at once, as they do in `gui_tauri`.
- **Detection in the model list.** The Storage page names the face-finding model's family "Detection" rather than
  "Face detection", the name of the family its operations carry. `gui_tauri` has no Storage page, so it does not decide
  this name. The catalogue key `settings.storage.faceDetection` becomes `settings.storage.detection` in every locale.
- **No crash while the Settings dialog is open.** Found during verification: with the dialog open, `gpui-pre`'s
  `Scene` could panic (`range end index out of range`, `unbalanced scene layers`). The Settings and Crop/Rotate dialogs
  are drawn uncached inside their overlay (design decision 7). Nothing the user sees changes.
- **Backtraces in development.** `just run` sets `RUST_BACKTRACE=1` for `gui`, `gui_tauri` and `cli`, so a panic
  prints where it happened.

No breaking changes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-settings`: the settings surface's pages are listed with Storage before Export, and the Storage page names the
  face-finding model's family Detection.
- `gui-enhance`: the remove control's emphasis is shown only while the pointer is over the control itself, not while
  it is over the rest of the row.
- `gui-shell`: the select-all control is also operated through its label, and the pane labels move with the drawer as
  it slides rather than jumping to their new place.

The Dimensions spacing and the slider ends restore the reference's look and change no requirement.

## Impact

- **Crates:** `gui` only, plus one line of the `Justfile`. Every change to `gui` is presentation: layout, colour, hit
  area, motion, copy, and how the dialogs are drawn. Neither `opai` nor `cli`
  would use any of it, so nothing belongs in `opai`. `gui_tauri` is not touched.
- **rust-sak:** no infrastructure is involved, and nothing in `rust-sak` applies.
- **Code:** `settings/pages.rs` and the settings dialog's tests, `navbar.rs`, `enhancements/row.rs`, `ui/slider.rs`,
  `ui/checkbox.rs`, `drawer/mod.rs`, `preview/mod.rs` and its tests, `settings/storage/format.rs` and its tests,
  `settings/dialog/mod.rs`, `crop/dialog.rs`, `app.rs` (the dialog-rebuild test), every locale under
  `crates/gui/locales`, and the `Justfile`.
- **Size:** 11 tasks, a single change and not a series.
