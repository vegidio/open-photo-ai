## Context

See proposal.md - Why. The behaviour is specified across `gui-crop`, `gui-shell`, `gui-images`, `gui-enhance`,
`gui-faces` and `gui-autopilot`. This document covers only how the GPUI `gui` comes to honour it.

Relevant parts of `crates/gui` today:

- **Per-image state is keyed by path and pruned from `Files`.** `Views` (zoom and pan) and `Faces` follow this
  rule. `ImageRecord` describes the file: path, identity (a hash of every byte), dimensions and size.
- **`Backend` is the one seam to the platform.**
  - `Native` decodes through a decoded cache (`images/decoded.rs`) and reduces into a byte-bounded `Renditions`
    cache, keyed by `Rendition { identity, bound }`.
  - A run (`run_chain`), the picker's detection (`detect_faces`) and an analysis (`analyse`) all load their input
    through one function, `load_verified(pipeline, path, identity)`. It refuses a file whose bytes changed.
- **`Run` re-runs whenever `Wanted { path, identity, operations, provider, choice }` changes.** It holds one result
  (`Held`) for the current image.
- **`Faces` keeps one `ImageFaces { identity, found, choice }` per path.** It refuses a record whose identity is not
  the open record's.
- **`Showing`, behind the canvas, the compare view and the miniature,** asks for a `Rendition` of the current
  record's identity and fits it at `record.dimensions`. The drawer's strip asks for its own thumbnails.

What constrains the approach:

- **GPUI cannot rotate an image.** `PolychromeSprite`, the primitive `paint_image` emits, carries no
  `TransformationMatrix`; only monochrome (SVG and glyph) sprites do. Anything that draws a turned photograph has to
  be handed pixels that are already turned. This slice draws only *applied* framings, so it needs nothing more. The
  interactive preview is slice 2's problem (see Slices).
- **`gui_tauri`'s seam is reference, not code to share.** Its `images/crop.rs` (the composition, the identity rule
  and its tests) carries over almost unchanged, because none of it is a webview workaround. What does not carry
  over:
  - the `opai://` URL's six-field encoding;
  - the serde `Wire` shape;
  - the "a crop that cannot be parsed is refused" path.

  All three exist only because a framing crossed IPC. Here a framing is a Rust value from end to end.

## Goals / Non-Goals

**Goals:**

- One `Crop` value and one composition (`frame`/`cropped`). Every reader of a framed photograph reaches it through
  them.
- Every reader the specs name follows the image's framing: the canvas and the compare view's original, the
  miniature, the navbar, a run, both detections, an analysis, and the Select faces dialog's picture.
- With no framing set, behaviour is unchanged: the same renditions, identities and runs as today.

**Non-Goals:**

- Any way for a user to set a framing: the cropper is slice 2, the dialog and the miniature's button slice 3.
- Persisting framings across launches. The reference keeps them in memory, and so does this.
- Export. It is not ported to `gui` yet. When it is, it reads the same per-image framing through the same loader.
- Analytics (`crop_applied`): an event fired when a framing is applied, so it belongs with the Apply action in
  slice 3.

## Slices

