## Why

Slices 1–5 let the user build a mask, and gave `opai` an operation that removes what a mask covers (Dubai). The two
are still not connected. The Object Removal row reads "Dubai, N% removed", but nothing is removed: no run, preview or
export reads the mask. This last slice connects them. Once the user applies a mask, the objects disappear from the
enhanced view and from every export.

## What Changes

- **Applying a mask removes what it covers.**
  - An image that carries a mask runs Object Removal before any other enhancement.
  - The enhanced view shows the result.
  - An image whose only change is a mask is still run, and its enhanced view shows the photograph with the objects
    removed.
- **Removal runs on the whole photograph, before framing** (the user's choice). Dubai sees the unframed photograph, so
  a fill near a crop edge can use the scenery beyond it. The removed photograph is then framed, and the rest of the
  chain runs over it as before.
  - A new framing does not run the removal again; the earlier result is reused.
  - A mask part that falls outside the crop still removes its object, but only the framed part of the result is shown.
- **What starts and stops a run:**
  - Apply in the Object Removal surface starts a run when the mask changed.
  - Removing the row starts a run without the removal.
  - Painting, undoing and Cancel start nothing; only Apply records a mask (slice 3).
- **Export removes each image's objects** the same way: removal on the whole photograph, at the source's depth, then
  the framing, then the rest of the chain. Each image in a batch uses its own mask.
- **Face Recovery sees the photograph after removal.** Faces are detected in the photograph after removal and framing,
  so a removed face is neither offered in the picker nor restored.
- **Progress** names Object Removal while it runs, and it takes its share of the chain as any other enhancement does.
- **Settings offers a Dubai quality.** The Enhancements page gains an Object Removal row with its model and quality
  choice (Dubai HD/SD, FP32/FP16), placed first and **with no Autopilot switch** (the user's choice). Autopilot still
  never suggests Object Removal.
  - The image's removal runs at the default in force **when it first got its mask**, as every other enhancement keeps
    the model it was added with.
  - A later change of the default does not change it. Removing the row and applying a mask again takes the new
    default.
- **The row** names the model from the catalogue rather than from a placeholder. The wording is unchanged:
  `{model}, {percent}% removed`.
- **Analytics** reuses the existing events (the user's choice), with family `object_removal`:
  - `enhancement_added`, source user, when Apply gives an image its first mask. Re-applying an edited mask sends
    nothing.
  - `enhancement_removed` when the row is removed.
- The requirement **"An image with a mask shows an Object Removal row that changes no output"** is replaced: the row
  now changes the output.
- **Screenshots** of the running app are compared with the Claude Design artifact. The design has the dialog (10a,
  20a, 20b), but no Object Removal sidebar row and no Settings row, so those follow the existing rows' look.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-object-removal`:
  - The row requirement "…that changes no output" is removed and restated without that clause: the row changes
    the output.
  - New requirements: the mask removes what it covers from the enhanced view, removal runs on the whole photograph
    before framing, what starts a run, export, and the model a removal runs at.
- `gui-enhance`:
  - "The enhancements decide what the enhanced view shows": a mask counts as a change to the image.
  - "A run enhances the image as the user has framed it": removal runs before the framing.
- `gui-export`: "An export is made from the photograph as the user has framed it" now removes the masked objects
  first, from the whole photograph.
- `gui-faces`: faces are found in the photograph after its objects are removed and it is framed.
- `gui-settings`:
  - Object Removal is offered a default model on the Enhancements page.
  - It is listed there with no Autopilot choice.
- `gui-analytics`: `enhancement_added` and `enhancement_removed` cover Object Removal.

## Impact

- **Crates:**
  - **`gui` only:**
    - the mask store keeps the built removal operation;
    - the run, export and face detection each take the image's removal as an input;
    - the backend runs removal, then the framing, then the chain;
    - the Settings row;
    - the progress label;
    - analytics;
    - i18n for the new Settings strings in all 14 locales.
  - **`opai`:** unchanged. `ObjectRemoval::dubai`, `Opai::process`, the run store, and progress reporting are all slice 5's. Removal before
    framing is two calls to `Opai::process`. Framing is `gui`'s own code (`images/crop.rs`), and the CLI has no
    framing and no mask, so splitting the chain around the framing is not logic the CLI would share.
  - **`cli`:** unchanged.
- **`rust-sak`:** nothing is needed. The removed photograph is cached by `opai`'s run store, which already uses
  `rust-sak::memo`. Hashing the mask is already done by `ObjectRemoval::dubai`, through `rust-sak::crypto`.
- **New crates:** none.
- **Settings file:** `models` may now hold an `object_removal` key (`"dubai_fp32"`). It is read leniently, so older
  files and older versions are unaffected.
- **Models:** none new. `or_dubai_{fp32,fp16}` were published in slice 5.
- **Task estimate:** 12. This is slice 6 of 6, the last of the series (design.md, Slices).
