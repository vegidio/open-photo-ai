## ADDED Requirements

### Requirement: Turning, mirroring, resetting and choosing a ratio are animated

When the user mirrors the photograph, operates the quarter-turn action, operates reset or chooses an aspect ratio,
the surface SHALL move from what it showed to what the action leaves over 350 ms on an ease-in-out curve, instead of
showing the result at once. Everything the action changes SHALL move together over the same 350 ms: the photograph's
turn, its mirroring, its size and position in the surface, and the rectangle.

- A mirror SHALL be shown as the photograph narrowing to a line through its centre along the mirrored axis, then
  widening again mirrored. The axis SHALL be the photograph's own, so a mirror applied to a leaning photograph narrows
  it along the lean.
- A quarter turn SHALL be shown as the photograph turning a quarter clockwise while it is resized to fit the surface
  in its new orientation, and the rectangle moving to where the turn leaves it.
- A reset SHALL turn the photograph back by the shortest way and unwind every mirror in force at the same time, while
  the rectangle and the magnification return to the whole, fitted photograph. Where both mirrors are undone at once
  the photograph SHALL narrow to a point midway and grow back.
- A ratio SHALL be shown as the rectangle moving to its new shape and place while the photograph stays still.
  **This diverges from the reference implementation**, where the rectangle reaches the new ratio at once.

Throughout, the photograph's mirroring and turn SHALL be shown as a mirror and a turn. The photograph SHALL NOT shear
or skew at any point. **This diverges from the reference implementation**, where the photograph shears mid-turn
during a quarter turn, whether or not it is mirrored.

On reset the rectangle SHALL take the full 350 ms, in step with the photograph. **This diverges from the reference
implementation**, where the rectangle reaches its end in about a third of that.

The fine rotation, dragging the rectangle, dragging or magnifying the photograph, typing a dimension and swapping the
dimensions SHALL take effect at once, without animation.

An action taken while an animation is running SHALL carry on from what is shown at that moment towards its own
result, rather than jumping to the end of the first animation or starting from the beginning.

While an animation is running, pressing on the rectangle or the photograph SHALL start no drag.

What the surface would apply SHALL be the action's result from the moment the action is taken. The animation SHALL
NOT change the framing that is applied, nor the dimensions shown.

When the operating system asks for reduced motion, every one of these actions SHALL show its result at once.
**This diverges from the reference implementation**, which animates whatever the setting.

#### Scenario: Mirroring horizontally

- **WHEN** the user operates the horizontal mirror on an unturned photograph
- **THEN** over 350 ms the photograph narrows to a vertical line through its centre and widens again mirrored, and the
  rectangle does not move

#### Scenario: Mirroring a leaning photograph

- **WHEN** the user sets a fine rotation of 20 degrees and then operates the horizontal mirror
- **THEN** the photograph narrows and widens along its own leaning axis, not the screen's

#### Scenario: A quarter turn on a landscape photograph

- **WHEN** the user operates the quarter-turn action on a landscape photograph framed whole
- **THEN** over 350 ms the photograph turns a quarter clockwise and shrinks to fit the surface standing up, and the
  rectangle moves from the landscape outline to the portrait one at the same time

#### Scenario: A quarter turn on a photograph mirrored on both axes

- **WHEN** the user mirrors the photograph horizontally and vertically and then operates the quarter-turn action
- **THEN** the photograph turns as a rectangle throughout and never shears into a parallelogram

#### Scenario: Resetting a turned and mirrored photograph

- **WHEN** the user has turned the photograph a quarter, mirrored it on both axes and locked 4:5, and then operates
  reset
- **THEN** over 350 ms the photograph turns back a quarter, narrows to a point midway and grows back unmirrored, and
  the rectangle moves to the whole photograph over the same 350 ms

#### Scenario: Choosing a ratio

- **WHEN** the user chooses 4:5 on a landscape photograph framed whole
- **THEN** over 350 ms the rectangle moves to the largest 4:5 rectangle centred where it was, and the photograph does
  not move

#### Scenario: Moving the fine rotation

- **WHEN** the user drags the fine rotation
- **THEN** the photograph follows it at once, with no animation behind it

#### Scenario: A second action during an animation

- **WHEN** the user operates the quarter-turn action and operates it again before the first turn has finished
- **THEN** the photograph turns on from where it was drawn at the second press to a half turn, without jumping

#### Scenario: Pressing the rectangle during an animation

- **WHEN** the user presses on a corner of the rectangle while a quarter turn is animating
- **THEN** no drag starts, and the rectangle continues to where the turn leaves it

#### Scenario: Applying during an animation

- **WHEN** the user chooses 16:9 and applies before the rectangle has finished moving
- **THEN** the framing applied is the 16:9 rectangle the choice produced

#### Scenario: Reduced motion

- **WHEN** the operating system asks for reduced motion and the user operates the quarter-turn action
- **THEN** the photograph is shown turned and fitted, and the rectangle in its new place, at once
