## 1. Vocabulary

- [x] 1.1 Read the published `dt_losangeles_decoder_fp32` and `_fp16` graphs' input and output names, dtypes and
      shapes, and the encoder's, from the installed files or the Hugging Face copies, with `onnx` in a scratch `uv`
      env. Record them in this task's completion note, the `input_labels` dtype especially (design Context, Risks).
      Done when the note lists all four graphs' I/O and the runner in 3.1 has a fact to build from.
      > Done. Read from slice 1's local copies, whose SHA-256 values equal the live Hugging Face listing's LFS oids
      > (encoder FP32 `57f35937…`, FP16 `ad30a080…`; decoder FP32 `e5d79bd5…`, FP16 `ee7f99da…`). All four are opset 18,
      > and FP32 and FP16 declare identical I/O (the FP16 edges are FP32):
      > - encoder: in `pixel_values` FLOAT `[1,3,1024,1024]`; out `image_embeddings` FLOAT `[1,256,64,64]`,
      >   `image_positional_embeddings` FLOAT `[1,256,64,64]`.
      > - decoder: in `input_points` FLOAT `[1,1,1,2]`, **`input_labels` INT64 `[1,1,1]`**, `image_embeddings` FLOAT
      >   `[1,256,64,64]`, `image_positional_embeddings` FLOAT `[1,256,64,64]`; out `iou_scores` FLOAT `[1,1,3]`,
      >   `pred_masks` FLOAT `[1,1,3,256,256]`.
      > So the label is **int64, not float** as design Context supposed. The 3.1 runner reads each input's element type
      > from the session and builds the tensor in it, so it never relies on either assumption.
- [x] 1.2 Add `DetectionVariant::LosAngeles(FloatPrecision)` and its row (`losangeles`, "Los Angeles") to
      `detection::ALL`. Cover:
      - `from_codename`;
      - precision;
      - the two suffixed artifacts `dt_losangeles_{encoder,decoder}_<p>`, encoder first (design D3);
      - the CoreML profile on its defaults, with a test asserting it never names `CPUAndNeuralEngine`;
      - display name `Los Angeles (FP16)`.

      Verify with unit tests for the artifact names, the INT8 refusal and the profile.
- [x] 1.3 Make `Detection` generic over its output (design D1). `Detection<Faces>` and `Detection<Silhouette>` hold
      the variant, plus the point for the second.
      - Constructors: `newyork`, `for_face_recovery`, and `losangeles(p, point)`, whose cache tag carries the point at
        hundredths.
      - `Detection::new` becomes `pub(crate)`.
      - `Analysis` gains a `Selection` arm and `From` impls, keeps its `Detection` arm's serde shape, and stops
        implementing `DataModel`.
      - Update every call site in `opai`, `gui` and `cli`.

      Verify that `cargo build --workspace` passes, and that the `models` tests for equality, tags, serde round trips
      (both arms) and "a published Detection serialization still deserializes" pass.
- [x] 1.4 Add `ParameterKind::Point` and an optional point on `ParameterValues` (design D2). Building Los Angeles
      without a point refuses with `BuildError::MissingParameter { name: "point" }`; with one it produces
      `Subject::Analysis(Analysis::Selection(..))`. Update the catalogue's "every row builds" and completeness tests to
      supply a point. Verify with the catalogue and build tests, and check that `gui`'s settings tests still exclude
      detection.

## 2. Mask and silhouette

- [x] 2.1 Add `image/mask.rs` with the public `Mask` (design D4, `object-selection` spec):
      - 8-bit coverage at the photograph's size;
      - `new`, `width`/`height`, `is_empty` (any pixel ≥ 128), `clear`, and coverage as a `Luma8` picture;
      - `to_binary()`: 255 where ≥ 128, otherwise 0.

      Verify with unit tests for 127/128, a binary-only output, and a PNG write-and-read round trip through the
      crate's existing image writer that is lossless.
- [x] 2.2 Port the post-processing into `losangeles/postprocess.rs` and `silhouette.rs` (design D5):
      - best-mask pick, and the crop to `round(256·resized/1024)`;
      - the ramp `ceil(127 + 16·logit)`, clamped, with the low-resolution bounds;
      - `Silhouette` with `score`, `is_empty`, `bounds`, `render(w, h)` (bilinear, then rim sharpening about 127.5
        inside the grown box), and `add_to` / `subtract_from` a `Mask`.

      Constants are named after the reference's. Verify with pure tests: every positive logit gives ≥ 128 and every
      non-positive one ≤ 127; sharpening moves no pixel across 127.5; adding then subtracting clears what was covered;
      and the bounds contain every covered rendered pixel.
- [x] 2.3 Port the preprocessing into `losangeles/preprocess.rs`:
      - the longer side resized to 1024 with Triangle;
      - ImageNet normalisation into a zeroed 1024² CHW buffer;
      - point mapping, with out-of-bounds detected.

      Verify with tests: a 2:1 image fills the top 1024×512 and zero elsewhere; the centre of a 4000×3000 image maps
      to (512, 384); one pixel's channels equal the hand-computed normalisation.

## 3. Engine

- [x] 3.1 Add a multi-input, named-output runner to `pipeline/session.rs`. It extracts every output before writing
      any, as `run_named_outputs` does, and builds each input in the dtype the graph declares (task 1.1). Verify with a
      unit test over the fake session, or a tiny generated graph if the fake cannot express several inputs.
