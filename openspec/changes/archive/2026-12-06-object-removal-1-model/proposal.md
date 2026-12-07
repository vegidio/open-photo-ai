## Why

Object Removal (design screens 10a, 20a and 20b) lets the user mask objects by clicking them. The mask comes from SAM,
the model `react-canvas-ai` runs, published as **Los Angeles** in the `dt` family:
`dt_losangeles_encoder_int8.onnx` and `dt_losangeles_decoder_int8.onnx`. Those two files are Xenova's
`slimsam-77-uniform` export, and they break every rule a model in this project has to meet:

- They are **opset 13**, not 18.
- They are **INT8 only**, dynamically quantized (`DynamicQuantizeLinear`, `MatMulInteger`). There is no FP32 or FP16
  build.
- Their dimensions are dynamic, and the quantized operators are not ones CoreML runs, so the graph is expected to
  split into several partitions.

Before any code depends on a particular build, this slice re-exports the model under the project's rules. It then
measures the result against the INT8 files on CPU and CoreML, and the user chooses which build ships.

## What Changes

- **Re-export SlimSAM-77** from its PyTorch checkpoint as two graphs, an image encoder and a prompt-and-mask decoder.
  Both are opset 18, simplified with `onnx-simplifier`, and use fixed input shapes (one image at 1024x1024, one
  point per prompt). They keep the **same input and output names** as the INT8 files, so slice 2's engine runs
  either build unchanged.
- **Build FP32 and FP16 of each.** In the FP16 builds the input and output nodes stay FP32, and so does every node
  the project's FP16 rule singles out: an output larger than 16384, or a reduction over more than 4096 elements.
- **Validate each graph:**
  - It runs as a single CoreML partition.
  - The CoreML compiled cache stores its weights in `weight.bin` and does not inline them into `model.mil`.
  - Its FP16 intermediates are finite and within 16384.
  - Its output matches the PyTorch reference.
- **Compare INT8, FP32 and FP16 on CPU and CoreML** from Rust (`ort`), using the preprocessing and best-mask
  selection `react-canvas-ai` uses, on `fixtures/test.dat`. The comparison measures:
  - session build time;
  - encoder time;
  - decoder time per click;
  - mask agreement (IoU) with the PyTorch FP32 masks;
  - file size.
- **Decision checkpoint.** Copy the re-exported models to `~/Desktop` with the results, and **stop** until the user
  picks a build.
- **Then, according to the choice:**
  - **Re-exported builds:** publish them to the project's Hugging Face `models` folder.
  - **INT8 files:** record why they are the exception to the model rules, for slice 2 to build on.

Nothing in the application changes. No crate gains code, no spec changes, and the change sets `skip_specs: true`.

## Capabilities

### New Capabilities

None. The model is registered in `opai`, and its behaviour specified, in slice 2 (`object-removal-2-engine`).

### Modified Capabilities

None.

## Impact

- **Crates:** none of `opai`, `gui` or `cli` changes in this slice. The comparison harness is a throwaway Rust program
  outside the workspace that depends on the workspace's own `ort` version, so it measures what the app would run.
- **`rust-sak`:** nothing is needed. `rust-sak::ai` installs and opens models, but exporting, converting and
  benchmarking ONNX graphs are not infrastructure it covers, nor should cover.
- **External:** Hugging Face `vegidio/open-photo-ai`, `models/`. Up to four new files are uploaded, and only after the
  user's decision and explicit go-ahead. The plan left the INT8 files in place, but the user removed them when
  uploading the re-exported builds, so `models/` now holds only the four FP32 and FP16 files.
- **Tooling, local and not committed:** Python via `uv` with `torch`, `transformers`, `onnx`, `onnxsim`,
  `onnxruntime` and `onnxconverter-common`.
- **Task estimate:** 12. The whole feature is about 50 tasks, so it is the first of four slices (see design.md).
