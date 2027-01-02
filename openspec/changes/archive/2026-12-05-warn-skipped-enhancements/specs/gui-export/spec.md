## MODIFIED Requirements

### Requirement: Saving runs the queue one file at a time and reports each file's stage

Saving SHALL export the queued images one after another, in queue order. Each row SHALL show one stage:

- **Queued:** not reached yet.
- **Analysing:** the image is being analysed before it is enhanced, by Autopilot or to find the faces a face
  recovery needs.
- **Enhancing:** its enhancements are running.
- **Writing:** the file is being encoded and written.
- **Done:** the file is written.
- **Warning:** the file is written, but one of its enhancements was skipped.
- **Failed:** it could not be exported.

Only the row being worked on SHALL show a bar of its own. The bar SHALL follow its enhancements' progress.

One overall bar SHALL carry the batch: finished rows, plus the fraction of the row in progress, over the number of
rows. The dialog's title SHALL summarise the batch:

- **Before saving:** how many files are ready, and that nothing is written yet.
- **While running:** how many are written out of how many, and how many remain after the one in progress.
- **Once ended:** how many were written out of how many, how many failed, if any did, and how many were written with a
  warning, if any were.

A file written with a warning SHALL count as written.

A face recovery SHALL restore the faces the user has left chosen for that image at its framing. Where those faces
are not known yet, they SHALL be found before the image is enhanced.

Each file SHALL be exported on the processor chosen in Settings, at the image's framing.

#### Scenario: A batch in progress

- **WHEN** the second of four rows is being enhanced and the first is written
- **THEN** the first reads Done with its written size, the second reads Enhancing with its own bar, the other two
  read Queued
- **AND** the title reads "1 of 4 written · 2 remaining"

#### Scenario: A batch finished

- **WHEN** every one of four rows has been written
- **THEN** every row reads Done, the overall bar is full, and the title reads "4 of 4 written"

#### Scenario: A batch finished with a warning

- **WHEN** every one of four rows has been written, and one of them had an enhancement skipped
- **THEN** that row reads Warning and the other three read Done
- **AND** the title reads "4 of 4 written, 1 with a warning"

#### Scenario: A batch with a failure and a warning

- **WHEN** of four rows, one cannot be written, one is written with an enhancement skipped, and two are written
- **THEN** the title reads "3 of 4 written, 1 failed, 1 with a warning"

#### Scenario: A face recovery at export

- **WHEN** a queued image carries a face recovery whose faces have not been found at its framing
- **THEN** its row reads Analysing while the faces are found, and then Enhancing

## ADDED Requirements

### Requirement: A file written with a skipped enhancement says which one

A file SHALL end its row on the Warning stage when one of its enhancements counts as skipped, by the rule the
enhancement list uses: the run kept every one of the tiles it ran. The stage SHALL be drawn as in screen 16f of the
design artifact: a yellow pill with a warning glyph that reads Warning.

Hovering the Warning stage SHALL show a yellow tooltip to its left with the same message the enhancement list shows
for that enhancement. Where more than one enhancement of the file was skipped, the tooltip
SHALL show the message for the first of them in apply order, and only that one.

Unlike the Failed stage, clicking the Warning stage SHALL NOT copy anything.

Every string the stage uses SHALL exist in every language the application offers.

#### Scenario: Hovering a Warning stage

- **WHEN** a file is written whose Stockholm denoise was skipped, and the pointer rests on its Warning stage
- **THEN** a yellow tooltip to the left of the stage says that Stockholm can't process this image and was skipped, and
  that another Denoise model may work, as the enhancement list says it

#### Scenario: Two enhancements skipped

- **WHEN** a file is written with a Stockholm denoise followed by a Petersburg sharpen, and both were skipped
- **THEN** its Warning stage's tooltip shows Stockholm's message only
