## ADDED Requirements

### Requirement: An enhancement that could not be applied is marked in the list

An enhancement SHALL count as **skipped** when the result held for its image reports that its run kept every one of
the tiles it ran. An enhancement that reports no tile counts, or that kept fewer than all of them, SHALL NOT count as
skipped.

The mark SHALL follow the result it came from. It SHALL be shown on an enhancement only while that enhancement and
every enhancement before it in the list are the ones the held result was made with, at the framing it was made at. A
change after it in the list SHALL NOT remove the mark, and a change to it or to anything before it SHALL remove the
mark until a result for the new list lands.

A skipped enhancement's row SHALL be drawn in the warning state of screen 06b of the design artifact:

- The row's background is tinted yellow.
- Its glyph and its info line are yellow.
- Its info line reads "*{model}* skipped", naming the model the enhancement ran, in place of what it is set to do.
- A yellow warning icon sits at the row's right edge.

Hovering the warning icon SHALL show a tooltip beneath it, drawn as in screen 06b. The tooltip SHALL say that the model
cannot process this image and was skipped, and that another model of the same family may work, and nothing else. It
SHALL NOT say that other enhancements were applied without it, whether or not the list holds others.

With the pointer on a skipped enhancement's row, the warning icon SHALL move left and the control that removes the
enhancement SHALL appear in its usual place, so that both stay reachable. The remove control SHALL behave exactly as it
does on any other row.

Every string the mark uses SHALL exist in every language the application offers.

#### Scenario: Every tile of a denoise kept its input

- **WHEN** the held result reports that a Stockholm denoise kept all of its tiles
- **THEN** the denoise's row is tinted yellow, with a yellow glyph and a yellow line reading "Stockholm skipped"
- **AND** a yellow warning icon is drawn at its right edge

#### Scenario: Only some tiles kept their input

- **WHEN** the held result reports that a Stockholm denoise kept 39 of its 40 tiles
- **THEN** the denoise's row is drawn as any other row

#### Scenario: Hovering the warning icon

- **WHEN** the pointer rests on a skipped denoise's warning icon, and the list also holds an upscale
- **THEN** a tooltip beneath the icon reads "Stockholm can't process this image, so it was skipped. Another Denoise
  model may work."
- **AND** it does not mention other enhancements

#### Scenario: The skipped enhancement is the only one

- **WHEN** the pointer rests on the warning icon of a skipped denoise that is the only enhancement in the list
- **THEN** the tooltip reads the same message as when the list holds others

#### Scenario: The pointer on a skipped row

- **WHEN** the pointer is over a skipped enhancement's row
- **THEN** the warning icon and the remove control are both drawn, the remove control in its usual place and the icon
  to its left

#### Scenario: A later enhancement changes

- **WHEN** the scale of an upscale that comes after a skipped denoise is changed
- **THEN** the denoise's row stays marked while the new result is made

#### Scenario: The skipped enhancement changes

- **WHEN** the model of a skipped denoise is changed from Stockholm to Gothenburg
- **THEN** the denoise's row is drawn without the mark, and reports what it is set to do
