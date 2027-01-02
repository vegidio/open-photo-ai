## Why

Screens 14 and 14b show how a face recovery is aimed. Its options say how many faces it will restore and open a
*Select faces* dialog, with one box per face over the photograph, where the user turns faces on and off. After slices
1–4, `gui` runs a face recovery over every face the library's default keeps (`FaceSelection::restorable()`). The row
never says how many faces that is, and the user cannot skip one. A face recovery is the only enhancement whose effect
the user cannot steer.

This is slice 5, the last of the `gui-enhance` series (see design.md - Slices). Slices 1–4 built the list, ran it,
opened each row's options and added the amount control. This slice adds faces.

## What Changes

- **Each open image keeps the faces found in it and the user's choice among them**, in memory. Both are forgotten when
  the image is closed (or on *Close all*), and nothing is persisted.
  - **Where the faces come from.** The run already detects inside `opai::process` (slice 2). Its
    `ChainFaces::Found` answer, which slice 2 discarded, is now recorded for the image. It is recorded only while the
    image is still open and its bytes are the ones the run read.
  - **The choice names faces, not positions.** It holds only the user's exceptions to each face's default, keyed by
    the face's bounding box:
    - *skipped*: a face the default would restore that the user turned off;
    - *restored*: a face the default leaves alone (one larger than 512×512) that the user turned on.

    A face in neither follows `Face::restorable`. Recording a detection therefore never writes a choice, and a face
    found again keeps what the user made of it.
  - **The choice belongs to the image, not to the enhancement.** Removing a face recovery and adding another keeps it.
- **The run restores the chosen faces.** The run passes `FaceSelection::Detect` with the image's choice in place of
  `FaceSelection::restorable()`, and the choice joins what decides the run. Applying a different choice re-runs the
  chain once. Recording faces re-runs nothing.
- **The row's info line counts faces** once they are known (gui_tauri's `infoFaces`):
  - `Athens, 2 Faces, HD` when every face found is chosen;
  - `Athens, 1/2 Faces, HD` when some are skipped, including `0/2 Faces`.

  Until the faces are known, the row keeps `Athens, HD`.
- **Face recovery's options gain the Faces block** (`FaceRecoveryOptions.tsx`, screen 14). Under the model tray, after
  a separator, it shows:
  - the *Faces* heading;
  - the centred two-line help;
  - a full-width 36px secondary button, *Select faces (N)*, where N is the chosen count.

  The button is unavailable while no faces are known, both before detection and for a photograph with nobody in it.
- **The picker's own detection.** Opening a face recovery's options over an image whose faces are not known yet asks
  for them at once, so the button does not wait for the chain to finish. This uses `Opai::execute` with
  `Detection::for_face_recovery()`, on the saved processor. It is the same detection the run makes, so `opai`'s run
  store serves whichever asks second.
  - It cannot be stopped, as in the reference.
  - It does not draw on the progress chip.
  - Its answer is recorded only while the image is open.
  - A failure is logged, not shown: the run's own detection is the one that reports a failure to the user.
- **The Select faces dialog** (`SelectFacesDialog.tsx` and `FaceBoxes.tsx`, screen 14b):
  - **Opening it:** pressing the button closes the options panel and opens the dialog.
  - **Placement:** a modal card 32px from the window's top and bottom, centred horizontally. Its width follows the
    photograph's proportions, and it is never narrower than its footer.
  - **Title bar:** *Select faces* with a close ✕.
  - **Picture:** the photograph drawn on the canvas black with a 2px pad. It uses a rendition bounded at 2048px, and
    the dialog opens before the pixels arrive.
  - **Boxes:** one box per face, positioned as shares of the photograph's dimensions, 3px border, 4px radius. A
    chosen face's box is `warning` yellow, a skipped face's is `foreground-dim` grey.
  - **Box behaviour:** each box is a button that the keyboard can reach. Its accessible name is *Toggle face N*, in
    detector order. Operating it toggles that face in a working copy.
  - **Footer:** 52px high, with the hint *Click a box to include or skip a face.* and a primary *Apply to K of N
    faces* button.
- **Apply commits, every other way out discards.** Escape, the ✕ and a press outside the card all leave the choice as
  it was.
  - Apply writes only a choice that differs, so opening and applying without a change starts no run.
  - Turning several faces off before applying costs one run.
  - The working copy is seeded each time the dialog opens. A detection that lands while it is open does not reset it.
