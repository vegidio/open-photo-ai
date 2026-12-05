## Why

Slices 1 and 2 open images, draw the current one and let the user move between them, but the canvas compares in
one way only. The drawer's comparison control is drawn disabled and reports Side by Side, and the canvas cannot
draw the enhanced image alone or the two superimposed under a divider. `gui-shell` requires all three, and the
Split comparison is the one the user reaches for to judge an enhancement up close.

This is slice 3, the last of the `gui-images` series. It completes screens 04b and 04 apart from the features
that come with their own changes: zoom, file options, Autopilot and Crop.

## What Changes

- **The comparison control is live.** With an image open its three items (Full, Side by Side, Split) can be
  pressed, and the chosen one is shown raised. Pressing the item already chosen leaves it chosen, because a
  comparison is always one of the three. With no image open it stays disabled and shows nothing chosen, as today.
- **Each item has a tooltip** naming its comparison, shown on hover with no delay above the item. This is the
  tooltip `gui-shell-2-empty` deferred to "only on enabled items". It is the `gui` crate's first hover tooltip.
- **The choice is remembered.** It is stored in `gui-settings.json` as `preview_mode`, spelled `full`, `side` or
  `split` as `gui_tauri` spells it, and Side by Side is the default. A missing or unrecognised value reads as Side
  by Side and does not cost the file's other settings.
- **Full** draws the current image alone across the whole canvas, with the right-hand pane's label.
- **Split** draws the two superimposed across the whole canvas: the original underneath, and the enhanced image
  over it, shown only to the right of a vertical divider. Each keeps its label (Original at bottom left, the
  enhanced pane's at bottom right), and both labels stay clear of the drawer as they do today.
- **The divider:**
  - It is a 2px line with a 32px round handle holding a left-right chevron, and an east-west resize cursor.
  - It starts at the middle. Dragging the line or its handle moves it across the canvas, kept between the two
    edges.
  - Moving it moves neither photograph. It changes only how much of the enhanced image is uncovered.
  - It is the only thing in the comparison that can be dragged.
  - It can be reached with Tab, and Left and Right move it by 2% of the canvas. It is announced as a slider named
    "Divider", with its position from 0 to 100.
  - It is not a property of a photograph and is not remembered across restarts. It stays where the user put it
    when they switch images or comparisons. It goes back to the middle only when the window empties, as
    `gui_tauri`'s does.
- **The canvas asks for pixels at the size of the pane it draws.** That is half the canvas side by side and the
  whole canvas in Full and Split. Changing the comparison asks again only when the new pane needs more pixels
  than the photograph already drawn. Until those pixels arrive the canvas keeps drawing that photograph, at the new
  pane's size.
- **Not in this slice:**
  - Zoom and pan, including both panes moving together and the miniature's viewport outline following a
    comparison change.
  - The enhanced pane drawing a result. That comes with the Autopilot and enhancement run. Until then both sides
    draw the source and are labelled Original, as in slice 1.
  - The `preview_mode_changed` analytics event. `gui` has no analytics yet, so the event is deferred to the
    `gui-analytics` port, as the TensorRT prompt's event was.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-shell` already requires everything this slice delivers. Its requirements describe behaviour, not the
toolkit, and stay the parity contract. The requirements involved are:

- `gui-shell`:
  - "The canvas compares the image in one of three ways", now in full rather than side by side only;
  - "The split comparison's divider is moved by the user";
  - "Controls that act on an image are unavailable while none is open", for the comparison control;
  - "What the window draws at the bottom of the canvas stays clear of the drawer", for the pane labels in Full and
    Split;
  - "The canvas changes photograph in one step", which must still hold in each comparison.

Two requirements are still only partly met after this slice. Each names the change that completes it.

- "The two panes are looked at together": nothing can magnify or move a pane until zoom and pan arrive. The slice
  keeps one pane size for both photographs in Split, so the rule holds trivially today.
- "The sidebar's miniature reports which part of the image the canvas is showing": the outline arrives with zoom.

`gui_tauri` still meets both, so the requirements are not weakened. The change sets `skip_specs: true`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched. Which comparison the canvas draws, where the divider sits
and the tooltip are all presentation. The CLI writes files and draws nothing, so none of this is shared logic. The
preference sits in `gui-settings.json` beside Autopilot and the processor, which is where `gui`'s own preferences
already live.

**`rust-sak`:** nothing needed. The settings file already uses `rust-sak::fs` for its atomic write, and the slice
adds one field to it.

**Kit:**

- The comparison control stays `ui::SegmentedControl` on Kit's base `ToggleGroup` and `Toggle`. Its `on_change`
  is wired, and its `dead_code` allowance is removed.
- The tooltip is Kit's styled `Tooltip` view, restyled as `gui_tauri`'s `TooltipContent`, shown by a base
  `TooltipOverlay` the control keeps. Kit's managed tooltip extension is private to Kit (design D5).
- The divider is application-drawn. Kit's base `Slider` was considered and refused, because its track would
  have to span the canvas and would take every press on it (design D4). The divider keeps the slider role and
  numeric value through the same accessibility attributes base `Slider` sets.

**New dependencies:** none.

**i18n:** one new key, `preview.divider`. It is copied from `gui_tauri`'s catalogue into all fourteen `gui`
locales. The tooltips reuse `drawer.preview.full`, `drawer.preview.sideBySide` and `drawer.preview.split`, which
already exist.

**Assets:** one new icon, Lucide's `chevrons-left-right` at stroke 1.5, for the divider's handle.

**Estimated size:** 11 tasks.
