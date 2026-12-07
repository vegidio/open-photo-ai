## 1. Model (GPUI-free)

- [x] 1.1 Add `removal/outline.rs` (design D5):
      - render a `Silhouette` at the trace size (longer side 1024);
      - marching squares at level 128 into closed rings, holes in the opposite winding;
      - Douglas–Peucker at 0.5 trace pixels;
      - scale to photograph pixels, then map through `Framing::to_framed`.

      Verify with unit tests on synthetic coverage:
      - a disc traces to one ring whose area is within 2% of πr²;
      - a ring with a hole traces to two rings of opposite winding;
      - simplification keeps every vertex within 0.5 trace px of the unsimplified ring;
      - an empty silhouette gives no rings;
      - under a 90° turn with a mirror, the rings land where `Framing::to_framed` sends the shape's own pixels.
- [x] 1.2 Add `removal/auto.rs`, the GPUI-free request scheduler and constants (design D1, D4, D6):
      - `PRECISION = Fp32`;
      - hover: a point is due after a 40 ms rest, and nothing is asked again within the same whole photograph pixel;
      - one hover in flight, a single `pending` slot, a generation counter, and the superseded token cancelled;
      - clicks numbered and released in order;
      - a click reuses the hover result for the same pixel.

      Verify with unit tests driven by a fake clock:
      - a sweep of 20 moves asks for one point, the last one;
      - a new point while one is in flight cancels it, and the pending point starts when it ends;
      - a stale generation's result is dropped;
      - clicks answered out of order are released in order;
      - a click on the hovered pixel asks for nothing.
- [x] 1.3 Make `RemovalPrefs::opened_tool()` return the stored tool (design D8, spec: last-used tool settings). Update
      slice 3's test that asserted Auto opens as Brush. Verify with unit tests: a stored `"auto"` opens as Auto, and an
      unreadable tool still reads as Brush.

## 2. Backend seam and canvas

- [x] 2.1 Add the selection seam to `Backend` (design D2):
      - `prepare_selection(path, identity, provider, reports, cancel) -> Task<Result<Selector, String>>` and
        `select(&Selector, point, purpose, cancel) -> Task<Result<Silhouette, SelectError>>`;
      - `Native` loads the unframed picture with `load_framed(.., None)` and calls `Opai::prepare`/`Opai::execute`
        with `Detection::losangeles(PRECISION, ..)`;
      - `Command::PrepareSelection` and `Command::SelectObject` wrap preparing and clicks, and hovers have no command
        span;
      - `Scripted` records preparations and selections, and a test answers them.

      Verify:
      - the `Command::ALL` names test is updated and passes;
      - a `Scripted` unit test answers a preparation with reports and then a selection;
      - an ignored live test, run with the installed runtime, prepares `fixtures/test.dat` and selects its centre on
        CPU, getting a non-empty silhouette.
- [x] 2.2 Hover in `RemovalCanvas` (design D3, D4, D5):
      - `AutoState::{Preparing, Ready, Failed}`;
      - the rest timer and the scheduler from 1.1 and 1.2 wired to `select(.., Hover, ..)`;
      - tracing on the background executor, with the rings kept in framed space;
      - the fill (mask colour at 0.15, nonzero rule) and the dashed 1.5px `#fafafa` stroke with a dark halo, through
        `PathBuilder`, clipped to the pane;
      - the outline cleared on leaving the plate, on a pan, on the Brush tool, on an empty result and on a mask change.

      Verify with GPUI tests on `Scripted`:
      - a rest over the plate asks for one hover at the photograph point `Framing::to_photo` gives;
      - nothing is asked before `Ready`;
      - the outline is gone after the pointer leaves;
      - a superseded answer is not drawn.

      Check visually that a ring with a hole is filled correctly, and record the outline's vertex count on the
      fixture in design.md's Risks.
- [x] 2.3 Clicks in `RemovalCanvas` (design D6):
      - a left press in Auto, `Ready`, on the plate and without Space starts a click;
      - the full-size render runs off the main thread;
      - on the main thread, `history.begin`/`touch(bounds)`, `max` or `saturating_sub` within `bounds()` only, then
        `history.end` and the dirty box;
      - `is_busy()` refuses undo, redo, Clear, Apply and new strokes while a click is pending.

      Verify with GPUI tests:
      - Paint adds the scripted silhouette and Erase takes it out, with each pixel equal to `add_to`/`subtract_from`
        on a copy;
      - one Command+Z undoes a click and leaves an earlier stroke;
      - a click answered empty records no step;
      - a click with Space held pans, and a click before `Ready` does nothing;
      - two clicks answered out of order apply in order.

      Measure a click on a 24 MP photograph (render plus apply) and record the time in design.md's Risks.

## 3. Dialog and frontend

- [x] 3.1 Preparation in the dialog (design D3, D7):
      - `prepare_selection` starts when the canvas is created, on the provider `Run::provider` resolves;
      - the token is cancelled in `on_release`;
      - `removal/chip.rs` draws the preview's own chip, lifted into `ui::progress_chip` (on `ui::Progress`: 148×32, an
        8px radius, the bevel, a 13px medium white label and the shadow stack), placed 16px from the canvas area's
        bottom left (design D7);
      - the label reads "Downloading N%" from the install's percent, and otherwise "Preparing";
      - on failure, a warning is logged, Auto's segment is disabled with `removal.autoFailed`, and the tool switches
        to Brush without changing `prefs.tool`.

      Verify with GPUI tests on `Scripted`:
      - an `Installing` report draws "Downloading 40%", and a `Running` report draws "Preparing";
      - the chip goes on success;
      - closing the dialog cancels the token;
      - a failure disables Auto, selects Brush and still remembers Auto.
- [x] 3.2 The Auto tool in the dialog (design D8):
      - the Auto segment is enabled, and `set_tool` accepts Auto unless the state is `Failed`;
      - the brush-size block is rendered only for Brush, with Auto's hint;
      - over the plate in Auto, the pointer is a crosshair with no ring;
      - the hover label is a Kit styled `Tag`, given 20b's colours, 3×8 padding and 6px radius through `Styled`,
        placed at the outline's top-centre and lifted 6px, kept inside the pane, reading "Click to add" or "Click to
        erase".

      Verify with GPUI tests that:
      - choosing Auto hides the brush-size block and changes the hint;
      - the label's text follows the mode;
      - the label stays inside the pane for an object at the top edge.
- [x] 3.3 i18n: add `removal.preparing`, `removal.clickToAdd`, `removal.clickToErase` and `removal.autoFailed` to all
      14 locale files (de, el, en, es, fr, hi, id, it, ja, nl, pt, ru, sv, zh), and remove `removal.autoSoon` from all
      of them. Verify that `the_object_removal_strings_are_in_every_locale` lists the new keys and passes, and that
      `grep -r autoSoon crates/gui` finds nothing.

## 4. Validation

- [x] 4.1 Validate by hand on macOS (Apple Silicon), CPU and CoreML, each chosen in Settings, with `fixtures/test.dat`
      open:
      - with the Los Angeles graphs deleted, opening shows "Downloading N%", then "Preparing", then nothing;
      - with them installed, opening shows only "Preparing";
      - hover outlines and click adds or erases objects on a photograph framed with a 30° turn and a mirror;
      - undo and redo work across mixed strokes and clicks.

      Take screenshots and compare them with 20a and 20b. Count the hover-time `opai` records in the log over a
      10-second sweep and record the count in design.md's Risks. Recheck slice 3's colour-picker overhang and record
      the outcome.
- [x] 4.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`,
      and verify all three pass with no new warnings.
