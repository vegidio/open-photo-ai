# object-removal Specification

## Purpose

Removing what a mask covers from a photograph with one of the object removal family's inpainting models, Dubai or Abu
Dhabi, so that the covered objects are replaced by plausible surroundings and every pixel the mask does not reach is
left exactly as it was.

## Requirements

### Requirement: A run replaces what the mask covers and leaves the rest untouched

An object-removal run SHALL take a photograph and the mask its operation carries, and SHALL return a photograph of the
same width, height and orientation in which every covered pixel has been replaced by inpainted content.

A pixel is covered where the mask's coverage is at least half, the rule the mask itself reports and exports by.

The run SHALL change only the covered pixels and a margin around them (the grown and feathered edge). Every pixel
farther from the covered area than that margin SHALL be returned bit-identical to the input.

#### Scenario: The covered object is replaced
- **WHEN** a photograph is run with a mask covering one object
- **THEN** the result has the photograph's width and height, and every covered pixel differs from the input

#### Scenario: Pixels away from the mask are untouched
- **WHEN** a photograph is run with a mask covering one object in its lower left quarter
- **THEN** every pixel of the upper right quarter of the result equals the corresponding input pixel exactly

#### Scenario: Partial coverage below half is not removed
- **WHEN** a mask's only non-zero coverage is below 128
- **THEN** the run treats the mask as empty

### Requirement: An empty mask returns the photograph, and a mismatched mask is refused

A run over an empty mask SHALL return the photograph unchanged at the depth asked for, and SHALL NOT load or run the
model.

A mask whose width or height differs from the photograph's SHALL be refused before any model is loaded. The refusal
SHALL name both sizes, and SHALL produce no image.

#### Scenario: Empty mask
- **WHEN** a photograph is run with a mask that covers nothing
- **THEN** the result equals the photograph at the requested depth, and no session is opened

#### Scenario: Mismatched size
- **WHEN** a 3072×4096 photograph is run with a 4096×3072 mask
- **THEN** the run is refused with an error naming both sizes, and produces no image

### Requirement: The model works on a fixed-size view of each region, with context

The system SHALL present the model with a fixed 512×512 view of each masked region, made from the region and the
photograph around it, rather than with the whole photograph at its own resolution. The context around a region SHALL
be at least twice the region's longer side, and at least 512 pixels, wherever the photograph is large enough.

Separate covered areas whose contexts do not overlap SHALL be removed as separate regions, each at its own scale, so
that two small objects far apart are not shrunk into one view of the whole photograph. Areas whose contexts overlap
SHALL be removed together.

Regions SHALL be removed one after another, each over the result of the ones before it.

The size of the photograph SHALL NOT change the model's input size.

#### Scenario: A large photograph with a small mask
- **WHEN** a 3072×4096 photograph is run with a mask covering an area of about 500×450 pixels
- **THEN** the model receives one 512×512 view and the run completes without holding a full-resolution copy of the
  photograph in floating point

#### Scenario: Two far-apart objects
- **WHEN** a mask covers one small object near the top left corner and one near the bottom right corner of a large
  photograph
- **THEN** the run removes them as two regions, each in its own view

#### Scenario: Two neighbouring objects
- **WHEN** a mask covers two small objects whose contexts overlap
- **THEN** the run removes them as one region

#### Scenario: A photograph smaller than the model's input
- **WHEN** a 300×200 photograph is run with a mask covering part of it
- **THEN** the run succeeds and returns a 300×200 photograph

### Requirement: The mask is grown before removal and the fill is feathered into the photograph

Before the model runs, the covered area SHALL be grown by 8 pixels at the model's 512-pixel scale, so that the edge
pixels a hand-drawn or detected outline leaves behind are removed with the object. The growth SHALL therefore scale with
the region: it is wider in photograph pixels for a region shrunk more to fit the view.

The fill SHALL be blended back through an alpha that is fully opaque over every originally covered pixel and fades out
across the grown margin. A covered pixel SHALL NEVER keep any of its original value.

#### Scenario: The original object is fully replaced
- **WHEN** a run's alpha is read at any pixel the mask covers
- **THEN** it is 1

#### Scenario: The growth scales with the region
- **WHEN** two runs remove a region whose view is shrunk by a factor of 2 and a region whose view is shrunk by a factor
  of 4
- **THEN** the second grows its covered area by about twice as many photograph pixels as the first

#### Scenario: The edge fades
- **WHEN** the result is read along a line leaving the covered area through the grown margin
- **THEN** the blend between fill and photograph changes gradually, with no step between a replaced and an untouched
  pixel

### Requirement: A run keeps the photograph's depth and is deterministic

A run SHALL return the depth the caller asked for, as every other enhancement does. Untouched pixels SHALL keep their
exact values at that depth.

Two runs of the same operation over the same photograph on the same execution provider SHALL produce the same pixels.

#### Scenario: Sixteen bits per channel
- **WHEN** a 16-bit photograph is run and 16 bits are asked for
- **THEN** the result has 16 bits per channel and its untouched pixels equal the input's 16-bit values

#### Scenario: Repeated runs
- **WHEN** the same operation is run twice over the same photograph on the CPU
- **THEN** the two results are identical

### Requirement: A run reports progress per region and stops between regions

A run SHALL report its progress as the number of regions removed out of the number found.

When the caller asks a run to stop, it SHALL stop before the next region's model pass, and the whole run SHALL fail as
cancelled rather than return a partly removed photograph.

#### Scenario: Progress over two regions
- **WHEN** a mask with two separate regions is run
- **THEN** progress is reported after the first region and after the second

#### Scenario: Cancelled after the first region
- **WHEN** the caller cancels while the first of two regions is being removed
- **THEN** the second region's model pass does not start, and the run fails as cancelled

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
