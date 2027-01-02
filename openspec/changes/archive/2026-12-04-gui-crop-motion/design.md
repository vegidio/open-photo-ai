## Context

See proposal.md for the motivation, and the `gui-crop` delta for the behaviour. This section covers only what shapes the
approach.

**How `gui_tauri` moves.** Every animated action calls `react-advanced-cropper` 0.20.1 (over `advanced-cropper` 0.17.1)
with its default transition of 350 ms, `ease-in-out`. Three layers move together:

- the photograph: one CSS `transition` on `translate3d(..) rotate(Adeg) scaleX(±s) scaleY(±s)`;
- the stencil (the crop rectangle): a JS animation loop, with a sine ease-in-out;
- the visible area: the zoom and the fit.

A mirror flips the sign of `scaleX` or `scaleY`, so the CSS interpolation takes it through zero. The fine-rotation
slider passes `transitions: false`.

**The recording.** `gui_tauri` was captured at 60 fps on a 640x360 copy of `fixtures/test.dat`. The frame differences
measured about 0.35 s for every action but the ratio (see below). The recording also showed three things the source
does not:

1. Reset with both mirrors on shrinks the photograph to a point.
2. A quarter turn shears the photograph into a parallelogram, mirrored or not (the side-by-side of task 5.2 showed it
   without any mirror too). This is how the browser falls back to interpolating a matrix.
3. On Reset the rectangle snaps in about 100 ms. A second `setCoordinates` call ends the first animation early.

The spec keeps (1) and drops (2) and (3), at the owner's decision.

**Found in the side-by-side (task 5.2).** Recorded at 60 fps on both `fixtures/test.dat` and the 640x360 copy,
`gui_tauri` does not animate a ratio: the stencil reaches the new ratio in one frame, whatever the source above
suggests. The owner kept the animation, so it is a fourth recorded difference.

**What `gui` has today.** `crop/cropper.rs` is raw GPUI; `crop/mod.rs` gives the reasons. Every operation changes the
`Model` (`crop/geometry.rs`) at once and calls `notify`. `Layout` maps the model's turned extent onto the pane.
`crop/turned.rs` mirrors and turns the photograph on the CPU through `rust_sak::image::rotate`. It always draws the
latest request, uses 1024 px drafts during a burst, and lands the full-size turn after 150 ms of quiet. The CPU does
the turning because the pinned GPUI cannot draw a transformed image: `PolychromeSprite` has no transformation. SVG
sprites have one, but they are monochrome.

## Goals / Non-Goals

**Goals:**

- One mechanism for all four actions, so that a turn, a mirror and a reset combine whatever the state. That includes a
  mirror on a leaning photograph and a reset that unwinds a turn and two mirrors at once.
- The `Model` stays the single truth about the framing. Animation is a view over it, as `Zoom` already is.

**Non-Goals:**

- Animating the slider, drags, typed dimensions, the swap, zoom, or the dialog's opening and closing.
- A GPU path for transformed images. That would need a GPUI with a sprite transform, which means a Kit upgrade, its
  own change.
- Changing what any action produces: `geometry.rs`'s rules stay as they are.

## Decisions

### D1. Animate a *pose* in screen space; the model jumps at once

Each action still changes the `Model` at once, so `crop()`, the dimension fields and Apply see the result immediately
(spec: "Applying during an animation"). What animates is a `Pose`, the drawing of the model:

| Field | Meaning | Interpolated as |
|---|---|---|
| `degrees` | the photograph's total turn | linear, along the path the action took |
| `mirror` | `(sx, sy)`, each in [-1, 1] | linear per axis, so a mirror passes through 0 |
| `centre` | the photograph's centre, in window pixels | linear |
| `scale` | window pixels per photograph pixel (fit x zoom) | linear |
| `rect` | the crop rectangle's window bounds | linear (Kit's `Bounds<Pixels>` impl) |

**Screen space, not model space.** The rectangle's model coordinates are in the turned extent, and a turn changes that
extent. Halfway through a quarter turn there is no model space in which both the start and the end are rectangles.
Window pixels are stable across the turn. They are also what `gui_tauri` interpolates: CSS translates and the
stencil's `left/top/width/height`.

**Degrees.** The target pose carries the *unwrapped* angle: the previous drawn angle plus the delta the action applied.
A reset from 90 degrees therefore runs 90 to 0, and a quarter turn from 350 runs 350 to 360, not back to 0. That is
the spec's "back by the shortest way", and it is `applyRotation`'s rule.

