# gui-object-removal Specification

## Purpose

The Object Removal surface: how a user marks the parts of one open photograph to be removed by painting a mask over it,
how that mask is kept with the image and reported in its list, and which tool settings the application remembers.

## Requirements

### Requirement: The user marks what to remove on a surface of its own

The application SHALL offer an Object Removal surface for the current image. The surface SHALL be drawn over the window,
with the photograph on one side and the mask's controls in a column on the other.

It SHALL be reachable only while an image is open: from the add-enhancement menu, and from the Edit mask control of the
options of the image's Object Removal row. While it is open it SHALL be the only thing the user can act on.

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

### Requirement: An image with a mask shows an Object Removal row

An image that carries a mask SHALL show an Object Removal row at the top of its enhancement list, above every other
enhancement, because removal runs before the rest of the pipeline. The row SHALL show the eraser glyph, the name
Object Removal, and a line naming the model that removes what is masked and how much of the photograph the mask
covers: `{model}, {percent}% removed` with a whole percentage, or `{model}, < 1% removed` when that rounds to zero.
The model's name SHALL be the one the application's catalogue gives it, never translated.

Operating the row SHALL open its options beside it, placed, dismissed and keyboard-operated as every other row's
options are, and SHALL NOT open the Object Removal surface by itself. Operating it again while they are open SHALL close
them. The options SHALL show the name Object Removal, the model choice the image's removal runs at, and, under a
separator, a Mask block: the heading "Mask", a centred two-line help text saying the user can create silhouettes
indicating objects to be removed, and a full-width Edit mask control. Operating Edit mask SHALL close the options and
open the Object Removal surface on that mask. Opening and closing the options without choosing anything SHALL change
nothing and start no run.

The row SHALL offer a remove control like every other row's, and removing it SHALL discard the mask, after which the
image is enhanced as if it had never had one.

The Mask block's heading, help text and Edit mask label SHALL be shown in the window's language, in every language the
application ships.

#### Scenario: The row after Apply

- **WHEN** the user applies a mask covering about a quarter of the photograph
- **THEN** the list shows an Object Removal row first, reading "Dubai, 25% removed"

#### Scenario: Opening the options from the row

- **WHEN** the user operates the Object Removal row
- **THEN** the row's options open beside it showing the model choice and the Mask block, the Object Removal surface is
  not shown, and nothing is re-run

#### Scenario: Opening the surface from the row

- **WHEN** the user operates the Object Removal row, then Edit mask in its options
- **THEN** the options close and the Object Removal surface opens with the image's mask

#### Scenario: Closing the options

- **WHEN** the Object Removal row's options are open and the user presses Escape, operates the close control, presses
  outside them or operates the row again
- **THEN** the options close, the surface is not shown, and the image's removal is unchanged

#### Scenario: The Mask block in every language

- **WHEN** the application is shown in any of its languages and the user opens the Object Removal row's options
- **THEN** the Mask heading, its help text and Edit mask are shown in that language, never as a missing key

#### Scenario: Removing the row

- **WHEN** the user removes the Object Removal row of the current image
- **THEN** the row is gone, the image carries no mask, Object Removal is available in the menu again, and the enhanced
  view shows the image's other enhancements without any removal, or the image itself if it has none

### Requirement: The mask removes what it covers from the enhanced view

An image that carries a mask SHALL have what the mask covers removed before any other enhancement is applied, and the
enhanced view SHALL show the result. The covered parts SHALL be filled in from their surroundings, and the parts of the
photograph the mask does not reach SHALL be unchanged by the removal.

An image whose only change is its mask SHALL be run, and its enhanced view SHALL show the photograph with the masked
objects removed.

While the removal is running, the canvas's progress indicator SHALL name Object Removal in the window's language, and
the removal SHALL take its share of the indicator's progress as every other enhancement does.

#### Scenario: Applying a mask to an image with no enhancements

- **WHEN** the user applies a mask over a person on an image with no other enhancement
- **THEN** a run starts, the indicator names Object Removal, and the enhanced view then shows the photograph without
  the person while the original view still shows them

#### Scenario: A mask and other enhancements

- **WHEN** an image with a denoise and an upscale is given a mask
- **THEN** the enhanced view shows the masked objects removed, and the denoise and the upscale applied to the result

#### Scenario: Pixels the mask does not reach

- **WHEN** a mask covers one small object and the image has no other enhancement
- **THEN** pixels far from that object are the same in the enhanced view as in the original

### Requirement: Objects are removed from the whole photograph before it is framed

The removal SHALL see the whole, unframed photograph, whatever the image's framing, so that the fill near a crop edge
can draw on the scenery beyond it. The photograph with its objects removed SHALL then be framed, and every other
enhancement SHALL run over that framed result.

