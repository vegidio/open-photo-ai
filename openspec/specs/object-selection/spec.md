# object-selection Specification

## Purpose

Turning a point on a photograph into the silhouette of the object under it, with the Los Angeles model, and
accumulating those silhouettes into a mask in the photograph's own pixels that can be exported as a black-and-white
image.

## Requirements

### Requirement: A point on a photograph produces the silhouette of the object under it

The system SHALL accept a photograph and one point on it, in the photograph's own pixel coordinates, and produce the
silhouette of the object at that point, as Los Angeles segments it. A silhouette SHALL carry the model's own score for
it, and its coverage SHALL be in the photograph's own pixel space, whatever size the model works at internally.

A point is a positive prompt: it marks what belongs to the object. A silhouette with no coverage SHALL be a legitimate
result rather than an error. So SHALL a point outside the photograph, which SHALL produce an empty silhouette without
running the decoder.

#### Scenario: A click on an object

- **WHEN** a selection is run at a point that lies on an object in the photograph
- **THEN** the result is a silhouette covering that object, with the model's score for it

#### Scenario: A point outside the photograph

- **WHEN** a selection is run at a point with a coordinate below zero or at or beyond the photograph's width or height
- **THEN** the result is an empty silhouette, and it is not an error

#### Scenario: The silhouette is in the photograph's pixels

- **WHEN** a silhouette is produced for a photograph of any size or aspect ratio
- **THEN** its coverage is reported at that photograph's width and height, not at the model's working size

### Requirement: The photograph is presented to the model as the reference pipeline presents it

The photograph SHALL be scaled so that its longer side is 1024 pixels, keeping its aspect ratio, and placed at the top
left of a 1024×1024 frame. Each channel SHALL be normalised with the ImageNet mean (123.675, 116.28, 103.53) and
standard deviation (58.395, 57.12, 57.375). The area outside the scaled photograph SHALL be zero after normalisation.

The point SHALL be mapped into the same frame by the same scale, so that it lands on the pixel it named in the
photograph.

Of the three candidate masks the model returns, the one with the highest score SHALL be used. Its logits SHALL be
cropped to the region covering the scaled photograph, so the padding never reaches the silhouette.

#### Scenario: A non-square photograph is letterboxed, not stretched

- **WHEN** a photograph twice as wide as it is tall is presented
- **THEN** it occupies the top 1024×512 of the frame, and the rest of the frame is zero in every channel

#### Scenario: The point lands where it was given

- **WHEN** a point at the centre of a 4000×3000 photograph is mapped into the frame
- **THEN** it is presented at (512, 384)

#### Scenario: The best-scored candidate wins

- **WHEN** the model returns three candidates whose scores differ
- **THEN** the silhouette is built from the highest-scored one

### Requirement: A silhouette's edge is where the model's logits cross zero

A silhouette's coverage SHALL be 8-bit. A pixel SHALL be covered (at least 128) exactly where the model's interpolated
logit is above zero, and uncovered (at most 127) elsewhere. Logits SHALL be mapped linearly to coverage over a band of
±8 logits around zero, saturating outside it. The low-resolution coverage SHALL be upscaled to the photograph's size by
bilinear interpolation. The anti-aliased rim SHALL then be narrowed to about one and a half pixels by rescaling about
the half level, which moves no pixel across it.

So the half-coverage contour a binary export cuts along is the model's own decision boundary, and an edge is smooth
rather than a staircase of the model's 256-pixel grid.

#### Scenario: Covered exactly where the logit is positive

- **WHEN** the low-resolution logits are converted to coverage
- **THEN** every logit above zero gives coverage of at least 128, and every logit at or below zero gives at most 127

#### Scenario: Sharpening does not move the edge

- **WHEN** the upscaled rim is narrowed
- **THEN** no pixel's coverage crosses from below 128 to 128 or above, or the other way

### Requirement: A photograph is encoded once, however many points are asked of it

The system SHALL run the image encoder at most once for a given photograph, model precision and provider while the
encoding is kept. Every further point on that photograph SHALL run only the decoder. Concurrent requests that need the
same encoding SHALL share one encoder run rather than each starting their own.

An encoding SHALL be kept while the model's sessions are kept. It SHALL be released when every session is released on
request, and 15 minutes after it was last used. A failed encode, and one cancelled before the encoder ran, SHALL NOT be
kept, so that the next request tries again. An encode whose selection was cancelled after the encoder had finished SHALL
be kept, because the point was superseded rather than the photograph; a preparation cancelled at that moment SHALL keep
nothing, as a cancelled preparation never does.

