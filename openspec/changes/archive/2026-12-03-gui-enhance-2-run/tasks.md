## 1. The seam to `opai` (`gui`)

- [x] 1.1 Add `Backend::enhance` with `RunRequest`, `RunOutcome` and the progress `Mailbox` (design D2, D3), and
      implement it on `Native`:
      - take `Ready.opai`;
      - load the source through the shared `Decoded` cache, refusing an identity mismatch;
      - call `opai.process` with the request's provider, `OutputDepth::Eight`, the token and
        `FaceSelection::restorable()`;
      - map the result: `Cancelled`/`Shutdown`/landed-after-cancel to `Stopped`, other errors to `Failed`, and
        `ChainFaces::Failed` to `faces_failed`.

      Verify: unit tests of the outcome mapping (each `InferenceError` arm, an `Ok` after cancel, `ChainFaces::Failed`).
      Add an `#[ignore]`d test, with its reason stated, that runs a denoise on `fixtures/test.dat` through `Native` on
      CPU and asserts a result of the source's dimensions.
- [x] 1.2 Implement the mailbox: a latest-wins slot plus a `bounded(1)` wake, drained by a GPUI task at most once per
      frame. Add the `Indicator` mapping (Installing → `Downloading(pct)`, Detection → FaceRecovery, nothing yet →
      `Enhancing` at 0) (design D3). Verify: unit tests show that 5,000 reports pushed between two drains yield one
      update carrying the last report, that an install report maps to its own rounded percentage, and that a
      detection report names Face Recovery.
- [x] 1.3 Add `Backend::render_picture` (reduce an in-memory `Picture` on the tokio runtime into the shared
      `Renditions` cache, keyed by the picture's identity) and `Renditions::forget(identity)`, which answers the
      removed images for the atlas (design D5, D6). Verify: unit tests show that a picture's rendition is made once per
      bound and served from the cache after, and that `forget` removes every bound of that identity, leaves other
      identities alone and answers what it removed.
- [x] 1.4 Extend the scripted backend:
      - record each `enhance` request with its token;
      - let a test push reports, and answer `Enhanced` (solid-colour picture, chosen size and identity), `Failed` or
        `Stopped`;
      - serve `render_picture` like `render`.

      Verify: it is used by the GPUI tests in sections 2–4, and a test asserts that a displaced request's token reads
      cancelled.

## 2. The run controller and the held result (`gui`)

- [x] 2.1 Add `enhancements/run.rs`: the global `Run` entity observing `Enhancements`, `Files`, the settings and
      `Setup`. It computes `Wanted` and starts, replaces or stops runs by generation, with no run while `Ready` is
      absent (design D1, D8). Verify: GPUI tests with the scripted backend:
      - adding an enhancement asks for one run;
      - a second edit while it runs cancels the first token and asks again;
      - removing the last enhancement cancels and asks nothing;
      - moving to an image with no enhancements cancels and asks nothing;
      - moving to another image with enhancements asks for that image's run;
      - changing the saved processor asks again with the new provider;
      - a `Files` notify that changes nothing (a pick) asks nothing.
- [x] 2.2 Hold the latest landed result in `Run`, applying only the current generation. Replace it on a newer result,
      and release it when its path leaves `Files`: drop the `Picture`, `forget` its renditions and drop them from the
      atlas (design D6). Verify: GPUI tests show that:
      - a displaced run that answers `Enhanced` is not held;
      - a newer result replaces the older one;
      - closing the enhanced image, and *Close all*, leave nothing held and forget its renditions;
      - closing another image keeps the held result;
      - a run landing after its image was closed is not held.

## 3. The canvas (`gui`)

- [x] 3.1 Teach `Showing` to follow `Source::Result` through `render_picture`. Give `Preview` a second `Showing` for
      the enhanced pane: it follows the held result when it belongs to the current image, and otherwise draws what
      the original pane draws. Label the pane `preview.pane.enhanced` only while it draws a result (design D5).
      Verify: GPUI tests in all three comparisons show that:
      - before a result, both panes draw the source and are labelled Original;
      - after one, the enhanced plate draws the result's rendition and is labelled Enhanced;
      - while a newer run is in flight the previous result stays drawn;
      - a stopped or failed run leaves it;
      - removing the last enhancement or moving to another image draws the source again.
- [x] 3.2 Draw the progress chip (design D4): 148×32px at top/right 16px, `rounded-lg`, the stacked shadows and bevel,
      `ui::Progress` at the indicator's fraction, and the label in 13px medium white. Verify: GPUI tests show that:
      - the chip is absent with nothing running;
      - it appears at 0% labelled Enhancing as soon as a run is asked for;
      - a running report labels it with the enhancement's short name and fills it to the chain fraction;
      - an install report reads *Downloading N%*;
      - it goes when the run settles, whether enhanced, failed or stopped;
      - its bounds are 148×32 at 16px from the canvas's top-right.
- [x] 3.3 Raise the notices (design D7): `errors.enhanceFailed` on `Failed` and `errors.faceDetectFailed` when
      `faces_failed`, using the `danger` tint and logging the reason; nothing on `Stopped` or a stale generation.
      Verify: GPUI tests show that a failed run raises exactly one error notice and keeps the pane, that a stopped run
      and a displaced run raise none, and that a face-detection failure raises its notice and still draws the result.

- [x] 3.4 Report the enlarged size in the navbar's dimensions block, as `gui_tauri`'s `NavbarDimensions` does: the
      list's upscale factor (`upscaleFactor`: the first upscale's scale, 1 for none or a non-positive one) gives the
      output, `round(w × scale) x round(h × scale)`. The trigger shows the output when the scale is above 1 and the
      file's size otherwise; the comparison's Output row always shows the output. The navbar redraws when the list
      changes. Found by 5.1: after a 4x upscale `gui` read 640 x 640 where `gui_tauri` read 2560 x 2560. Verify: unit
      tests of the factor and of the reported size (4x, a rounded 1.5x, none).

