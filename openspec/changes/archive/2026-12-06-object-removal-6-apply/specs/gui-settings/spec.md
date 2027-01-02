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
- **THEN** Object Removal is the first row, offering Dubai at each quality it is published at, and reads as Dubai at
  its first quality while the user has chosen none

#### Scenario: A settings file from before Object Removal had a choice

- **WHEN** the application starts with a settings file that names no Object Removal model
- **THEN** Object Removal reads as its default and every other remembered choice is kept

### Requirement: The user can choose which enhancements Autopilot may suggest

The settings surface SHALL let the user choose, for each enhancement the application offers, whether Autopilot may
suggest it. The choice SHALL be shown beside that enhancement's default model, so each enhancement is listed once with
everything the surface holds about it.

Object Removal SHALL be listed with no such choice: Autopilot never suggests it, because what it removes is something
only the user can mark. Its row SHALL leave the Autopilot column empty.

An enhancement Autopilot may not suggest SHALL still be available to add by hand. The choice governs what Autopilot
proposes, not what the application can do.

Where the user has expressed no preference, Autopilot SHALL be allowed to suggest every enhancement, so that Autopilot
behaves as it did before the choice existed until the user opts an enhancement out. An enhancement the application
offers that the user has never been asked about - one added in a later version - SHALL likewise start allowed.

The choice SHALL be remembered across restarts and be a draft until saved, like every other preference the surface
holds. A remembered choice that cannot be read SHALL be treated as allowing every enhancement, by the rule every other
remembered preference already follows.

Whenever the application analyses an image for Autopilot, it SHALL ask for only the enhancements the user allows.
Switching every enhancement off SHALL leave Autopilot suggesting nothing, and SHALL NOT be an error. The choice in
force is the saved one at the moment an analysis is asked for. Saving a different choice SHALL NOT stop or change an
analysis already under way, and SHALL NOT analyse again a photograph that has already been analysed.

#### Scenario: A user who has never chosen

- **WHEN** the user opens the Enhancements page without having changed any Autopilot choice
- **THEN** every enhancement is shown as one Autopilot may suggest, except Object Removal, which shows no choice

#### Scenario: Opting an enhancement out

- **WHEN** the user switches Autopilot off for colorization and saves
- **THEN** colorization is recorded as an enhancement Autopilot may not suggest
- **AND** colorization can still be added by hand
- **AND** the choice is still in effect after a restart

#### Scenario: A choice made but not saved

- **WHEN** the user switches Autopilot off for an enhancement and cancels
- **THEN** that enhancement is still recorded as one Autopilot may suggest

#### Scenario: A remembered choice that cannot be read

- **WHEN** the application starts and the remembered Autopilot choice is not something it can read
- **THEN** every enhancement reads as one Autopilot may suggest
- **AND** every other remembered preference is left as it was

#### Scenario: The choice governs the next analysis

- **WHEN** the user switches colorization off for Autopilot and saves, then opens a grayscale photograph with
  Autopilot on
- **THEN** the photograph is analysed and no colorization is added to it

#### Scenario: Every enhancement switched off

- **WHEN** the user switches every enhancement off for Autopilot and saves, then opens a photograph with Autopilot on
- **THEN** nothing is added to it and nothing is reported

#### Scenario: Object Removal in a remembered exclusion

- **WHEN** the settings file lists Object Removal among the enhancements Autopilot may not suggest
- **THEN** that entry is ignored, and every other remembered exclusion is kept
