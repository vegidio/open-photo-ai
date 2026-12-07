## MODIFIED Requirements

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
