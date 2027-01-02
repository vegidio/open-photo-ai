## MODIFIED Requirements

### Requirement: The application starts itself

The graphical application SHALL begin initializing as soon as its window is ready and its storage location is
available, without the user asking for it. When the location is available, there SHALL be no control to press to start it
and no prompt to accept first.

Where no location was ever chosen, or the chosen one is unavailable, the application SHALL ask for one first, and SHALL
begin initializing as soon as the user has answered. Nothing SHALL be installed before that.

Initialization is what puts the ONNX Runtime and the GPU libraries on disk and starts the inference
environment, and nothing in the application can be used before it has finished. Where the files go is the only part of it
that is the user's to decide, and it can only be decided before they are downloaded.

#### Scenario: A first launch

- **WHEN** the application is launched on a machine where it never initialized
- **THEN** it asks where to keep its files, and installs nothing until the user continues

#### Scenario: A launch with a location

- **WHEN** the application is launched and its storage location is available
- **THEN** it begins installing what the machine needs without the user doing anything

#### Scenario: A user who upgrades

- **WHEN** the application is launched by a user who initialized an earlier release and never chose a location
- **THEN** it begins initializing at the default location without asking

## ADDED Requirements

### Requirement: The user chooses where the files are kept before the first download

Where no location was ever chosen, the application SHALL show a location screen over its window. It SHALL explain that
the application downloads the components that run the AI models, and later each model used, and SHALL show:

- the selected parent folder, with the default location selected at first and marked as the default;
- the free space available there, or nothing where it cannot be read;
- Browse…, which opens the system's folder picker;
- a way back to the default location, only while another folder is selected;
- Quit and Continue.

The folder shown SHALL be the parent folder itself, not the folders the application creates in it. A path too long for
its field SHALL be shortened with an ellipsis.

Continue SHALL record the selected location and begin initializing there. The screen SHALL stay, with its controls
unavailable, until the first component begins transferring or the application is ready.

The screen SHALL NOT be dismissible, and nothing behind it SHALL be usable. Quitting from it SHALL record nothing, so the
next launch asks again.

#### Scenario: Keeping the default

- **WHEN** a new user chooses Continue without changing anything
- **THEN** the default location is recorded, and the setup dialog follows when the first component begins transferring

#### Scenario: Choosing another folder

- **WHEN** the user picks `D:\` and it can be used
- **THEN** the screen shows `D:\` and its free space, without the default mark, and offers the default location again
- **AND** after Continue the components are installed under `D:\`

#### Scenario: Going back to the default

- **WHEN** another folder is selected and the user chooses to use the default location
- **THEN** the default location is selected again and its free space is shown

#### Scenario: Cancelling the folder picker

- **WHEN** the user closes the folder picker without choosing
- **THEN** the selection is unchanged

#### Scenario: A folder with everything installed

- **WHEN** the user continues with a folder that already holds every component
- **THEN** the application becomes ready, and the setup dialog is never shown

#### Scenario: Quitting without choosing

- **WHEN** the user quits from the location screen and launches the application again
- **THEN** the location screen is shown again

#### Scenario: Trying to dismiss it

- **WHEN** the user presses Escape or clicks outside the location screen
- **THEN** it stays where it is

### Requirement: A folder that cannot be used is refused on the location screen

A picked folder SHALL be checked before it becomes the selection. Where it is refused, the screen SHALL say why in the
user's language, and the earlier selection SHALL stay. The reason SHALL distinguish a folder that cannot be written to
from one the application already uses for its own files.

Where recording the location fails after Continue, the screen SHALL stay, say why, and let the user try again or select
another folder. That includes another Open Photo AI process being in use.

A message SHALL go away when the user picks a folder that is accepted, goes back to the default, or continues.

#### Scenario: A read-only folder

- **WHEN** the user picks a folder they cannot write to
- **THEN** the screen says it cannot be written to, and the earlier selection is still shown

#### Scenario: The command line is running

- **WHEN** the user chooses Continue while the command-line application is in use
- **THEN** the screen says Open Photo AI is already running, and Continue can be chosen again

### Requirement: The location screen states the real download size

The location screen SHALL state how much this machine's components come to, as their published download size. Until that
is known, and where it cannot be found out, the screen SHALL show the same explanation without a figure. It SHALL NOT
show an estimate.

Looking the size up SHALL NOT delay the screen or Continue, and a failure to do so SHALL NOT be shown as an error.

#### Scenario: The size is known

- **WHEN** the location screen is shown on a machine whose components come to 9 MB
- **THEN** the explanation says about 9 MB

#### Scenario: No connection

- **WHEN** the location screen is shown while the computer is offline
- **THEN** the explanation carries no figure, no error is shown, and Continue is available

### Requirement: An unavailable location is asked about again

Where the recorded location is unavailable, the application SHALL show the location screen with the default location
selected, rather than a failed setup. Its title and text SHALL say that the files cannot be found, name the recorded
folder where it is known, and say that reconnecting the drive and opening the application again also solves it.

The record SHALL be kept until the user continues. The same screen SHALL be shown where the location turns out to be
unavailable during initialization or on Try again.

#### Scenario: The drive is unplugged

- **WHEN** the application is launched while the drive of its recorded location is not connected
- **THEN** the location screen names that folder, and the default location is selected
- **AND** nothing is downloaded

#### Scenario: Reconnecting the drive

- **WHEN** the user quits from that screen, reconnects the drive and launches the application again
- **THEN** it initializes at the recorded location without asking

#### Scenario: Continuing without the drive

- **WHEN** the user chooses Continue with the default location selected
- **THEN** the default location is recorded, and the components are installed there

#### Scenario: A record that cannot be read

- **WHEN** the application is launched and the record of its location cannot be read
- **THEN** the location screen is shown without naming a folder

### Requirement: The application restarts itself where the chosen location needs it

Where the libraries of the chosen location can only be found by a process started for it, the application SHALL restart
by itself once the location is recorded and before downloading anything. The restarted application SHALL initialize at
that location without asking again.

Where the restart cannot be started, the application SHALL go on initializing without it, and SHALL log that GPU
processing may be unavailable until the next launch. It SHALL NOT be left on a screen that can no longer be answered.

#### Scenario: A custom folder on Linux

- **WHEN** a new user on Linux continues with a folder other than the default
- **THEN** the application closes and opens again by itself, and then downloads its components to that folder

#### Scenario: The default folder on Linux

- **WHEN** a new user on Linux continues with the default location, which the process was started for
- **THEN** the download begins without a restart

#### Scenario: macOS and Windows

- **WHEN** a user on macOS or Windows continues with any folder
- **THEN** the download begins without a restart

#### Scenario: The restart does not start

- **WHEN** the restart is needed and cannot be started
- **THEN** initialization goes on in the running application
