## MODIFIED Requirements

### Requirement: The result type is the operation's own, not the caller's to choose

Each operation whose result is not an image SHALL name exactly one result type, and the system SHALL bind a run of
that operation to that type. A caller SHALL NOT be able to ask such a run for a result type the operation does not
produce, and SHALL NOT be able to put an operation that produces an image onto this path. Two operations of one family
MAY name different result types: a New York detection names a set of faces, and a Los Angeles detection names a
silhouette.

Operations whose result is not an image SHALL be carried in values of their own, distinct from the one carrying
operations whose result is an image. Which of the two an operation is carried in SHALL follow from the model being
named rather than being stated separately, so a caller naming a model is never also asked which path it runs on and
can never answer wrongly.

Neither of those is a refusal the system reports at run time. They are pairings that cannot be expressed: the type a
run produces follows from the operation being run, so there is no second place for a caller to state it and nothing to
state it wrongly. A system that decided this while the model was already loaded would discover a mismatch only after
transferring and opening it, and would report as an error what was never a legitimate request.

#### Scenario: A detection run produces faces

- **WHEN** a New York detection operation is run on this path
- **THEN** the result is the set of faces that operation produces, and no other type can be asked for

#### Scenario: An object selection run produces a silhouette

- **WHEN** a Los Angeles detection operation is run on this path
- **THEN** the result is the silhouette that operation produces, and neither a set of faces nor any other type can be
  asked for

#### Scenario: An operation that produces an image

- **WHEN** an operation whose result is an image is named for this path
- **THEN** the request cannot be expressed, rather than being accepted and then refused

#### Scenario: Naming a model decides its path

- **WHEN** a caller names a model whose result is not an image
- **THEN** the operation produced is carried in a value this path takes, with no further statement from the caller
  about which path it runs on

### Requirement: A non-image run's result is kept and reused

Where the same operation has already been run over the same image, the system SHALL serve the result it produced
then rather than running the model again. A stored result SHALL be kept for the same length of time an enhancement's
is, and SHALL be reclaimed on the same terms.

What makes this worth doing is **when** the lookup happens rather than what it saves. A served run SHALL NOT
transfer the model, open a session, or execute anything: the cost a repeated analysis actually pays is putting the
model into memory, which is orders of magnitude larger than the arithmetic the model then performs. A lookup made
after the model was opened would save the cheaper half and pay the expensive one.

A result SHALL be stored under the image it was computed from together with the operation that computed it, so that
the same operation over a different image, and a different operation over the same image, are each a separate entry
and neither is served the other's answer. A stored result SHALL NOT be readable as an enhanced picture, nor a stored
picture as a result, whatever either happens to contain.

The execution provider SHALL NOT be part of what an entry is stored under. The same analysis of the same photograph
is the same analysis whichever processor produced it.

An operation SHALL be able to declare that its result is not kept. Such a run SHALL neither read from nor write to the
store, exactly as a run whose caller asked for no store. A Los Angeles selection SHALL declare this: its expensive half
is the encoding of the photograph, which is kept in memory by the selection itself, and what remains is a decoder pass
cheaper than a store round trip, asked for at pointer rate at points that are rarely asked for twice.

#### Scenario: The same operation run twice over the same image

- **WHEN** an operation whose result is not an image, and which does not decline the store, is run a second time over
  the same image
- **THEN** the result of the first run is produced
- **AND** no model is transferred, opened or executed

#### Scenario: A run with nothing stored for it

- **WHEN** no result is stored for this image and this operation, and the operation does not decline the store
- **THEN** the model runs, and the result it produces is stored

#### Scenario: A different operation over the same image

- **WHEN** a second, different operation whose result is not an image is run over an image one has already been run over
- **THEN** it is not served the first operation's result, and runs its own model

#### Scenario: The same operation over a different image

- **WHEN** the same operation is run over a different image
- **THEN** it is not served the first image's result, and runs its own model

#### Scenario: A selection is never stored

- **WHEN** a Los Angeles selection is run twice at the same point on the same image with the store enabled
- **THEN** the decoder runs both times, and nothing is written to the store by either run
