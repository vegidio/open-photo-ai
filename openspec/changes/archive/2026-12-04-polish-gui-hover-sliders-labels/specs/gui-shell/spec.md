## MODIFIED Requirements

### Requirement: The select-all control reports how much of the strip is picked

The select-all control SHALL report three states - nothing picked, some of the open images picked, and
all of them picked - and SHALL read as an instruction to unpick once every open image is picked.

Operating it SHALL pick every open image when not all of them are picked, and unpick every one of them
when they all are.

The control's label SHALL be part of the control: pressing the label SHALL operate it exactly as
pressing its checkbox does, and the label and checkbox SHALL be one control to assistive technology,
named by the label.

#### Scenario: Nothing is picked

- **WHEN** no open image is picked
- **THEN** the control reports nothing picked and offers to select all

#### Scenario: Some are picked

- **WHEN** some but not all of the open images are picked
- **THEN** the control reports a partial selection

#### Scenario: All are picked

- **WHEN** every open image is picked
- **THEN** the control reports all picked and offers to unselect all

#### Scenario: Picking everything

- **WHEN** the user operates the control while only some images are picked
- **THEN** every open image is picked

#### Scenario: Unpicking everything

- **WHEN** the user operates the control while every image is picked
- **THEN** no image is picked

#### Scenario: Pressing the label

- **WHEN** the user presses the "Select all" label rather than its checkbox, while only some images are picked
- **THEN** every open image is picked
- **AND** pressing the label, now reading "Unselect all", once more unpicks them all

#### Scenario: The label while the control is unavailable

- **WHEN** the select-all control is disabled and the user presses its label
- **THEN** nothing is picked or unpicked

### Requirement: What the window draws at the bottom of the canvas stays clear of the drawer

The drawer is drawn over the canvas rather than beside it, so whatever the window anchors to the
canvas's bottom edge SHALL be drawn clear of whichever of the drawer's two states is showing - the
unfolded body or the folded header - rather than behind or over it.

This covers the notices the window raises and the labels naming each side of a comparison. Both say
which of several things the user is looking at, and both are unreadable behind the strip; the drawer
moving is what makes where they sit a question at all.

The labels naming each side of a comparison SHALL travel with the drawer while it unfolds and folds,
over the same duration and with the same easing as the drawer, so they keep the same distance from it
throughout rather than jumping to their new place at the start or the end of the drawer's movement.
Where the system asks for reduced motion, they SHALL move in one step, as the drawer then does.

#### Scenario: A notice with the drawer unfolded

- **WHEN** a notice is raised while the drawer is unfolded
- **THEN** it is drawn clear of the drawer's body

#### Scenario: A notice with the drawer folded

- **WHEN** a notice is raised while the drawer is folded
- **THEN** it is drawn clear of the drawer's header

#### Scenario: The drawer moves under a notice already shown

- **WHEN** the drawer unfolds while a notice is on screen
- **THEN** the notice moves with it and stays clear of the strip

#### Scenario: The pane labels with the drawer unfolded

- **WHEN** the drawer is unfolded
- **THEN** each pane's label is drawn clear of the drawer's body, in every comparison

#### Scenario: The pane labels with the drawer folded

- **WHEN** the drawer is folded
- **THEN** each pane's label is drawn clear of the canvas's bottom edge

#### Scenario: The pane labels while the drawer slides

- **WHEN** the drawer unfolds or folds while an image is shown
- **THEN** each pane's label moves up or down together with the drawer, over the drawer's own duration and easing
- **AND** midway through the movement the label is between its folded and unfolded places, not already at either

#### Scenario: The drawer turns back midway

- **WHEN** the drawer is folded again before it has finished unfolding
- **THEN** the pane labels turn back with it from where they are, without jumping
