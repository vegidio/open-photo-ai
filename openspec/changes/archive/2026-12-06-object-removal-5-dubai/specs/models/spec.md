## ADDED Requirements

### Requirement: The object removal family and its variant

The system SHALL offer an object-removal family with one variant, Dubai, published at FP32 and FP16 and at no other
precision, resolving to `or_dubai_fp32` and `or_dubai_fp16`.

An object-removal operation SHALL report exactly one artifact as required: its own graph. It SHALL NOT report any
detection graph, because the mask is supplied to it already made.

The family SHALL be applied before every other family in a chain, because its mask is in the coordinates of the
photograph as the user saw it, and every later family may clean, move or resize those pixels.

#### Scenario: Dubai names its published artifacts
- **WHEN** Dubai is requested at FP32 and at FP16
- **THEN** the two operations resolve to `or_dubai_fp32` and `or_dubai_fp16`

#### Scenario: Dubai cannot be requested at INT8
- **WHEN** Dubai is paired with INT8
- **THEN** the request cannot be expressed, and no artifact name containing `_int8` is produced

#### Scenario: Object removal is applied first
- **WHEN** the families are listed in the order they are applied
- **THEN** object removal is first, before denoise

### Requirement: Object removal carries the mask it is to remove

An object-removal operation SHALL carry the mask of what the run is to remove, supplied by the caller and taken in the
photograph's own pixels.

The operation SHALL hold the mask as the model will use it - which pixels are covered, at half coverage - so that two
masks covering exactly the same pixels make the same operation, whatever their coverage below half.

An empty mask SHALL be a legitimate value rather than an error, as an empty set of faces is.

#### Scenario: An operation reports the mask it was given
- **WHEN** an object-removal operation is built over a 640×480 mask covering a 10×10 square
- **THEN** it reports a 640×480 mask covering exactly those 100 pixels

#### Scenario: Coverage below half does not distinguish two operations
- **WHEN** two operations are built over masks that cover the same pixels at or above 128 but differ in pixels below 128
- **THEN** the two operations are equal

#### Scenario: An empty mask is accepted
- **WHEN** an object-removal operation is built over a mask that covers nothing
- **THEN** the operation is produced, reports an empty mask, and is not an error

### Requirement: A mask is inside the model's identity and inside its run cache tag

Two object-removal operations SHALL be equal exactly when they name the same model at the same precision and carry
masks of the same size covering the same pixels.

The mask SHALL also distinguish two operations in the run cache, because a different mask produces a different image.
The cache tag SHALL fold in the mask's size and a digest of the pixels it covers. The tag SHALL be identical across
repeated runs and processes for the same mask, and SHALL change when any covered pixel changes.

As for every other family, a cache tag SHALL NOT be spelled the way a published artifact name is, and no two
distinguishable operations across all nine families SHALL share one.

Comparing or hashing two operations SHALL NOT compare every pixel of their masks when their digests differ.

#### Scenario: One pixel more
- **WHEN** two operations differ only in one covered pixel of their masks
- **THEN** they are not equal and their cache tags differ

#### Scenario: A tag is stable
- **WHEN** the same mask is turned into an operation twice, in two separate processes
- **THEN** both report the same cache tag

### Requirement: Object removal reports a display name

An object-removal operation SHALL report a display name made of its model and its precision, in the form every other
family uses.

#### Scenario: Dubai's display name
- **WHEN** a Dubai operation at FP16 is asked for its display name
- **THEN** it reports "Dubai (FP16)"

### Requirement: Object removal operations survive a round trip through serialization

An object-removal operation SHALL serialize to a form that carries its mask compactly, and SHALL deserialize back to an
equal operation.

A serialized form whose mask cannot describe exactly its own width times height pixels SHALL be refused on the way back
in.

#### Scenario: A round trip
- **WHEN** a Dubai operation over a 3072×4096 mask is serialized and deserialized
- **THEN** the result equals the original, including its precision and every covered pixel

#### Scenario: A corrupt mask is refused
- **WHEN** a serialized object-removal operation's mask describes more or fewer pixels than its width times height
- **THEN** deserialization fails rather than producing an operation

## MODIFIED Requirements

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
not a control, supplied by a click on the photograph. Dubai SHALL report the mask it requires as a parameter of a
further kind that is not a control, supplied by the user's selection over the photograph.

#### Scenario: The catalogue lists every family
- **WHEN** the catalogue is asked what the library offers
- **THEN** it reports nine families - object removal, denoise, sharpen, light adjustment, colour balance,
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

#### Scenario: Dubai reports the mask it needs
- **WHEN** the catalogue is asked for Dubai's parameters
- **THEN** it reports one parameter of the mask kind, and no range

