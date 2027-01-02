# storage-location Specification

## Purpose

Where the application keeps its large files: the runtime libraries, the models, what is compiled from them and the run
cache. It covers the default, choosing and checking another folder, what happens when that folder is unavailable, and
what is deleted when it changes.

## Requirements

### Requirement: The large files are kept in one storage location

The application SHALL keep its large files in a storage location, which is a parent folder holding two folders:

- `io.vinicius.ai`: the ONNX Runtime and the NVIDIA libraries;
- `io.vinicius.opai`: the models, what execution providers compiled from them, the run cache, and the record of when
  each model was last used.

The default location SHALL be the user's configuration directory: `~/Library/Application Support` on macOS,
`%LOCALAPPDATA%` on Windows and `~/.config` on Linux. It SHALL be used when no other location was chosen.

The settings, the logs, the analytics record, the instance claim and the record of the chosen location SHALL stay in
`io.vinicius.opai` in the default location, whichever location is chosen.

#### Scenario: No location was chosen

- **WHEN** the application initializes and no location was ever chosen
- **THEN** both folders are in the user's configuration directory, as in earlier releases

#### Scenario: A custom location

- **WHEN** the user chose `D:\` and the application initializes
- **THEN** the runtime is installed under `D:\io.vinicius.ai`, and models and the run cache are kept under
  `D:\io.vinicius.opai`
- **AND** the settings and logs are still in `%LOCALAPPDATA%\io.vinicius.opai`

### Requirement: A location is checked before it is accepted

The application SHALL check a folder before accepting it as the storage location, and SHALL refuse, with a
distinguishable reason:

- a path that is not absolute, or is not an existing folder;
- a folder the user cannot create folders in, or whose existing `io.vinicius.ai` or `io.vinicius.opai` cannot be
  written to;
- a folder that is, or is inside, the `io.vinicius.ai` or `io.vinicius.opai` folder of the current or the default
  location;
- when changing the location, the location already in use, however its path is spelled.

A check SHALL leave nothing behind on disk, whether or not it passes.

#### Scenario: A writable folder

- **WHEN** a folder the user can write to is checked
- **THEN** it is accepted, and the folder's contents are the same as before the check

#### Scenario: A folder that cannot be written to

- **WHEN** a folder the user has no permission to write to is checked
- **THEN** it is refused, and the reason says it cannot be written to

#### Scenario: A folder inside the application's own

- **WHEN** the `models` folder of the current location is checked
- **THEN** it is refused

#### Scenario: The current location under another spelling

- **WHEN** the location is changed to a symbolic link to the current location
- **THEN** the change is refused and nothing is deleted

### Requirement: The free space of a location can be read

The application SHALL report the bytes available to the user on the volume that holds a given path. A path that does not
exist yet SHALL be answered for its nearest existing parent. A failure to read it SHALL be reported as such, and SHALL
NOT make a location unacceptable.

#### Scenario: Reading free space

- **WHEN** the free space of an existing folder is read
- **THEN** the bytes the user can still write to that volume are reported

### Requirement: Choosing a location records it

Choosing a location SHALL check it, create both folders in it and record it, so every later launch of any front end
uses it. The record SHALL be written atomically. Choosing the default SHALL be recorded as the default rather than as a
path.

Choosing SHALL be refused while another process holds the instance claim. A choice that fails SHALL leave the earlier
record as it was.

Valid files already in the chosen folder SHALL be used under the rules that apply to any existing install, rather than
downloaded again.

#### Scenario: Choosing a custom folder

- **WHEN** the user chooses `/Volumes/Photos` and the application is started again
- **THEN** it uses `/Volumes/Photos` without asking

#### Scenario: Choosing a folder with an earlier install

- **WHEN** the chosen folder already holds an intact install of the runtime this build names
- **THEN** that install is used, and nothing is downloaded for it

#### Scenario: Another process is running

- **WHEN** a location is chosen while another process holds the instance claim
- **THEN** the choice is refused as already running, and the record is unchanged

### Requirement: A front end can tell whether a location needs choosing

Before initialization, the application SHALL report one of three states, without creating or changing anything:

- **not chosen**: there is no record, and no release has initialized for this user;
- **available**: the location to use, and whether it is the default;
- **unavailable**: a recorded location whose `io.vinicius.opai` folder cannot be found, or a record that cannot be read,
  with the recorded path where it is known.

A user with no record who has initialized before SHALL be reported as available, at the default location.

#### Scenario: A new user

- **WHEN** the state is read on a machine where the application never initialized
- **THEN** it is not chosen

#### Scenario: A user who upgrades

- **WHEN** the state is read after upgrading from a release that had no storage location
- **THEN** it is available at the default location

#### Scenario: The drive is unplugged

- **WHEN** the recorded location is on a drive that is not connected
- **THEN** it is unavailable, and the recorded path is reported

#### Scenario: An empty mount point

- **WHEN** the recorded path exists but holds no `io.vinicius.opai` folder, as when a Linux volume is not mounted
- **THEN** it is unavailable, and nothing is created there

### Requirement: An unavailable location is never replaced silently

Initialization SHALL fail with a distinguishable error when the recorded location is unavailable. The error SHALL name
the location where it is known. Nothing SHALL be downloaded, and nothing SHALL be created in the recorded location or
installed in the default one.

The record SHALL be kept until another location is chosen, so reconnecting the drive makes the location available again.

#### Scenario: Initializing without the drive

- **WHEN** initialization runs while the recorded location's drive is not connected
- **THEN** it fails naming the location, and nothing is downloaded

#### Scenario: The drive is connected again

- **WHEN** initialization failed for an unplugged drive, and it runs again after the drive is connected
- **THEN** it succeeds using what is installed there

#### Scenario: Another location is chosen instead

- **WHEN** the recorded location is unavailable and the user chooses the default
- **THEN** the default is recorded and used
- **AND** the files on the missing drive are left there

### Requirement: Changing the location deletes the files in the old one

An initialized application SHALL be able to change its storage location. The change SHALL check the new location, record
it, and then delete from the old location:

- the whole `io.vinicius.ai` folder, including in the default location, where other applications share it;
- the models, compiled artifacts, run cache and last-use record in `io.vinicius.opai`. In a custom location, that folder
  SHALL be removed too once nothing else is in it.

It SHALL NOT delete the parent folder, anything else in it, or anything that stays in the default location. It SHALL NOT
follow a symbolic link out of those folders.

The bytes to be deleted SHALL be readable beforehand, and progress SHALL be reported as bytes deleted out of the total.

The change SHALL be refused, with nothing recorded or deleted, while a model is in use or being installed. Once it has
begun deleting, the process SHALL NOT start new model work, since the application is expected to restart.

#### Scenario: Moving away from the default

- **WHEN** the location is changed from the default to `D:\`
- **THEN** `%LOCALAPPDATA%\io.vinicius.ai` is deleted, and so are the models, compiled artifacts and run cache in
  `%LOCALAPPDATA%\io.vinicius.opai`
- **AND** the settings, logs and recorded location are still there

#### Scenario: Moving away from a custom location

- **WHEN** the location is changed from `D:\`, which also holds the user's `Photos` folder
- **THEN** `D:\io.vinicius.ai` and `D:\io.vinicius.opai` are gone, and `D:\Photos` is untouched

#### Scenario: A run is in progress

- **WHEN** the location is changed while an image is being enhanced
- **THEN** the change is refused as in use, and the run completes

#### Scenario: The new location cannot be written to

- **WHEN** the location is changed to a folder that fails its check
- **THEN** the change is refused, and the old location still holds every file

### Requirement: An interrupted or partial deletion is finished at the next launch

The new location SHALL be recorded before the first file is deleted, together with what is still to be deleted. A
process that ends part-way SHALL therefore use the new location at its next launch.

A file that cannot be deleted SHALL NOT fail the change or stop the other files from being deleted. What is left SHALL be
deleted by the next initialization, after it holds the instance claim and before the runtime is loaded. A failure there
SHALL be logged and SHALL NOT fail initialization.

What is left of a shared `io.vinicius.ai` folder in the default location SHALL be attempted by one later initialization
only, since another application may install into that folder again. What is left of the application's own files SHALL be
attempted until it is gone.

Nothing in the location currently in use SHALL be deleted this way.

#### Scenario: Libraries in use on Windows

- **WHEN** the location is changed on Windows, where the loaded runtime's files cannot be deleted
- **THEN** every other file is deleted and the change succeeds
- **AND** the next launch deletes the files that were left, before it loads the runtime from the new location

#### Scenario: The process is killed while deleting

- **WHEN** the process is killed part-way through deleting
- **THEN** the next launch uses the new location and finishes deleting the old files

#### Scenario: Another application reinstalled the shared libraries

- **WHEN** the one later attempt has been made, and another application then installs into the default `io.vinicius.ai`
- **THEN** no later launch deletes that install

#### Scenario: Moving back before the deletion finished

- **WHEN** files are still to be deleted from the default location and the user changes the location back to the default
- **THEN** those files are no longer deleted

### Requirement: The default location can be read before one is chosen

The application SHALL report the default location's parent folder at any time, without creating or changing anything, and
whichever location is recorded.

#### Scenario: A new user

- **WHEN** the default location is read on a machine where the application never initialized
- **THEN** the user's configuration directory is reported, and nothing is created

#### Scenario: An unavailable custom location

- **WHEN** the default location is read while the recorded location's drive is not connected
- **THEN** the user's configuration directory is reported, and the record is unchanged
