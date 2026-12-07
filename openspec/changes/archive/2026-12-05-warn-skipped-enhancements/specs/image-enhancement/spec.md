## ADDED Requirements

### Requirement: The result of a chain reports, for each operation, the tiles its guard kept

The result of a chain SHALL carry one entry per operation of the chain, in apply order. Each entry SHALL hold the tile
counts that operation's run reported (tiles run and tiles kept), or say that the operation reports none.

An operation served from the run cache SHALL report the counts of the run that stored it, so that a caller sees the
same report for a result whether it was computed or served.

The report SHALL NOT enter the result's identity. It describes how the pixels came about, and the identity is already
decided by the image and the operations.

The system SHALL NOT decide on the caller's behalf when an operation counts as not applied. It reports the counts, and
the caller applies its own rule.

#### Scenario: A chain with a guarded operation

- **WHEN** a chain of a light adjustment and a Stockholm denoise is run, which applies the denoise first, and Stockholm
  keeps every one of its tiles
- **THEN** the result reports no counts for the light adjustment
- **AND** it reports the denoise's tiles run and an equal number kept

#### Scenario: A chain served from the cache

- **WHEN** a chain whose denoise kept every one of its tiles is run a second time and served from the cache
- **THEN** the second result reports the same counts for the denoise as the first

#### Scenario: An empty chain

- **WHEN** an empty chain is run
- **THEN** the result reports no entries