#### Scenario: Many clicks, one encode

- **WHEN** ten points are selected on the same photograph one after another
- **THEN** the encoder runs once and the decoder ten times

#### Scenario: Two requests at once

- **WHEN** two selections on the same, not yet encoded photograph are requested concurrently
- **THEN** the encoder runs once and both are answered from it

#### Scenario: A different photograph

- **WHEN** a point is selected on a second photograph
- **THEN** that photograph is encoded, and the first photograph's encoding is not used for it

#### Scenario: A selection superseded once its encode has finished

- **WHEN** a selection is cancelled after the encoder has run for it, and before its decoder runs
- **THEN** the decoder does not run, it reports that it was cancelled, and the encoding is kept, so the next point on
  the photograph runs only the decoder

#### Scenario: Released with the sessions

- **WHEN** every resident session is released on request and a point is then selected on a photograph encoded before
- **THEN** the photograph is encoded again

### Requirement: Selection can be prepared before the first point

The system SHALL let a caller prepare a detection variant for a photograph before running it. Preparing SHALL install
the variant's graphs, reporting progress as a run does, and open their sessions. For Los Angeles it SHALL also encode
the photograph, so that the first point pays only for the decoder. Preparing SHALL report what it was asked to run on
beside what it opened on, as a run does. It SHALL stop when cancelled, and then keep nothing it had not finished.

#### Scenario: A prepared photograph's first click

- **WHEN** Los Angeles is prepared for a photograph and a point is then selected on it
- **THEN** nothing is installed or encoded for the point, and only the decoder runs

#### Scenario: Preparing reports the install

- **WHEN** Los Angeles is prepared on a machine that does not yet have its graphs
- **THEN** the install is reported as progress, and the preparation finishes at the maximum

#### Scenario: Preparing is stopped

- **WHEN** a preparation is cancelled while it is installing or encoding
- **THEN** it reports that it was cancelled, and no encoding is kept for the photograph

### Requirement: A superseded point does not pay for the decoder

A selection whose cancellation was requested before its decoder run started SHALL NOT run the decoder, and SHALL report
that it was cancelled. A caller previewing the object under a moving pointer can then abandon the points it has moved
past.

#### Scenario: Cancelled while waiting for the encoding

- **WHEN** a selection is cancelled while the photograph's encoding is still running
- **THEN** the decoder does not run for it, it reports that it was cancelled, and the encoding is still kept for the next
  request

### Requirement: A mask is coverage in the photograph's own pixels

The system SHALL provide a mask: 8-bit coverage with the width, height and orientation of the photograph it belongs
to, independent of any framing. A new mask SHALL be empty. A silhouette SHALL be able to be added to a mask, which
keeps the greater coverage at each pixel, and subtracted from it, which removes the silhouette's coverage at each
pixel. A mask SHALL be able to be cleared, and SHALL report whether it covers anything (any pixel at 128 or above).

A mask's coverage SHALL be available as an 8-bit grayscale picture, so a front end can frame, scale and draw it as it
does the photograph's own pixels.

#### Scenario: Adding a silhouette

- **WHEN** a silhouette is added to an empty mask of the same photograph
- **THEN** the mask's coverage equals the silhouette's at every pixel

#### Scenario: Subtracting a silhouette

- **WHEN** a silhouette is subtracted from a mask it was previously added to
- **THEN** no pixel the silhouette covered is covered in the mask any more

#### Scenario: A mask is unaffected by framing

- **WHEN** a mask is built from silhouettes and the photograph's framing then changes
- **THEN** the mask's width, height and coverage are unchanged

#### Scenario: Clearing a mask

- **WHEN** a mask is cleared
- **THEN** it reports that it covers nothing

### Requirement: A mask exports as a black-and-white image at half coverage

The system SHALL export a mask as a binary image: white (255) where the coverage is at least 128, and black (0)
elsewhere, with no intermediate value, at the mask's own width and height. The export SHALL be a grayscale picture that
the system's existing image writer encodes losslessly as PNG.

#### Scenario: The export is binary

- **WHEN** a mask with soft edges is exported
- **THEN** every pixel of the exported image is either 0 or 255

#### Scenario: Half coverage is the threshold

- **WHEN** a mask containing coverage values of 127 and 128 is exported
- **THEN** the pixels at 127 are black and the pixels at 128 are white

#### Scenario: The PNG round trip is lossless

- **WHEN** an exported mask is written as PNG and read back
- **THEN** every pixel is unchanged
