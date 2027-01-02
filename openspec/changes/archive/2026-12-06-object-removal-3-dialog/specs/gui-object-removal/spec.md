## Purpose

The Object Removal surface: how a user marks the parts of one open photograph to be removed by painting a mask over it,
how that mask is kept with the image and reported in its list, and which tool settings the application remembers.

## ADDED Requirements

### Requirement: The user marks what to remove on a surface of its own

The application SHALL offer an Object Removal surface for the current image. The surface SHALL be drawn over the window,
with the photograph on one side and the mask's controls in a column on the other.

It SHALL be reachable only while an image is open: from the add-enhancement menu, and from the image's Object Removal
row. While it is open it SHALL be the only thing the user can act on.

It SHALL draw the dotted surface behind the photograph whatever the preview canvas is set to draw, as Crop/Rotate does.

If the image is closed while the surface is open, the surface SHALL close without writing anything.

#### Scenario: Opening from the menu

- **WHEN** the user chooses Object Removal from the add-enhancement menu while an image is open
- **THEN** the Object Removal surface is shown over the window with the current image on it, and the enhancement list
  is unchanged

#### Scenario: The rest of the window while it is open

- **WHEN** the Object Removal surface is open
- **THEN** the controls behind it cannot be operated until it is dismissed

#### Scenario: The image is closed behind it

- **WHEN** the image is closed from the menu bar while its Object Removal surface is open
- **THEN** the surface closes and nothing is recorded for that image

### Requirement: The photograph is shown as the user framed it, and the mask stays in the photograph's own pixels

The surface SHALL show the current image with its recorded framing applied: the same mirroring, turn and rectangle the
canvas uses. The mask SHALL be drawn over it through that same framing.

The mask SHALL belong to the whole, unframed photograph, at the photograph's own width and height. Every part the user
paints on the surface SHALL land on the photograph pixels that are under it as drawn. A framing changed afterwards SHALL
leave the mask unchanged, and the mask SHALL then be drawn through the new framing.

#### Scenario: Painting on a turned photograph

- **WHEN** the user paints a stroke on a photograph framed with a 30-degree turn and a horizontal mirror
- **THEN** the mask is drawn exactly under the stroke, and the covered pixels are the photograph pixels shown under it

#### Scenario: Reframing after masking

- **WHEN** an image with a mask is reframed in Crop/Rotate, and its Object Removal surface is opened again
- **THEN** the mask covers the same parts of the photograph as before, drawn through the new framing

#### Scenario: A mask outside the framed rectangle

- **WHEN** a mask covers part of the photograph and the image is then cropped so that part falls outside the rectangle
- **THEN** the hidden part is not drawn but is kept, and widening the crop shows it again

### Requirement: The mask is painted and erased with a brush sized on the screen

The surface SHALL offer two modes, Paint and Erase, and a brush tool. In Paint mode, dragging over the photograph SHALL
add the area under the brush to the mask. In Erase mode, dragging SHALL take that area out of the mask. A press without
movement SHALL mark one brush-sized spot. A drag SHALL cover the whole path between pointer positions, with no gaps,
however fast the pointer moves.

The brush size SHALL be set from 4 to 200 pixels **on the screen**, 40 by default. It SHALL be shown next to its slider
and SHALL be the same on screen at any magnification. A brush therefore covers fewer photograph pixels when the user
has zoomed in.

While the pointer is over the photograph with the brush tool, the surface SHALL show a ring the size of the brush
centred on the pointer, which is drawn as a crosshair there: solid in Paint mode and dashed in Erase mode.

The surface SHALL show a one-line hint saying what the current mode and tool do.

#### Scenario: Painting a stroke

- **WHEN** the user drags across the photograph in Paint mode
- **THEN** the area the brush passed over is added to the mask, with no gaps along the path

#### Scenario: Erasing part of the mask

- **WHEN** the user drags across part of the mask in Erase mode
- **THEN** that part is no longer masked, and the rest of the mask is unchanged

#### Scenario: The brush size under magnification

- **WHEN** the user zooms the photograph in to twice its size and paints with a 40-pixel brush
- **THEN** the ring and the painted path are 40 pixels wide on screen, covering half as many photograph pixels across
  as before zooming

#### Scenario: The brush size range

- **WHEN** the user moves the brush-size slider to either end
- **THEN** the brush is 4 or 200 pixels and the value shown next to the slider follows

### Requirement: The Auto tool is shown but not yet available

The surface SHALL show a tool choice of Brush and Auto. Until automatic selection is delivered, Auto SHALL be shown as
unavailable and cannot be chosen, and Brush SHALL be the tool in use.

#### Scenario: Trying to pick Auto

- **WHEN** the user operates the Auto tool option
- **THEN** nothing changes and Brush stays the tool in use

### Requirement: The photograph can be magnified and moved within the surface

The user SHALL be able to magnify the photograph with the mouse wheel or a trackpad pinch, centred on the pointer, and
SHALL be able to move it by dragging with the Space key held or with the middle mouse button. A drag with neither
SHALL always paint or erase.

Magnifying and moving SHALL change only what the surface draws. They SHALL NOT change the mask, and SHALL NOT be
remembered after the surface closes. The surface SHALL say how to undo and redo, that magnifying is possible, and that
holding Space and dragging moves the photograph.

#### Scenario: Zooming at the pointer

- **WHEN** the user turns the mouse wheel over a point on the photograph
- **THEN** the photograph is drawn larger, and the photograph point under the pointer stays under it

#### Scenario: Moving with Space held

- **WHEN** the user holds Space and drags over the magnified photograph
- **THEN** the photograph moves with the pointer and the mask is unchanged

#### Scenario: Moving with the middle button

- **WHEN** the user drags with the middle mouse button
- **THEN** the photograph moves and nothing is painted

