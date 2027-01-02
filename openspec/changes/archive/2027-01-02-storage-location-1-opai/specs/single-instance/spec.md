## MODIFIED Requirements

### Requirement: At most one process per user may be initialized

The application SHALL permit at most one initialized process per user. A process attempting to
initialize while another process of the same user holds the claim SHALL be refused with an error
distinguishable from every other initialization failure.

The claim is scoped to the configuration directory, which each platform resolves per user. Two users
signed into one machine resolve two directories and contend for nothing, so neither is refused
because of the other. Two applications initialized under different names likewise resolve two
directories and both succeed.

A storage location outside the configuration directory (see the `storage-location` capability) can be
chosen by more than one user. The claim SHALL therefore cover the application's folder in that location
too, and a process SHALL be refused, with the same error, while a process of any user holds it.

The claim is made by the library, not by each application, so every binary that initializes is
subject to it whether or not it asked to be.

#### Scenario: A second process is refused

- **WHEN** a process initializes under an application name while another process of the same user is
  already initialized under that name
- **THEN** initialization fails with an "already running" error, distinguishable from an error about
  the disk, the network or the hardware
- **AND** the first process is unaffected and continues running

#### Scenario: Two users on one machine

- **WHEN** two users signed into the same machine each initialize under the same application name
- **THEN** both succeed, because each resolves its own configuration directory and neither chose a storage location the
  other uses

#### Scenario: Two application names in one process or on one machine

- **WHEN** initialization runs under one application name while another is initialized under a
  different name
- **THEN** both succeed, because the two names resolve two configuration directories that share no
  cache, no models and no log

#### Scenario: Two users sharing one storage location

- **WHEN** two users on one machine chose the same storage location, and one is already initialized
- **THEN** the other's initialization fails with the "already running" error, and nothing in the location is changed
