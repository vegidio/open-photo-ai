## ADDED Requirements

### Requirement: The models that pick objects are prepared when the surface opens

When the Object Removal surface opens, whichever tool is chosen, the application SHALL get the object-selection model
ready for the image. It SHALL install the model if the machine does not have it, open it on the processor chosen in
Settings, and analyse the whole, unframed photograph, so that hovering and clicking afterwards are quick.

While it does this, the surface SHALL show a progress indicator at the bottom left of the photograph's area. The
indicator SHALL read "Downloading" with the download's whole percentage while the model is downloaded, and
"Preparing" while it is opened and the photograph is analysed. It SHALL disappear once the model is ready.

Preparing SHALL NOT block anything else on the surface: painting, erasing, zooming, moving, the colour, the opacity,
Clear, undo, redo, Cancel and Apply SHALL all work while it runs. Closing the surface by any route SHALL stop a
preparation in progress.

If preparation fails, the indicator SHALL disappear, and the Auto tool SHALL become unavailable, with its tooltip
saying it could not be loaded. If Auto was the tool in use, the surface SHALL switch to Brush. The next time the
surface opens, it SHALL try again.

#### Scenario: Opening on a machine without the model

- **WHEN** the user opens Object Removal on a machine that has never downloaded the object-selection model
- **THEN** the indicator at the bottom left reads "Downloading" with a rising percentage, then "Preparing", and then
  disappears

#### Scenario: Opening when the model is installed

- **WHEN** the user opens Object Removal and the model is already on the machine
- **THEN** the indicator reads "Preparing" until the model is ready, and never reads "Downloading"

#### Scenario: Painting while it prepares

- **WHEN** the user paints a stroke with the brush while the indicator is showing
- **THEN** the stroke is added to the mask as it would be at any other time

#### Scenario: Closing while it prepares

- **WHEN** the user cancels the surface while the model is still downloading
- **THEN** the surface closes and the preparation stops

#### Scenario: Preparation fails

- **WHEN** the model cannot be downloaded or opened while Auto is the tool in use
- **THEN** the indicator disappears, Auto is shown as unavailable with a tooltip saying it could not be loaded, and
  Brush becomes the tool in use

### Requirement: The Auto tool selects a whole object at the point clicked

The surface SHALL offer Auto beside Brush as a tool, and the user SHALL be able to choose it. While Auto is the tool
in use and the model is ready, a left click on the photograph SHALL find the object under the pointer and add all of
it to the mask in Paint mode, or take all of it out of the mask in Erase mode. The object's edge SHALL be found
automatically, and the click SHALL land on the photograph pixel drawn under the pointer, whatever the framing and
magnification.

A click that finds nothing, and a click outside the photograph, SHALL leave the mask unchanged. Before the model is
ready, a click with Auto SHALL do nothing.

A click with Space held, and a press of the middle button, SHALL move the photograph and select nothing, as they do
with the brush. Several clicks SHALL be applied in the order they were made.

While Auto is the tool in use, the brush-size control and the brush ring SHALL be hidden, the pointer SHALL be a
crosshair over the photograph, and the hint SHALL say what a click does in the current mode.

#### Scenario: Adding an object

- **WHEN** the user chooses Auto in Paint mode and clicks on a person in the photograph
- **THEN** the whole person is added to the mask, edge to edge, and the rest of the mask is unchanged

#### Scenario: Taking an object out

- **WHEN** the user chooses Auto in Erase mode and clicks on an object that is masked
- **THEN** that object is no longer masked, and the rest of the mask is unchanged

#### Scenario: Clicking on a turned photograph

- **WHEN** the user clicks an object with Auto on a photograph framed with a 30-degree turn and a horizontal mirror
- **THEN** the object that is added is the one drawn under the pointer

#### Scenario: Clicking before the model is ready

- **WHEN** the user clicks the photograph with Auto while the indicator still reads "Preparing"
- **THEN** the mask is unchanged

#### Scenario: The brush controls in Auto

- **WHEN** the user switches the tool from Brush to Auto
- **THEN** the brush-size control and the ring are hidden, and the hint reads Auto's text for the current mode

### Requirement: Hovering with Auto outlines the object under the pointer

While Auto is the tool in use and the model is ready, the surface SHALL outline the object under the pointer before
any click. The outline SHALL be drawn through the photograph's framing, over the object as drawn: a dashed light edge
around a faint fill in the mask colour. A short label SHALL sit above the object: "Click to add" in Paint mode, and
"Click to erase" in Erase mode.

The outline SHALL follow the pointer. When the pointer moves on, the object under a point it has left SHALL NOT be
outlined afterwards. The outline SHALL be removed when the pointer leaves the photograph, when nothing is found under
it, while the photograph is being moved, and when the tool is Brush. Hovering SHALL NOT change the mask.

#### Scenario: Previewing an object

- **WHEN** the user holds the pointer still over an object with Auto in Paint mode
- **THEN** the object is outlined with a dashed edge and a faint fill in the mask colour, with "Click to add" above it,
  and the mask is unchanged

#### Scenario: Previewing in Erase mode

- **WHEN** the user holds the pointer over an object with Auto in Erase mode
- **THEN** the object is outlined, with "Click to erase" above it

