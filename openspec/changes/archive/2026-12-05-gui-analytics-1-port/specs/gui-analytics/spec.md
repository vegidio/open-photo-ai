## ADDED Requirements

### Requirement: The graphical application sends only while analytics is on and its build names a collector

The graphical application SHALL send to the collector only in a launch that began with analytics on, and only in a
build that names a collector. It SHALL decide this at launch from the analytics choice the settings surface holds,
before the application initializes, so the initialization's own records are sent.

It SHALL send nothing:
- when the launch began with analytics off
- after analytics was turned off and saved in this session
- in a build that names no collector

Turning analytics off and saving SHALL stop sending before anything about the save is recorded. Nothing recorded after
that moment SHALL be sent, and the opt-out SHALL NOT itself be sent: not as an event, not as a record, not as a span.
Turning analytics on and saving SHALL take effect at the next launch.

A build that names no collector, or a collector that refuses the build's credentials, SHALL NOT stop the application
from running.

#### Scenario: A launch with analytics on

- **WHEN** the application starts with analytics on, in a build that names a collector
- **THEN** the collector receives the session's start and the application's initialization

#### Scenario: A launch with analytics off

- **WHEN** the application starts with analytics off
- **THEN** the collector receives nothing from that session

#### Scenario: A build without a collector

- **WHEN** the application starts with analytics on, in a build that names no collector
- **THEN** nothing is sent and the application runs as it otherwise would

#### Scenario: Turning analytics off

- **WHEN** the user turns analytics off and saves
- **THEN** the collector receives nothing about the save
- **AND** nothing the application does for the rest of the session is sent

#### Scenario: Turning analytics back on

- **WHEN** the user who launched with analytics off turns it on and saves
- **THEN** nothing is sent during that session
- **AND** the next launch sends

### Requirement: The graphical application sends a fixed set of usage events

While it is sending, the graphical application SHALL send an event for each of these user actions, and for no others:

| Event | When | Carries |
|---|---|---|
| `app_ready` | setup completes, once per launch | the chosen processor, language and background, whether Autopilot is on, and the window's width and height |
| `files_added` | images are admitted | how many, how they were brought in (browsing, the empty canvas, or a drop), and their file types |
| `files_refused` | a drop held files that cannot be opened | how many, and their file types |
| `enhancement_added` | an enhancement is added to an image | its family, and whether the user or Autopilot added it |
| `enhancement_removed` | the user removes an enhancement | its family |
| `autopilot_run` | an analysis the user started completes | how many enhancements it suggested, zero included |
| `preview_mode_changed` | the comparison view changes | the view |
| `crop_applied` | a framing that changes something is applied | whether it rotates, flips, or keeps a ratio |
| `export_started` | a batch export starts | how many files, the format, the processor |
| `export_finished` | a batch export ends | how many files, how many were exported, whether it ran to the end, how long it took in milliseconds |
| `settings_saved` | settings that changed something are saved | which preferences changed |
| `tensorrt_prompt_answered` | the TensorRT question is answered | whether it was accepted |
| `update_opened` | the update notice is followed | nothing |

Each event SHALL be sent as an informational record that names the event and carries each parameter as a field
of its own. An event and a parameter that the command-line application also sends SHALL use the same name and the
same spelling of its values, so the two applications' events can be queried alike and told apart by the
application that sent them.

Turning analytics off SHALL NOT be an event, and `settings_saved` SHALL NOT name the analytics choice among the
preferences that changed.

#### Scenario: Adding enhancements through Autopilot

- **WHEN** the user runs Autopilot on an image and it suggests three enhancements
- **THEN** one `autopilot_run` event carries three
- **AND** three `enhancement_added` events each say Autopilot added them

#### Scenario: An export's own analysis

- **WHEN** an export analyses an image to decide its enhancements
- **THEN** no `autopilot_run` and no `enhancement_added` event is sent for it

#### Scenario: A save that changes nothing

- **WHEN** the user saves settings without changing any preference
- **THEN** no `settings_saved` event is sent

#### Scenario: A save that changes the analytics choice and the language

- **WHEN** the user turns analytics on and changes the language, and saves
- **THEN** the `settings_saved` event names the language and does not name analytics

#### Scenario: An aborted export