**No shear, by construction.** The drawn linear map is always composed from interpolated scalars as
`rotate(degrees) x scale(sx, sy)`, in that order, so the mirror is applied in the photograph's own frame. That is the
order `Model::to_turned` uses, and it makes the spec's "narrows along its own lean" hold. A matrix is never
interpolated, which is what sheared the photograph in WebKit.

- *Rejected:* interpolating the 2x2 matrix. That reproduces the shear the spec rules out, and passes through singular
  matrices other than the intended one.
- *Rejected:* animating the `Model` itself, i.e. stepping its turn and mirrors per frame. Readers would see in-between
  framings, Apply could record one, and every step would emit `CropperChanged` and re-clamp the rectangle.

### D2. Kit's `base::motion::transition_with_status` drives the pose

`Pose: Interpolate + PartialEq`. During render, the cropper computes the target pose from the model and the last
measured layout, then samples it through `transition_with_status`. The channel key is the cropper's own. The policy:

- **For the four actions:** `Transition::new(350 ms)` with GPUI's `ease_in_out` and
  `ReducedMotion::Finish`. The operation sets a one-shot `animate` flag that the next render consumes.
- **For every other change** (slider, drag, zoom, typing, swap, a resize of the pane): the same channel with a
  zero-duration policy. Kit then adopts the target at once and resets the transition's start point (motion.rs,
  `sample_transition`). Mixing the two on one channel is what keeps a drag after an animation from starting a stale
  animation.

What Kit's transition gives for free:

- **Retargeting from the drawn value.** An action mid-animation starts from where the pose is (spec: "A second action
  during an animation").
- **Reduced motion.** `Finish` reads `cx.reduce_motion()`, so the platform setting is honoured without platform code
  here.
- **Frame requests.** It calls `request_animation_frame` itself while running.

This follows the drawer's choice in `gui-images-2-drawer` D2, which also refused GPUI's `with_animation` because it
restarts from scratch on every change.

- *Rejected:* a hand-written tween in `Cropper` (start instant, from/to, its own frame loop). It would duplicate
  retargeting and reduced motion, and get them subtly different from the drawer.

`MotionStatus` is kept from each render as `moving: bool`. It gates input (D5) and the hand-over of the picture (D4).

### D3. `rust-sak` gains a general linear warp; `rotate` becomes one case of it

The `rust-sak` feature in use is `image`, already enabled by `gui` at `26.12.0`. Searched for a warp: `src/image/`
has `rotate` and nothing else geometric; `fit` is a resize. `rotate` maps each output pixel back through the inverse
rotation and samples bilinearly, weighted by alpha. It keeps the bit depth, and it leaves the uncovered canvas
transparent on a canvas expanded to the bounding box.

A pose needs the same thing with a general 2x2 matrix: a mirror-scale that may pass through 0, then a turn.

The gap is general-purpose: any project that previews a transform wants this. So it goes into `rust-sak`, as the
project rules require, and not into `gui`:

- a new public function in `rust_sak::image` that maps an image through a 2x2 linear map about its centre, onto the
  canvas expanded to the result's bounding box (at least 1x1, so a squash to zero answers a one-pixel line rather than
  an empty image), with `rotate`'s sampler, alpha rule and bit-depth rule. Its name and signature are settled in
  `rust-sak`'s own review; `transform(image, [[a, b], [c, d]])` is the working shape;
- `rotate` re-expressed on it for every angle except the exact quarter turns. Those keep the `image` crate's exact
  rotations, so `rotate`'s output does not change;
- tests: identity, mirrors equal `imageops::flip_*`, rotation equals today's `rotate` output, a zero-scale axis, alpha
  at the edges, 16-bit and f32 survive;
- the module README.

As first planned, it was to ship as `rust-sak` `26.12.1`, the next tag after `26.12.0`. All five manifests (`opai`, `gui`, `gui_tauri`, `cli`,
`perf`) and `Cargo.lock` move to it in one step. Two tags would put two copies of the `image` crate in the graph, and
`opai`'s `DynamicImage` would stop being `rust-sak`'s. **`gui_tauri`'s `Cargo.toml` is edited by that one line only.**
The owner approved this exception to the freeze, following `abc508e`. Pushing the tag is a release, so the tasks stop
for the owner's go-ahead before it.

