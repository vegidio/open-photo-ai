## MODIFIED Requirements

### Requirement: An enhancement is added from a menu of what can be run

While an image is open, the interface SHALL offer a control that lists the enhancements this
application can run, and choosing one SHALL add it to that image's list.

The menu's first entry SHALL be Object Removal, above every enhancement, because removal runs before the rest of the
pipeline. Choosing it SHALL open the Object Removal surface for the current image instead of adding anything; the
image's list gains its Object Removal row only when a mask is applied there (see `gui-object-removal`).

The menu SHALL offer every enhancement the application presents, and SHALL offer each of them once:
an enhancement already in the list SHALL be shown as unavailable rather than removed from the menu,
so the menu keeps its shape as a list is built up. Object Removal SHALL be shown as unavailable in the same way while
the image carries a mask.

An enhancement SHALL be added carrying the model the user chose as that enhancement's default, and an
upscale SHALL additionally be added at a scale suited to the image's size rather than at a fixed one -
a small photograph can afford more enlargement than a large one. A light adjustment and a colour balance
SHALL each be added at a bias of 50%. A denoise and a sharpen SHALL each be added at a strength of 100%,
the model's own output. A colorization SHALL be added carrying its model alone.

Adding an enhancement SHALL NOT open its options: the user opens them from its row.

The list SHALL be shown in the order the enhancements are applied, whatever order they were added in.

#### Scenario: Adding an enhancement

- **WHEN** the user chooses an enhancement from the menu
- **THEN** it is added to the current image's list, carrying that enhancement's default model, and its options stay
  closed

#### Scenario: Every enhancement in the menu

- **WHEN** the menu is opened
- **THEN** it offers Object Removal, Denoise, Face Recovery, Colorization, Light Adjustment, Color Balance, Sharpen and
  Upscale, in that order

#### Scenario: An enhancement already added

- **WHEN** the menu is opened while an enhancement is already in the list
- **THEN** that entry is shown as unavailable and cannot be chosen a second time

#### Scenario: The scale a new upscale arrives at

- **WHEN** an upscale is added to a small image and to a large one
- **THEN** the smaller image's upscale arrives at a larger scale than the larger image's

#### Scenario: The bias a new light adjustment arrives at

- **WHEN** a light adjustment is added
- **THEN** it carries a bias of 50%

#### Scenario: The bias a new colour balance arrives at

- **WHEN** a colour balance is added
- **THEN** it carries a bias of 50%

#### Scenario: The strength a new denoise arrives at

- **WHEN** a denoise is added
- **THEN** it carries a strength of 100%

#### Scenario: The strength a new sharpen arrives at

- **WHEN** a sharpen is added
- **THEN** it carries a strength of 100%

#### Scenario: The model a new colorization arrives with

- **WHEN** a colorization is added by a user who has not chosen a default colorization model
- **THEN** it carries Delhi

#### Scenario: Added between the enhancements already there

- **WHEN** a light adjustment is added to a list holding a face recovery and an upscale
- **THEN** it is shown between the two, whatever order the three were added in

#### Scenario: Colour balance in pipeline order

- **WHEN** a colour balance is added to a list holding a light adjustment and an upscale
- **THEN** it is shown between the two, whatever order the three were added in

#### Scenario: Denoise first in pipeline order

- **WHEN** a denoise is added to a list holding a face recovery and an upscale
- **THEN** it is shown above both, whatever order the three were added in

#### Scenario: Sharpen in pipeline order

- **WHEN** a sharpen is added to a list holding a colour balance and an upscale
- **THEN** it is shown between the two, whatever order the three were added in

#### Scenario: Colorization in pipeline order

- **WHEN** a colorization is added to a list holding a face recovery and a light adjustment
- **THEN** it is shown between the two, whatever order the three were added in

#### Scenario: Denoise first in the menu

- **WHEN** the menu is opened
- **THEN** Denoise is the first enhancement it offers, directly after Object Removal

#### Scenario: Object Removal first in the menu

- **WHEN** the menu is opened
- **THEN** Object Removal is its first entry

#### Scenario: Choosing Object Removal

- **WHEN** the user chooses Object Removal from the menu
- **THEN** the Object Removal surface opens for the current image and the image's list is unchanged

#### Scenario: Object Removal on an image that carries a mask

- **WHEN** the menu is opened for an image that carries a mask
- **THEN** Object Removal is shown as unavailable and cannot be chosen

#### Scenario: Sharpen in the menu

- **WHEN** the menu is opened
- **THEN** Sharpen is offered after Color Balance and before Upscale

#### Scenario: Colorization in the menu

- **WHEN** the menu is opened
- **THEN** Colorization is offered after Face Recovery and before Light Adjustment

#### Scenario: No image open

- **WHEN** no image is open
- **THEN** the control that adds an enhancement is unavailable
