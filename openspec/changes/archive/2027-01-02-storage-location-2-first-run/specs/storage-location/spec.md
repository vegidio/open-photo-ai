## ADDED Requirements

### Requirement: The default location can be read before one is chosen

The application SHALL report the default location's parent folder at any time, without creating or changing anything, and
whichever location is recorded.

#### Scenario: A new user

- **WHEN** the default location is read on a machine where the application never initialized
- **THEN** the user's configuration directory is reported, and nothing is created

#### Scenario: An unavailable custom location

- **WHEN** the default location is read while the recorded location's drive is not connected
- **THEN** the user's configuration directory is reported, and the record is unchanged
