## MODIFIED Requirements

### Requirement: The graphical application sends a fixed set of usage events

While it is sending, the graphical application SHALL send an event for each of these user actions, and for no others:

| Event | When | Carries |
|---|---|---|
| `app_ready` | setup completes, once per launch | the chosen processor, language and background, whether Autopilot is on, and the window's width and height |
| `files_added` | images are admitted | how many, how they were brought in (browsing, the empty canvas, or a drop), and their file types |
| `files_refused` | a drop held files that cannot be opened | how many, and their file types |
| `enhancement_added` | an enhancement is added to an image, or an image without a mask is given one | its family, and whether the user or Autopilot added it |
| `enhancement_removed` | the user removes an enhancement, or an image's Object Removal row | its family |
| `autopilot_run` | an analysis the user started completes | how many enhancements it suggested, zero included |
| `preview_mode_changed` | the comparison view changes | the view |
| `crop_applied` | a framing that changes something is applied | whether it rotates, flips, or keeps a ratio |
| `export_started` | a batch export starts | how many files, the format, the processor |
| `export_finished` | a batch export ends | how many files, how many were exported, whether it ran to the end, how long it took in milliseconds |
| `settings_saved` | settings that changed something are saved | which preferences changed |
| `tensorrt_prompt_answered` | the TensorRT question is answered | whether it was accepted |
| `update_opened` | the update notice is followed | nothing |

A mask SHALL be reported as an enhancement of the Object Removal family, added by the user. Applying a changed mask to
an image that already carries one SHALL NOT be an event.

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

#### Scenario: Applying and editing a mask

- **WHEN** the user applies a mask to an image without one, then edits it and applies again, then removes its row
- **THEN** one `enhancement_added` event names the Object Removal family and says the user added it, no event is sent
  for the edit, and one `enhancement_removed` event names the Object Removal family
