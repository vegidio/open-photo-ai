## Why

Slice 2 gave `opai` a `Mask` in the photograph's own pixels, but the user has no way to make one. This slice adds the
Object Removal dialog (design screens 10a and 20a): the user paints and erases a mask with a brush over the framed
photograph, and the image keeps that mask. Slice 4's Auto tool then adds and removes whole objects in the same dialog,
on the same mask.

## What Changes

- **The add menu offers Object Removal first, above Denoise.** It uses the Lucide `eraser` glyph, as in 10a.
  - Choosing it opens the dialog. It does not add a row by itself.
  - Like every other entry, it is shown as unavailable once the image already carries an Object Removal.
- **An Object Removal row in the sidebar list** sits first, as it will run first, and states how much of the
  photograph the mask covers.
  - Clicking the row reopens the dialog on the image's mask.
  - Its ✕ removes the row and discards the mask.
  - The row changes no output yet: no run, export or Autopilot analysis reads the mask, and adding or removing it
    starts no run. Removing the object is not part of this series.
- **A per-image mask store** in `gui`, kept beside the framings. It holds `opai::Mask`, in the unframed photograph's
  pixels. It is forgotten when the image closes and is never persisted.
- **The Object Removal dialog (20a)**, over the window, with the photograph framed as the user framed it, on the dotted
  surface:
  - **Mode:** Paint or Erase.
  - **Tool:** Brush, and Auto shown but unavailable until slice 4.
  - **Brush size:** 4–200 screen pixels, default 40. A ring cursor shows the size, solid while painting and dashed
    while erasing.
  - **A hint** for the current mode and tool.
  - **Mask colour** through GPUI-Kit's `ColorPicker`, with its hex value beside it, and an opacity field from 0 to
    100 %. The defaults are red (`#EF4444`) and 50 %.
  - **Clear mask**, the undo and zoom hints (the latter naming Space+drag), and **Cancel** and **Apply**. Apply is unavailable while the mask is empty.
- **Zoom and pan.** The mouse wheel or a trackpad pinch zooms at the pointer, as in Crop/Rotate. Space+drag or a
  middle-button drag pans. A plain drag always paints or erases.
- **Undo and redo** with ⌘Z / ⇧⌘Z on macOS and Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z elsewhere. Each stroke is one step, and
  so is Clear. The history lasts for one opening of the dialog, and Cancel, Escape or the close control return the
  mask to what it was when the dialog opened.
- **The last-used mode, tool, brush size, colour and opacity** are remembered in `gui-settings.json`. They are read
  leniently, as every other preference is.
- **i18n:** every new string in all 14 locales.

## Capabilities

### New Capabilities

- `gui-object-removal`: what the dialog is and how it behaves:
  - opening and dismissing it, and what Apply writes;
  - the per-image mask, and the framing it is drawn and painted through;
  - Paint and Erase with a screen-sized brush;
  - zoom and pan;
  - the colour and opacity it is drawn in;
  - Clear, undo and redo;
  - the remembered tool settings;
  - the list row, which reports the mask and changes no output.

### Modified Capabilities

- `gui-enhance`: the add-enhancement menu requirement. Object Removal becomes the menu's first entry, choosing it opens
  its dialog rather than adding an entry with defaults, and the menu's full order is restated.

## Impact

- **Crates:**
  - **`gui` only.** It holds the menu entry, the row, the mask store, the dialog and its canvas, brush rasterisation,
    the photograph↔framed point mapping, the undo history, the preferences and i18n.
  - **`opai`:** unchanged. It already provides `Mask` (slice 2), and the mask is edited through `Mask::coverage_mut`.
  - **`cli`:** unchanged.
  - **Why the brush and the framing map live in `gui`:**
    - A brush stroke is a pointer gesture sized in screen pixels. A CLI has no such gesture, and it would supply a
      mask some other way.
    - Framing is already `gui`'s (`images/crop.rs`), as slice 2 recorded. The point map sits next to `frame` so that
      slice 4's clicks use it too.
- **`rust-sak`:** nothing is needed. The work is pixel editing on an in-memory `GrayImage`, UI state and a preference
  in the existing settings file, and none of it is infrastructure that `rust-sak` covers. The settings file is already
  written through the existing `settings` module.
- **New crates:** none. GPUI-Kit 0.11.0, already pinned, provides `ColorPicker` (`gpui_kit::component`).
- **Memory:** an image with a mask holds one byte per pixel, about 24 MiB for a 24 MP photograph. Undo patches are
  held only while the dialog is open, under a byte budget (see design.md).
- **Task estimate:** 13. This is slice 3 of 4 (see design.md, Slices).
