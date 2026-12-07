## Why

Stockholm (denoise) and Petersburg (sharpen) guard every tile: a tile whose output blows up keeps its own input. On
some photographs every tile blows up, so the enhancement changes nothing at all, and nothing tells the user. They see a
denoise or a sharpen in the list, an enhanced view that looks untouched, and no reason why. The design now has a state
for this: screen 06b in the sidebar, and screen 16f in the export queue.

## What Changes

- `opai` reports, for each operation of a chain it ran, how many tiles the guard kept out of how many it ran. An
  unguarded operation reports nothing. A tile the rescue retry saved counts as applied, not kept.
- `opai::Enhanced` gains that per-operation report, in apply order, beside the picture, the providers and the faces.
- The run cache keeps that report with each stored step, so a step served from the cache reports what the run that
  stored it reported. An entry written before this change is read as a miss and run again.
- The GUI treats an operation as **skipped** when the guard kept every one of its tiles.
- In the sidebar (screen 06b), a skipped enhancement's row is tinted yellow. Its glyph and its line turn yellow, and
  the line reads "*{model}* skipped". A yellow warning icon sits at the row's right edge, and hovering it shows a
  tooltip that explains the skip and suggests another model of the family. With the pointer on the row, the icon
  moves left and the remove control appears in its usual place beside it.
- The tooltip always reads "*{model}* can't process this image, so it was skipped. Another *{family}* model may work." This replaces
  the 06b mock's sentence, whose clause "the other enhancements were applied without it" is not always true.
- In the export queue (screen 16f), a file that was written with a skipped enhancement ends its row on a yellow
  **Warning** stage instead of Done. Hovering it shows a yellow tooltip with the sidebar's message for the first
  skipped enhancement in apply order. Once the batch ends, the title counts the files written with a warning.
- Every new string is added to all of `crates/gui`'s locales.

Out of scope: the CLI does not report a skip. The 16f mock's metadata warning ("its metadata could not be copied") is
a different feature that does not exist yet, and only its pill and tooltip styling are taken from it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `denoise`: a run reports how many of Stockholm's tiles the guard kept out of how many it ran.
- `sharpen`: a run reports how many of Petersburg's tiles the guard kept out of how many it ran.
- `image-enhancement`: the result of a chain carries that report for each operation, in apply order.
- `run-cache`: a stored step keeps its report and serves it back, and an entry without one is a miss.
- `gui-enhance`: a skipped enhancement's row shows the warning state, icon and tooltip, beside the remove control.
- `gui-export`: a file written with a skipped enhancement ends on a Warning stage with a tooltip, and the batch title
  counts those files.

## Impact

- **Crates:** `opai` and `gui`. `cli` is untouched. Whether an operation was skipped is a fact about the run, so its
  report comes from `opai`. Only the rule "every tile kept means skipped", and how that is shown, live in `gui`: the
  rule is a presentation choice, and keeping it out of `opai` lets a front end change it without changing the report.
- **`opai` API:** `Enhanced` gains a public field. The internal `ImagePipeline::run` returns the picture together with
  the operation's tile report, which touches each of its implementations. Callers that destructure `Enhanced` with
  `..` are unaffected, but code that builds an `Enhanced` with a struct literal has to add the field. Two test helpers in
  the frozen `gui_tauri` do, so they each gain `tiles: Vec::new()` (see design.md, "The frozen `gui_tauri` gains one
  line in two test helpers").
- **Run cache:** a stored step's value changes format, so every existing entry becomes a miss once, after the upgrade.
- **rust-sak:** nothing is needed. `memo` already stores opaque bytes, and the new entry format is this cache's own
  encoding, written in `opai`'s `cache.rs`.
- **Reference:** `gui_tauri` has no such state. The design artifact (screens 06b and 16f) is the only source for the
  new visuals, and the side-by-side check against `gui_tauri` covers only the parts of a row and of the dialog that
  are unchanged.
