## Context

Slices 1 and 2 (`gui-images-1-open` and `gui-images-2-drawer`, both archived) left the following in place:

- **`PreviewMode { Full, Side, Split }`** is declared in `drawer/mod.rs` and has no other use. The header's
  `SegmentedControl` shows `Side` while an image is open and `None` otherwise. `Live.preview_mode` is `false`, so
  `Availability` keeps the control disabled.
- **`ui::SegmentedControl`** already has `on_change`, built on base `ToggleGroup`/`Toggle`. Nothing calls it, so
  it carries `#[allow(dead_code)]`.
- **`Preview`** (`preview.rs`) always draws `side_by_side`: a 2px-padded row of two `pane`s. Each pane fits
  `Showing`'s photograph into `pane_size(measured)`, which is half the canvas. Each carries a label at
  `label_bottom(drawer_open)`. Both labels read `preview.pane.original` until enhancing exists.
- **`Preview::follow`** asks `Showing` for a rendition bounded by the pane's longest edge in device pixels, rounded
  up to a power of two (`pixels::canvas_bound`). `Showing::follow` keeps what it is showing when that rendition is
  of the same identity and at least the bound asked for.
- **`settings.rs`** stores `Settings { autopilot, processor }`, flattened into `gui-settings.json` beside
  `tensorrt_asked`. It is read once at start and written atomically in the background. `settings::observe`
  re-renders a view when it changes.
- **The drop region** is an absolutely positioned sibling drawn over the canvas. It listens only for
  `ExternalPaths` drags, and it does not occlude.

The behavioural reference is `gui_tauri`'s:

- `features/preview/PreviewImage.tsx`, for the three layouts, the clip and the divider;
- `stores/preview.ts`, for the persisted mode and its spellings;
- `features/drawer/DrawerHeader.tsx`, for the control and its tooltips;
- `components/ui/tooltip.tsx`, for the tooltip's look.

Not ported:

- the shared pane transform, which belongs to zoom;
- the `ProgressBar`, which belongs to the enhancement run;
- the zustand `persist` key `app-storage`, which is a `localStorage` mechanism. The value's spelling is kept
  (D2).

## Goals / Non-Goals

**Goals:**

- All three comparisons pixel for pixel against `gui_tauri`:
  - the 2px inset;
  - the overlay that covers exactly the box the panes are laid out in;
  - the label corners;
  - the divider's line, handle and cursor.
- One source of truth for the mode, which is the settings file. Two consumers read it: the header and the
  canvas.
- The divider can be operated without a mouse and is announced as a slider, as in the reference.

**Non-Goals:**

- Zoom, pan, and the pan surface on the panes. Only the divider listens to the pointer in this slice.
- Persisting the divider's position. The reference does not keep it.
- An enhanced result in the right-hand pane.
- Any change to `Showing` or the pixel pipeline.

## Decisions

### D1. `PreviewMode` moves to `preview.rs` and is stored in `Settings`

The mode is about what the canvas draws, so the enum moves from `drawer/mod.rs` to `preview.rs`, and the drawer
imports it. It gains `Serialize`/`Deserialize` with `#[serde(rename_all = "lowercase")]`, which gives
`"full"`/`"side"`/`"split"`, `gui_tauri`'s own spellings. `Default` is `Side`.

`Settings` gains `preview_mode: PreviewMode`. `Settings` stays `Copy`, so the one-file, one-atomic-write model is
unchanged. The field is a preference like `autopilot`, so it belongs in `Settings` and not beside it in `Stored`.

**The field is read leniently.** `#[serde(default)]` covers a missing field, but an unknown string would fail
the whole `Stored` and drop `autopilot`, `processor` and `tensorrt_asked` to their defaults. A file written by a
newer build that adds a fourth mode would then re-ask the TensorRT question. So the field uses a
`deserialize_with` that reads any value and maps an unrecognised one to `Side`, with a `tracing::warn!`. This is
the file's existing promise ("unknown fields are ignored so a file written by a newer build still loads"),
extended to unknown values of a known field.

The header writes with `settings::update(cx, |s| s.preview_mode = mode)`. `update_stored` already skips the write
when nothing changed, so pressing the chosen item again costs nothing. `Drawer` and `Preview` each add
`settings::observe`.

*Alternatives:*

- A `PreviewState` entity like `DrawerState`. Refused: the mode outlives every image and the process, which is
  what the settings file is for. A second store would have to be kept in step with it.
- A plain `#[serde(default)]` without the lenient reader. Refused for the reason above.

