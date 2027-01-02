## Context

See proposal.md for why. What exists in `gui` today, after slice 1 (`gui-file-menu`):

- **The preview** (`preview.rs`):
  - it draws each pane as a centred flex box holding a plate, `img(RenderImage)` sized by
    `fit_inside(pane, dimensions, true)`, in an `overflow_hidden` pane;
  - Split overlays the enhanced pane in a clip box at the divider;
  - `follow` asks `Showing` for the current image at `canvas_bound(pane long edge × scale factor)`, the next power of
    two and at least 256;
  - `Showing::follow` asks for nothing when the shown rendition of the same identity is at that bound or larger.
- **The rendition cache** (`images/renditions.rs`) is a `Budgeted` cache of 512 MiB. A single rendition over its
  128 MiB share (about 5800 px square) is neither kept nor answered.
- **The drawer** (`drawer/mod.rs`) already draws the zoom row:
  - a `SliderState` from 1 to 8 in 0.1 steps, keyed `drawer-zoom`, with − and + Ghost buttons;
  - all three are disabled through `LIVE.zoom = false`.
- **The slider wrapper** (`ui/slider.rs`) documents that the zoom's value bubble and hover ring arrive "with the
  zoom itself".
- **The sidebar** (`sidebar.rs`) draws the miniature at `fit_inside(area, dimensions, false)` with no outline.
- **`Files::close` and `close_all`** exist (slice 1).
- **GPUI** delivers `ScrollWheelEvent` for the wheel and for two-finger trackpad scrolls, and a separate
  `PinchEvent` (position, delta, phase) for trackpad pinches.
- **The reference** (`gui_tauri` `stores/transform.ts`, `features/preview/geometry.ts`, `PreviewImage.tsx`):
  - transforms keyed by image identity, each with a scale and a pixel position;
  - `ZOOM_WHEEL_STEP` is 0.05 per wheel event whatever its magnitude, and a pinch arrives as ctrl-wheel;
  - `ZOOM_BUTTON_STEP` is 0.5;
  - `constrain` centres an axis that fits and clamps one that overflows;
  - the anchor is the point under the pointer for the wheel, and the pane's middle for the slider;
  - the drag is coalesced per frame;
  - the cursor is `grab`, and `grabbing` while dragging;
  - the miniature's viewport is a `border-2 border-white` box at fractions of the miniature;
  - the preview draws the original at full size (`renditionFor(file, 0)`).

## Goals / Non-Goals

**Goals:**
- One view per open image, read by the canvas, the drawer's slider and the miniature, written by the slider, the
  buttons, the wheel, the pinch and the pan.
- Pure, unit-tested geometry for zooming about a point, clamping and the viewport, independent of pane size.
- Sharp zoomed pixels within the existing cache's limits, with no full-resolution decode held per pane.

**Non-Goals:**
- Inertia or momentum on pan.
- Keyboard zoom shortcuts, which the reference does not have.
- Re-fitting on crop, which comes with Crop/Rotate.
- Tiling or region renditions for photographs beyond the 128 MiB share. See Risks.

## Decisions

### D1. A view is a scale and the photograph point at the pane's centre

`View { scale: f32, centre: Point<f32> }`:
- `scale` is in [1, 8], where 1 is fitted;
- `centre` is the point of the photograph drawn at the middle of the pane, as fractions in [0, 1].
- `View::FITTED` is `{ 1.0, (0.5, 0.5) }`.

The reference stores a pane-pixel position and re-resolves it whenever the pane or the scale changes. A
photograph-relative centre is chosen instead, because it makes three spec rules true by construction rather than by
reconciliation:

- **Both panes look together.** Every pane derives its offset from the same view and its own size, so Side by Side
  halves and Split's full-width panes agree with nothing to synchronise.
- **The view carries across comparisons and window resizes** without the reference's "previous drawn" bookkeeping.
- **The miniature's outline** is a function of the view and one pane's aspect ratio.