The `gui-crop` series ports Crop/Rotate (design screen 19) to the GPUI `gui`. It is three slices, in order:

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-crop-1-seam` | The `Crop` value and its composition, each image's framing, and every reader following it (canvas, compare, miniature, navbar, run, detections, analysis, faces dialog). Verified with an injected framing; no UI. | - | **current** |
| 2 | `gui-crop-2-cropper` | The cropper element, in raw GPUI. The photograph turned and mirrored on the CPU (`rust_sak::image::rotate` on a bounded rendition, off the main thread, latest wins). The rectangle with its outline, thirds grid and eight handles. Moving and resizing with clamping, the minimum size and a locked ratio. Wheel and pinch zoom, clipped to what the rectangle can reach. Includes measuring how fast the rotation is during a slider drag. | 1 | pending |
| 3 | `gui-crop-3-dialog` | The Crop/Rotate dialog. Title bar and the dotted surface. The ratio grid with inverses. Width and height in the photograph's pixels, and their swap. The -90..+90 slider with 15-degree marks, the quarter turn and both mirrors. Reset, Cancel and Apply (Apply writes slice 1's framing). Re-opening on the recorded framing. The miniature's Crop/Rotate button, `crop_applied` analytics, and i18n in every locale. Removes slice 1's `expect(dead_code)` markers on `Crop::new`, `Framings::set` and `framings::set`, which the dialog brings into use. | 1, 2 | pending |

Decisions carried in from the series discussion:

- Applying a framing keeps the image's enhancement list and re-runs it on the framed photograph, as `gui_tauri`
  does. Faces are found again where needed, and an analysis still in flight is asked again (D6, D7).
- The design's screen 19 dims the area outside the rectangle. `gui_tauri`, which outranks the design artifact, does
  not, and `gui-crop` says it must not. Slice 2 follows `gui-crop`.

## Decisions

### D1. Where it lives: `gui`, not `opai`

`cli` has no framing and no plan for one, and the framing's coordinate space is defined by one window's widget. That
makes it GUI logic under the project's "would both front ends need it?" test. The reference application keeps every
one of its crop sites under its GUI as well.

`frame`/`cropped` take and return `opai::Picture`/`DynamicImage`, so promoting them into `opai` later is a move, not
a rewrite. That happens in the change that gives them a second front end, not in anticipation of one.

### D2. `Crop`: re-derived from `gui_tauri`'s, minus the IPC

`images/crop.rs` holds:

- **`Crop { flip_horizontal, flip_vertical, millidegrees: i32, left, top, width, height }`**, with:
  - private fields and one constructor, `Crop::new`, which refuses a rectangle with no area;
  - `width()` and `height()`;
  - `scaled(factor)`;
  - one private `rotation_degrees()`.
- **`frame(&DynamicImage, Crop) -> Cow<DynamicImage>`.** It flips, flips, turns, then cuts. With no turn it cuts
  first and flips only the cut. It never fails: the rectangle is clamped inside the picture, with at least one pixel
  on each edge. `Cow::Borrowed` means the framing changes nothing.
- **`cropped(&Picture, Crop) -> Picture`.** A framing that changes nothing answers the source picture, identity
  included. Any other answers `Picture::new(path, framed, identity_of(source, crop))`.
- **`identity_of(source, crop)`**, made `pub(crate)`. It is `xxh3_string("{source}|crop|{millidegrees}|...")`, the
  same fold as the reference. The window needs it without pixels (D6).

**Why the turn is integer millidegrees:** a `Crop` is part of three keys here (`Rendition`, `Wanted` and the derived
identity), and `f64` is neither `Eq` nor `Hash`.

**Why the rectangle is in the turned picture's coordinates, at the file's full resolution:** that is what the
reference's widget reports and what `gui-crop` specifies ("in the photograph's own pixels"). Slice 2's cropper is
built to report it that way.

The tests carry over from the reference:
- refusal of a rectangle with no area;
- the cut-before-flip equivalence;
- a turn exposes transparent corners;
- clamping;
- one identity per framing;
- an unchanged framing keeps the source's identity;
- `scaled` keeps a legal crop.

*Alternative considered:* `Option<f32>` degrees with a hand-written `Hash`. Rejected: equality on floats leaks into
every key, and the reference already paid for this decision.

### D3. Each image's framing: a `Framings` entity keyed by path

This is a global entity beside `Views` and `Faces`, and it follows their rules:
- keyed by path;
- pruned when `Files` drops a path;
- writers are GPUI-free and answer whether anything changed.

Its methods:
- **`set(&files, path, Option<Crop>)`.** It normalises a framing that changes nothing to `None`. That test needs the
  record's dimensions: no flips, no turn, origin at zero, and the rectangle at least the file's size. It refuses a
  path that is not open.
- **`get(path)`.**

Two helpers are what every reader uses, so none of them spells the rule a second time:
- **`framed_identity(record, framings)`** gives `identity_of(record.identity, crop)`, or the file's own identity when
  the image has no framing.
- **`framed_dimensions(record, framings)`** gives `(crop.width(), crop.height())`, or `record.dimensions`.

*Alternative considered:* a `framing` field on `ImageRecord`. Rejected: the record describes the *file*, and the
drawer's strip must keep reading the file (`gui-shell`: "the strip of open images is drawn uncropped"). Every
observer of `Files` would also be woken by a framing change.

### D4. Renditions key on the framing, and a bounded one reduces first

`Rendition` gains `crop: Option<Crop>`, so the cache keys on it with no invalidation to reason about. The meaning of
`Rendition.identity` does not change: it stays the file's identity, which `render_blocking` still checks against the
decoded picture.

For a rendition with a crop, `render_blocking` works as follows:

1. Decode through the decoded cache, as today.
2. Reduce the whole photograph so the *framing's* longest edge lands at about the bound. The factor is
   `bound / max(crop.width, crop.height)`, capped at 1.
3. Frame the reduced copy with `crop.scaled(factor)`.
4. Bound the result once more, because rounding can leave it a pixel over.

This is the reference's order. It means a 60-megapixel file is never rotated in order to fill a 144px miniature.
`Crop::scaled` exists for this.

`render_picture` (enhanced results) needs no crop. A result is already the framed photograph's, under its own
derived identity.

The strip keeps asking with `crop: None`.

### D5. Readers of the picture: `Showing`, the miniature and the navbar

- **`Showing` follows `Framings`.** It asks for `Rendition { identity: record.identity, bound, crop }` and fits at
  `framed_dimensions`. The canvas, the compare view's *original* pane and the miniature all draw through it, so all
  three follow. A framing change is a new rendition key, so the old sprite stays drawn until the new one lands, as on
  any zoom change.
- **The Select faces dialog** asks for its picture with the image's crop, because the faces' coordinates are in the
  framed photograph (`gui-faces`).
- **The navbar** reports `framed_dimensions`, times the list's scale when it enlarges. On hover it shows the file's
  size, the framing's (only when one is set) and the output's. This replaces the "The framing's arrives with Crop"
  placeholder in `navbar.rs`.
- **A framing change returns that image's view to fitted** (`Views::set(path, FITTED)`). The pan and zoom were
  measured against a photograph of a different shape. The reference does the same on Apply. It is done here, where
  the framing changes, rather than in slice 3's Apply button, so every way a framing can change gets it.

### D6. A run, a detection and an analysis load through one framed loader

`load_verified(pipeline, path, identity)` becomes `load_framed(pipeline, path, identity, crop)`:

1. Decode and check the file's identity, as today.
2. If there is a crop, `cropped` the picture on the same blocking thread.

`RunRequest`, `SuggestRequest` and `Backend::detect` each gain `crop: Option<Crop>`, filled from `Framings` where the
request is built. There is no other route to the loader, which is the property `Backend`'s documentation already
claims.

Because `cropped` derives the identity `opai` keys its run store on, returning to a framing serves the earlier
chain, detection or analysis from that store. Nothing in `gui` caches this.

**Run.**
- `Wanted` gains `crop`, so a framing change is a different run. That one rule is "changing the framing starts a new
  run" (`gui-enhance`).
- `Held` records the crop it was made at. A held result from another framing is let go, exactly as a result from
  another identity is today.
- The image's list is untouched. This is the "keep the stack and re-run" decision.

**Faces.**
- `ImageFaces.identity` stores the *framed* identity (D3's `framed_identity`).
- `Faces::record` compares against the framed identity of the open record and framing. A late answer for the
  previous framing is therefore refused by the same check that already refuses a rewritten file.
- On a framing change, `Faces` drops `found` for that path but keeps the `choice`. The `gui-faces` rule is "already
  recorded at *any* framing": the choice holds exceptions keyed by a bounding box in the framed photograph, so a face
  at another framing lands at other coordinates and takes the default, and returning to a framing finds its
  exceptions again.
- The existing triggers then find faces again where an enhancement needs them: the run's own detection, or the
  picker's when its panel is open.
- `detecting` keys on the framed identity.

**Autopilot.**
- An analysis in flight records the crop it was asked at.
- A framing change for that path cancels it and asks again at the new framing, as `gui-autopilot` requires.
- If Autopilot is switched off by the time it looks again, the analysis is only cancelled and not asked again,
  as when Autopilot is switched off with no framing change.
- `record_faces` after a face-recovery suggestion records against the framed identity.
- Autopilot still analyses only a photograph that has never had a list. A framing change on an image that already
  has a list never starts an analysis.

### D7. Order of effects when a framing changes

`Framings::set` notifies, and its observers then act:

1. `Views` resets the path to fitted.
2. `Faces` drops `found` for the path.
3. `Autopilot` cancels and re-asks, if an analysis is in flight for the path.
4. `Run` recomputes `Wanted`, which now differs by its crop, and starts the run. The run's own detection then supplies
   the faces again.

`Run` already observes `Faces` (gui-enhance-5), so the order between steps 2 and 4 is not significant: `Wanted`
carries the choice, not `found`.

### D8. `rust-sak` and other crates

`crates/gui` enables the `image` feature (for `rotate`) and the `crypto` feature (for `xxh3_string`) on its existing
`rust-sak` entry. The tag stays 26.12.0. `opai` already builds both, so `Cargo.lock` gains no crate.

No third-party crate is added. The `image` crate's own `crop_imm` and `apply_orientation` do the cut and the flips,
reached through `DynamicImage` so a 16-bit RAW keeps its depth.

## Risks / Trade-offs

- **[Rotating at full resolution for a run is expensive]** A 60 MP turn is about 240 M samples before the first
  model runs. → It runs on the blocking thread that already decodes the file, and `opai`'s run store serves a
  framing that was already processed. A run was already seconds long, and the reference has the same cost.
- **[A framing change sets off several effects at once]** These are a run, a detection and maybe an analysis. → Each
  was already cancellable or deduplicated per path. D7 fixes the order, and GPUI tests drive one framing change and
  count the backend calls.
- **[The framed identity is derived in two places]** It comes from `cropped` on the pixel side and from
  `framed_identity` on the window side. → Both call the same `identity_of`. A test asserts that the identity a
  scripted run is handed equals `cropped(source, crop).identity()`, which the reference tested on the same terms.
- **[Nothing in the running application exercises this slice]** → This is accepted for one slice. GPUI tests inject
  a framing through `Framings::set`, and `#[ignore]` native tests run a framed chain and a framed detection on
  `fixtures/test.dat`. Slice 3 is where the side-by-side comparison with `gui_tauri` happens.
- **[The canvas briefly draws the old framing]** It stays on screen until the new rendition lands. → This is the
  same behaviour as a zoom-level change today. The new rendition of a modest bound arrives in milliseconds.

## Validation

- Platform: macOS (Apple Silicon) only. Windows and Linux are untested by this slice. Nothing in it is
  platform-specific: no new GPUI drawing, only pixels and keys.
- Execution providers: the `#[ignore]` native tests (framed chain, framed detection) run on CPU and CoreML. CUDA and
  TensorRT are untested; the framing happens before any session is acquired and does not depend on the provider.
- No model sessions, memory budgets or providers change ownership or lifetime. The framing is applied to the input
  picture before `opai::process` / `Opai::execute` acquire anything.