## 4. Strings (`gui`)

- [x] 4.1 Add `preview.progress.{downloading, denoise, faceRecovery, colorization, lightAdjustment, colorBalance,
      upscale, sharpen, enhancing}`, `errors.enhanceFailed` and `errors.faceDetectFailed` to all fourteen
      `crates/gui/locales/*.yml`. Copy them from `gui_tauri`'s catalogues, converting `{{x}}` to `%{x}`. Verify: a test
      in `i18n.rs`, modelled on slice 1's, shows that every key is present in every locale file (not reached through
      the `en` fallback) and that none keeps a `{{x}}` placeholder.

## 5. Verification

- [x] 5.1 Run `gui` and `gui_tauri` side by side on `fixtures/test.dat` in the same state, with Settings → Processor
      set to CPU and then to CoreML. Capture screenshots of both in these states:
      - the chip mid-run with an Upscale (2x Kyoto) in Side by Side;
      - the chip reading *Downloading N%* for a model not yet installed;
      - the landed result in Side by Side, Full and Split, with the *Enhanced* label;
      - the error notice, forced by a model deleted mid-run or the network cut during a fetch.

      Verify: chip placement, size, shadows, label and fill match. The result's sharpness and fit match. A face
      recovery on a photo with faces runs and restores them. Any difference is fixed or recorded.

      Recorded (macOS, Apple Silicon, the apps one after the other at 1280x720):
      - Matches: the chip's place, size, shadows, bevel, fill and labels (*Upscale*, *Downloading N%*); the result's fit
        and the *Enhanced* label in Side by Side, Full and Split on CPU, and in Side by Side on CoreML; a face
        recovery on `fixtures/test.dat` runs and lands.
      - Fixed: the navbar read 640 x 640 after a 4x upscale where `gui_tauri` reads 2560 x 2560 (task 3.4).
      - Left for slice 5: the row reads *Athens, HD* where `gui_tauri` reads *Athens, 2 Faces, HD*.
      - The failure notice was forced in both apps by replacing an unused model's `.onnx` with same-size garbage
        (*Protobuf parsing failed*): same text, place, text colour and border, and the pane is unchanged. The notice
        card itself differs slightly: Kit's circle icon, top-aligned, vs sonner's OctagonX, centred; text about 3.5%
        wider with a 23.5pt vs 20.5pt line pitch; the card about 2pt taller and its background slightly lighter. This
        is the shared `notify_failure` card every error notice uses, not this slice's, and is left for a change of its own.
      - `gui_tauri` with a missing model it had to fetch hung over 11 minutes with no report: a reference bug, not ported.

- [x] 5.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`.
      Verify: all three are clean, and the ignored real-model test from 1.1 passes when run with `--ignored` on this
      machine.
