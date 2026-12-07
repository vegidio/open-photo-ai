## ADDED Requirements

### Requirement: Every object removal model removes through the same steps

Each model of the object removal family SHALL be given the same regions, the same fixed-size views with context, the
same grown mask and the same feathered composite for a given photograph and mask. Only the inpainted fill SHALL differ
between models.

The region rules, the minimum context, the growth and the feather SHALL therefore not depend on which model the user
chose. The guarantees of this capability (what stays untouched, depth, progress and cancellation, empty and mismatched
masks) SHALL hold for every model of the family.

#### Scenario: Two models change the same pixels
- **WHEN** one photograph is run with one mask, once with Dubai and once with Abu Dhabi
- **THEN** both runs report the same number of regions, and every pixel either run leaves untouched is left untouched
  by the other

#### Scenario: Abu Dhabi leaves the rest of the photograph untouched
- **WHEN** a photograph is run with Abu Dhabi and a mask covering one object in its lower left quarter
- **THEN** every pixel of the upper right quarter of the result equals the corresponding input pixel exactly

#### Scenario: Abu Dhabi over an empty mask
- **WHEN** a photograph is run with Abu Dhabi and a mask that covers nothing
- **THEN** the result equals the photograph at the requested depth, and no session is opened

### Requirement: Abu Dhabi's fill does not vary between runs

Abu Dhabi's model is generative and draws from a random latent and random noise in its original form. Its fill SHALL
NOT depend on any random draw at run time: the same operation over the same photograph on the same execution provider
SHALL produce the same pixels, as the family's determinism requirement asks of every run.

#### Scenario: Repeated Abu Dhabi runs
- **WHEN** the same Abu Dhabi operation is run twice over the same photograph on the CPU
- **THEN** the two results are identical

#### Scenario: A run in a new process
- **WHEN** an Abu Dhabi operation is run in one process, and the same operation over the same photograph is run again in
  another process on the same execution provider
- **THEN** the two results are identical
