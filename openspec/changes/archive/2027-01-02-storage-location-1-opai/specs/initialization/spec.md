## MODIFIED Requirements

### Requirement: The ONNX Runtime is installed on first initialization

Initialization SHALL take an application name and install the ONNX Runtime release this build names, for the running
platform, into a dependency root: the `io.vinicius.ai` directory in the storage location (see the `storage-location`
capability), which is the user's configuration directory unless another was chosen. Inside that root the runtime has a
folder of its own, `<dependency>/<version>` (for the 1.30.1 runtime, `onnx/1.30.1`), named after the Hugging Face
folder it is published in. The folder is created if it does not exist. Initialization SHALL NOT complete successfully
unless the runtime's files are in place.

In the default location, the dependency root is shared by every application that installs from the same published
folders, so that the same runtime is installed once per user rather than once per application. The application name
still determines the application's own configuration directory: the user's configuration directory joined with `<name>`.
That directory holds the application's settings and logs. The models and caches are in the folder named `<name>` in the
storage location, which is the same directory in the default location. The same name must be passed on every call for
them to be found again.

Initialization SHALL claim the application's configuration directory for this process before it probes the machine's
hardware, transfers anything or creates anything beneath that directory or the dependency root, and SHALL be refused
where another process of the same user already holds that claim (see the `single-instance` capability). A refused
initialization SHALL leave both directories exactly as it found them and SHALL transfer nothing.

The application name is validated and the configuration directory resolved before the claim is made, because the claim
is recorded within that directory. A name that cannot be a directory segment is therefore still rejected as a name
rather than as a contended claim.

#### Scenario: First launch on a machine with nothing installed

- **WHEN** initialization runs with an application name and no runtime is present in the dependency root
- **THEN** the archive published for the running platform is downloaded, expanded into the runtime's
  `<dependency>/<version>` folder under `io.vinicius.ai` in the storage location, and the archive itself is removed
- **AND** initialization reports success

#### Scenario: Another application already installed the same runtime

- **WHEN** initialization runs and the dependency root already holds an intact install of the runtime release this
  build names, installed by another application
- **THEN** that install is used as it is, and nothing is downloaded for it

#### Scenario: An application name that cannot be a directory segment

- **WHEN** initialization runs with a name that is empty, `.`, `..`, or contains a path separator
- **THEN** initialization fails with an error naming the rejected value
- **AND** nothing is created, downloaded or removed on disk

#### Scenario: Another process of the same user is already initialized

- **WHEN** initialization runs with an application name and no runtime is present, while another process of the same
  user is already initialized under that name
- **THEN** initialization fails with an "already running" error
- **AND** no hardware is probed, nothing is downloaded, and nothing is created under the configuration directory or
  the dependency root

### Requirement: The installed libraries are on the loader's search path

The application SHALL ensure the directories the GPU libraries are installed into are searched by
the dynamic loader, so that the execution providers shipped inside the runtime can load them.

The application SHALL provide one step, run before anything else the program does, that establishes
that search path. On platforms where the search path can be changed by the running process, that
step adds each library directory to it. On platforms where it cannot - where the loader reads its
search path once when the process starts - that step replaces the process image once with one
started under the corrected path.

Every library directory SHALL be created before it is named on a search path, whether or not
anything has been installed into it yet, because a loader that finds a search-path entry missing at
startup skips it for the rest of the process's life - which would leave a library downloaded later
in the same session unfindable.

The application's own library directories SHALL take precedence over any inherited entries, since
they are version-matched to the runtime, and any inherited entries SHALL be preserved rather than
discarded. A directory SHALL NOT appear on the search path more than once.

The directories SHALL be those of the storage location in use. When that location is unavailable, the
step SHALL create nothing in it, SHALL leave the search path as it was, and SHALL report the failure
without stopping the program.

The process image SHALL be replaced at most once for a given storage location, however many times the
entry point runs. A process started by an earlier one that used another storage location inherits that
one's search path, and SHALL establish its own. A replacement that fails SHALL NOT stop the program: startup continues under the inherited search
path, with the failure reported.

#### Scenario: Establishing the search path before the loader reads it

- **WHEN** the program establishes its library search path on a platform where the loader reads it
  at process start
- **THEN** the runtime and all three library directories exist and are on that path, ahead of any
  inherited entries
- **AND** the process is running under that path rather than the one it was started with

#### Scenario: The re-started process does not re-start again

- **WHEN** the program that has already replaced its process image reaches the same entry point
  again
- **THEN** it does not replace it a second time and continues startup

#### Scenario: The process image cannot be replaced

- **WHEN** replacing the process image fails
- **THEN** the failure is reported and startup continues
- **AND** initialization still installs everything the hardware supports

#### Scenario: Restarting after the storage location changed

- **WHEN** the program is restarted by a process that used another storage location, on a platform where the loader
  reads its search path at process start
- **THEN** the process runs with the new location's library directories ahead of every inherited entry

#### Scenario: The storage location is unavailable

- **WHEN** the search path is established while the recorded storage location's drive is not connected
- **THEN** nothing is created at that path, and startup continues with the failure reported
