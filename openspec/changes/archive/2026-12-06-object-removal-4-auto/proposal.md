## Why

Slice 3 gave the user an Object Removal dialog where they paint a mask by hand, with Auto shown but unavailable.
Slice 2 already gave `opai` everything needed to pick a whole object from one point: Los Angeles, `Opai::prepare`,
`Silhouette` and `Mask`. This slice joins the two. The user picks Auto, sees the object under the pointer outlined,
and clicks to add it to the mask, or to take it out in Erase mode. This is the last slice of the series.

## What Changes

- **Auto becomes available** in the dialog's Tool control. It is remembered like the other tool settings, so a
  remembered Auto now opens as Auto.
- **The models are prepared when the dialog opens**, whichever tool is chosen. Los Angeles is installed, its sessions
  are opened, and the unframed photograph is encoded at FP32 on the processor the Settings page resolves to.
  - A **progress chip** at the bottom left of the canvas (screen 20b) reads "Downloading N%" during the install and
    "Preparing" while sessions open and the photograph is encoded. It disappears once the models are ready.
  - Closing the dialog by any route stops a preparation in progress.
  - Until the models are ready, Auto can be chosen, but hovering shows nothing and a click does nothing.
  - If preparation fails, Auto becomes unavailable and its tooltip says it could not be loaded. A remembered or
    chosen Auto falls back to Brush. The failure is logged. The next opening of the dialog tries again.
- **Hovering previews the object.** With Auto chosen and the models ready, the object under the pointer is outlined
  as 20b shows it: a dashed white edge over a light fill in the mask colour, with a "Click to add" or "Click to
  erase" label above it. A point the pointer has moved past is cancelled, so only the latest point is decoded.
- **Clicking adds the object to the mask,** or in Erase mode takes it out. Each click is one undo step, recorded in
  the same history as brush strokes and Clear. A click on nothing, or outside the photograph, changes nothing and
  records no step.
- **The brush-size slider is hidden while Auto is the tool** (20b), and the hint reads Auto's text for the mode.
- **Clicks and hover land on the photograph's own pixels** through slice 3's photograph↔framed point map, whatever the
  framing is.
- **The Brush ring and crosshair are unchanged.** In Auto the pointer is a crosshair over the photograph, with no
  ring.
- **i18n:** the new strings ("Preparing", "Click to add", "Click to erase", and why Auto is unavailable) in all 14
  locales. The "coming in a later version" tooltip is removed.
- **Recheck slice 3's open issue:** the colour picker's popover sticking out past the card's right edge.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-object-removal`:
  - "The Auto tool is shown but not yet available" is replaced by requirements for selecting objects automatically:
    - preparing the models when the surface opens, with progress;
    - what Auto does before the models are ready, and after a failure;
    - the hover outline;
    - adding or removing an object with a click, and undoing it.
  - "The mask is painted and erased with a brush sized on the screen" now says the brush size and ring belong to the
    Brush tool only.
  - "The last-used tool settings are remembered" now says that a remembered Auto opens as Auto. It falls back to
    Brush only when Auto cannot be loaded.

## Impact

- **Crates:**
  - **`gui` only.** It holds the Auto tool in the canvas and dialog, the hover and click requests, the outline, the
    progress chip, the backend seam for preparing and selecting (`Native` and `Scripted`), and i18n.
  - **`opai`:** unchanged. It already offers `Opai::prepare`, `Detection::losangeles`, `Opai::execute` returning
    `Silhouette`, and `Silhouette::{render, bounds, add_to, subtract_from}` (slice 2).
  - **`cli`:** unchanged.
  - **Why the new logic lives in `gui`:** the logic this slice adds is hover-and-click interaction:
    - cancelling superseded hover points;
    - tracing an outline to draw on the screen;
    - mapping a pointer through the framing;
    - recording a click as an undo step.

    A CLI would take a point or a mask file and call the `opai` API that already exists, so none of this is shared
    logic.
- **`rust-sak`:** nothing is needed. Install, download progress and sessions already go through `opai`, which uses
  `rust-sak`'s `fetch` and `ai`. This slice only draws and calls those.
- **New crates:** none. The outline is traced in `gui` and stroked with GPUI's `PathBuilder`, which has a dash
  pattern.
- **Telemetry:** preparing and each click become spans of their own. Hover points do not, because they happen at
  pointer rate.
- **Task estimate:** 11. This is slice 4 of 4 (see design.md, Slices).
