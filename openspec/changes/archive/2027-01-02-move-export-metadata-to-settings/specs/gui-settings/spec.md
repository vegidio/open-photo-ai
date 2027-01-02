## ADDED Requirements

### Requirement: The user can choose what metadata exported files keep

The Export page SHALL let the user choose whether exported files keep their source's metadata - its EXIF, IPTC and XMP
data - and, separately, whether the metadata kept leaves out where the photograph was taken.

- **Metadata:** Keep all or Remove all. Where the user has expressed no preference, it SHALL be Keep all.
- **Remove location:** on or off. Where the user has expressed no preference, it SHALL be on.

While Remove all is chosen, Remove location SHALL be shown on and unavailable, with a line saying the location is
already removed with the rest of the metadata. The user's own choice SHALL be kept meanwhile, and SHALL be shown again
when Keep all is chosen.

Both SHALL be remembered across restarts and be drafts until saved, like every other preference the surface holds. A
remembered value that cannot be read SHALL be treated as its default and SHALL cost no other preference, so an
unreadable location choice removes the location rather than exposing it.

#### Scenario: A user who has never chosen

- **WHEN** the user opens the Export page without having changed any metadata preference
- **THEN** Metadata reads Keep all and Remove location reads on

#### Scenario: Keeping the location

- **WHEN** the user switches Remove location off, saves and restarts the application
- **THEN** Remove location still reads off

#### Scenario: A choice made but not saved

- **WHEN** the user chooses Remove all and cancels
- **THEN** Metadata still reads Keep all the next time the surface is opened

#### Scenario: Removing all metadata

- **WHEN** Remove location is off and the user chooses Remove all
- **THEN** Remove location is shown on and cannot be changed
- **AND** its description says the location is already removed with the rest of the metadata

#### Scenario: Keeping metadata again

- **WHEN** the user switches Remove location off, chooses Remove all, then chooses Keep all
- **THEN** Remove location reads off and can be changed

#### Scenario: A remembered choice that cannot be read

- **WHEN** the application starts and the remembered Remove location value is not something it can read
- **THEN** Remove location reads on
- **AND** every other remembered preference is left as it was

## MODIFIED Requirements

### Requirement: A page's settings can be reset to their defaults

The settings surface SHALL offer a way to put the settings on the page being viewed back to their defaults. Only that
page's settings SHALL change; the settings on the other pages SHALL be left as they are in the draft.

A reset SHALL change the draft and nothing else. Nothing SHALL be applied until the user saves, and cancelling after a
reset SHALL leave every preference as it was when the surface was opened. A reset SHALL NOT empty the image cache,
delete a model, or undo either. A reset SHALL NOT change or forget the remembered window placement.

A setting's default SHALL be the value it reads as for a user who has never chosen: the language the application
would start in on a first launch, the window's size and position remembered, the particle field, analytics on, the
automatic processor, each enhancement's first catalogue model at its first quality level, every enhancement allowed
for Autopilot, each export format's starting quality, exports keeping their metadata without its location, and unused
models deleted after 30 days.

#### Scenario: Resetting the Export page

- **WHEN** the user changes the JPEG quality and the language, then resets the Export page
- **THEN** every export quality reads its starting value
- **AND** the language still reads as the user changed it

#### Scenario: Resetting the Export page's metadata preferences

- **WHEN** the user switches Remove location off and chooses Remove all, then resets the Export page
- **THEN** Metadata reads Keep all and Remove location reads on

#### Scenario: A reset is a draft

- **WHEN** the user resets a page and then cancels
- **THEN** every preference is what it was before the surface was opened

#### Scenario: A reset that is saved

- **WHEN** the user resets the Enhancements page and saves
- **THEN** every enhancement defaults to its first catalogue model at its first quality level
- **AND** Autopilot may suggest every enhancement

#### Scenario: Resetting the General page

- **WHEN** the user switches off remembering the window's size and position, then resets the General page
- **THEN** remembering the window's size and position reads as on

#### Scenario: Resetting the Storage page

- **WHEN** the user switches auto-delete off, sets 90 days, then resets the Storage page
- **THEN** auto-delete reads as on, after 30 days
- **AND** no model and no cached result is removed
