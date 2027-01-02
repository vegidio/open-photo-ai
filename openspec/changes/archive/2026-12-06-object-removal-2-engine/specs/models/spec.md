## MODIFIED Requirements

### Requirement: The detection family and its variant

The system SHALL offer two detection variants, each published at FP32 and FP16 and at no other precision:

- **New York**, the face detector, resolving to the one artifact `dt_newyork_fp32` or `dt_newyork_fp16`;
- **Los Angeles**, the object segmenter, resolving to two artifacts per precision, its image encoder and its prompt
  decoder: `dt_losangeles_encoder_fp32` and `dt_losangeles_decoder_fp32`, or `dt_losangeles_encoder_fp16` and
  `dt_losangeles_decoder_fp16`.

A New York run SHALL take no per-run parameter: the variant and its precision are the whole of what one is. A Los
Angeles run SHALL take exactly one: the point on the photograph whose object it selects. A request pairing either
variant with INT8 SHALL be refused rather than resolved to an artifact that does not exist.

#### Scenario: New York names its published artifact
- **WHEN** New York is requested at FP32 and at FP16
- **THEN** the operations resolve to `dt_newyork_fp32` and `dt_newyork_fp16` respectively

#### Scenario: A detection operation resolves to exactly one artifact
- **WHEN** a New York operation is asked what must be on disk before it can run
- **THEN** it reports exactly one artifact, its own graph

#### Scenario: Los Angeles names its two published artifacts
- **WHEN** Los Angeles is requested at FP16
- **THEN** the operation reports exactly two required artifacts, `dt_losangeles_encoder_fp16` and
  `dt_losangeles_decoder_fp16`, and no artifact containing `int8`

#### Scenario: Detection cannot be requested at INT8
- **WHEN** New York or Los Angeles is paired with INT8
- **THEN** the request is refused, and no artifact name containing `dt_newyork_int8` or `dt_losangeles` with `int8` is
  ever produced

#### Scenario: A detection operation is fully described by its variant and precision
- **WHEN** a New York operation is constructed
- **THEN** there is no amount, strength, bias, scale or point to supply, and none is accepted

#### Scenario: A Los Angeles operation carries its point
- **WHEN** two Los Angeles operations differing only in their point are compared
- **THEN** they are not equal, and they report different cache tags

### Requirement: Detection produces faces rather than an image

Detection SHALL be the one family whose result is not an image, and each detection variant SHALL produce a result of
its own kind. A New York run SHALL produce the set of faces found in the input image, in the order the model reports
them, and SHALL produce an empty set rather than an error when the image contains no face. A Los Angeles run SHALL
produce the silhouette of the object under its point, and SHALL produce an empty silhouette rather than an error when
there is none.

The order of faces SHALL be preserved as reported, because a consumer that lets a user pick faces refers to them by
position, and a reordering would silently re-target that selection.

#### Scenario: A detection result is a set of faces
- **WHEN** the library is asked what a New York run produces
- **THEN** it is a set of faces, not an image

#### Scenario: An image with no face yields an empty set
- **WHEN** a New York run finds no face
- **THEN** the result is an empty set of faces, and is not an error

#### Scenario: A Los Angeles run produces a silhouette
- **WHEN** the library is asked what a Los Angeles run produces
- **THEN** it is a silhouette, neither an image nor a set of faces

### Requirement: The catalogue publishes every family and the parameters each variant takes

The catalogue SHALL describe all eight families - detection and face recovery alongside the six named
before them - reporting for each the variants available, each variant's display label, the precisions
each variant admits, and the parameters each of those variants takes.

A front end SHALL be able to populate every model chooser and configure every parameter control from
the catalogue alone, without restating a variant name, precision or bound of its own. This includes
which model detects faces and which model selects objects: a front end reads each detection variant and its
precisions from the catalogue rather than naming that model itself.

A variant that takes no parameter SHALL report that it takes none, rather than being absent or reporting
a parameter with an empty range. New York SHALL report no parameters, because a run is its variant and precision
alone. Face recovery SHALL report the faces it requires as a parameter of a kind that is not a control, so that
reporting nothing - which is what a family with nothing to supply reports - is not also what a family requiring a
detection run's output reports. Los Angeles SHALL report the point it requires as a parameter of a further kind that is
not a control, supplied by a click on the photograph.

