## REMOVED Requirements

### Requirement: An image with a mask shows an Object Removal row that changes no output

**Reason**: Dubai is delivered, so the mask now removes what it covers: the row changes the run, the enhanced view and
every export. The row itself is kept, restated under "An image with a mask shows an Object Removal row".
**Migration**: None for users. The row's line, its place, opening the surface from it and its remove control are
unchanged; the requirements "The mask removes what it covers from the enhanced view", "Only a recorded change to the
mask starts a run" and "An export removes what each image's mask covers" say what it now changes.

## ADDED Requirements

### Requirement: An image with a mask shows an Object Removal row

An image that carries a mask SHALL show an Object Removal row at the top of its enhancement list, above every other
enhancement, because removal runs before the rest of the pipeline. The row SHALL show the eraser glyph, the name
Object Removal, and a line naming the model that removes what is masked and how much of the photograph the mask
covers: `{model}, {percent}% removed` with a whole percentage, or `{model}, < 1% removed` when that rounds to zero.
The model's name SHALL be the one the application's catalogue gives it, never translated.

Operating the row SHALL open the Object Removal surface on that mask. The row SHALL offer a remove control like every
other row's, and removing it SHALL discard the mask, after which the image is enhanced as if it had never had one.

#### Scenario: The row after Apply

- **WHEN** the user applies a mask covering about a quarter of the photograph
- **THEN** the list shows an Object Removal row first, reading "Dubai, 25% removed"

#### Scenario: Opening the surface from the row

- **WHEN** the user operates the Object Removal row
- **THEN** the Object Removal surface opens with the image's mask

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
image first gets a mask. Later edits to that mask SHALL keep the same model and quality, and a later change of the
default in Settings SHALL NOT change them, as every other enhancement keeps the model it was added with. Removing the
row and applying a mask again SHALL take the default then in force.

#### Scenario: Changing the default after applying

- **WHEN** the user applies a mask while the default is Dubai HD, then changes the default to Dubai SD and saves
- **THEN** that image's removal still runs at HD, and a mask applied afterwards to an image that had none runs at SD
