## MODIFIED Requirements

### Requirement: An export is made from the photograph as the user has framed it

The enhancements SHALL run over the photograph as it is framed at the time of the request: the crop, rotation and
flip the window carries with the request are applied first. A request that carries no framing SHALL be exported from
the whole photograph.

A request for a photograph that carries a mask SHALL remove what the mask covers from the whole, unframed photograph
before anything else, at the depth the export is written at, and SHALL then apply the framing to that result. The
enhancements then run over the framed result, as for any other photograph.

#### Scenario: A cropped photograph

- **WHEN** the window asks for a photograph to be exported with a crop that keeps a 400 by 300 region and no
  enhancements
- **THEN** the file written is 400 by 300

#### Scenario: A cropped photograph carrying a mask

- **WHEN** the window asks for a photograph to be exported with a mask over one object and a crop that keeps a 400 by
  300 region around it
- **THEN** the file written is 400 by 300, and shows that region with the object removed
