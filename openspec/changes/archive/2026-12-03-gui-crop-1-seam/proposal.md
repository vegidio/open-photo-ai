## Why

Screen 19 of the design, like `gui_tauri`'s screen 18, is the Crop/Rotate dialog. With it the user frames a
photograph: they mirror it, turn it by any angle from -90 to +90 degrees, and cut the rectangle to keep. The
`gui-crop` spec already describes that surface. `gui-shell`, `gui-images`, `gui-enhance`, `gui-faces` and
`gui-autopilot` already describe what a framing does everywhere else: the canvas, miniature and navbar show the
framed photograph, a run, a face detection and an analysis all see it, and changing the framing re-runs the chain.
The GPUI `gui` has none of this. No image in it can carry a framing, and nothing reads one.

This is slice 1 of the `gui-crop` series (see design.md - Slices). It builds the seam, so the dialog that slices 2
and 3 add writes into something that already works. This is the order the Tauri series used, and the dialog never
ships as a control that does nothing.

## What Changes

Task estimate for the whole feature: about 35. That is three slices of at most 15 tasks each. This change is the
first, estimated at **14**.

**Crates touched: `gui` only.** `opai`, `cli` and `rust-sak` are not changed.

**Why the framing is in `gui` and not `opai`.** A framing is a flip, a turn and a rectangle that a user drags in one
window, measured in the coordinate space that window's widget defines. `cli` has no framing and no plan for one, so
by the project's test ("would both front ends need it?") it is GUI logic. The code is a plain function over an
`opai::Picture`, so a second front end could move it into `opai` unchanged. It is re-derived from `gui_tauri`'s
`images/crop.rs`, not shared with it.

**`rust-sak`.** Version 26.12.0, the tag already pinned, provides everything needed:
- `image::rotate`, an expanding arbitrary-angle rotation, positive clockwise, added by `add-crop-1-rust-sak`;
- `crypto::xxh3_string`, used to derive a framed picture's identity.

`gui` enables those two features (`image`, `crypto`) next to the `fs` it already has. `opai` already builds both, so
the build gains no new code. Nothing in `rust-sak` is missing.

**In `gui`:**

- **A framing value and its composition** (`images/crop.rs`): flip horizontally, flip vertically, rotate, then cut
  the rectangle. A framing that changes nothing answers the source picture, identity and all. Any other framing
  answers pixels named by an identity derived from the source's identity and the framing. That derived identity is
  what makes a framed picture look like any other picture to `opai`'s run store. The turn is an integer number of
  millidegrees, so a framing is `Eq + Hash` and can be part of a cache key.
- **Each open image's framing**, kept in memory per path:
  - forgotten when the image is closed, and nothing is persisted, as in the reference;
  - setting a framing that frames the whole photograph unturned and unmirrored records no framing.
- **Every reader follows the framing:**
  - The canvas, the compare view's original and the sidebar's miniature draw the framed photograph, at the framing's
    shape. The drawer's strip stays uncropped.
  - The rendition cache keys on the framing as well as on the identity and bound. A bounded rendition reduces first
    and frames the small copy, so a 60-megapixel photograph is never rotated to fill a 144px miniature.
  - The navbar reports the framing's dimensions. Its hover shows the file's size, the framing's size and the output
    size.
  - A run, a face detection (the run's own and the Select faces picker's) and an Autopilot analysis are each given
    the framed photograph.
  - Changing the framing starts a new run of the image's existing enhancement list, and lets go of the previous
    result.
  - It also discards the faces held for the previous framing, and finds them again where an enhancement needs them.
  - An analysis still in flight is stopped and asked for again at the new framing.
  - The image's zoom and pan go back to fitted.
- **No way to set a framing yet.** Slices 2 and 3 add the surface. This slice is verified with a framing injected in
  tests, and an unframed application behaves exactly as it does today.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. Every behaviour this slice implements is already specified:
- `gui-shell`: the canvas, miniature and navbar show the framing, and the strip does not;
- `gui-images`: renditions carry a framing;
- `gui-enhance`: a run enhances the framed photograph, and changing the framing starts a new run;
- `gui-faces`: faces are found in the framed photograph and discarded when the framing changes;
- `gui-autopilot`: an analysis sees the framing, and a new framing re-asks it.

This slice ports that behaviour to the GPUI `gui`, as the other `gui-*` port slices did, so the change sets
`skip_specs: true`.

## Impact

- **Code:** `crates/gui`, as follows:
  - new: `images/crop.rs`, and the per-image framing state;
  - changed: `images/renditions.rs` and `images/backend.rs` (render, run, detect and suggest);
  - changed: `images/showing.rs` and `images/views.rs`;
  - changed: `navbar.rs` and the miniature in `sidebar.rs`;
  - changed: `enhancements/run.rs`, `faces/` and `autopilot.rs`.
- **Dependencies:** `crates/gui/Cargo.toml` adds the `image` and `crypto` features to the existing `rust-sak` entry.
  The tag is unchanged, and no new crate is added.
- **User-visible:** nothing until slice 3. An application with no framing set renders, runs and analyses exactly as
  before.
