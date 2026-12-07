## MODIFIED Requirements

### Requirement: Each enhancement can be given the model it defaults to

The settings surface SHALL let the user choose, for each enhancement the application offers, which of that
enhancement's models is used when an enhancement is added without the user picking one. Object Removal SHALL be among
them, listed first because it runs first: its choice is the model and quality an image's removal runs at when the
image first gets a mask.

The models on offer, their names and the quality levels each is published at SHALL come from the catalogue the
application publishes, so no enhancement's models are restated by the surface and a model added to the library appears
here without the surface being edited.

Each model SHALL be offered at every quality level it is published at, because the level is part of the choice: it
decides what an enhancement is built at when it is added. Where a model is published at fewer or different levels than
its siblings, the levels offered for it SHALL be its own.

Every model offered SHALL show its description in the language the application is shown in.

Where the user has expressed no preference for an enhancement, the model offered first for that enhancement SHALL be
the one it defaults to, at the first quality level that model offers.

#### Scenario: Choosing a default model

- **WHEN** the user picks a model and a quality level for an enhancement and saves
- **THEN** that enhancement's default is the chosen model at the chosen level

#### Scenario: An enhancement never chosen for

- **WHEN** the user has expressed no preference for an enhancement
- **THEN** its default reads as the first model the catalogue offers for it, at that model's first quality level

#### Scenario: A model published at its own quality levels

- **WHEN** the user opens the choice for an enhancement one of whose models is published at different levels from its
  siblings
- **THEN** that model is offered at its own levels and the others at theirs

#### Scenario: Object Removal's default

- **WHEN** the user opens the Enhancements page
- **THEN** Object Removal is the first row, offering Dubai and then Abu Dhabi, each at every quality it is published at
  ("Dubai HD", "Dubai SD", "Abu Dhabi HD", "Abu Dhabi SD"), and reads as Dubai at its first quality while the user has
  chosen none

#### Scenario: Choosing Abu Dhabi for Object Removal

- **WHEN** the user chooses Abu Dhabi SD for Object Removal and saves, then applies a mask to an image that had none
- **THEN** that image's removal runs on Abu Dhabi at FP16, and its row reads "Abu Dhabi, N% removed, SD"

#### Scenario: Abu Dhabi's description in every language

- **WHEN** the application is shown in any of its languages and the user opens the Object Removal choice
- **THEN** Abu Dhabi's description is shown in that language, never as a missing key

#### Scenario: A settings file from before Object Removal had a choice

- **WHEN** the application starts with a settings file that names no Object Removal model
- **THEN** Object Removal reads as its default and every other remembered choice is kept