#### Scenario: The catalogue reports the precisions every enhancement variant admits
- **WHEN** the catalogue is asked which precisions the fourteen enhancement variants admit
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

### Requirement: An operation of any family is one value

The system SHALL provide, for each of its two run paths, a single value carrying an operation of any family that runs
on that path - one for the families whose result is an image and one for the families whose result is not - so that an
operation can be stored, serialized, sent across a process boundary and dispatched on without the holder knowing which
family it belongs to.

Each carrying value SHALL report, for any family it carries: the family, the precision the operation runs at, the
display name a user interface shows, the artifacts that must be on disk before it can run, and the run cache tag its
result is stored under - each identical to what the family's own type reports for the same operation.

Carrying an operation in this form SHALL NOT weaken any guarantee the per-family types give. In
particular a variant of one family SHALL NOT be pairable with a different family, and a family that
takes no per-run parameter SHALL NOT gain one.

The two carriers SHALL NOT be interchangeable. An operation whose result is an image SHALL NOT be presentable to the
path for operations whose result is not, and the reverse SHALL equally not be presentable - and neither SHALL be a
refusal reported at run time.

#### Scenario: Every family can be carried
- **WHEN** an operation of each of the nine families is placed in the carrier for its path
- **THEN** each reports the same family, precision, display name, required artifacts and cache tag as
  the family's own type reports for that same operation

#### Scenario: A codename cannot cross families
- **WHEN** an operation is built for a family
- **THEN** only that family's variants can be supplied, and pairing another family's codename with it
  is not expressible

#### Scenario: A carrier cannot be handed to the other path
- **WHEN** an operation whose result is an image is named for the path that produces no image, or an operation whose
  result is not an image is placed in an ordered chain
- **THEN** the request cannot be expressed, rather than being accepted and then refused

#### Scenario: A carried operation survives a round trip
- **WHEN** an operation is serialized from its carrier and deserialized back
- **THEN** the result equals the original, including its family, its variant, its precision and any
  per-run parameter it carries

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
no neutral point exists to fall back to. A row that requires a mask SHALL likewise be refused, naming the missing mask,
when built without one.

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

#### Scenario: A mask-taking row built without a mask
- **WHEN** Dubai is built from its catalogue row with no mask supplied
- **THEN** the build is refused with an error naming the mask, and no operation is produced

#### Scenario: An unpublished pairing names nothing
- **WHEN** a variant is paired with a precision the catalogue does not publish for it - Osaka at FP32,
  or any single-graph variant at INT8
- **THEN** the inverse reports that the pairing names no variant, and no operation is produced

#### Scenario: An unknown codename names nothing
- **WHEN** a codename no family publishes is supplied
- **THEN** the inverse reports that the pairing names no variant

### Requirement: A set of faces is inside the model's identity and inside its run cache tag

Two face-recovery operations SHALL be equal exactly when they name the same model at the same precision, carry the
same fidelity where they carry one, and carry the same faces in the same order.

The faces SHALL also distinguish two operations in the run cache, because a different selection produces a different
image. The cache tag SHALL therefore fold in the faces the run carries, at a resolution of two decimal places - the
same resolution the coordinates themselves are carried at, and the same the reference implementation folds in.

The tag SHALL be order-sensitive, SHALL be identical across repeated runs of the same selection, and SHALL distinguish
every distinct selection. An operation carrying no faces SHALL report a tag that says so and that no non-empty
selection can produce.

As for every other family, a cache tag SHALL NOT be spelled the way a published artifact name is, and no two
distinguishable operations across all nine families SHALL share one.

#### Scenario: Two face selections do not collide in the cache
- **WHEN** Athens at FP32 over two faces and Athens at FP32 over one face are asked for their cache tags
- **THEN** the tags differ, so the two runs cannot be served one another's image

#### Scenario: A reordered selection is a different cache entry
- **WHEN** two operations carry the same faces in a different order
- **THEN** their cache tags differ

#### Scenario: A repeated selection hits the cache
- **WHEN** an operation is rebuilt over an equal set of faces
- **THEN** it reports the same cache tag as before

#### Scenario: An empty selection has a tag of its own
- **WHEN** a face-recovery operation carrying no faces is asked for its cache tag
- **THEN** it reports a tag that no operation carrying faces reports

#### Scenario: A difference below the coordinates' resolution is one selection
- **WHEN** two detections of one image differ only in a coordinate below the second decimal place
- **THEN** the two selections are equal and report the same cache tag, so a re-detection that moved a box by a
  hundredth of a pixel neither reads as a different request nor discards the cached image