### Requirement: The mask is drawn in a colour and an opacity the user chooses

The mask SHALL be drawn over the photograph in a single colour at a single opacity. The surface SHALL offer a colour
picker, with the chosen colour's hexadecimal value shown beside it, and an opacity from 0 to 100 percent. The default
colour SHALL be red (`#EF4444`) and the default opacity 50 percent.

A typed opacity outside 0 to 100 SHALL be brought inside that range rather than refused.

Colour and opacity SHALL change only how the mask is drawn, never what it covers.

#### Scenario: Changing the colour

- **WHEN** the user picks blue in the colour picker
- **THEN** the mask is drawn in blue, the hexadecimal value beside the picker reads the new colour, and what the mask
  covers is unchanged

#### Scenario: Opacity beyond the range

- **WHEN** the user types 150 as the opacity
- **THEN** the opacity becomes 100 percent

### Requirement: The mask can be cleared, and every change can be undone and redone

The surface SHALL offer Clear mask, which empties the mask. It SHALL be unavailable while the mask is empty.

Each completed stroke, and each Clear, SHALL be one step that can be undone and redone from the keyboard: Command+Z and
Shift+Command+Z on macOS; Control+Z, and Control+Y or Shift+Control+Z, on Windows and Linux. A new stroke after an
undo SHALL discard the steps that could have been redone. The history SHALL cover only the current opening of the
surface.

#### Scenario: Undoing a stroke

- **WHEN** the user paints two strokes and presses Command+Z
- **THEN** the second stroke is gone and the first remains

#### Scenario: Redoing it

- **WHEN** the user then presses Shift+Command+Z
- **THEN** the second stroke is back

#### Scenario: Undoing a Clear

- **WHEN** the user clears a mask and presses Command+Z
- **THEN** the mask is as it was before the Clear

#### Scenario: A new stroke after an undo

- **WHEN** the user undoes a stroke and then paints a new one
- **THEN** the undone stroke can no longer be redone

### Requirement: Only Apply records the mask

Apply SHALL record the surface's mask as the image's mask and close the surface. Apply SHALL be unavailable while the
mask is empty.

Cancel, the close control and Escape SHALL close the surface and leave the image's mask exactly as it was when the
surface opened, whatever was painted, cleared, undone or redone meanwhile. A press on the backdrop SHALL do nothing.

#### Scenario: Applying a mask

- **WHEN** the user paints on an image with no mask and applies
- **THEN** the surface closes and the image carries the painted mask

#### Scenario: Cancelling an edit

- **WHEN** the user opens the surface on an image that has a mask, clears it, paints something else and cancels
- **THEN** the image carries the mask it had before the surface was opened

#### Scenario: Nothing to apply

- **WHEN** the mask on the surface is empty
- **THEN** Apply and Clear mask are unavailable

### Requirement: An image's mask is kept with the image while it is open

Each open image SHALL have its own mask, or none. Opening the surface SHALL start from the image's mask, or from an
empty one. A mask SHALL be discarded when its image is closed, and SHALL NOT survive a restart.

#### Scenario: Reopening the surface

- **WHEN** the user applies a mask, then opens Object Removal again for the same image
- **THEN** the surface opens with that mask on it

#### Scenario: Two images

- **WHEN** one open image carries a mask and the user opens Object Removal for another
- **THEN** the surface opens with an empty mask, and the first image keeps its own

#### Scenario: Closing the image

- **WHEN** an image carrying a mask is closed and the same file is opened again
- **THEN** it carries no mask

### Requirement: An image with a mask shows an Object Removal row that changes no output

An image that carries a mask SHALL show an Object Removal row at the top of its enhancement list, above every other
enhancement, because removal runs before the rest of the pipeline. The row SHALL show the eraser glyph, the name
Object Removal, and a line naming the model that will remove what is masked and how much of the photograph the mask
covers: `{model}, {percent}% removed` with a whole percentage, or `{model}, < 1% removed` when that rounds to zero.
The model is Dubai; until Dubai is delivered its name is a placeholder.

Operating the row SHALL open the Object Removal surface on that mask. The row SHALL offer a remove control like every
other row's, and removing it SHALL discard the mask.

Until removal is delivered, the mask SHALL NOT change what is run, shown as enhanced, exported, or analysed by
Autopilot. Adding, changing or removing a mask SHALL NOT start or stop a run.

#### Scenario: The row after Apply

- **WHEN** the user applies a mask covering about a quarter of the photograph
- **THEN** the list shows an Object Removal row first, reading "Dubai, 25% removed"

#### Scenario: Opening the surface from the row

- **WHEN** the user operates the Object Removal row
- **THEN** the Object Removal surface opens with the image's mask

#### Scenario: Removing the row

- **WHEN** the user removes the Object Removal row
- **THEN** the row is gone, the image carries no mask, and Object Removal is available in the menu again

#### Scenario: The row changes no output

- **WHEN** a mask is applied to an image whose enhanced view is showing a finished result
- **THEN** no run is started and the enhanced view is unchanged

### Requirement: The last-used tool settings are remembered

The application SHALL remember the last-used mode, tool, brush size, mask colour and opacity across surfaces and across
restarts. A value it cannot read, or one outside its range, SHALL read as its default rather than discarding the
user's other preferences. A remembered tool that is not available SHALL open as Brush.

#### Scenario: Settings carry over

- **WHEN** the user sets Erase, a 90-pixel brush, green and 70% and closes the surface by any route
- **THEN** the next time the surface opens, for any image and after a restart, it shows Erase, 90 pixels, green and 70%

#### Scenario: A damaged value

- **WHEN** the preferences file holds a brush size of 1000
- **THEN** the surface opens with a 40-pixel brush and every other preference is kept
