## MODIFIED Requirements

### Requirement: A run enhances the image as the user has framed it

A request to enhance an open image SHALL be able to carry that image's crop, and the chain SHALL run
over the framed pixels rather than over the whole photograph.

A request for an image that carries a mask SHALL first remove what the mask covers from the whole,
unframed photograph, and SHALL then frame that result and run the rest of the chain over it. The
framing applies to the photograph with its objects removed, never to the photograph the removal
started from.

The result of such a run SHALL be identified by what produced it — the framed pixels and the chain —
so that the same chain run over two different framings of one photograph answers two different
results, and neither can be drawn where the other was asked for.

Work already done for one framing SHALL NOT be reused for another, with one exception: the removal,
which is done before framing, SHALL be reused for every framing of the same photograph with the same
mask. A run over a newly framed photograph SHALL produce the enhancement of that framing, whatever the
application has already computed for the same chain over the same photograph framed differently.

A request carrying no crop SHALL run exactly as it does today, over the whole photograph, and so SHALL
a request carrying a crop that frames the whole photograph unturned and unflipped: a framing that
changes no pixel SHALL cost no work, so opening the framing controls and changing nothing does not
discard everything already computed for that photograph.

#### Scenario: A chain over a framed image

- **WHEN** the window asks for an open image to be enhanced and carries a crop with the request
- **THEN** the chain runs over the framed pixels, and the result's dimensions are those of the
  enhanced framing

#### Scenario: Two framings of one photograph

- **WHEN** one chain is run over an image with one crop and then over the same image with another
- **THEN** the two results carry different identities and each answers its own framing

#### Scenario: A repeated chain over one framing

- **WHEN** a chain that has already been run over a framed image is asked for again with the same crop
- **THEN** the same result is answered

#### Scenario: No crop

- **WHEN** the window asks for an open image to be enhanced and carries no crop
- **THEN** the chain runs over the whole photograph

#### Scenario: A framing that changes nothing

- **WHEN** a chain that has already been run over a photograph is asked for again carrying a crop with
  no flip, no rotation and a rectangle covering the whole photograph
- **THEN** the result already computed is answered, rather than the chain being run a second time

#### Scenario: A masked image under two framings

- **WHEN** an image carrying a mask is run with one crop and then with another, the mask unchanged
- **THEN** the objects are removed once, and both results are framed from the same removed photograph

### Requirement: The enhancements decide what the enhanced view shows

Whenever the current image's enhancements change, the application SHALL run them over that image and
show the result as the enhanced view, leaving the original view showing the image as it was. An
image's mask SHALL count among its enhancements for this purpose: a mask recorded, changed or
discarded is a change to them, and an image whose only change is a mask has enhancements to run.

A run SHALL also be started when the image being looked at changes, and when the processor the user
has chosen changes. Each SHALL stop the run it replaces, and the interface SHALL stop a run that
nothing is waiting for any more - the last enhancement removed, or an image with no enhancements moved
to - rather than leaving it working.

An image with no enhancements and no mask SHALL show the image itself as the enhanced view, so both
views agree and neither is blank.

A run that was stopped SHALL leave the view showing what it showed before, and SHALL NOT replace it
with a partly-enhanced image.

#### Scenario: An enhancement is added

- **WHEN** an enhancement is added to the current image
- **THEN** the enhancements are run over it and the enhanced view shows the result, with the original
  view unchanged

#### Scenario: An enhancement is changed while one is running

- **WHEN** the user changes a model or a scale while a run is still working
- **THEN** that run is stopped and a run of the new enhancements takes its place

#### Scenario: The last enhancement is removed

- **WHEN** the only enhancement is removed from the current image, which carries no mask
- **THEN** any run in flight is stopped and the enhanced view shows the image itself

#### Scenario: The last enhancement is removed from a masked image

- **WHEN** the only enhancement is removed from the current image, which carries a mask
- **THEN** a run of the removal alone takes the place of any run in flight, and the enhanced view shows the
  photograph with its objects removed

#### Scenario: Moving to another image

- **WHEN** the user moves to another image while a run is working
- **THEN** that run is stopped, and what is shown is the new image and its own enhancements' result