- **WHEN** the user aborts a batch export after two of five files
- **THEN** one `export_finished` event says five files, two exported, and not run to the end

#### Scenario: The application becomes ready

- **WHEN** setup completes in a window 1280 wide and 720 high
- **THEN** one `app_ready` event carries the processor, language, background, whether Autopilot is on, 1280 and 720

### Requirement: Nothing an event carries identifies a person or their files

No event SHALL carry a file name, a path, a folder, an image's dimensions, text the user typed, or an error message.
File types SHALL be sent as a sorted list of distinct lowercase extensions, joined by commas.
Every other value an event carries SHALL be a count, a duration, a yes-or-no, the window's size, or one of the fixed
names the application already uses, such as an enhancement family or a processor.

#### Scenario: Opening files of several types

- **WHEN** the user opens `Holiday.JPG`, `scan.tiff` and `IMG_2.jpg`
- **THEN** the `files_added` event carries three, and the types `jpg,tiff`
- **AND** carries no file name

### Requirement: Each action that starts the library's work is one trace

While it is sending, the graphical application SHALL send a span for each user action that starts work in the
library: opening images, describing them, enhancing, analysing for Autopilot, detecting faces, exporting, and
showing a file in the file manager. Each span SHALL be named after the action, with the names the previous graphical
application gave its requests, and SHALL last until the work it started has ended. All the work the library does for
the action SHALL be in the same trace, beneath that span.

An action whose work failed SHALL have its span marked as failed, carrying the reason. A stopped action SHALL NOT be
marked as failed. A span SHALL carry nothing beyond its name, its timing, how it ended, and what every span the
application sends carries. It SHALL NOT carry a path, a file name, or any other argument of the action.

Recording the analytics choice SHALL have no span.

#### Scenario: An enhancement

- **WHEN** the user enhances an image while the application is sending
- **THEN** the collector holds one trace for it
- **AND** its root is the span for the `enhance` action
- **AND** the enhancement's operations are beneath it

#### Scenario: An enhancement that fails

- **WHEN** an enhancement the user asked for fails while the application is sending
- **THEN** the `enhance` span is marked as failed with the reason

#### Scenario: A reveal carries no path

- **WHEN** the user shows an exported file in the file manager while the application is sending
- **THEN** the span names the action
- **AND** carries neither the file's path nor any other argument

### Requirement: Quitting sends what the session still holds

When the graphical application quits while it is sending, it SHALL first wait a bounded time for the run cache to
finish writing the last results, and record a warning if it had to abandon them. It SHALL then record the session's
end, and only then stop telemetry, sending what it still holds within the export timeout.

#### Scenario: Quitting while sending

- **WHEN** the user quits while the application is sending
- **THEN** the collector receives the record of the session's end, with how long the session lasted

#### Scenario: Quitting while a result is still being cached

- **WHEN** the user quits while a large result is still being written to the run cache, and the write outlasts the wait
- **THEN** a warning says the last results were abandoned
- **AND** the collector receives that warning before the session's end

## REMOVED Requirements

### Requirement: The window sends only while analytics is on and its build names a collector

**Reason**: The window and the backend are one process in the GPUI application, and there is one collector. A
window that sends without the backend, or the backend without the window, no longer exists.
**Migration**: See "The graphical application sends only while analytics is on and its build names a collector".

### Requirement: The window's failures reach Grafana once

**Reason**: The window has no reporting path of its own to Grafana. Its failures are records, and the `logging`
capability sends them once, as it does every record.
**Migration**: See `logging`, "A graphical application's window records the failures only it observes".

### Requirement: The window sends a fixed set of usage events

**Reason**: The events are sent by the application as records, not by a window through its own SDK. The set of
events is unchanged, and `app_ready` now carries the window's size.
**Migration**: See "The graphical application sends a fixed set of usage events".

### Requirement: Nothing the window sends identifies a person or their files

**Reason**: Restated for the application as a whole, and to allow the window's size.
**Migration**: See "Nothing an event carries identifies a person or their files".

### Requirement: Each request the window makes is one trace with the backend's work

**Reason**: There are no requests across a process boundary to stitch together. The user's action is the root of
its trace directly.
**Migration**: See "Each action that starts the library's work is one trace".
