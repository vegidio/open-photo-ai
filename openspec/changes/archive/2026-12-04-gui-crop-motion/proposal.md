## Why

The Crop/Rotate dialog in `gui` works, but every change snaps into place. `gui_tauri` animates the photograph and the
crop rectangle for 350 ms whenever the user mirrors, quarter-turns, resets or picks an aspect ratio. The rewrite's rule
is that motion matches `gui_tauri` too, so `gui` is not yet at parity. A recording of the running `gui_tauri` (60 fps,
on a 640x360 copy of `fixtures/test.dat`) fixed what that motion actually is.

## What Changes

- **Mirroring** (either button): the photograph squashes to a line through its centre along the mirrored axis, then
  opens out mirrored. On a tilted photograph the squash follows the photograph's own axis, as in `gui_tauri`.
- **Quarter turn**: the photograph turns 90 degrees while shrinking or growing to its new fit, and the crop rectangle
  moves to its new place at the same time.
- **Reset**: the photograph turns back the short way and any mirror unwinds at the same time. With both mirrors on, it
  shrinks to a point mid-animation and grows back, as in `gui_tauri`. The rectangle and the zoom move back to the
  whole, fitted photograph alongside it.
- **Aspect-ratio preset**: the rectangle slides to the largest rectangle of the new ratio; the photograph stays still.
- All four run for 350 ms with an ease-in-out curve. The fine-rotation slider, dragging, typed dimensions, the swap and
  zoom stay immediate.
- A second action during an animation carries on from where the picture is, rather than restarting.
- Dragging the rectangle or the photograph does nothing while an animation runs, as in `gui_tauri`.
- **Four deliberate differences from `gui_tauri`**, each recorded in the spec:
  1. With the OS "reduce motion" setting on, every change lands at once. `gui_tauri` ignores the setting.
  2. A quarter turn is a clean turn. In `gui_tauri` the photograph shears into a parallelogram mid-turn, mirrored or
     not, an artefact of how the browser interpolates the transform.
  3. On Reset the rectangle moves with the photograph for the full 350 ms. In `gui_tauri` it snaps in about 100 ms,
     because a second update cuts its animation short.
  4. Choosing a ratio slides the rectangle over 350 ms. In `gui_tauri` it reaches the new ratio in a single frame:
     the side-by-side (task 5.2) found the reference does not animate it, and the owner kept the animation.
- **New in `rust-sak`**: a general affine warp in the `image` module. At the owner's decision it was released by
  moving the existing `26.12.0` tag onto its commit, so no manifest here changes; only `Cargo.lock` does.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-crop`: one added requirement, "Turning, mirroring, resetting and choosing a ratio are animated". It covers what
  each of the four actions shows, the timing, which controls stay immediate, overlapping actions, input during an
  animation, that the framing applied is never the in-between one, reduced motion, and the four differences from the
  reference. No existing requirement changes. Those requirements define what each action produces; this one defines
  how the surface moves to it.

## Impact

- **Crates**: `gui` only (`crates/gui/src/crop/`: the cropper, its turned-picture worker, and their tests). `opai` and
  `cli` are untouched. This is presentation, not shared logic: no other front end draws a cropper, and the `Model`
  that decides what is cropped does not change.
- **rust-sak**: there is no affine warp today. `rust_sak::image::rotate` does rotation only, onto an expanded canvas,
  with its own bilinear, alpha-weighted, depth-preserving sampler. The change adds a general warp built on that
  sampler, with `rotate` as one case of it. The plan was a new tag, `26.12.1`, with all five manifests that pin
  `rust-sak` moving to it together. At the release checkpoint the owner chose instead to move the existing `26.12.0`
  tag onto the warp's commit (`d6da163`). All five manifests already pin `26.12.0`, so none changes, and
  `Cargo.lock` changes only `rust-sak`'s commit, keeping a single `rust-sak` in the graph.
- **`gui_tauri`**: untouched. The one-line freeze exception the owner approved for the tag bump went unused.
- **Release**: pushing to `rust-sak` is a release, so it waited for the owner's go-ahead (task 1.3).
- **GPUI-Kit**: no upgrade. It uses Kit's `base::motion` (`transition_with_status`, `Interpolate`,
  `ReducedMotion::Finish`). The pinned GPUI cannot draw a transformed image (`PolychromeSprite` has no
  transformation), so each frame is warped on the CPU.
- **Performance**: during an animation, each frame warps a reduced copy of the photograph (longest edge 1024) on a
  background thread. The full-size picture lands when the animation ends, so the photograph is slightly soft while it
  moves.
- **Task estimate**: 13 (4 in `rust-sak`, 9 in `gui`). One change; no series.
