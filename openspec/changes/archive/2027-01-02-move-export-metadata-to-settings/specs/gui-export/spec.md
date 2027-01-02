## ADDED Requirements

### Requirement: Exported files follow the metadata preferences in Settings

Every file the window exports SHALL keep or leave out its source's metadata, and the location in it, as the saved
preferences in Settings say (see `gui-settings`). The preferences in force SHALL be the ones saved when the batch
starts, and SHALL apply to every file in it.

The export dialog SHALL NOT offer these choices. A choice an earlier version of the export dialog stored SHALL be
ignored.

The color profile SHALL be kept whatever the preferences are, because the picture's colors depend on it.

#### Scenario: A user who has never chosen

- **WHEN** the user exports a photograph carrying a GPS position without having changed any metadata preference
- **THEN** the file keeps the photograph's other metadata, such as when it was taken
- **AND** the file carries no GPS position

#### Scenario: The location kept

- **WHEN** the user switches Remove location off in Settings, saves, then exports the photograph
- **THEN** the file carries the photograph's GPS position

#### Scenario: All metadata removed

- **WHEN** the user chooses Remove all in Settings, saves, then exports several photographs
- **THEN** no file carries EXIF, IPTC or XMP data
- **AND** each file keeps its source's color profile, where its format can hold one

#### Scenario: The export dialog

- **WHEN** the user opens the export dialog
- **THEN** it shows no metadata and no location choice

#### Scenario: A choice stored by the earlier export dialog

- **WHEN** the settings file holds a metadata choice stored by the earlier export dialog, and none made in Settings
- **THEN** the export follows the defaults in Settings
- **AND** the remembered prefix, suffix, folder, overwriting and format are kept
