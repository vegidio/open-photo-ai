## ADDED Requirements

### Requirement: The command uses the recorded storage location

The command SHALL use the storage location recorded for the user (see the `storage-location` capability), and the
default location when none was chosen. It SHALL NOT ask for a location or change the recorded one.

When the recorded location is unavailable, the command SHALL fail before downloading anything. The message SHALL name
the location where it is known, and SHALL tell the user to connect the drive or choose another location in the
application. No output SHALL be written.

#### Scenario: A location chosen in the GUI

- **WHEN** the user chose `D:\` in the GUI and runs `opai photo.jpg --up -o out.png`
- **THEN** the command uses the runtime and models in `D:\`, and downloads none that are already there

#### Scenario: First use is the command line

- **WHEN** the application never ran for this user, and the user runs the command
- **THEN** it installs into the default location without asking

#### Scenario: The drive is not connected

- **WHEN** the recorded location's drive is not connected and the user runs `opai photo.jpg --up -o out.png`
- **THEN** the command fails naming the location, nothing is downloaded, and `out.png` is not written