#### Scenario: Moving across several objects

- **WHEN** the user sweeps the pointer quickly across several objects and stops on the last one
- **THEN** the outline shown in the end is the last object's, and no object the pointer passed earlier is outlined
  after it

#### Scenario: Leaving the photograph

- **WHEN** the pointer moves off the photograph onto the dotted surface
- **THEN** no outline is shown

## MODIFIED Requirements

### Requirement: The mask is painted and erased with a brush sized on the screen

The surface SHALL offer two modes, Paint and Erase, and two tools, Brush and Auto. With the Brush tool in Paint mode,
dragging over the photograph SHALL add the area under the brush to the mask. With the Brush tool in Erase mode,
dragging SHALL take that area out of the mask. A press without movement SHALL mark one brush-sized spot. A drag SHALL
cover the whole path between pointer positions, with no gaps, however fast the pointer moves.

The brush size SHALL be set from 4 to 200 pixels **on the screen**, 40 by default. It SHALL be shown next to its slider
and SHALL be the same on screen at any magnification. A brush therefore covers fewer photograph pixels when the user
has zoomed in. The brush-size control SHALL be shown only while Brush is the tool in use.

While the pointer is over the photograph with the brush tool, the surface SHALL show a ring the size of the brush
centred on the pointer, which is drawn as a crosshair there: solid in Paint mode and dashed in Erase mode.

The surface SHALL show a one-line hint saying what the current mode and tool do.

#### Scenario: Painting a stroke

- **WHEN** the user drags across the photograph in Paint mode with the Brush tool
- **THEN** the area the brush passed over is added to the mask, with no gaps along the path

#### Scenario: Erasing part of the mask

- **WHEN** the user drags across part of the mask in Erase mode with the Brush tool
- **THEN** that part is no longer masked, and the rest of the mask is unchanged

#### Scenario: The brush size under magnification

- **WHEN** the user zooms the photograph in to twice its size and paints with a 40-pixel brush
- **THEN** the ring and the painted path are 40 pixels wide on screen, covering half as many photograph pixels across
  as before zooming

#### Scenario: The brush size range

- **WHEN** the user moves the brush-size slider to either end
- **THEN** the brush is 4 or 200 pixels and the value shown next to the slider follows

### Requirement: The mask can be cleared, and every change can be undone and redone

The surface SHALL offer Clear mask, which empties the mask. It SHALL be unavailable while the mask is empty.

Each completed stroke, each Auto click that changed the mask, and each Clear SHALL be one step that can be undone and
redone from the keyboard: Command+Z and Shift+Command+Z on macOS; Control+Z, and Control+Y or Shift+Control+Z, on
Windows and Linux. An Auto click that changed nothing SHALL NOT be a step. A new stroke or Auto click after an undo
SHALL discard the steps that could have been redone. The history SHALL cover only the current opening of the surface.

#### Scenario: Undoing a stroke

- **WHEN** the user paints two strokes and presses Command+Z
- **THEN** the second stroke is gone and the first remains

#### Scenario: Redoing it

- **WHEN** the user then presses Shift+Command+Z
- **THEN** the second stroke is back

#### Scenario: Undoing an Auto click

- **WHEN** the user paints a stroke, then adds an object with Auto, and presses Command+Z
- **THEN** the object is no longer masked and the stroke remains

#### Scenario: An Auto click on nothing

- **WHEN** the user clicks with Auto where no object is found, then presses Command+Z
- **THEN** the step undone is the one before that click

#### Scenario: Undoing a Clear

- **WHEN** the user clears a mask and presses Command+Z
- **THEN** the mask is as it was before the Clear

#### Scenario: A new stroke after an undo

- **WHEN** the user undoes a stroke and then paints a new one
- **THEN** the undone stroke can no longer be redone

### Requirement: The last-used tool settings are remembered

The application SHALL remember the last-used mode, tool, brush size, mask colour and opacity across surfaces and across
restarts. A value it cannot read, or one outside its range, SHALL read as its default rather than discarding the
user's other preferences. A remembered Auto SHALL open as Auto. If Auto then cannot be loaded on that opening, the
surface SHALL switch to Brush without changing what is remembered.

#### Scenario: Settings carry over

- **WHEN** the user sets Erase, a 90-pixel brush, green and 70% and closes the surface by any route
- **THEN** the next time the surface opens, for any image and after a restart, it shows Erase, 90 pixels, green and 70%

#### Scenario: Auto carries over

- **WHEN** the user chooses Auto and closes the surface
- **THEN** the next time the surface opens, Auto is the tool in use

#### Scenario: Auto remembered but not loadable

- **WHEN** Auto is remembered and the model fails to prepare on the next opening
- **THEN** Brush becomes the tool in use, and Auto is still remembered for the opening after that

#### Scenario: A damaged value

- **WHEN** the preferences file holds a brush size of 1000
- **THEN** the surface opens with a 40-pixel brush and every other preference is kept

## REMOVED Requirements

### Requirement: The Auto tool is shown but not yet available

**Reason**: Automatic selection is delivered in this change. Auto is now a working tool, described by "The Auto tool
selects a whole object at the point clicked" and the requirements around it.

**Migration**: None for users. A remembered Auto, which used to open as Brush, now opens as Auto.
