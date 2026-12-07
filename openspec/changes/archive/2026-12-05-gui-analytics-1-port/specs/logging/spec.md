## MODIFIED Requirements

### Requirement: A graphical application's window records the failures only it observes

A graphical application's window runs code this library never sees, and its failures otherwise go only to a
console no user can open. Each failure only the window observes SHALL be recorded in the file, under the graphical
application's identity. That covers:
- an error raised while drawing the window
- an error nothing caught
- a promise rejection nothing handled
- a failure the window catches and continues through

While telemetry is running, each of these records SHALL reach the collector once, as every other record does. A
failure SHALL NOT be sent a second time by any other path.

A record SHALL carry what the window said about the failure, and the error's own text. It SHALL also carry the stack
and, for a drawing error, the drawn component path, when the error has them. Each SHALL be written on one line of
the file, however many lines the stack has.

**Severity:**
- An error raised while drawing the window SHALL be recorded at error severity. It is what the window does not
  survive: nothing is left on screen except the way to recover.
- Every other failure the window observes SHALL be recorded at warning severity.

**Once:**
- A failure the window receives in answer to one of its requests SHALL NOT be recorded by the window, at any
  severity, when the graphical application or this library has already recorded it or it was a stop. The requirement
  that a failure is recorded once, where it happened, already demands that.
- A request that failed without ever reaching the graphical application's handling of it SHALL be recorded by the
  window, because nothing else can. This includes a request that could not be delivered.

Recording a failure SHALL NOT change what the window does about it, and SHALL NOT be a unit of work of its own.
Recording is not a request of the window's that is sent to the collector as a span.

#### Scenario: A drawing error

- **WHEN** part of the window throws an error while it is being drawn
- **THEN** one record at error severity in the file names the error and carries the drawn component path

#### Scenario: A rejection nothing handled

- **WHEN** a promise in the window rejects and nothing handles it
- **THEN** one record at warning severity in the file carries the rejection's reason

#### Scenario: A failure the window catches

- **WHEN** copying a failure's reason to the clipboard is refused
- **THEN** one record at warning severity in the file says the copy was refused and why

#### Scenario: A failure the library already recorded

- **WHEN** the window asks for an enhancement, the enhancement fails, and the window shows the user a notice
- **THEN** exactly one record at warning severity or above describes that failure, and it is the library's

#### Scenario: A stop

- **WHEN** the window stops an analysis it asked for, and the analysis answers that it was stopped
- **THEN** the window records nothing about it

#### Scenario: Records while telemetry runs

- **WHEN** the window records a failure while telemetry is running
- **THEN** the file holds the record
- **AND** the collector receives the record once
- **AND** no span is sent for the recording itself
