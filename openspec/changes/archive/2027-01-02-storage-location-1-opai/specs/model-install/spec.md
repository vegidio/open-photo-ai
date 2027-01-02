## MODIFIED Requirements

### Requirement: A named model artifact installs to disk

The application SHALL install the files backing a named model artifact under the application's folder
in the storage location (see the `storage-location` capability), creating what does not exist. An install SHALL NOT report success unless
every file backing that artifact is in place at its published size.

#### Scenario: A model that is not yet installed

- **WHEN** an install runs for an artifact whose files are not on disk
- **THEN** every published file backing that artifact is downloaded and placed under the
  application's folder in the storage location
- **AND** the install reports success

#### Scenario: An artifact the published listing does not name

- **WHEN** an install runs for an artifact with no entry in any available manifest
- **THEN** the install fails with an error naming that artifact
- **AND** no transfer is attempted