### D2. The control is live, and a press on the chosen item is a no-op

`LIVE.preview_mode` becomes `true`. `Availability` is unchanged, which is the point of slice 1's table. The
control reads `has_image.then_some(settings::get(cx).preview_mode)`: nothing is chosen with no image open, as
before, and the stored mode is chosen otherwise. `on_change` writes the value of the item pressed. Kit's
`Toggle` reports an unpress as a change too, but the control passes the item's own value, so an unpress of the
chosen item writes the same mode. That is the reference's "ignore the empty string".

`SegmentedControl::on_change` loses its `#[allow(dead_code)]`.

### D3. Three layouts in one container, geometry from one function

`Preview::comparison(mode, drawer_open)` replaces `side_by_side`. It keeps the reference's structure: a relative
container with `p(INSET)` and `gap(INSET)`.

- **Side:** the original pane and the enhanced pane as flex halves, as today.
- **Full:** the enhanced pane alone, as the container's one flex child. Its label is at bottom right.
- **Split:** the original pane as the one flex child, so it fills the inset box. The enhanced pane is absolutely
  positioned over the same inset box (`inset-0.5`), clipped as described in D4. Then comes the divider.

`pane_size(canvas)` becomes `pane_size(canvas, mode)`. It returns half the inset width less the gap for `Side`,
and the whole inset box for `Full` and `Split`. That one function feeds three things:

- the plate's fit (`fit_inside`);
- `follow`'s bound;
- the tests.

So the size a pane draws at and the size it asks pixels for cannot disagree. Every pane in one mode has the same
size, so in Split both photographs are fitted to the same box and lie exactly over one another.

**Pixels across a mode change.** `Preview` re-runs `follow` when the settings change, as it does on a resize.
Going from Side to Full or Split doubles the pane's width. A new rendition is asked for only if the power-of-two
bound grows. Meanwhile `Showing` keeps the photograph it has, and the plate is sized from the record's dimensions
and not from the pixels, so the old rendition is drawn at the new size, which is never distorted. That is
"the canvas changes photograph in one step" applied within one photograph. Going back to Side never decodes,
because `Showing` keeps a rendition whose bound is at least the one asked for.

The labels keep `label_bottom(drawer_open)` and their corners: Original at `left(10px)`, the enhanced pane's at
`right(10px)`. In Split the enhanced pane's label is inside the clip. Dragging the divider past it hides it, as
in the reference, where the chip is a child of the clipped pane.

### D4. The split clip and the divider

**The clip.** GPUI has no `clip-path`. The enhanced pane in Split is wrapped in a clip box that is absolutely
positioned at `left = divider × inset width`, spans to the right edge of the inset box, and is `overflow_hidden`.
Inside it, the pane is laid out at the full inset width and moved left by the same `divider × inset width`. The
photograph therefore stays where the original's is, and only the box's left edge moves. That is the requirement
"moving the divider moves neither photograph". The geometry is one function,
`split_clip(inset_box, divider) -> (clip_bounds, pane_offset)`, and it is unit-tested.

**The divider's state** is `divider: f32` on `Preview`, as a fraction from 0 to 1. It starts at `0.5`
(`DIVIDER_START = 50` in the reference). It is the view's own state because it is not a property of a
photograph, and `Preview` lives as long as the window, so it survives changes of image and of mode. It is reset
to `0.5` when `Files` reaches zero images, which is when the reference's `PreviewImage` unmounts and its
`useState` starts again.

**The element** is drawn only in Split, and it copies the reference's geometry:

- A 2px `foreground` line from the top of the container to the bottom, with its left edge at `divider` of the
  container's width.
