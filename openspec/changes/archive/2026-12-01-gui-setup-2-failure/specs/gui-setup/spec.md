## MODIFIED Requirements

### Requirement: The reason for the failure is on screen and can be copied

The failure dialog SHALL show the reason the initialization gave, as its own text rather than as a summary or a
fixed sentence - so that two different failures do not read identically.

It SHALL be shown on **one line**, with what does not fit ellipsised rather than wrapped, so that the row
carrying it is the height the same row is while a component is transferring. A failure must not resize the list
it is reported in.

Clicking that text SHALL copy the **whole** reason - not the part of it that was drawn - and the dialog SHALL
confirm that it was copied, for long enough to read and no longer. This is what makes the truncation
affordable: what a user puts in a bug report is the sentence the library composed, URL and all. The text on
screen does not need to be selectable: copying on click is how the reason is taken, and a selection could only
cover the part that was drawn.

Where a component is marked as having stopped, the reason SHALL be shown against that component, so which
failure belongs to which component needs no working out.

#### Scenario: A transfer that was reset

- **WHEN** a component's transfer fails because the connection was reset
- **THEN** the dialog shows the reason the initialization gave, against that component's row, on one line

#### Scenario: A reason longer than the row

- **WHEN** the reason does not fit on one line
- **THEN** it is ellipsised rather than wrapped, and the row is the height it would be with a progress track

#### Scenario: Copying the reason

- **WHEN** the user clicks the reason
- **THEN** the whole reason is on the clipboard, including the part that was not drawn
- **AND** the dialog says it was copied, and stops saying so shortly afterwards
