## MODIFIED Requirements

### Requirement: The object removal family and its variant

The system SHALL offer an object-removal family with two variants, Dubai and Abu Dhabi, in that order. Each SHALL be
published at FP32 and FP16 and at no other precision. Dubai SHALL resolve to `or_dubai_fp32` and `or_dubai_fp16`, and
Abu Dhabi to `or_abudhabi_fp32` and `or_abudhabi_fp16`.

An object-removal operation SHALL report exactly one artifact as required: its own graph. It SHALL NOT report any
detection graph, because the mask is supplied to it already made.

The family SHALL be applied before every other family in a chain, because its mask is in the coordinates of the
photograph as the user saw it, and every later family may clean, move or resize those pixels.

#### Scenario: Dubai names its published artifacts
- **WHEN** Dubai is requested at FP32 and at FP16
- **THEN** the two operations resolve to `or_dubai_fp32` and `or_dubai_fp16`

#### Scenario: Abu Dhabi names its published artifacts
- **WHEN** Abu Dhabi is requested at FP32 and at FP16
- **THEN** the two operations resolve to `or_abudhabi_fp32` and `or_abudhabi_fp16`, and each reports only that one
  artifact as required

#### Scenario: Dubai cannot be requested at INT8
- **WHEN** Dubai is paired with INT8
- **THEN** the request cannot be expressed, and no artifact name containing `_int8` is produced

#### Scenario: Abu Dhabi cannot be requested at INT8
- **WHEN** Abu Dhabi is paired with INT8
- **THEN** the request cannot be expressed, and no artifact name containing `_int8` is produced

#### Scenario: Two models over one mask are two operations
- **WHEN** a Dubai and an Abu Dhabi operation are built at the same precision over the same mask
- **THEN** the two operations are not equal and their cache tags differ

#### Scenario: Object removal is applied first
- **WHEN** the families are listed in the order they are applied
- **THEN** object removal is first, before denoise

### Requirement: Object removal reports a display name

An object-removal operation SHALL report a display name made of its model and its precision, in the form every other
family uses.

#### Scenario: Dubai's display name
- **WHEN** a Dubai operation at FP16 is asked for its display name
- **THEN** it reports "Dubai (FP16)"

#### Scenario: Abu Dhabi's display name
- **WHEN** an Abu Dhabi operation at FP32 is asked for its display name
- **THEN** it reports "Abu Dhabi (FP32)"

### Requirement: The catalogue publishes every family and the parameters each variant takes

The catalogue SHALL describe all nine families - detection, face recovery and object removal alongside the six named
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
not a control, supplied by a click on the photograph. Dubai and Abu Dhabi SHALL each report the mask they require as a
parameter of a further kind that is not a control, supplied by the user's selection over the photograph.

#### Scenario: The catalogue lists every family
- **WHEN** the catalogue is asked what the library offers
- **THEN** it reports nine families - object removal, denoise, sharpen, light adjustment, colour balance,
  colorization, upscale, detection and face recovery

#### Scenario: The catalogue lists each family's variants and labels
- **WHEN** the catalogue is asked for the denoise family
- **THEN** it reports Stockholm, Gothenburg and Malmo with their display labels

#### Scenario: The catalogue lists the object removal models in order
- **WHEN** the catalogue is asked for the object removal family
- **THEN** it reports Dubai and then Abu Dhabi, with those display labels

#### Scenario: The catalogue names the model that detects faces
- **WHEN** the catalogue is asked for the detection family
- **THEN** it reports New York and Los Angeles with their display labels and the precisions each is published in, so a
  front end never has to name either model itself

#### Scenario: Los Angeles reports the point it needs
- **WHEN** the catalogue is asked for Los Angeles's parameters
- **THEN** it reports one parameter of the point kind, and no range

#### Scenario: Dubai reports the mask it needs
- **WHEN** the catalogue is asked for Dubai's parameters
- **THEN** it reports one parameter of the mask kind, and no range

#### Scenario: Abu Dhabi reports the mask it needs
- **WHEN** the catalogue is asked for Abu Dhabi's parameters
- **THEN** it reports one parameter of the mask kind, and no range

#### Scenario: The catalogue reports the precisions every enhancement variant admits
- **WHEN** the catalogue is asked which precisions the fifteen enhancement variants admit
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
  required and a mask supplied where one is required
- **THEN** each one is constructible and resolves to at least one artifact
