## 1. ONNX export and validation

- [x] 1.1 Set up a `uv` environment in the session scratchpad with `torch` 2.7, `pytorch_lightning` (to unpickle),
      `omegaconf`, `onnx`, `onnxsim`, `onnxruntime` and `onnxconverter-common`, and a fresh clone of `advimman/lama`.
      Copy `~/Desktop/lama.ckpt`, `image.jpg` and `mask.png` into the scratchpad first, so later edits to the
      Desktop cannot change the reference.
      Build the generator from the checkpoint's `hyper_parameters` (design Context). Save two PyTorch FP32
      references at 512×512:
      - `fixtures/test.dat` with a fixed synthetic mask (a centred rectangle);
      - the Desktop photograph's region, through the spike's crop, grow 8 and feather steps (design D5).

      Done when both references are saved and the Desktop one matches the spike's `e2e` output to within 1/255.
- [x] 1.2 Monkeypatch every `FourierUnit`'s `rfftn`/`irfftn` with constant DFT matmuls (design D2). Check the
      patched model against the unpatched one: max |Δ| ≤ 1e-4.
      Then export `or_dubai_fp32.onnx` at opset 18, with the fixed inputs `image [1,3,512,512]` and
      `mask [1,1,512,512]`, masking and concatenation inside the graph (D1), and run `onnxsim`.
      Verify with onnxruntime on CPU against both references: max |Δ| ≤ 1e-3. Record the node count before and after
      `onnxsim` and the file size.
- [x] 1.3 Load the FP32 graph with the CoreML provider (MLProgram) and verbose logging, and read the partition count.
      Where it is more than 1, rewrite the declined operator and repeat 1.2's parity check.
      Then check the compiled CoreML cache: `weights/weight.bin` should hold essentially all ~204 MB of weights, and
      `model.mil` should be a few MB at most.
      Done when there is exactly 1 partition and the weights are not inlined. Record the operators and the fixes.
- [x] 1.4 Build `or_dubai_fp16.onnx` (design D3):
      1. Run the FP32 graph on CPU over both references with every intermediate exposed.
      2. Keep in FP32 every node whose output exceeds 16384 or that sums over more than 4096 elements, with its I/O
         in FP32.
      3. Convert, and run `onnxsim`.

      Verify:
      - a CPU run with every tensor exposed has no non-finite or > 16384 FP16 intermediate;
      - the FP16 output is within a mean |Δ| of 2/255 of FP32 over the masked area, on CPU and on CoreML;
      - 1.3's partition and `weight.bin` checks pass.

      Record the nodes kept in FP32 and why.
- [x] 1.5 In a throwaway Rust program outside the workspace, depending on the workspace's own `ort` version, run
      FP32 and FP16 on the CPU and on CoreML. Use `ALL` and `CPUAndGPU` for both precisions, plus
      `CPUAndNeuralEngine` for FP16.
      Measure for each: session build time, median inference time over 5 runs after warm-up, and parity with the
      PyTorch references.
      Try at least two things to improve FP16 speed, for example compute units or keeping fewer nodes in FP32 where
      the overflow check still passes.
      Done when a table of every combination is recorded and the CoreML compute units for the profile are chosen
      (design D7).
- [x] 1.6 **Decision checkpoint.** Copy both graphs and the measurement table to `~/Desktop`, with before/after images
      of both references from the Rust runs. **Stop** until the user approves.
      Then upload `or_dubai_fp32.onnx` and `or_dubai_fp16.onnx` to the project's Hugging Face `models` folder and
      record their SHA-256 values. Done when the published files' hashes match the local ones.

## 2. `opai`: Object Removal

- [x] 2.1 Add `imaging::filter` (design D6):
      - a separable Gaussian blur over a width×height `f32` plane, generalised from Face Recovery's square one;
      - a separable square max filter (dilation) over a `u8` plane.

      Switch Face Recovery to the Gaussian blur and delete its local copy. Verify with unit tests: the blur matches
      the old one bit-for-bit on Face Recovery's 512² plane; the dilation equals a naive square max filter on random
      planes and at the edges. Face Recovery's existing tests must pass unchanged, except those that test the blur
      itself (its kernel and its split pass), which move to `imaging::filter` with the code they cover.