A masked part that the framing leaves out SHALL still be removed from the photograph, and only the framed part of the
result SHALL be shown.

Changing the framing of an image whose mask is unchanged SHALL NOT remove the objects again: the removal already done
for that photograph and that mask SHALL be reused.

#### Scenario: A crop edge through a masked object

- **WHEN** a mask covers a person standing across the line where the image is later cropped
- **THEN** the enhanced view shows the cropped photograph with the part of the person inside the crop removed, filled
  in consistently with the scenery on both sides of the crop edge

#### Scenario: Reframing a masked image

- **WHEN** the objects of a masked image have been removed and the user then changes its crop
- **THEN** a run of the new framing starts, the removal is not done again, and the enhanced view shows the new framing
  with the objects removed

#### Scenario: A turned and mirrored photograph

- **WHEN** an image framed with a 30-degree turn and a horizontal mirror is given a mask over one object
- **THEN** the enhanced view shows that object removed where it is drawn in the framed photograph

### Requirement: Only a recorded change to the mask starts a run

Recording a different mask with Apply SHALL start a run of the current image with the new mask, stopping a run in
flight. Applying a mask identical to the one recorded, painting, erasing, undoing, redoing and clearing on the surface,
and closing it with Cancel, Escape or the close control SHALL NOT start or stop a run.

A mask given to an image that is not the current one SHALL start no run until that image is looked at.

#### Scenario: Editing the mask

- **WHEN** the user reopens the surface on a masked image, adds another object and applies
- **THEN** the run in flight, if any, is stopped and a run with the new mask starts

#### Scenario: Painting without applying

- **WHEN** the user paints several strokes on the surface and cancels
- **THEN** no run is started or stopped

#### Scenario: Applying the same mask again

- **WHEN** the user opens the surface on a masked image and applies without changing anything
- **THEN** no run is started

### Requirement: An export removes what each image's mask covers

An export of an image that carries a mask SHALL remove what the mask covers, from the whole photograph and at the
source's own depth, before the image is framed and its other enhancements are applied, exactly as the enhanced view is
made. Each image in a batch SHALL be exported with its own mask as it stands when the batch reaches it. An image with no
mask SHALL be exported as it was before masks existed.

#### Scenario: Exporting a masked image

- **WHEN** the user exports an image whose mask covers a person, with no other enhancement
- **THEN** the written file shows the photograph without the person

#### Scenario: A batch with one masked image

- **WHEN** the user exports two images and only one of them carries a mask
- **THEN** the objects are removed from that one's file only

#### Scenario: A 16-bit photograph

- **WHEN** a 16-bit photograph carrying a mask is exported to a format that holds 16 bits
- **THEN** the file is written at 16 bits with the masked objects removed

### Requirement: A removal keeps the model it was first applied with

An image's removal SHALL run on the Object Removal model and quality that Settings gives as its default at the moment the
image first gets a mask. Later edits to that mask SHALL keep the image's model and quality, and a later change of the
default in Settings SHALL NOT change them. Removing the row and applying a mask again SHALL take the default then in
force.

The options of the image's Object Removal row SHALL offer every Object Removal model the catalogue publishes, each at
every quality it is published at, in the catalogue's order, with the one the image's removal runs at shown as chosen.
Choosing another SHALL switch that image's removal to it, keep the mask, update the row's line, re-run the image and
leave the options open; it SHALL change neither Settings' default nor any other image's removal. Choosing the one
already chosen SHALL change nothing and start no run. A mask applied after the switch SHALL keep the chosen model.

#### Scenario: Changing the default after applying

- **WHEN** the user applies a mask while the default is Dubai HD, then changes the default to Dubai SD and saves
- **THEN** that image's removal still runs at HD, and a mask applied afterwards to an image that had none runs at SD

#### Scenario: The models on offer

- **WHEN** the user opens the options of an image's Object Removal row whose removal runs on Dubai HD
- **THEN** the options offer Dubai HD, Dubai SD, Abu Dhabi HD and Abu Dhabi SD, with Dubai HD shown as chosen

#### Scenario: Switching the model of one image

- **WHEN** two images carry masks on Dubai HD and the user chooses Abu Dhabi SD in the first image's Object Removal
  options
- **THEN** the first image's row reads "Abu Dhabi, N% removed, SD" with the same N, the first image is re-run on Abu
  Dhabi at FP16, the options stay open, the second image still runs on Dubai HD, and Settings' default is unchanged

#### Scenario: Choosing the model already chosen

- **WHEN** the user chooses the model and quality the image's removal already runs at
- **THEN** nothing changes and nothing is re-run

#### Scenario: Editing the mask after switching

- **WHEN** the user switches an image's removal to Abu Dhabi HD, then operates Edit mask, changes the mask and applies
- **THEN** the image's removal runs the new mask on Abu Dhabi HD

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