**Amended at the release checkpoint (owner's decision):** no `26.12.1` was cut. The warp was committed to
`rust-sak` `main` (`d6da163`) and the existing `26.12.0` tag was moved onto it and force-pushed. Every manifest
already pinned `26.12.0`, so only `Cargo.lock` changed, and `gui_tauri` needed no edit: the freeze exception above
went unused.

`opai` and `cli` get no code change. No third-party crate is added. `imageproc` has `warp`, but it duplicates
`rust-sak`'s `image` module, and its sampler weights neither alpha nor depth the way `rotate` does.

### D4. `Turned` draws in-between frames from the draft, and holds the full-size result until the motion ends

`Turned` already keeps a 1024 px draft, always draws the latest request, and releases replaced sprites from the
atlas. It gains a second kind of request:

- **`settle(transform)`**: what `request` does today. It is asked **at the moment of the action**. The full-size turn
  takes about 140 ms at 3072 px (D7 of the crop change), less than the 350 ms of motion, so it is normally ready when
  the motion ends.
- **`frame(linear map)`**: a warp of the draft through the pose's sampled map, on the background executor. A newer
  frame request replaces an older one that has not started.

The cropper draws the latest landed `frame` while `moving`, and the settled image once the motion has finished.
Whichever it draws is placed by the pose, so an action that changes no turn or mirror, and so starts no frames (a
reset that only returns the magnification, or a ratio whose zoom clamp moves the view), still slides the settled
image with the rectangle instead of snapping it. If the
settled image is not ready by then, the last frame stays up until it lands, which matches today's behaviour after a
turn.

**Painting a frame.** The frame's canvas is the bounding box of its warp, centred on the photograph's centre. It is
painted at the pose's `centre`, sized by the pose's `scale` and the frame's own extent. A frame that lands one render
late is therefore drawn a frame's worth of angle behind, but never misplaced. The clip stays the boundary
(`ClippedBackground`), as `gui_tauri` clips its moving photograph.

**Sprites.** Each frame is a new sprite of up to 4 MB at 1024 px. The previous frame is released from the atlas when
it is replaced, as `release_drawn` does today, so there are at most two alive.

### D5. No drag starts while the pose is moving

`press` returns early while `moving`, which is `gui_tauri`'s `disabled: transitions.active`. The wheel and the pinch
are ignored for the same span. A zoom would retarget the pose with zero duration and cut the animation off.

## Risks / Trade-offs

- **[A 1024 px warp misses the frame budget on slower machines]** → The frame request always draws the latest result,
  so a slow warp lowers the frame rate rather than adding lag. A release-build measurement (an ignored test beside
  `turn_speed`) picks the draft bound: 1024 if the median warp is at most 16 ms, otherwise 768.
- **[The photograph is softer while it moves]** → Accepted by the owner. The full-size image lands at the end.
- **[A frame lands a render late, so the photograph trails the rectangle by one frame's angle]** → At 60 Hz and 90
  degrees over 350 ms that is about 4 degrees for one frame, and only while moving. The alternative, holding the
  rectangle to the frame's pose, makes the rectangle stutter whenever a warp is slow.
- **[Reduced motion is only as good as Kit's platform reading]** → Kit owns it. If a platform reports nothing, the
  animations run there, which is `gui_tauri`'s behaviour everywhere.
- **[The `rust-sak` release blocks the `gui` work]** → The tasks order `rust-sak` first. The warp's behaviour is fixed
  by its tests before the tag, so `gui` builds against a settled API.
- **[Editing `gui_tauri/Cargo.toml` breaks the freeze]** → Did not arise. Moving the existing `26.12.0` tag (D3's
  amendment) left every manifest as it was, so `gui_tauri` is untouched.

## Migration Plan

No data or settings change. Rolling back means reverting the `gui` commit. The `rust-sak` tag can stay: the new
function is additive, and `rotate`'s output is unchanged by its tests.

## Validation

- **Validated:** macOS (Apple Silicon). That is the platform of the `gui_tauri` recording and of the side-by-side
  check.
- **Untested:** Windows and Linux, including how each reports reduced motion through Kit.
- No execution provider is involved. Nothing here touches models, sessions or memory budgets.

## Open Questions

None. The one open question, the draft bound for the in-between frames (1024 or 768), was settled at 1024 by task
4.5's release-build measurement: a median warp of 7 ms (p95 about 15 ms) against a budget of 16 ms. The numbers are
recorded in `turned.rs`'s docs.