- **`ui::modal` gains dismissal by a press on the backdrop**, for the caller that asks for it. Today's dialogs are
  unchanged.
- **Strings:** the following are added to all fourteen `crates/gui/locales/*.yml`, copied from `gui_tauri`'s
  catalogues with `{{x}}` converted to `%{x}` and `<br/>` to `\n`:
  - `enhancements.infoFaces`;
  - `enhancements.faces_{one,other}` and `enhancements.faces_partial_{one,other}`;
  - `enhancements.faceSelector.{title, help, button}`;
  - `faces.{selectFaces, toggleFace, hint, apply_one, apply_other}`.
- **Not in this slice:**
  - **Crop and framing.** Crop is not ported, so faces are always found in the whole photograph. The framing
    requirements of `gui-faces` (discarding faces on a change of framing, and finding them again at a framing
    returned to) are met when crop is ported.
  - **Autopilot's face detection** (its own series).
  - **Analytics events**, because `gui-analytics` is not ported.
  - **Colorization's Recolor toggle**, deferred to a change of its own.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-faces` and `gui-enhance` already require what this slice delivers, and they remain the parity contract:

- `gui-faces`:
  - "Faces are found only for a photograph whose enhancements need them";
  - "The faces found in a photograph can be chosen among";
  - "Faces are chosen on the photograph itself, one box per face";
  - "A choice takes effect only when it is applied, and dismissing discards it";
  - "A choice names the faces themselves, not their place in the photograph";
  - "The boxes are drawn where the choice is made and nowhere else";
  - "Finding faces is reported as part of the enhancement that needed them";
  - "The detection and the run it was for are one movement of the indicator";
  - "A photograph with no faces, and a detection that fails";
  - "Faces are forgotten when the photograph is closed".
- `gui-enhance`:
  - "A face-recovery enhancement carries the faces it will restore";
  - "A face-recovery enhancement in the list reports how many faces it will restore";
  - "How closely a restoration keeps to the original face is fixed by the application" (already met: Athens runs at
    `Fidelity::MAXIMUM`).

Some of these requirements are worded for the webview boundary, where the window detects first and then sends the faces
with the operation. The reference instead detects inside the run and sends the choice. Slice 2 adopted that design,
and design.md D2 records how each requirement is met. The framing requirements wait for crop. The change sets
`skip_specs: true`.

## Impact

**Task estimate:** 14 tasks, within the 15-task limit.

**Crates: `gui` only.** `opai` and `cli` are untouched. `opai` already publishes what this slice needs:

- `Face`, with `bounding_box()` and `restorable()`;
- `Faces`;
- `ChainFaces::Found`;
- `FaceSelection::Detect(SelectFaces)`;
- `Opai::execute` and `Detection::for_face_recovery()`;
- `Fidelity::MAXIMUM`, already set by slice 1's entry.

Everything added is window state:
- which faces an open image has;
- which of them the user turned off or on;
- the dialog's working copy.

The CLI restores every face the default keeps, has no picker and no open images, so none of this belongs in `opai`. The
rule that decides a face nobody has chosen about is already `opai`'s (`Face::restorable`), and `gui` applies it rather
than restating it.

**rust-sak:** nothing applies. The slice is in-memory state, views and two calls into `opai`, with no IO, hashing,
fetching or caching of its own. The detector's download and the run store are already `opai`'s, built on rust-sak's
`fetch` and `memo`.

**Code:**
- A new `faces/` module in `gui`: the per-image store (pruned from `Files`), the choice and its rules, the dialog and
  its boxes.
- `images/backend.rs`:
  - `RunRequest` carries the choice;
  - `RunOutcome::Enhanced` carries the faces found;
  - a new `detect` seam method, for the picker's detection, with a scripted test double.
- `enhancements/run.rs`: the choice joins `Wanted`, and found faces are recorded.
- `enhancements/entry.rs`: the faces info line.
- `enhancements/options.rs` and `enhancements/row.rs`: the Faces block, the picker's detection and opening the dialog.
- `ui/modal.rs`: backdrop dismissal.
- The shell draws the dialog.
- The fourteen `crates/gui/locales/*.yml` and the `i18n.rs` tests.

**Dependencies:** none new.
