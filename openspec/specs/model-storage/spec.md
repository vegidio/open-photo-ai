# model-storage Specification

## Purpose

The models installed on disk as a user thinks of them: one entry per catalogue model, with the space it takes and
when it was last used. This capability also covers recording that use from every front end, deleting a model on
request, and deleting the models nobody has used within an age the caller chooses.

## Requirements

### Requirement: Installed models are listed one entry per catalogue model

The system SHALL list the installed models with one entry per model of the catalogue, identified by its family and
codename (for example Upscale and Kyoto), rather than one entry per installed file.

An entry SHALL cover every installed artifact of that model: every native scale, every precision and every graph of a
multi-graph model. It SHALL also cover everything an execution provider compiled from those artifacts. A model SHALL be
listed when any of these is on disk.

Each entry SHALL report:

- the family, the codename and the label the catalogue gives the model;
- the total size on disk, in bytes, of everything the entry covers, including a partial download still waiting to be
  resumed;
- when the model was last used, or that no use has been recorded.

A folder that matches no model in the catalogue SHALL NOT be listed and SHALL NOT be changed. Listing SHALL NOT need
the network and SHALL NOT install, verify or modify anything.

#### Scenario: One model installed at two scales and two precisions

- **WHEN** Kyoto is installed as `up_kyoto_4x_fp32`, `up_kyoto_2x_fp32` and `up_kyoto_4x_fp16`, and CoreML has
  compiled an engine from one of them
- **THEN** the list holds one Kyoto entry
- **AND** its size is the sum of the three artifacts' files and the compiled engine

#### Scenario: A multi-graph model

- **WHEN** Osaka's graphs are installed as separate artifacts
- **THEN** the list holds one Osaka entry covering all of them

#### Scenario: Only a compiled engine remains

- **WHEN** a model's artifact folders are gone but an engine compiled from one of them is still on disk
- **THEN** the model is listed, with the engine's size

#### Scenario: A folder from a model no longer in the catalogue

- **WHEN** the models folder holds a folder whose name matches no catalogue model
- **THEN** it is not listed, and it is still on disk afterwards

#### Scenario: Nothing installed

- **WHEN** no model has been installed
- **THEN** the list is empty

### Requirement: Every run records when it used a model

Every successful acquisition of a model session for a run SHALL record the current time as that artifact's last use.
This SHALL apply whichever front end ran it, and whether the run was an enhancement, an analysis or face detection. A
model's last use SHALL be the latest last use among its artifacts.

The record SHALL survive the process. It SHALL be kept apart from the model folders, so installing or replacing a
model does not erase it.

The record SHALL be written at most once per artifact per hour, so the reported time can be up to an hour behind the
latest use. A failure to read or write the record SHALL NOT fail a run, and SHALL be logged.

A record the system cannot read SHALL be treated as empty, and an unreadable entry SHALL be dropped while the other
entries are kept. A time recorded later than the current time SHALL be read as the current time.

#### Scenario: A run from the command line

- **WHEN** the command-line application runs an enhancement with Stockholm
- **THEN** the model list shows Stockholm as last used at the time of that run

#### Scenario: Several runs in one hour

- **WHEN** one model is used by many runs within one hour
- **THEN** its record is written once in that hour

#### Scenario: A record that cannot be written

- **WHEN** a run uses a model and the record cannot be written
- **THEN** the run succeeds
- **AND** a warning is logged

#### Scenario: A model reinstalled after a new release

- **WHEN** a model with a recorded use has its files replaced by a newly published version
- **THEN** its recorded last use is unchanged

#### Scenario: A damaged record

- **WHEN** the record holds one entry that cannot be read and others that can
- **THEN** the readable entries are reported
- **AND** the model with the unreadable entry reports no recorded use

### Requirement: A model can be deleted unless it is in use

The system SHALL delete one model on request: every installed artifact of it, everything compiled from them, and its
usage entries. It SHALL report how many bytes were freed. Whether the model is a front end's default SHALL NOT protect
it. A deleted model SHALL install again the next time a run needs it.

A model SHALL be in use while a run holds a session of any of its artifacts, or while any of its artifacts is being
installed or its session built. A delete of a model in use SHALL be refused, and SHALL leave every file and every
session of that model as it was.

A session of the model that is loaded but not held by any run SHALL be released, and the delete SHALL then go ahead.

The check and the release SHALL be atomic with respect to runs: no run SHALL obtain a session of the model between
the check and the deletion of its files. A run that asks for the model while it is being deleted SHALL wait for the
delete to finish, then install the model again.

A request to delete a model that is not installed SHALL report that nothing was installed, and SHALL change nothing.
A failure to remove a file SHALL be reported, naming the path, and the model's usage entries SHALL be kept.

#### Scenario: Deleting a model that is not in use

- **WHEN** Kyoto is installed and no run is using it, and the user deletes it
- **THEN** every Kyoto artifact folder and compiled engine is gone from disk
- **AND** the result reports the bytes freed
- **AND** Kyoto is no longer listed

#### Scenario: Deleting a model whose session is loaded but idle

- **WHEN** a run finished with Kyoto a minute ago, so its session is still loaded, and the user deletes Kyoto
- **THEN** the session is released
- **AND** the model is deleted

#### Scenario: Deleting a model a run is using

- **WHEN** a run is processing an image with Kyoto and the user deletes Kyoto
- **THEN** the delete is refused as in use
- **AND** the run completes, and Kyoto's files are all still on disk

#### Scenario: Deleting a model while it is being installed

- **WHEN** a run is downloading a Kyoto artifact and the user deletes Kyoto
- **THEN** the delete is refused as in use
- **AND** the download continues

#### Scenario: A run that asks for a model being deleted

- **WHEN** a run asks for Kyoto while Kyoto is being deleted
- **THEN** the run waits for the delete to finish, installs Kyoto again and completes

#### Scenario: Deleting a model that is not installed

- **WHEN** the user deletes a model none of whose artifacts is on disk
- **THEN** the result reports that nothing was installed and nothing changes

### Requirement: Models unused for longer than a given age can be swept

The system SHALL delete, on request, every installed model whose last use is older than a maximum age the caller
gives. Models in use SHALL be skipped. A loaded but idle session SHALL be released, as it is for a single delete. The
result SHALL name each model deleted with the bytes freed, and each model skipped because it was in use or because it
could not be removed.

A listed model with no recorded use SHALL get a record dated now and SHALL NOT be deleted by that sweep. A model
installed before last use was recorded is therefore deleted only after a full age with no use.

The system SHALL NOT run the sweep on its own. When it runs, and with what age, is the calling front end's decision.
A failure to delete one model SHALL NOT stop the sweep from going on to the others.

#### Scenario: A model unused for longer than the age

- **WHEN** Saitama was last used 45 days ago and the sweep runs with a 30-day age
- **THEN** Saitama is deleted and named in the result

#### Scenario: A model used within the age

- **WHEN** Kyoto was last used 3 days ago and the sweep runs with a 30-day age
- **THEN** Kyoto is kept

#### Scenario: The first sweep after upgrading

- **WHEN** models are installed with no recorded use and the sweep runs
- **THEN** none of them is deleted
- **AND** each now reports a last use dated at that sweep

#### Scenario: An old model in use

- **WHEN** a model last used 45 days ago is being used by a run when the 30-day sweep runs
- **THEN** it is skipped, named as in use, and its files are kept