#### Scenario: The catalogue lists every family
- **WHEN** the catalogue is asked what the library offers
- **THEN** it reports eight families - denoise, sharpen, light adjustment, colour balance,
  colorization, upscale, detection and face recovery

#### Scenario: The catalogue lists each family's variants and labels
- **WHEN** the catalogue is asked for the denoise family
- **THEN** it reports Stockholm, Gothenburg and Malmo with their display labels

#### Scenario: The catalogue names the model that detects faces
- **WHEN** the catalogue is asked for the detection family
- **THEN** it reports New York and Los Angeles with their display labels and the precisions each is published in, so a
  front end never has to name either model itself

#### Scenario: Los Angeles reports the point it needs
- **WHEN** the catalogue is asked for Los Angeles's parameters
- **THEN** it reports one parameter of the point kind, and no range

#### Scenario: The catalogue reports the precisions every enhancement variant admits
- **WHEN** the catalogue is asked which precisions the thirteen enhancement variants admit
- **THEN** it reports FP32 and FP16 for each of them, and INT8 for none of them

#### Scenario: The catalogue reports the parameter bounds the constructors enforce
- **WHEN** the catalogue is asked for the denoise and light adjustment parameters
- **THEN** it reports a range of 0 to 3 for the first and -1 to 1 for the second, the same bounds that
  constructing those values enforces

#### Scenario: The catalogue reports that colorization takes no parameter
- **WHEN** the catalogue is asked for the colorization family
- **THEN** it lists the family and its variants and reports no parameters, so a front end knows to draw
  no control rather than having to know it itself

#### Scenario: Face recovery and colorization are told apart
- **WHEN** the catalogue is asked for the face recovery and colorization families
- **THEN** colorization reports no parameters while both face recovery variants report a parameter naming the faces
  they require, so a front end learns that choosing one means running a detection first

#### Scenario: Everything the catalogue offers can be built
- **WHEN** every variant and precision pairing the catalogue lists is constructed, with a point supplied where one is
  required
- **THEN** each one is constructible and resolves to at least one artifact

### Requirement: A published catalogue row names the operation it builds

The system SHALL provide, as public API, the inverse of the catalogue: given a family, a variant
codename and a precision as the catalogue publishes them, it SHALL produce the variant that pairing names, or report
that the pairing names none.

A pairing the catalogue does not publish SHALL report that it names no variant rather than producing one that
resolves to an artifact which was never published.

The variant SHALL then name the constructor that builds an operation from it, and the parameters that constructor
requires SHALL be exactly those the catalogue published for that variant - so a front end that read the catalogue has
already been told what it must collect from the user, and a parameter a variant does not take SHALL have nowhere to
be supplied. A row that requires a point SHALL be refused, naming the missing point, when built without one, because
no neutral point exists to fall back to.

This inverse SHALL be available to any consumer of the library, not only to its own tests, so that a
front end populating a chooser from the catalogue can turn the user's selection back into an
operation without restating any model vocabulary of its own.

#### Scenario: Every published row builds
- **WHEN** every variant and precision the catalogue publishes is resolved and then built with the parameters the
  catalogue published for it
- **THEN** each produces an operation, and each such operation reports at least one required artifact

#### Scenario: A variant's constructor takes exactly what the catalogue published
- **WHEN** a variant publishing a parameter and a variant publishing none are each built
- **THEN** the first cannot be built without that parameter and the second has nowhere to supply one

#### Scenario: A point-taking row built without a point
- **WHEN** Los Angeles is built from its catalogue row with no point supplied
- **THEN** the build is refused with an error naming the point, and no operation is produced

#### Scenario: An unpublished pairing names nothing
- **WHEN** a variant is paired with a precision the catalogue does not publish for it - Osaka at FP32,
  or any single-graph variant at INT8
- **THEN** the inverse reports that the pairing names no variant, and no operation is produced

#### Scenario: An unknown codename names nothing
- **WHEN** a codename no family publishes is supplied
- **THEN** the inverse reports that the pairing names no variant
