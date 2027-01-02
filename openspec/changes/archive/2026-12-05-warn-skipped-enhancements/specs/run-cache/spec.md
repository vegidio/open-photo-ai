## ADDED Requirements

### Requirement: A stored step keeps what its run reported about its tiles

A stored step SHALL keep, with its picture, the tile counts its run reported, or that it reported none. Serving the
step SHALL serve those counts with it.

Reading a step's counts SHALL NOT need its picture to be decoded. A chain served across several stored steps reports
every one of them, and decodes only the picture it uses.

An entry stored before steps kept their counts SHALL be treated as a miss and run again. Serving it with no counts
would report an operation that was skipped as applied.

#### Scenario: A skipped step served from the cache

- **WHEN** a denoise that kept every one of its tiles is stored, and a later chain extends that one with an upscale
- **THEN** the denoise is served from the store, with the counts its first run reported
- **AND** only the upscale runs

#### Scenario: An entry from before this change

- **WHEN** a step's stored entry holds a picture without its counts
- **THEN** the step is run again, as on a miss
- **AND** the run's result and counts replace the entry
