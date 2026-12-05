## MODIFIED Requirements

### Requirement: An enhancement can be removed

Each enhancement in the list SHALL offer a way to remove it, reachable both by pointer and by
keyboard, and removing one SHALL leave the rest of the list untouched.

The control SHALL be revealed when its own enhancement is under the pointer or holds focus rather
than being drawn on every row at once, so a list of several reads as a list rather than as a column of
controls.

Once revealed, the control SHALL show the emphasis of a control about to be operated only while the
pointer is over the control itself. While the pointer is over the rest of its row, the control SHALL
show only its glyph, without a background of its own that stands out from the row's. Revealing a
control is not inviting the user to press it, and emphasising it before the pointer reaches it would
point at the wrong target.

#### Scenario: Removing one of several

- **WHEN** the user removes one enhancement from a list of several
- **THEN** that one is gone from the list and the others remain, in their order

#### Scenario: Reaching the control

- **WHEN** an enhancement's row is under the pointer, or reached with the keyboard
- **THEN** the control that removes it is available

#### Scenario: The pointer over the row but not the control

- **WHEN** the pointer is over an enhancement's row and not over its remove control
- **THEN** the remove control's glyph is shown
- **AND** the control has no background that stands out from the row's

#### Scenario: The pointer over the control

- **WHEN** the pointer moves onto an enhancement's remove control
- **THEN** the control is drawn with a background that stands out from the row's
- **AND** the emphasis goes away when the pointer moves off the control and stays on the row
