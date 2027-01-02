## ADDED Requirements

### Requirement: The cache's size can be read and the cache emptied on request

The system SHALL report how many bytes the cache holds on disk. When the cache is kept in memory or there is no
cache, it SHALL report that no disk is used rather than a figure.

The system SHALL empty the cache on request. After the request, no result stored before it SHALL be served, and the
disk space those results held SHALL be returned to the filesystem then, not when the next launch sweeps the store.

Emptying the cache SHALL NOT fail or alter a run in progress. A run that stores a result after the cache was emptied
keeps that result, as an ordinary new entry. A failure to empty the cache SHALL be reported to the caller who asked
for it, and SHALL NOT affect runs.

#### Scenario: Reading the size of a cache on disk

- **WHEN** the cache is kept on disk and holds the results of several runs
- **THEN** the reported size is the bytes its files occupy on disk

#### Scenario: Reading the size when the cache is not on disk

- **WHEN** the cache is kept in memory because the disk store could not be opened
- **THEN** the report says no disk is used, with no size figure

#### Scenario: Emptying the cache

- **WHEN** the cache holds results and the user empties it
- **THEN** a chain run again over the same image runs its models rather than being served
- **AND** the reported size afterwards is the size of an empty store, not the size before

#### Scenario: Emptying the cache while a run is in progress

- **WHEN** the cache is emptied while a chain is running
- **THEN** the run completes with a correct result
- **AND** the results it stores after the clear are served to a later identical run
