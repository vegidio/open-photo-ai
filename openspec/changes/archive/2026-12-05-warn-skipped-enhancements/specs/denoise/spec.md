## ADDED Requirements

### Requirement: A run reports how many of Stockholm's tiles kept the photograph's own pixels

A run of Stockholm SHALL report two counts with its result: how many tiles it ran, and how many of them the guard
kept, which means their output was discarded for the tile's own input pixels. A tile whose output the model
eventually produced correctly, including on a second attempt, SHALL NOT count as kept.

A run of Gothenburg or Malmö, which are not guarded, SHALL report no counts at all, rather than zero kept tiles. A
caller has to be able to tell "nothing was kept" from "nothing was checked".

The counts SHALL describe the run before the strength is applied. A strength that brings the result back towards the
photograph SHALL NOT change them.

#### Scenario: Some tiles diverge

- **WHEN** Stockholm diverges on 3 of the 40 tiles of a photograph
- **THEN** the run reports 40 tiles run and 3 kept
- **AND** it returns an image, as it does when no tile diverges

#### Scenario: Every tile diverges

- **WHEN** Stockholm diverges on every tile of a photograph
- **THEN** the run reports as many kept tiles as tiles run
- **AND** the image it returns is the photograph's own pixels

#### Scenario: No tile diverges

- **WHEN** Stockholm diverges on no tile of a photograph
- **THEN** the run reports its tile count and 0 kept

#### Scenario: A model that is not guarded

- **WHEN** Gothenburg or Malmö runs over a photograph
- **THEN** the run reports no tile counts