- On top of the panes (the reference's `z-[3]`, here drawn last).
- A 32px round handle centred on the line: a 2px `foreground` border, a `background/75` fill, and the
  `chevrons-left-right` icon at 16px.
- `CursorStyle::ResizeLeftRight` over the line and the handle.

**Pointer.** The reference captures the pointer on the line and its handle only. In GPUI the element calls
`on_drag` with a zero-size drag view and a `DividerDrag` marker. A press sets the divider to the press's x at
once, as the reference's `onPointerDown → moveDivider` does. The comparison container listens with
`on_drag_move::<DividerDrag>` and sets `divider = clamp((x − container.left) / container.width, 0, 1)`. A press
anywhere else on the canvas does nothing to the divider, which is the reference's "the divider is the only
draggable thing". Zoom will make the panes the pan surface. This is the same drag mechanism base `Slider` and the
drop region use, and it ends when the mouse is released anywhere.

The drop region's `on_drag_move` is typed to `ExternalPaths`, so a divider drag does not draw the drop mark. The
render path's `if !cx.has_active_drag()` reset still holds: no external drag is active, so `dragged_over` stays
`None`.

**Keyboard and accessibility.** The element has its own focus handle and is in the tab order. It has
`role(Role::Slider)`, `aria_label(t!("preview.divider"))`, a numeric value of `round(divider × 100)` from 0 to
100, a step of 2, and horizontal orientation. These are the attributes base `Slider` sets. Left and Right move it
by `DIVIDER_STEP = 0.02` and are clamped. The `Increment` and `Decrement` accessibility actions do the same. It
draws no focus ring: the reference's divider is `outline-hidden`, and the design's screens draw none. A press on
the handle focuses the divider, as a press on the reference's focusable `<div>` does.

*Alternative:* building the divider on Kit's base `Slider` with an invisible track across the canvas. Refused.
The track's hitbox would take every press on the canvas, a press anywhere would jump the divider there, and zoom
needs those presses for panning. The base primitive cannot be made to accept a drag from the thumb only, and the
reference rejected exactly that (`onlyHandleDraggable`). The divider is application-drawn for that reason only,
and it keeps the base primitive's accessibility contract.

### D5. The tooltip is Kit's styled `Tooltip`, restyled to `TooltipContent`, shown by base `TooltipOverlay`

Each segment carries an optional tooltip, given the segment's label. Kit 0.11's managed tooltip extension (the
one its styled components use) and the per-window overlay its `Root` keeps are both private to Kit. So the
`SegmentedControl` keeps a base `TooltipOverlay` of its own, under its id, and draws it as a child. `ui::tooltip::hover`
wires each enabled `Toggle` to that overlay: it measures the trigger's bounds, sends a `TooltipRequest` on hover
enter and `request_hide` on leave, and calls `hide` on a press, as Radix closes on pointer-down. The view the overlay
shows is Kit's styled `component::Tooltip`, customised through `Styled`:

- `bg(foreground)`, `text_color(background)`;
- `rounded-md`, `px-3 py-1.5`, `text-xs`;
- placed on the top side with offset 0.

- its margin, border and shadow removed.

The reference's 10px rotated-square arrow is a `canvas` triangle below the bubble, added by the overlay's renderer.
The renderer also fades the bubble in over 150ms (`fade-in-0`). The setup failure dialog already painted that
triangle for its "Copied!" bubble. The painter and the bubble's style move to `ui::tooltip` (`arrow`, `bubble`) and
both use them, so the two bubbles cannot drift apart. The dialog's own show/hide logic is unchanged.

**The delay** is `gui_tauri`'s `TooltipProvider delayDuration={0}`. It is installed once in `lib.rs` as
`TooltipDefaults::new().with_show_delay(Duration::ZERO)`, so every later tooltip in `gui` matches the reference's
provider too. The grace period stays at Kit's 300ms, which is Radix's own skip-delay behaviour.

A disabled item gets no hover wiring, so the tooltips show only while an image is open, and a bubble still up
when the control is disabled is hidden. That is `gui-shell-2-empty`'s note "only on enabled items".

*Alternatives:*

- Kit's managed tooltip extension on the `Toggle`. The first choice, and not reachable: it is `pub(crate)` in
  Kit 0.11, and so is the `Root` overlay it shows in. The base overlay and request are the public layer under it.
- GPUI's native `tooltip`. Refused: it shows at the pointer after its own fixed delay, not on the item's top side
  with no delay.
- Drawing the bubble by hand, as the setup dialog does. Refused: that bubble exists because its trigger is a
  click, not a hover.

### D6. Where the work divides

Everything is in `gui`:

- the enum and its stored field;
- the three layouts;
- the clip and the divider;
- the tooltip.

`opai` supplies nothing new, and the CLI draws nothing. Sharing would mean moving presentation into the core,
which the architecture forbids. **`rust-sak`:** no new feature. The settings write already goes through
`rust-sak::fs::mk_temp_file_in`. **New crates:** none.

### D7. Deferred: `preview_mode_changed`

`gui_tauri` calls `track("preview_mode_changed", { mode })` on every change. `gui` has no analytics, so the call
site is left as a comment in the header's `on_change`, naming the event and its one property. The
`gui-analytics` port adds it, as it will the TensorRT prompt's event.

## Slices

The `gui-images` series ports screens 04b and 04: opening images, the drawer and the comparisons.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-images-1-open` | rfd picker from Browse and Add images; drop on the canvas with the drop mark; unsupported-files notice; `Files` entity (records, current, selection rules); describe off the main thread; decode, reduce and `RenderImage` pipeline with a byte-bounded rendition cache; canvas side by side with pane labels and one-step change; navbar name, disabled file options, Dimensions and its hover; sidebar miniature; i18n | `gui-shell` series, `gui-setup` series (done) | done (archived 2026-12-02) |
| 2 | `gui-images-2-drawer` | Screen 04: `DrawerState` and its count rules; fold toggle live with the 300ms slide; fold on click-away and on reaching zero; windowed strip of lazily rendered thumbnails with passing decodes; current outline; per-file checkbox; click to make current; three-state Select all; labels, drop region and notices tracking the unfolded drawer | 1 | done (archived 2026-12-02) |
| 3 | `gui-images-3-compare` | `PreviewMode` stored in `gui-settings.json` (lenient read); the comparison control live with zero-delay tooltips; Full and Split layouts with pane sizes and bounds per mode; the split clip; the draggable, keyboard-operable divider with slider semantics; `preview.divider` in all locales | 1 | **current** |

Outside this series, each in its own later change:

- the Autopilot and enhancement run, which gives the enhanced pane its result and its Enhanced label;
- the file options menus with close, close all and reveal, which also make the divider's reset-on-empty reachable;
- zoom and pan, which add the shared pane transform, the pan surface and the miniature's viewport outline;
- Crop/Rotate;
- the particle background;
- the `gui-analytics` port, which adds `preview_mode_changed`.

## Validation

This slice is verified on macOS (Apple Silicon) only.

- **Pure tests** cover:
  - `pane_size` per mode;
  - `split_clip` at 0, 0.5 and 1, with the pane's offset cancelling the clip's;
  - the lenient reader: `"full"`, `"side"`, `"split"`, a missing field, and an unknown string. The unknown string
    must leave `autopilot`, `processor` and `tensorrt_asked` as written;
  - a round trip that writes the reference's spellings.
- **GPUI tests** cover:
  - the control disabled with nothing chosen and no image, and enabled with the stored mode with one;
  - pressing each item changes the canvas and the stored value;
  - pressing the chosen item keeps it;
  - Full draws one pane across the inset box with its label at the right;
  - Split draws both plates at identical bounds with the overlay clipped at the divider;
  - dragging the divider moves the clip and not either plate;
  - a press on a pane does not move the divider;
  - Tab reaches the divider, and Left and Right move it by 2% and stop at the ends;
  - the divider stays put across a change of image and of mode;
  - labels clear the unfolded drawer in Full and Split;
  - a tooltip shows on hovering an enabled item and not a disabled one.
- **By hand:** the three comparisons, the divider's look and cursor, and the tooltip. These are screenshotted
  against `gui_tauri` and against the design's screens. A RAW is switched Side → Full → Side to confirm that the
  return decodes nothing.

Windows and Linux are built in CI only, so their cursor shapes and tooltip placement are untested. No execution
provider is involved.

## Risks / Trade-offs

- [The drop region is drawn over the canvas and could take the divider's hover or press.] → It does not occlude,
  and its listeners are typed to external drags. A GPUI test drags the divider with the region present. If GPUI
  routes the cursor style to the top hitbox, the divider is drawn after the region, which is the fallback.
- [Moving the clip box re-lays out the overlay on every drag frame.] → The overlay is one image in one box, so this
  is cheap. If profiling disagrees, the fallback is a custom element that paints the plate under
  `window.with_content_mask`.
- [Full and Split can double the bound, which means a larger rendition and possibly a fresh decode the first time
  per image.] → This is the same cost as resizing the window to twice the width. `Showing` keeps the old
  rendition drawn meanwhile, and the byte-bounded cache bounds what is kept.
- [Installing a zero show-delay as a global changes every future Kit tooltip in `gui`.] → That matches the
  reference, whose provider sets 0 for the whole app. No other `gui` tooltip exists yet.
- [The control keeps its own tooltip overlay rather than sharing the `Root`'s, which Kit keeps private.] → It is
  the only hover tooltip in `gui`. If Kit makes its managed extension public, the control moves to it.
- [Two requirements stay partly met (proposal, Capabilities).] → Each names the change that completes it, and
  `gui_tauri` meets them until `gui` reaches parity.