- [x] 3.2 Add `pipeline/retained.rs` (design D6):
      - a keyed, type-erased store with one flight per key;
      - a failed or cancelled computation discarded; a cancelled waiter returning `Cancelled` while the computation
        is kept;
      - at most 4 entries, least recently used first, and a 15-minute idle expiry.

      Own it beside `Sessions`, reach it from `Backend`, and have `release_sessions` and the idle sweep clear it. Add
      `&Retained` to `DataPipeline::run`, which New York ignores. Verify with unit tests for one computation under two
      concurrent callers, recompute after a failure, the waiter cancellation, LRU eviction, and clearing on release.
- [x] 3.3 Write the Los Angeles `DataPipeline` (design D5):
      - sessions for the encoder, then the decoder;
      - the encoding through the store, keyed on identity, encoder artifact and built-on provider;
      - an out-of-bounds point returns empty without the decoder;
      - cancellation checked before the decoder;
      - a `prepare` hook that fills the store.

      Implement `sealed::DataModel` for both `Detection` instantiations. `Detection<Silhouette>` declares
      `kept() == false`, and `execute` treats that as `cache: false` (design D7). Make `Opai::execute` generic:
      `<O: DataOperation> -> Executed<O::Output>`. Verify with fake-backend tests: ten points give one encoder and ten
      decoder runs; nothing is written to the store with cache on; a cancel while encoding skips the decoder;
      `execute(&Detection::newyork(..))` still returns `Faces`. Rewrite the `execute` and `DataOperation` doctests,
      and check the `compile_fail` one still fails.
- [x] 3.4 Add `Opai::prepare(&Picture, DetectionVariant, Option<ExecuteOptions>) -> Result<ProviderReport, _>` with
      its driver in `inference/prepare.rs` (design D8). It acquires through `inference::acquire` with progress and
      cancellation, then calls the `prepare` hook; the default hook does nothing, and Los Angeles encodes. Verify with
      fake-backend tests:
      - progress reaches its maximum, with the install at the head;
      - a click after `prepare` installs and encodes nothing;
      - a cancelled `prepare` keeps no encoding;
      - New York's `prepare` opens its session.

## 4. Validation and wrap-up

- [x] 4.1 Add live tests, ignored by default like `inference/live.rs` (design D10). Run Los Angeles FP32 and FP16 on
      CPU and CoreML on `fixtures/test.dat` at slice 1's 9 grid points, against FP32 on CPU. Assert:
      - IoU ≥ 0.98 for FP32 CoreML and FP16 CPU, and ≥ 0.80 for FP16 CoreML (slice 1's accepted exception, stated in
        the test);
      - one encoder run per photograph;
      - one CoreML partition per graph.

      Run them, record the per-point IoUs and the encoder and click medians in this task's completion note, and
      compare them with slice 1's figures.
      > Done. `models/detection/losangeles/live.rs`, ignored by default. Run on macOS arm64 against `fixtures/test.dat`
      > (640x640), ORT 1.30.0, `test` profile; end to end through `prepare`/`execute`. Per-point IoU against FP32 CPU:
      > - FP32 CPU: encode 574 ms, click 18.7 ms (the reference).
      > - FP16 CPU: encode 727 ms, click 22.1 ms; IoU 1.000, 0.995, 0.999, 0.999, 1.000, 1.000, 0.999, 0.988, 0.999.
      > - FP32 CoreML: encode 102 ms, click 3.99 ms; IoU 1.000 at all 9.
      > - FP16 CoreML: encode 90 ms, click 3.68 ms; IoU 0.997, 0.985, 0.999, 0.996, 1.000, 0.997, 0.997, 0.915, 0.999.
      > Every point non-empty; one encode for the 9 points on each build and provider (counted in the store); all four
      > graphs are 1 CoreML partition (verbose log). Against slice 1's graph-only CoreML medians (FP32 76 / 4.10 ms,
      > FP16 65 / 3.27 ms) the clicks agree, and the encodes add about 25 ms of resize and normalisation. FP16 CoreML's
      > minimum (0.915, point 7) is above slice 1's 0.818 at the same near-tied point.
- [x] 4.2 Document the new surface in `lib.rs`:
      - a "Selecting an object" section with a `no_run` example: prepare, execute at a point, add to a `Mask`, export;
      - the re-exports `Silhouette` and `Mask`;
      - the updated `execute` docs, including that a selection is never stored.

      Verify with `cargo doc -p opai --no-deps` without warnings and `cargo test --doc -p opai`.
- [x] 4.3 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace`, and fix anything they report. Done when all three pass. Record any live test left
      ignored, with its reason.
      > Done. All three pass: fmt clean; clippy clean with `-D warnings` across all targets; `cargo test --workspace`
      > green (opai 1643 unit + 26 public API + 15 doctests, gui 1124, cli 206, perf 128, imaging 82). The new live
      > test (`losangeles::live`) stays `#[ignore]`d like the others, because it downloads the ONNX Runtime and the
      > four graphs; it was run by hand for 4.1 and passed. `cargo doc -p opai --no-deps` reports 4 warnings, all
      > in `export/write.rs`, which this change does not touch; none come from this change.