*Alternative considered:* porting the reference's pixel position and `resolve`. It is rejected because its
correctness depends on which pane last wrote, which is exactly what the reference's comments spend paragraphs
guarding.

### D2. Pure geometry in `images/views.rs`

All functions take the pane size and the fitted size `fit_inside(pane, dimensions, true)`, and are unit-tested:

- `clamp(view, fitted, pane) -> View`:
  - clamps `scale` to [1, 8];
  - for each axis, if `fitted × scale` is at most the pane, the centre is 0.5 (centred);
  - otherwise the centre is clamped to [h, 1 − h], where h = pane / (2 × fitted × scale), so no edge comes inside.
  - This is the reference's `constrain`, restated in fractions.
- `offset(view, fitted, pane) -> Point<Pixels>` is where the plate's top-left sits:
  `pane / 2 − centre × fitted × scale`.
- `zoom_about(view, new_scale, anchor_in_pane, fitted, pane) -> View` keeps the photograph point under
  `anchor_in_pane` fixed, then clamps.
  - The slider and buttons pass the pane's middle, which leaves the centre unchanged except for clamping.
  - The wheel and pinch pass the pointer.
- `pan(view, delta_px, fitted, pane) -> View` sets centre −= delta / (fitted × scale), then clamps.
- `viewport(view, fitted, pane) -> Bounds<f32>` is the visible part as fractions of the photograph, clipped to
  [0, 1]. It is the whole photograph when fitted.

### D3. A `Views` entity beside `Files`, keyed by path

`Views` is a global GPUI entity created in `images::init`:
- `HashMap<PathBuf, View>` plus the last published `viewport: Option<Bounds<f32>>`.
- `get(path)` returns `FITTED` when the path is absent.
- `set(path, view)`.
- It observes `Files` and drops every key that is no longer open. That covers `close`, `close_all` and any future
  remover in one rule, so "a closed image's view is forgotten" cannot be bypassed.

**Separate from `Files`, not a field on its records,** because a pan writes at frame rate. Everything observing
`Files` (the strip, the navbar, the sidebar, select-all) would re-render on every frame. Only the preview, the
drawer's zoom row and the miniature observe `Views`.

**Keyed by path, not identity** as the reference does:
- `Files` admits each path once, and a reopened path is a new admission after its key was dropped, so path is
  unique per open image;
- a record whose identity could not be computed still has a path.

### D4. Zooming from the drawer

- `LIVE.zoom` becomes `true`.
- The drawer reads the current image's view from `Views` each render and sets the `SliderState` value when it
  differs. That makes the slider follow the wheel and image switches.
- A `SliderEvent::Change` from the user writes `zoom_about(view, value, pane centre)`.
- The buttons write `scale ∓ 0.5` through the same path. `clamp` holds at the ends, and an unchanged result writes
  nothing, which is the spec's "a step that would change nothing changes nothing".
- The drawer does not know the pane size. It writes a scale-only request, and the preview, which knows the pane,
  applies `zoom_about` about the pane's middle.
  - Concretely, `Views::zoom_to(path, scale)` sets the scale and keeps the centre of the view *as last drawn*: the
    clamped view the preview publishes beside the viewport (D9), not the stored one, so the point drawn in the
    middle stays there even when the pane had clamped the stored centre. The preview's `clamp` at draw time fixes
    any edge, and the centre is the middle anchor by D1, so this is exact. A request that changes no scale writes
    nothing.

The value bubble is added to `ui/slider.rs`: `drawer.zoomScale` with the value rounded to one decimal, shown
above the thumb while hovered or dragged. It reuses the tooltip bubble that `ui::tooltip` already draws for the
comparison control.

The thumb's `hover:ring-4` is drawn on every enabled slider, not only the zoom, because the reference's shared
`components/ui/slider.tsx` puts it on every thumb. The bubble stays opt-in, as the reference's `formatValue` is.

### D5. Wheel and pinch: a fixed 0.05 step per event, as the reference does

