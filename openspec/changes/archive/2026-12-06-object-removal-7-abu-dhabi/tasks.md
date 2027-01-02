## 1. ONNX export and validation

- [x] 1.1 Set up a `uv` environment in the session scratchpad with `torch`, `onnx`, `onnxsim`, `onnxruntime`,
      `onnxconverter-common`, `timm`, `easydict` and `requests`, and a fresh clone of `fenglinglwb/MAT`.
      Copy `~/Desktop/MAT_Places_512_FullData_G.pth`, `test.jpg` and `mask.png` into the scratchpad first, so later
      edits to the Desktop cannot change the reference.
      Load the generator with only the `noise_strength`/`noise_const` keys missing, and zero them (design D2).
      Compute `ws` from `z` (seed 240), and draw the two dropout masks once (seed 240, design D2).
      Save the PyTorch CPU FP32 reference through the D1 wrapper at 512×512: the Desktop photograph (`test.jpg`) and
      `mask.png`, through the family pipeline's crop, grow 8 and feather steps. This is the only reference photograph.

      Done when the reference is saved, two runs are bit-identical, and it is shown to the
      user beside a fresh random-dropout draw. The spike's `mat_cpu` cannot be replayed: it drew random dropout
      (design Context).
- [x] 1.2 Export `or_abudhabi_fp32.onnx` at opset 18 (design D1, D2):
      - fixed inputs `image [1,3,512,512]` and `mask [1,1,512,512]`, and output `output`;
      - MAT's conventions converted inside the graph;
      - `ws` and both dropout masks as constants, so there is no mapping network and no random op in the graph.

      Run `onnxsim`. Verify on onnxruntime CPU against the reference: max |Δ| ≤ 1e-3. Record the node count before
      and after `onnxsim`, the file size, and that the graph has no `Random*` op.
- [x] 1.3 Load the FP32 graph with the CoreML provider (MLProgram) and verbose logging, and read the partition count.
      Rewrite each declined operator in the export patch (design D5), checking each rewrite against the unpatched
      model at max |Δ| ≤ 1e-4, and repeat 1.2's parity check.
      Then check the compiled CoreML cache: `weights/weight.bin` should hold essentially all ~250 MB of weights, and
      `model.mil` should be a few MB at most.
      Done when there is exactly 1 partition and the weights are not inlined. Record the operators and the fixes.
- [x] 1.4 Build `or_abudhabi_fp16.onnx` (design D4):
      1. Run the FP32 graph on CPU over the reference with every intermediate exposed.
      2. Keep in FP32 (Cast in and out) every node whose output exceeds 16384 or that sums over more than 4096
         elements, and keep the I/O in FP32.
      3. Convert, and run `onnxsim`.

      Verify:
      - a CPU run with every tensor exposed has no non-finite or > 16384 FP16 intermediate;
      - the updated masks inside the graph match FP32 exactly;
      - the FP16 output is within D4's bound of FP32 (a masked mean ≤ 2/255) on CPU and on CoreML;
      - 1.3's partition and `weight.bin` checks pass.

      Record the nodes kept in FP32 and why.
- [x] 1.5 In a throwaway Rust program outside the workspace, depending on the workspace's own `ort` version, run
      FP32 and FP16 on the CPU and on CoreML. Use `ALL` and `CPUAndGPU` for both precisions, plus
      `CPUAndNeuralEngine` for FP16.
      Measure for each: session build time, median inference time over 5 runs after warm-up, and parity with the
      PyTorch references.
      Try at least two things to improve FP16 speed.
      Done when a table of every combination is recorded and the CoreML compute units for the profile are chosen
      (design D6).
- [x] 1.6 **Decision checkpoint.** Copy both graphs, the measurement table, and before/after images of the reference
      from the Rust runs to `~/Desktop`. **Stop** until the user approves.
      Then the **user** uploads `or_abudhabi_fp32.onnx` and `or_abudhabi_fp16.onnx` to `vegidio/open-photo-ai/models`.
      Done when both files are listed in that folder and their SHA-256 values match the local ones.

