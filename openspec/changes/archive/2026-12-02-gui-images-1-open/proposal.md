## Why

The GPUI `gui` draws the empty frame and runs first-launch setup, but it cannot open a photograph: Browse images is
inert, a file dropped on the window does nothing, and nothing in the frame can show an image. Opening images is the
first step of every workflow the application has, so nothing past screen 01 can be ported until it exists.

This is slice 1 of the `gui-images` series, which ports screens 04b and 04 of the design. This slice opens images
and shows the current one, which is screen 04b without the controls slices 2 and 3 bring to life.

## What Changes

- **Browse images and Add images open the platform's picker.** It allows several files, is filtered to the formats
  the decoder opens, and its title and filter name are in the window's language. Dismissing it changes nothing and
  says nothing.
- **Dropping files on the preview canvas opens them**, above the drawer's top edge and nowhere else. While a drag is
  over the canvas, a decorative mark shows where files will be accepted.
- **Files the application cannot open are named in a notice and not opened.** They are judged by extension against
  the decoder's own list. The rest of the drop still opens. The notice sits clear of the drawer.
- **The window holds its open images**: an ordered set, deduplicated by path, with a current image and a selection.
  Opening makes the first new file current. A batch opened into an empty window also picks its first file.
- **The canvas draws the current image side by side**, which is the persisted default comparison. Each pane is sized
  to fit, whole and in proportion, and labelled Original or Enhanced. Both panes show the same photograph, because
  nothing can enhance it yet. When the current image changes, the canvas keeps the previous photograph until the new
  one can be painted.
- **The navbar reports the current image**: its file name, a file-options control drawn but disabled, and a
  Dimensions block with the pixel size. Resting the pointer on the dimensions shows the file's own size and the
  output size.
- **The sidebar draws a miniature of the current image** in place of "No preview available".
- **A pixel pipeline built for shared memory**, replacing `gui_tauri`'s `opai://` scheme and re-encoded rendition
  cache. A file is decoded through `opai`, reduced to the size drawn off the main thread, and handed to GPUI as a
  decoded image, with a bounded cache of what was drawn recently.
- **Not in this slice:** the drawer's body, unfolding and folding, thumbnails, Select all, and switching images
  (slice 2); the Full and Split comparisons and the live comparison control (slice 3); the Autopilot "Analysing
  image..." row, the file-options menus, the miniature's zoom rectangle and crop control, and zoom, each of which
  arrives with its own feature.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-images` and `gui-shell` already require everything this slice delivers. Their requirements describe
behaviour, not the toolkit, and stay the parity contract. The requirements involved are:

- `gui-images`: "Asking the user for image files", "What the application records about a file", "One unreadable
  file does not lose the selection", "Files supplied without the picker are described identically", "A described
  selection has a stable order", "An opened image's pixels are served to the interface at a requested size" (without
  the crop, which arrives with Crop), "Only files the user has opened can be served", "An identity and a bound always
  denote the same pixels", "The formats the application opens can be reported to the interface", "Images are opened
  from the window's own controls", "Images dropped onto the preview canvas are opened", "The region that accepts a
  drop identifies itself while a drag is over it", "Files the application cannot open are named and not opened", "The
  window's open images have a current one", "Opening images into an empty window picks the first of them".
- `gui-shell`: "With an image open the canvas draws it", "The canvas compares the image in one of three ways"
  (side by side only, as stated), "The navbar reports the current image", "The sidebar shows a miniature of the
  current image", "What the window draws at the bottom of the canvas stays clear of the drawer" (the folded state),
  and "The canvas changes photograph in one step".

Three of these are met only in part until a later change, as the shell slice did with the particle background. The
miniature has no crop control until Crop. The navbar's file-options control is drawn disabled until the file
options menu. Only the side-by-side comparison is drawn until slice 3. `gui_tauri` still meets all three, so the
requirements are not weakened. The change sets `skip_specs: true`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched. What `gui` adds is GUI-only:
- which images a window holds, which one it shows and which ones are picked;
- reducing a photograph to the size a pane, a miniature or (later) a thumbnail draws it at;
- the picker, the drop and the notice.

The CLI opens files it is given on the command line and draws nothing, so none of this is shared logic. Everything
that is shared comes from `opai` and is not restated:
- decoding (`opai::image::load`);
- identity (`identity_blocking`, `identify_raw_blocking`);
- header probes (`probe_blocking`);
- the list of formats the application opens (`input_extensions`).

**`rust-sak`:** the decoding behind `opai` reaches `image` and `image-raw` exactly as it already does. `memo` was
considered for the rendition cache and does not fit, because it stores serialised bytes with a time to live, while
the cache needs to hand out shared decoded pixels by reference within a byte budget (design.md, D4). The gap is
specific to this front end, so it is filled locally. `fs`, already a dependency, is not needed here. Nothing is
missing from `rust-sak`.

**New dependencies:**
- `rfd`, already in `Cargo.lock` at 0.16 through `gui_tauri`'s dialog plugin, for a picker that can filter by
  extension, which GPUI's own picker cannot (design.md, D1).
- `image`, already in the graph at 0.25.10 through both `opai` and GPUI, so the reduced pixels can be built as
  GPUI's frame type without a copy (design.md, D3).

**i18n:** new keys for the picker's title and filter name, the unsupported-files notice (one and other), the two
pane labels, the Dimensions block and its hover comparison, and the file-options control's accessible name. Each is
copied from `gui_tauri`'s catalogue and added to all fourteen `gui` locales.

**Estimated size:** 14 tasks.