- [x] 2.2 Add `Family::ObjectRemoval` (prefix `or`, "Object Removal", serde `object_removal`), placed right after
      Detection in `Family::ALL`, so `APPLY_ORDER` begins with it (design D7).
      Add `ObjectRemovalVariant::Dubai(FloatPrecision)`: codename `dubai`, one artifact `or_dubai_<p>`, display
      "Dubai (FP16)", and the CoreML profile chosen in 1.5, pinned by a test that names the measurement.
      Verify with unit tests for artifact names, INT8 unexpressible, the display name, `APPLY_ORDER[0]`, and the
      family-completeness checks.
- [x] 2.3 Add `ObjectRemoval` and `RemovalMask` (design D4):
      - a run-length encoding of the pixels covered at ≥ 128, with its XXH3 digest via
        `rust_sak::crypto::xxh3_bytes`, behind an `Arc`;
      - `Eq`/`Hash` by size and digest, falling back to the runs only on a digest match;
      - the tag `or-dubai-<p>-m<digest>-<w>x<h>`;
      - serde as `{width, height, runs}`, refusing runs that do not sum to width·height;
      - `Operation::ObjectRemoval`.

      Verify with the `models` spec scenarios as unit tests: sub-128 coverage is equal; one pixel more is unequal with
      a different tag; an empty mask is accepted; a 3072×4096 serde round trip; a corrupt form is refused; the carrier
      reports the same answers as the family type; no tag is spelled like an artifact.
- [x] 2.4 Add `ParameterKind::Mask` (`"mask"`) and an optional mask on `ParameterValues` (design D8). Building Dubai
      without a mask refuses with `BuildError::MissingParameter { name: "mask" }`; with one, it produces
      `Subject::Enhancement(Operation::ObjectRemoval(..))`.
      Make Autopilot never suggest Object Removal, and let a narrowed set containing it match nothing.
      Verify with the catalogue scenarios (nine families, fourteen enhancement variants, Dubai reports a mask, every
      row builds with a mask supplied), and the `autopilot` delta's two scenarios as tests.
- [x] 2.5 Implement region planning in `object_removal/dubai/regions.rs` (design D5 step 2): 8-connected components
      of covered pixels, context boxes (grown bounding box, ×2 on the longer side, ≥ 512, clamped), merged until
      stable, in reading order.
      Verify with unit tests: two far-apart squares give two regions; two neighbours give one; a chain of three that
      merges only transitively gives one; a mask touching the photograph's edge is clamped; a 4096² mask plans in
      under 200 ms in release.
- [x] 2.6 Implement the Dubai `ImagePipeline` (design D5 steps 1 and 3–7):
      - validation (an empty mask returns the picture at the requested depth with no session; a size mismatch is
        refused naming both sizes);
      - fitting to 512 with reflect padding;
      - growth of `round(8·crop_longer/512)` px, and the "any covered" mask downscale;
      - one inference;
      - Catmull-Rom back to the crop;
      - the `max(binary, gauss(grown, g/3))` composite at depth `T`;
      - progress per region, and cancellation before each pass.

      Verify with tests on a fake backend: pixels outside the grown and feathered margin are bit-identical, at 8 and
      16 bits; alpha is 1 on every covered pixel; growth scales with the crop; a 300×200 photograph works; progress
      is reported once per region; cancelling after region 1 stops before region 2's pass and fails as cancelled.
- [x] 2.7 Make `gui` and `cli` compile with the new family and change nothing visible (design D9):
      - Settings' default-model rows and Autopilot's family lists skip Object Removal as they skip Detection;
      - exhaustive matches gain an arm.

      Verify that `cargo build --workspace` passes, and that `gui`'s Settings and Autopilot tests pass with the
      filtered order.

## 3. Verification

- [x] 3.1 Add an `opai` integration test (ignored by default, like the other model tests) that installs
      `or_dubai_fp32`/`_fp16` and runs `fixtures/test.dat` with the synthetic mask from 1.1, on the CPU and on CoreML.
      Check that the output is within 1.5's parity of the PyTorch reference, and that every pixel outside the margin
      is bit-identical.
      Also run the Desktop photograph and mask through `Opai::process` on CoreML. Record the end-to-end time against
      the spike's 354 ms, and save the result to `~/Desktop` for the user to see.
      Done when both pass and the timing is recorded.
- [x] 3.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
      Done when all three are clean.
