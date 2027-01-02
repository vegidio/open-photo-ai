## ADDED Requirements

### Requirement: Object removal is never suggested

An analysis SHALL NOT suggest object removal. No signal reads whether a photograph has something the user wants
removed, and an object removal cannot run without a mask only the user can make.

Object removal in a narrowed set SHALL match nothing and SHALL NOT be an error, as face detection does.

#### Scenario: An unnarrowed analysis
- **WHEN** any image is analysed without a set of families
- **THEN** no suggestion names object removal

#### Scenario: A set naming only object removal
- **WHEN** an image is analysed with a set containing only object removal
- **THEN** the analysis returns no suggestions, is complete, and is not a failure
