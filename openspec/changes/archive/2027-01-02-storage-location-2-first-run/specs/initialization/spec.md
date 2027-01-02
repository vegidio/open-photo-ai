## ADDED Requirements

### Requirement: The search path can follow a location chosen while the program runs

After a storage location is chosen in a running program, the application SHALL be able to establish the library search
path for it, and SHALL report whether the running process can find that location's libraries:

- on a platform with no library search path to establish, it can, and nothing is changed;
- on a platform where the running process can change its search path, the location's library directories are created and
  added ahead of the others, and it can;
- on a platform where the loader reads its search path once at process start, it can only if the process was started with
  that location's directories first. Otherwise the program has to be restarted.

It SHALL NOT restart the process itself. A restart SHALL NOT be reported as needed where one could not help, as when the
location's path cannot be expressed on a search path.

#### Scenario: A location the process was not started for

- **WHEN** another location is chosen on a platform where the loader reads its search path at process start
- **THEN** a restart is reported as needed, and the process keeps running

#### Scenario: The location the process was started for

- **WHEN** the default location is chosen by a process that was started with its directories on the search path
- **THEN** no restart is reported as needed

#### Scenario: Windows

- **WHEN** another location is chosen on Windows
- **THEN** its library directories exist and are searched first, and no restart is reported as needed

### Requirement: The download size can be read before initializing

The application SHALL report, before initialization and without installing, creating or claiming anything, the total
published size of the components this machine needs. It SHALL select the components as initialization does, and count
those already installed.

A size that cannot be found out SHALL be reported as a failure, never as zero or as an estimate.

#### Scenario: A machine without an NVIDIA card

- **WHEN** the download size is read on a machine without an NVIDIA card
- **THEN** it is the published size of the ONNX Runtime for that platform alone

#### Scenario: Offline

- **WHEN** the download size is read on a machine that has no connection and nothing installed
- **THEN** a failure is reported

#### Scenario: Nothing is left behind

- **WHEN** the download size is read by a user who never initialized
- **THEN** no folder is created, and the storage location is still reported as not chosen
