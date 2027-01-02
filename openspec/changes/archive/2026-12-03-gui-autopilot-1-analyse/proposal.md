## Why

Screens 04 and 04b show Autopilot at work. A photograph the user comes to, with Autopilot on, is analysed, and the
sidebar says *Analysing image...* until its enhancements appear. The `gui` sidebar already has the Autopilot switch, and
Settings already has the per-enhancement Autopilot switches. Neither does anything yet: no photograph is ever analysed,
so every enhancement has to be added by hand.

`opai::suggest` already answers what a photograph calls for. This slice connects it to the window.

This is slice 1 of the `gui-autopilot` series (see design.md - Slices).

## What Changes

- **When a photograph is analysed.** The window asks for an analysis when all three of these hold:
  - the photograph is the current one;
  - Autopilot is on;
  - the photograph has never had a list of enhancements.

  It asks whichever of the three changed last, including when the user switches Autopilot on over such a photograph.
  It also waits for setup to finish, as an enhancement run does.
  - Opening a folder analyses only the photograph that becomes current. The others are analysed when the user comes to
    them.
  - A photograph has at most one analysis in flight. Coming back to one still being analysed asks for nothing new.
- **What it asks for.** Every enhancement family except the ones the user switched off for Autopilot in Settings, as
  those switches stand at the moment of asking. Analyses run on the saved processor.
- **"Has had a list" becomes visible.** Today the enhancement store forgets an image's list when the list becomes
  empty, so a photograph the user emptied looks like one never analysed. An emptied list is now kept, empty, until its
  image closes. This means:
  - an analysis that answers *nothing* still leaves the photograph with a list;
  - removing every suggestion does not start a second analysis;
  - closing and reopening a photograph analyses it afresh.
- **The analysing row** (screens 04 and 04b). While the current photograph is being analysed, a single row stands in
  place of its list:
  - a 22px ring spinning, with its top edge in `success-bright` and its right edge in `activity`;
  - *Analysing image...* in bold 14px primary, with padding 12/16/12/40.

  The row belongs to that photograph: moving to another one shows that photograph's own list. *Add enhancement* stays
  available, and the canvas's progress chip does not report an analysis.
- **How an answer is applied.** Each suggestion becomes the entry the add menu would build: the user's default model,
  at its quality, with the family's starting amount. An upscale keeps the scale the analysis chose instead. The
  suggestions are added in one update, in apply order, to the photograph they were made for, even if the user has
  moved on. A family the user added by hand during the analysis is kept as it is, and its suggestion is dropped.
- **Faces found by the analysis are recorded.** When face recovery is among the suggestions, the window asks for the
  photograph's faces and records them in the image's face store. This makes the row's face count and *Select faces (N)*
  ready at once. `opai`'s run store serves that request from the analysis's own detection. `opai` already keeps the
  suggestion only where a face is restorable (512×512 or smaller), so the window does not filter again.
- **Failures.**
  - An analysis that fails raises a non-interrupting notice, *Something went wrong. Failed to run autopilot.*, and
    leaves the list as it was.
  - The photograph is analysed again the next time the trigger's conditions become true. The window does not ask
    again for the current photograph straight away, so a photograph that cannot be read does not loop.
  - An analysis that could read only some of its signals applies what it found, logs why, and says nothing to the user.
- **Stops.** An analysis is stopped, and its answer discarded, when its photograph closes (including *Close all*) or
  Autopilot is switched off. Switching Autopilot off stops every analysis in flight. Stopping one analysis never touches
  another one or an enhancement run. A stopped analysis reports nothing.
- **Strings:** `sidebar.analysing` and `errors.autopilotFailed` are added to all fourteen `crates/gui/locales/*.yml`,
  copied from `gui_tauri`'s catalogues.
- **Not in this slice** (see design.md - Slices). Each part of `gui-autopilot` that depends on a feature `gui` does not
  have yet arrives with that feature:
  - **Export:** an analysis asked for by a batch export, its failure on the export row, and an export waiting for an
    analysis already under way.
  - **Crop:** stopping an analysis and analysing again when the photograph is cropped, rotated or flipped. Until Crop
    exists, every analysis is made on the whole photograph.
  - **Analytics:** the `autopilot_run` and `enhancement_added` (source *autopilot*) events.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-autopilot` already requires what this slice delivers, and it remains the parity contract:

- "A photograph is analysed when it is looked at with Autopilot on and nothing done to it yet", except the export
  exception;
- "An analysis asks only for the enhancements the user allows";
- "A photograph is analysed once";
- "A photograph being analysed says so where its enhancements are listed";
- "What an analysis suggests is added as the enhancements the menu would add";
- "Face recovery is suggested only where a face is small enough to restore". The size rule is held by `opai`'s
  suggestion, and the recording is held by this slice;
- "A failed analysis is reported, and a stopped one is not", except the export row;
- "An analysis the user has moved past is stopped", except the reframe stop.

The boundary requirements ("The interface can ask for an open photograph to be analysed", "Only a photograph the user
has opened can be analysed", "An analysis the interface no longer wants can be stopped", "Analysing does not disturb
enhancing" and "An incomplete analysis answers what it could read") are met by `opai::suggest` behind `gui`'s backend
seam. The window holds a cancellation token instead of naming analyses.

The export and framing parts are met by the slices that bring Export and Crop. The change sets `skip_specs: true`.

## Impact

**Task estimate:** 11 tasks, within the 15-task limit.

**Crates: `gui` only.** `opai` and `cli` are untouched. `opai` already publishes what this slice needs:
- `Opai::suggest(picture, families, ExecuteOptions)`;
- `Suggestion` and `Suggestions`;
- `Opai::execute` with `Detection::for_face_recovery()`, already behind `Backend::detect`;
- `CancellationToken`.

The analysis itself, the signals, the scale ladder and the restorable-face rule all stay in `opai`. What this slice
adds is window state the CLI has no counterpart for:
- which photograph is current;
- the Autopilot switch and its per-family exclusions (stored in `gui`'s settings);
- the per-image list;
- the in-flight set.

Turning a suggestion into an entry reads the user's default models, which also live only in `gui`'s settings. The CLI
already makes its own analysis and its own operations from `--autopilot`.

**rust-sak:** nothing applies. The slice is in-memory window state, a view and two calls into `opai`, with no IO,
hashing, fetching or caching of its own. The analysis's caching and the detector's download are already `opai`'s, built
on rust-sak's `memo` and `fetch`.

**Code:**
- A new `autopilot` module in `gui`: the in-flight set, the trigger, applying an answer, and the analysing row.
- `images/backend.rs`: a new `suggest` seam method and its scripted test double.
- `enhancements/mod.rs`: emptied lists are kept, and `has_list` is added.
- `sidebar.rs`: draws the analysing row in place of the list.
- `app.rs`: initialises the module and raises the failure notice.
- The fourteen `crates/gui/locales/*.yml`.

**Dependencies:** none new.
