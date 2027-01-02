## Why

`gui_tauri` lets the user magnify the preview up to 8x with the drawer's slider, its step buttons, the mouse wheel
or a trackpad pinch, and drag the magnified photograph around. `gui` draws the zoom controls disabled, and its
canvas can only draw a photograph fitted.

`gui-shell` and `gui-images` already require zoom and pan:
- each image keeps its own zoom;
- both panes are looked at together;
- the miniature outlines the visible part.

These are the requirements the `gui-images` slices left "partly met". Zoom is also how a user judges an
enhancement up close, which is the reason the comparison exists.

This is slice 2 of the series that began with `gui-file-menu`. It depends on slice 1's `Files::close` to forget a
closed image's view.

## What Changes

- **Each open image keeps its own zoom and position.** A newly opened image is fitted. Switching images and coming
  back restores where the user was. Closing an image, or closing all, forgets its view, so reopening the file shows
  it fitted again. The view is not remembered across restarts.
- **The drawer's zoom control is live** with an image open. The slider runs from 1x to 8x in 0.1 steps, and the −
  and + buttons step by 0.5, holding at either end.
  - The slider follows the current image: it moves when the wheel zooms, and shows each image's own zoom when the
    current image changes.
  - Its thumb shows the zoom in words, for example "2.4x", while hovered or dragged.
  - Zooming from the drawer magnifies about the middle of the pane.
- **The wheel and the trackpad pinch zoom** while the pointer is over the canvas. Each event moves the zoom by 0.05,
  up for wheel-up or pinch-out, within 1x–8x, as `gui_tauri` does. The point under the pointer stays under the
  pointer. Wheel events over the sidebar or the drawer do not zoom.
- **Dragging a magnified image pans it**, following the pointer. No edge of the photograph comes inside the pane.
  A fitted image stays centred whatever the drag. The pane shows the grab cursor, and the grabbing cursor while
  dragging, as `gui_tauri` does.
- **Both panes show the same view** in Side by Side and Split, and the view carries over when the comparison
  changes. The split divider is unaffected and is still the only thing a drag on it moves.
- **The sidebar's miniature draws a 2px white outline** around the part of the photograph the canvas shows. It
  follows zoom, pan, comparison changes, window resizes and the current image. It surrounds the whole miniature
  when the image is fitted.
- **Zoomed photographs stay sharp.** The canvas asks for a new, larger rendition at each whole zoom level from 1x
  to 8x.
  - Between levels it draws the closest rendition it already has, scaled, until the larger one arrives.
  - Zooming out never asks for a smaller one.
  - Renditions are capped at the photograph's own size and at the rendition cache's 128 MiB share per rendition,
    so very large photographs are slightly soft at the highest zoom levels.
  - The fitted, 1x size is the first level of the same ladder.
- **Not in this slice:**
  - re-fitting an image when a crop is applied, since Crop/Rotate does not exist in `gui` yet and arrives with its
    own change;
  - the `gui-analytics` events.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. The existing specs already require the behaviour, and the rendition ladder is how pixels reach the screen,
not what the user is promised. The requirements involved are:

- `gui-images`: "Each open image is looked at at its own zoom and position", and "The user closes an open image"
  for its scenario "A closed image's view is forgotten";
- `gui-shell`:
  - "The zoom control magnifies the current image";
  - "The wheel and the trackpad pinch magnify the canvas";
  - "Dragging the canvas moves the image within it";
  - "The two panes are looked at together";
  - "The sidebar's miniature reports which part of the image the canvas is showing";
  - "Controls that act on an image are unavailable while none is open", for the zoom control.

One scenario stays unmet until Crop/Rotate exists: re-fitting an image when a framing is applied.

The change sets `skip_specs: true`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched.
- How closely the window looks at a photograph is presentation, and the CLI has no view.
- The rendition pipeline it extends lives in `gui/src/images`, by the earlier slices' design: GPUI's decoded pixels
  replacing the `opai://` scheme.

**rust-sak:** nothing applies. The rendition cache is `gui`'s own `Budgeted` cache, and no new infrastructure is
needed.

**Code:**
- a new `images/views.rs`: the per-image `Views` entity and the pure zoom geometry;
- `preview.rs`: the transformed plate, wheel, pinch, pan, the rendition level, and the viewport it publishes;
- `drawer/mod.rs`: the live zoom slider and buttons;
- `ui/slider.rs`: the value bubble;
- `sidebar.rs`: the outline;
- `images/pixels.rs` and `showing.rs`: the ladder bound and its cap.

No new strings: `drawer.zoom`, `zoomIn`, `zoomOut` and `zoomScale` exist in every locale already.

**Estimated tasks:** about 13, within the 15-task limit.