- Each pane registers `on_scroll_wheel`. The sign of the vertical delta picks the direction (up zooms in), and the
  step is `ZOOM_WHEEL_STEP = 0.05` whatever the magnitude. This keeps parity with the reference, including the
  surprise that a two-finger trackpad scroll zooms.
- `PinchEvent` takes the same 0.05 per event in the sign of its delta. The reference's webview delivered a pinch as
  ctrl-wheel events at that same fixed step. GPUI (`gpui-pre` 0.3.14, `PinchEvent::delta`) documents a positive
  delta as zooming in, so a pinch out zooms in.
- The anchor is the pointer, in the pane's own coordinates.
- Both handlers stop propagation, so nothing behind the canvas scrolls.
- The sidebar and the drawer register nothing, so wheel events there do not zoom.

*Alternative considered:* a pinch proportional to its delta (`scale × (1 + delta)`). It would feel smoother than the
reference, but the project's rule is parity of feel. It is noted under Open Questions as a possible follow-up, not
built.

### D6. Pan by GPUI drag, coalesced to the frame

- A press on a pane starts a drag with a `PanDrag` marker and a zero-size view, the same pattern as the divider's
  `DividerDrag`.
- `on_drag_move::<PanDrag>` accumulates the pointer delta and writes `pan(...)` once per frame, through
  `cx.on_next_frame`. The reference coalesces to one store write per animation frame for the same reason: each
  write re-renders both panes.
- The divider's own drag still wins over its line and handle, which stop the press from reaching the pane.
- The cursor is `CursorStyle::OpenHand`, and `ClosedHand` while a pan drag is active. These are the reference's
  `grab` and `grabbing`.
- A fitted image clamps to centred, so dragging it visibly does nothing.

### D7. The pane draws the plate at `fitted × scale`, positioned at `offset`

- The plate becomes absolutely positioned at `offset(clamp(view))`, sized `fitted × scale`, inside the existing
  `overflow_hidden` pane.
- The flex centring is no longer used for the plate: `offset` centres it at 1x.
- Split's overlay already lays the enhanced pane out at the full inset width, so both panes resolve the same
  offset.
- **The clamped view is never written back.** Clamping happens only when drawing. The stored view changes only
  through a user's zoom or pan, and those writers start from the clamped view, as every reference writer constrains
  before storing. A resize or a change of comparison writes nothing. So a centre that a smaller pane clamped (the
  window shrinking, or Full → Side by Side) comes back when the pane grows again, as in the reference.

### D8. Renditions on a whole-level ladder: one rendition per level from 1x to 8x

The bound asked for is `ladder_bound(pane long edge in device px, scale, photo long edge)`:

```
level  = ceil(scale), clamped to 1..=8       (1.0 -> 1, 1.05 -> 2, 2.0 -> 2, 2.4 -> 3)
base   = canvas_bound(pane long edge × scale factor)   (today's power of two, unchanged)
bound  = min(base × level, photo long edge, share cap)
```

- **Ceiling, not floor.** The image drawn is never larger than the rendition behind it once the level's rendition
  has arrived. With floor, zooming to 1.9x would draw a 1x rendition at almost double its size.
- **The base keeps today's power-of-two rounding**, so level 1 is exactly today's fitted bound. The fitted size is
  the ladder's first rung. Window resizes still do not re-render for every pixel of the resize.
- **The share cap** is the largest long edge whose rendition, at the photograph's aspect ratio and 4 bytes per
  pixel, fits the 128 MiB share. Clamping before the bound becomes a cache key means every level above the cap is
  the same key. So a large photograph asks once and stops, and the cache never holds the same pixels twice under
  two bounds.
- **Capping at the photograph's own long edge** makes "level 8 of a small photo" the original, not an enlargement.
- `Showing::follow` already keeps whatever larger rendition it has, so zooming out never asks for less. It also
  drops an in-flight request when a new bound is wanted, so a fast wheel from 1x to 4x ends on the level-4 request.
  The superseded renders finish into the cache and are not wasted if the user zooms back.
