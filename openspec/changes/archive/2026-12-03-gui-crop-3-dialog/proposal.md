## Why

Slices 1 and 2 of the `gui-crop` series gave every open image a framing that every reader honours, and built the
cropper element that turns, mirrors and frames a photograph. The GPUI `gui` still gives the user no way to frame
anything: no button opens Crop/Rotate, and no dialog mounts the cropper or writes a framing. Design screen 19 shows
that dialog, `gui_tauri`'s `features/crop/CropRotate.tsx` is the reference for it, and `gui-crop` specifies it. This
slice builds it, and with it the feature ships.

This is slice 3, the last of the `gui-crop` series (see design.md - Slices).

## What Changes

Task estimate for the whole feature: about 35, in three slices. Slices 1 and 2 are done. This change is estimated at
**14**.

**Crates touched: `gui` only.** `opai`, `cli` and `rust-sak` are not changed.

**Why it is in `gui` and not `opai`.** It is a dialog: layout, controls, focus and i18n in one window. The only new
logic below the controls is in the cropper's model (swap, typed dimensions, reset, seeding from a recorded framing).
That model is measured in one widget's coordinate space, which slices 1 and 2 already placed in `gui` for the same
reason. `cli` has no framing.

**`rust-sak`.** Nothing is needed. Tag 26.12.0 and the `image` and `crypto` features that slice 1 enabled cover the
turn and the framed identity, and this slice adds no infrastructure.

**In `gui`:**

- **The model gains the operations the dialog's controls call** (`crop/geometry.rs`, then `Cropper`):
  - `seed`, which opens on a recorded framing and splits its signed turn back into quarter turns and a fine rotation;
  - `swap`, which transposes the rectangle and moves a locked ratio to its inverse;
  - `set_width` and `set_height`, which take typed photograph pixels, clamped, and derive the other edge under a lock;
  - `reset`, which returns every control to its default.
- **The ratio table** (`crop/ratios.rs`): the ten options, each with its inverse and the proportions of the shape the
  grid draws for it.
- **The Crop/Rotate dialog** (`crop/dialog.rs`), laid out as screen 19 and `CropRotate.tsx`:
  - inset 32px over the window, with a title bar and close control;
  - the dotted surface behind the photograph, always;
  - on the left, the cropper, then the row with the quarter turn, the two mirrors, the -90..+90 slider with a mark
    every 15 degrees, and Reset;
  - on the right, the ratio grid, the `w`/`h` fields with the swap between them, the zoom hint, and Cancel and Apply.
- **How it opens and closes:**
  - the shell opens it as a new `Modal::Crop`;
  - Escape and the close control dismiss it, and a click outside does not;
  - Apply writes the framing through slice 1's `framings::set`, which records nothing for a framing that changes
    nothing and refits the canvas only when the framing changed.
- **The miniature's Crop/Rotate button**: an outline icon button over the sidebar's miniature area, bottom-right,
  drawn only with the miniature.
- **Icons and strings:**
  - the Lucide icons `crop`, `rotate-cw`, `flip-horizontal`, `flip-vertical` and `arrow-left-right`, the two flips
    saved under their current Lucide names, `square-centerline-dashed-horizontal` and `-vertical` (design.md D5);
  - the `crop.*` keys, `common.apply` and `common.reset`, in all fourteen locales. The wording is taken from
    `gui_tauri`'s catalogues, which stay frozen.
- **Removes the `expect(dead_code)` markers** that slices 1 and 2 left for this slice: on `Crop::new`,
  `Framings::set`, `framings::set` and `mod crop;`.
- **The side-by-side comparison with the running `gui_tauri`.** Slice 2 deferred four checks to this slice:
  - the stencil's colours;
  - that a magnified view confines the rectangle;
  - that a drag outside the rectangle pans;
  - the body's cursor.

**Not in this slice: the `crop_applied` event.** The series plan listed it here, but the GPUI `gui` has no analytics
yet. Following the precedent of the TensorRT prompt, the Settings dialog and the drawer, the call site carries a
comment naming the event and its properties (`rotated`, `flipped`, `has_ratio`, sent only on an Apply that changed
something), and the `gui-analytics` port adds it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. Everything this slice implements is already specified:
- `gui-crop`: the dialog, its controls and what each way out leaves behind;
- `gui-shell`: the miniature's Crop/Rotate button, drawn only with the miniature;
- `gui-images`: a changed framing refits the canvas, and an unchanged one does not.

This slice ports that behaviour to the GPUI `gui`, as slices 1 and 2 did, so the change sets `skip_specs: true`.

## Impact

- **Code:** `crates/gui` only:
  - new: `crop/dialog.rs` and `crop/ratios.rs`;
  - changed: `crop/geometry.rs`, `crop/cropper.rs` and `crop/mod.rs`;
  - changed: `app.rs` (`Modal::Crop`), `sidebar.rs` (the button) and `assets.rs` (the icons);
  - changed: `images/crop.rs` and `images/framings.rs`, where only the markers are removed;
  - changed: `lib.rs`, where the `mod crop;` marker is removed.
- **Assets:** five Lucide SVGs in `crates/gui/assets/icons`, under the licence already there.
- **Locales:** `crates/gui/locales/*.yml`, all fourteen.
- **Dependencies:** none added.
- **User-visible:** the user can frame a photograph. The Crop/Rotate button appears on the miniature, and applying a
  framing changes the canvas, the miniature, the navbar's dimensions and what is enhanced.