## 2. `opai`: the family pipeline and Abu Dhabi

- [x] 2.1 Promote the region pipeline to the family tier (design D3):
      - move `dubai/regions.rs` and `dubai/crop.rs` to `object_removal/`;
      - move `Removal`, `pipeline` and the constants to `object_removal/pipeline.rs`, with its fake-backend tests
        beside it;
      - make seam 2 call it for every variant.

      Dubai keeps its `profile` and `live.rs`. Pure refactor, no behaviour change. Verify that every moved test passes
      unchanged, that no file under `dubai/` is imported from outside it, and that Dubai's ignored live test still
      passes on CPU and CoreML.
- [x] 2.2 Add `ObjectRemovalVariant::AbuDhabi(FloatPrecision)` (design D6):
      - codename `abudhabi`, label "Abu Dhabi", artifact `or_abudhabi_<p>`, `MASK_PARAMETER`;
      - `ALL = [DUBAI, ABU_DHABI]`;
      - `ObjectRemoval::abu_dhabi(precision, &Mask)`;
      - `abudhabi/mod.rs` holding the profile chosen in 1.5, pinned by a test that names the measurement, plus the
        module note recording the checkpoint, the noise-free weights and the CC BY-NC 4.0 licence.

      Verify with unit tests covering the `models` delta's scenarios: artifact names, INT8 unexpressible, the display
      name "Abu Dhabi (FP32)", Dubai and Abu Dhabi over one mask being unequal with different tags, the catalogue
      order, the mask parameter, fifteen enhancement variants, every row building with a mask, and the
      family-completeness checks.
- [x] 2.3 Add `abudhabi/live.rs`, ignored by default like Dubai's. It installs `or_abudhabi_fp32`/`_fp16` and runs
      the Desktop photograph and mask from 1.1 (paths from environment variables), on the CPU and on CoreML. Check:
      - the output is within 1.5's parity of the PyTorch reference;
      - every pixel outside the margin is bit-identical;
      - two runs are identical.

      Also run Dubai and Abu Dhabi over the same photograph and mask, and check that both report the same region
      count and leave the same pixels untouched (the `object-removal` delta).
      Done when it passes on both providers.

## 3. `gui`: Abu Dhabi in Settings and the row

- [x] 3.1 Add `enhancements.objectRemoval.models.abudhabi` to all 14 locale files (`de`, `el`, `en`, `es`, `fr`, `hi`,
      `id`, `it`, `ja`, `nl`, `pt`, `ru`, `sv`, `zh`). Each describes MAT in the style of its Dubai sibling, written
      for that language.
      Update `i18n.rs`'s description count to 21. Update the Settings dialog tests to expect Dubai HD, Dubai SD,
      Abu Dhabi HD and Abu Dhabi SD, and add a test that saving Abu Dhabi SD writes `"abudhabi_fp16"`.
      Add a row test that a mask set under Abu Dhabi SD reads "Abu Dhabi, N% removed, SD".
      Verify with `cargo test -p gui`.
- [x] 3.2 Run the app and take screenshots of:
      - Settings → Enhancements → Object Removal's choice open, in English and one other language;
      - an image's Object Removal row after applying a mask under Abu Dhabi.

      Compare them with the "Open Photo AI" design artifact (`project/Main.dc.html`). Done when the four options and
      the row match the design's layout, and Abu Dhabi visibly removes the masked object.

## 4. Verification

- [x] 4.1 Run the Desktop photograph and mask through `Opai::process` with Abu Dhabi on CoreML, at FP32 and FP16.
      Record the end-to-end time against Dubai's, and save the results to `~/Desktop` for the user.
      Update the `object-removal` main spec's Purpose so that it names the family's models rather than Dubai alone.
      Done when the timings are recorded and the images are saved.
- [x] 4.2 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
      Done when all three are clean.
