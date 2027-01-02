## 1. The framing value and its composition (`gui`)

- [x] 1.1 Add the `image` and `crypto` features to `crates/gui`'s existing `rust-sak` entry, keeping tag 26.12.0
      (design D8). Verify: `cargo build -p gui` succeeds, and `cargo tree -p gui -d` shows no second `rust-sak` or
      `image` in the lock.
- [x] 1.2 Add `images/crop.rs` (design D2):
      - `Crop`, with private fields, `Crop::new` (refuses a rectangle with no area), `width`, `height` and `scaled`;
      - `frame`, `cropped` and `pub(crate) identity_of`.

      Re-derive these from `gui_tauri/src/images/crop.rs` without its serde `Wire` and URL parsing. Verify: unit tests
      show that:
      - a rectangle with no area is refused;
      - cutting before flipping gives the same pixels as flipping first;
      - a turn exposes transparent corners and promotes to an alpha colour type, and no turn keeps the colour type;
      - a rectangle past an edge is clamped, keeping at least one pixel;
      - a framing that changes nothing answers the source identity;
      - two framings give two identities, and the same framing twice gives one;
      - `scaled` keeps a legal crop;
      - a 16-bit picture keeps its depth.

## 2. Each image's framing (`gui`)

- [x] 2.1 Add the global `Framings` entity (design D3), with:
      - `set(&files, path, Option<Crop>)`, which normalises a framing that changes nothing to `None` and refuses a
        path that is not open;
      - `get`;
      - pruning from `Files`;
      - the `framed_identity` and `framed_dimensions` helpers.

      Install it in `images::init` and in the test setup. Verify: GPUI tests show that:
      - setting a framing that covers the whole photograph unturned and unmirrored records none;
      - closing an image drops its framing and keeps the others';
      - *Close all* drops every framing;
      - setting a framing for a closed path is refused;
      - an equal framing set twice notifies once;
      - `framed_identity` equals `cropped(...).identity()` for the same source and crop.

## 3. Drawing the framed photograph (`gui`)

- [x] 3.1 Add `crop: Option<Crop>` to `Rendition`. In `Pipeline::render_blocking`:
      1. reduce the whole photograph by `bound / framing's longest edge` (capped at 1);
      2. frame the reduced copy with `crop.scaled(factor)`;
      3. bound the result again.

      The file-identity check stays as it is (design D4). The drawer's strip keeps `crop: None`. Verify: pipeline
      unit tests show that:
      - a framed rendition is the framing's shape, with its longest edge at most the bound;
      - framed and unframed renditions of one file are cached separately;
      - a bounded framed rendition matches the unbounded one downscaled, within a small tolerance;
      - an unframed rendition is byte-identical to today's.
- [x] 3.2 Make `Showing` follow `Framings`: it asks with the image's crop and fits at `framed_dimensions`, so the
      canvas, the compare view's original and the miniature follow the framing. The Select faces dialog asks for its
      picture with the crop (design D5). Verify: GPUI tests with the scripted backend show that:
      - setting a framing makes the canvas and the miniature ask for a rendition carrying it, and lay out at the
        framing's proportions;
      - the strip still asks with no crop;
      - clearing the framing returns to the unframed rendition.
- [x] 3.3 Reset the image's view to fitted when its framing changes (design D5). Verify: a GPUI test zooms and pans an
      image, sets a framing, and finds `Views::get(path) == View::FITTED`. A framing set on another image leaves this
      image's view untouched.
- [x] 3.4 Report the framing in the navbar (design D5):
      - the block shows `framed_dimensions` (times the list's scale when it enlarges);
      - the hover shows the file's, the framing's (only when one is set) and the output's sizes;
      - remove the "arrives with Crop" placeholder.

      Verify: unit tests of `reported_dimensions` and GPUI tests show that:
      - a framed image reports the framing's size;
      - a framed and upscaled image reports framing × scale;
      - the hover lists three sizes when framed and two when not.

## 4. Runs, detections and analyses see the framing (`gui`)

- [x] 4.1 Replace `load_verified` with `load_framed(pipeline, path, identity, crop)`, which decodes, checks the file's
      identity, then `cropped`s on the same blocking thread. Add `crop` to `RunRequest`, `SuggestRequest` and
      `Backend::detect`, and to the scripted double's records (design D6). Verify: backend unit tests show that a
      framed load answers the framing's dimensions and identity, and an unframed load answers the file's own.
- [x] 4.2 Add `crop` to `Wanted` and `Held` in `enhancements/run.rs`, filled from `Framings`. A held result from
      another framing is let go (design D6). Verify: GPUI tests with the scripted backend show that:
      - setting a framing starts exactly one run, whose request carries the crop;
      - the image's list is unchanged;
      - the previous result is released through `Backend::forget`;
      - an answer landing for the previous framing is not held;
      - setting the same framing again starts no run;
      - a framing set on an image that is not current starts no run.
- [x] 4.3 Key `Faces` on the framed identity (design D6):
      - `record`, `begin_detecting`, `end_detecting` and the picker's `detect` use `framed_identity`, and `detect`
        sends the crop;
      - a framing change drops `found` for that path and keeps its `choice`.

      Verify: GPUI tests show that:
      - a framing change discards the found faces;
      - a late record for the previous framing is refused;
      - the choice survives the framing change;
      - with a face recovery in the list, the re-run's detection records faces at the new framing;
      - with the picker open, a framing change asks for one detection carrying the crop.
- [x] 4.4 Make Autopilot follow the framing (design D6):
      - the analysis request carries the crop;
      - a framing change for a path with an analysis in flight cancels it and asks again with the new crop;
      - `record_faces` uses the framed identity.

      Verify: GPUI tests show that:
      - a framing change mid-analysis cancels the first analysis and starts a second with the crop, and only the
        second's suggestions are applied;
      - a framing change on an image that already has a list starts no analysis.
- [x] 4.5 Check the order of effects for one framing change (design D7). Verify: a GPUI test sets a framing on the
      current image (with a face recovery in its list and an analysis in flight) and counts backend calls:
      - one analysis cancelled and one re-asked;
      - one run with the crop;
      - no detection asked for at the previous framing;
      - the view fitted.

## 5. Native check and housekeeping

- [x] 5.1 Add `#[ignore]` native tests on `fixtures/test.dat` (they need the models on disk):
      - a framed run (a 12° turn plus a cut, through a single fast enhancement) lands at the framing's dimensions;
      - running it a second time is served from `opai`'s run store;
      - a framed detection reports faces in framed coordinates;
      - each runs on CPU and on CoreML.

      Verify: `cargo test -p gui -- --ignored framed` passes on macOS.
- [x] 5.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace`. Verify: all three are clean, and an unframed run of the existing `gui` test suite
      passes unchanged.
