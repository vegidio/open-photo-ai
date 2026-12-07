## MODIFIED Requirements

### Requirement: Faces are found in the photograph as it is framed, and are expressed in its pixels

Faces SHALL be found in the photograph as the user has framed it - flipped, turned and cut - and
every coordinate reported SHALL be in the pixels of that framed photograph rather than of the file
on disk. Where the photograph carries a mask, faces SHALL be found after what the mask covers has been
removed, so a face that is removed is not found.

The framed photograph, with its objects removed, is what a face-recovery run is applied to and what
the window draws, so a coordinate in the unframed photograph's space would name a place in neither.

#### Scenario: An unframed photograph

- **WHEN** faces are found in a photograph the user has not framed
- **THEN** the coordinates are in the pixels of the photograph as it was opened

#### Scenario: A framed photograph

- **WHEN** faces are found in a photograph that has been turned and cut
- **THEN** the coordinates are in the pixels of the framed photograph, and a face the cut removed is
  not among them

#### Scenario: A face under the mask

- **WHEN** faces are found in a photograph with two people, one of whom is covered by its mask
- **THEN** only the other person's face is found, and only it can be chosen and restored