- Until the level's rendition arrives, the plate draws the shown rendition at the new size. This is the same "keep
  drawing what is shown" rule `Showing` already applies to comparison changes.

*Alternatives considered:*
- the reference's full-size original, rejected for the share and texture limits;
- power-of-two levels and 1.5x levels, both discussed and replaced by whole levels at the user's choice for a
  smoother sharpening as the image grows;
- region or tile renditions, rejected as far more machinery for photographs beyond the share.

### D9. The miniature's outline

- The preview publishes `viewport(view, fitted, pane)` into `Views` after layout, for the enhanced (right-hand)
  pane, as the reference's enhanced pane does. It publishes the clamped view it drew alongside, for the drawer's
  zoom (D4). It only publishes when the value changes, to avoid a notify loop.
- The sidebar observes `Views` and draws an absolute `border_2` white box at those fractions of the miniature's
  drawn size, over the image, not taking presses.
- When fitted, the viewport is (0, 0, 1, 1), so the outline surrounds the whole miniature.

## Risks / Trade-offs

- **Photographs beyond the 128 MiB share are soft at high zoom.** A 50 MP image caps near 7000 px on its long edge,
  so past about 3–4x on a 2048-device-pixel pane it is upscaled. → Accepted by the user. Raising the share or
  region renditions would be a later change.
- **Many levels means more decodes per zoom gesture**, up to seven extra renders from 1x to 8x. → Each reuses the
  decoded cache (`Keep::Decoded`), so only the reduction repeats. Superseded requests are dropped from view and kept
  in the cache.
- **Ceiling levels ask for level 2 the moment the scale passes 1.0**, which is one 0.05 wheel step. → This is the
  cost of never upscaling. A short settle delay before asking can be added if it proves busy in the manual run.
- **Pinch through `PinchEvent` is untested on Windows and Linux**, where trackpad pinch may not arrive as this
  event. → The wheel path still zooms. Recorded as untested.
- **A two-finger trackpad scroll zooms rather than pans.** This is parity with the reference, and the spec's own
  wording.

## Open Questions

- Should pinch later become proportional to its delta (D5)? It can be decided after using the parity behaviour. It
  changes no spec and no task here.

## Slices

The file options and zoom series ports screens 09 and 09b and the preview's zoom, pan and viewport outline.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-file-menu` | The file options menu at both anchors; `Files::close` and `close_all`; the guarded reveal with its notice; live triggers; strings in all locales | the `gui-images` series (done) | pending |
| 2 | `gui-zoom` | Per-image views in a `Views` entity, forgotten on close; the live zoom slider, buttons and value bubble; wheel and pinch zoom about the pointer; pan with clamping; both panes sharing one view; the miniature's outline; renditions at whole zoom levels 1x–8x within the share | 1 | **current** |

## Validation

This slice is verified on macOS (Apple Silicon) only. Windows and Linux are untested, notably for `PinchEvent`
(D5) and the grab cursors (D6).

- **Pure tests:**
  - `clamp`, `offset`, `zoom_about` (the anchor point is fixed), `pan` and `viewport`, including fitted, one-axis
    overflow and both-axes overflow;
  - `ladder_bound`:
    - the level at 1.0, 1.05, 2.0, 7.99 and 8.0;
    - the cap at the photograph's edge;
    - the cap at the share for a large photograph, where every level above the cap gives the same bound.
- **GPUI tests:**
  - the zoom row is enabled with an image open;
  - the slider follows a `Views` write and an image switch;
  - the buttons step and hold at the ends;
  - a wheel event over a pane zooms with the pointer's photograph point fixed;
  - a wheel event over the drawer does nothing;
  - a pan moves the plate and stops at the edge;
  - a fitted pan stays centred;
  - both panes in Side by Side have equal relative offsets;
  - closing an image and reopening it shows it fitted;
  - the miniature's outline matches `viewport`;
  - the scripted backend sees a request per level and none on zooming out.
