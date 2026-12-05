## Why

Slice 1 opens images and draws the current one, but the window cannot show what else it holds or switch between
them. With twenty files open, nineteen are unreachable. The drawer header's fold toggle and Select all are drawn
disabled. The strip they act on does not exist, and neither does a way to pick files for a later export.

This is slice 2 of the `gui-images` series. It ports screen 04 of the design: the drawer unfolded onto the strip of
open images.

## What Changes

- **The fold toggle is live.** With an image open it unfolds the drawer onto its 128px body and folds it again. Its
  icon and accessible name follow the state (Show images / Hide images). The body slides up and down over the canvas
  in `gui_tauri`'s 300ms ease-out, without resizing the canvas. Under reduced motion it moves in one step.
- **The drawer opens and closes itself on `gui_tauri`'s rules.** It unfolds whenever the number of open images
  changes to more than one, including after the user folded it. It stays folded for a batch that adds nothing. It
  folds when the count reaches zero, and when the user presses anywhere outside it.
- **The body is the strip of open images.** It has one square thumbnail per file, in the order opened, and scrolls
  horizontally. It is windowed, so only the thumbnails in view are laid out and only those request pixels. Each
  thumbnail:
  - shows the whole photograph, uncropped, filling its square;
  - has a name bar with the file name;
  - has a checkbox that picks the file, named "Select <name>";
  - has a file-options control, drawn but disabled.
- **The strip marks the current image** with a 3px primary outline and an inverted name bar. Clicking a thumbnail
  makes its image current, and the canvas, navbar and miniature follow, using slice 1's one-step change.
- **Select all is live and has three states.** It shows unchecked, a dash or a tick for none, some or all picked.
  Its label reads Unselect all once every file is picked. Using it picks all files, or unpicks all of them when every
  file is already picked.
- **Things anchored to the canvas's bottom edge follow the unfolded drawer.** The pane labels move to 138px, the drop
  region stops at the drawer's top, and notices move above the body, including a notice already on screen.
- **Thumbnails are cheap to decode.** A thumbnail decode reuses a full decode the cache already holds. Otherwise it
  decodes the file and does not keep the result, so the decodes the canvas relies on stay in the cache. `gui_tauri`
  calls this a "passing" read.
- **Not in this slice:**
  - The file options menus, their close actions and reveal. These come with the file options change, which is the
    only way to close an image, so the fold-at-zero rule is in place but no user action reaches it yet.
  - The Full and Split comparisons (slice 3).
  - Zoom.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-shell` and `gui-images` already require everything this slice delivers. Their requirements describe
behaviour, not the toolkit, and remain the parity contract. The requirements involved are:

- `gui-shell`:
  - "The image drawer can be folded and unfolded"
  - "The drawer unfolds itself when there is more than one image to choose from"
  - "Clicking away folds the drawer"
  - "Closing the last open image folds the drawer"
  - "The drawer's body is the strip of open images"
  - "The strip of open images is drawn uncropped"
  - "The strip marks which image is the current one"
  - "The select-all control reports how much of the strip is picked"
  - "A large set of open images does not cost what it would cost to draw them all"
  - "What the window draws at the bottom of the canvas stays clear of the drawer" (the unfolded state)
  - "Controls that act on an image are unavailable while none is open" (the fold toggle and Select all)
- `gui-images`:
  - "The user chooses which open image is the current one"
  - "The window keeps a selection of its open images"

Three requirements are only partly met until a later change, as in slice 1:

- "Each open image offers a file options menu": the thumbnail's control is drawn but disabled.
- "Clicking away folds the drawer": the menu scenarios need that menu to exist.
- "Closing the last open image folds the drawer": nothing can close an image yet. The rule is implemented and
  unit-tested.

`gui_tauri` still meets all three, so the requirements are not weakened. The change sets `skip_specs: true`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched. The drawer's state, the strip and the thumbnail requests are
all GUI-only:

- whether the drawer is unfolded;
- which thumbnails are laid out;
- whether a decode is kept.

The CLI has no notion of any of these.

**`rust-sak`:** nothing new is needed.

**Kit:**

- The strip uses Kit's base `h_virtual_list` and its horizontal scrollbar.
- The slide uses Kit's base `motion::transition` with its reduced-motion handling.
- The click-away uses GPUI's `on_mouse_down_out`.
- The thumbnail button uses Kit's base button primitive.
- `ui::Checkbox` gains a size and an overlay style for the 18px checkbox on a photograph.

No raw GPUI controls are expected. Design.md D5 states the one fallback, for the outline, if Kit's list clips it.

**New dependencies:** none.

**i18n:** two new keys, `drawer.unselectAll` and `drawer.selectImage` (`Select %{name}`). Each is copied from
`gui_tauri`'s catalogue into all fourteen `gui` locales. `drawer.hideImages` and `menu.file.options` already exist.

**Estimated size:** 14 tasks (2.2 was added after the manual RAW check; see design D9).
