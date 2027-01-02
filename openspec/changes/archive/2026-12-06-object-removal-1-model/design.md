## Context

See proposal.md (Why). Facts this design rests on:

- **What the published INT8 pair is.** It is the Xenova export of the Hugging Face Transformers `SamModel` for
  SlimSAM-77-uniform: a SAM ViT image encoder pruned to 77% fewer parameters, with SAM's own prompt encoder and mask
  decoder. Both graphs are opset 13, 8-bit and dynamically quantized:
  - `dt_losangeles_encoder_int8.onnx` (8.9 MB): `pixel_values [B,3,1024,1024]` in, and `image_embeddings` and
    `image_positional_embeddings` out, each `[B,256,64,64]`.
  - `dt_losangeles_decoder_int8.onnx` (4.9 MB): `input_points [B,P,N,2]` float, `input_labels [B,P,N]` int64 and
    both embeddings in, and `iou_scores [B,P,3]` and `pred_masks [B,P,3,256,256]` out.
- **How `react-canvas-ai` drives it** (cloned at `../react-canvas-ai`, `packages/react-canvas-ai/src/internal/sam/`):
  - **Preprocessing:** the longest side is resized to 1024 and the image is padded at the bottom and right to
    1024x1024. Pixels are normalised with the ImageNet mean and std, and the padding is left at 0 after
    normalisation.
  - **The click:** one positive point (label 1), mapped into the resized frame.
  - **The result:** the best of the 3 masks by `iou_scores`. Logits above 0 count as object. The 256x256 output is
    cropped to the unpadded region and then upscaled.
  - **Runs:** the encoder runs once per image, and the decoder once per click or hover.
- **How the app runs ONNX.** `ort =2.0.0-rc.15` through `rust-sak`'s `ai` feature, with `load-dynamic` against ONNX
  Runtime 1.30.0, the runtime the app downloads into its own folder. The providers are CPU and CoreML on macOS.

## Goals / Non-Goals

**Goals:**

- FP32 and FP16 builds of both graphs that meet every rule in `CLAUDE.md`'s "Creating a new enhancement".
- A like-for-like comparison of INT8, FP32 and FP16, run from Rust on both providers, that the user can choose from.

**Non-Goals:**

- Registering Los Angeles in `opai`: its variant, catalogue row, session path and public API belong to slice 2.
- Any GUI work.
- Removing the INT8 files from Hugging Face. (The user removed them anyway when uploading the re-exported builds;
  see Decision.)
- Exporting any SAM other than SlimSAM-77. The model is fixed by `react-canvas-ai` parity.

## Decisions

### D1. Export from the original checkpoint, not by converting the INT8 graph

The source is the PyTorch weights `Zigeng/SlimSAM-uniform-77` in Transformers format, which is what Xenova exported.
Dequantizing the INT8 graph would bake its quantization error into the "FP32" build, and the comparison would then
measure nothing.

### D2. Keep the INT8 pair's split and its tensor names

There are two graphs: the vision encoder, and the prompt encoder with the mask decoder. Their input and output
**names** are the INT8 files' names.

- **Why the split:** it is SAM's natural cut, since one encode per image serves many clicks. It is also the cut
  `react-canvas-ai` and the INT8 files already use.
- **Why the same names:** slice 2's engine then runs whichever build the user picks without a branch.
- **Alternative rejected:** one fused graph. It would re-encode the image on every click.

### D3. Fixed shapes

| Graph | Input | Fixed shape |
|---|---|---|
| Encoder | `pixel_values` | `[1,3,1024,1024]` |
| Decoder | `input_points` | `[1,1,1,2]` |
| Decoder | `input_labels` | `[1,1,1]` |
| Decoder | embeddings | `[1,256,64,64]` |

- SAM's encoder input is 1024x1024 by construction, because the reference letterboxes every image into it. A fixed
  shape therefore costs no quality and needs no tiling.
- The decoder takes exactly what the reference feeds it: one image and one positive point.
- **Trade-off:** a later feature that sends several points (for example a box prompt, or positive and negative
  clicks together) needs a re-export. Nothing in the Object Removal design asks for one.

### D4. The export pipeline

1. `torch.onnx.export` at opset 18 (the TorchScript exporter, `dynamo=False`, because Transformers' SAM is not
   dynamo-clean).
2. `onnxsim` on the result.
3. Parity check against PyTorch on `fixtures/test.dat`:
   - **Encoder:** compare the embeddings.
   - **Decoder:** compare the IoU scores and masks over a fixed grid of 9 click points.

### D5. Partitions before anything is timed

Each FP32 graph is loaded with CoreML (MLProgram) and verbose logging, and the partition count is read from the log.
More than one partition is fixed in the graph before going on, by rewriting the export around the unsupported
pattern; it is not accepted. The likely suspects in SAM are:

- the mask decoder's two-way transformer reshapes;
- the prompt encoder's random-Fourier positional `sin`/`cos`;
- the `pred_masks` upscaling.

Each one found and fixed is recorded in tasks.md.

### D6. FP16 builds follow the project rule

The sequence for each graph:

1. Run the FP32 graph on CPU with every intermediate exposed, on `fixtures/test.dat` (and the 9 points for the
   decoder).
2. Mark as FP32-kept, with Casts in and out:
   - every node whose output magnitude exceeds 16384;
   - every reduction or contraction over more than 4096 elements (`ReduceSum`, `ReduceMean`, `GlobalAveragePool`,
     `MatMul`).
3. Convert the rest with `onnxconverter-common`, with the input and output nodes kept FP32.
4. Re-run the FP16 graph on CPU with everything exposed, and assert that no intermediate is non-finite or above 16384.

SAM's softmax-attention `MatMul`s over 4096 tokens (64x64) are expected to stay FP32 in the encoder. That cuts into
FP16's gain, which is part of what the comparison shows.

### D7. The comparison runs in Rust, outside the workspace

A scratch cargo binary under the session scratchpad, depending on `ort =2.0.0-rc.15` with `load-dynamic` and pointed
at the same `libonnxruntime` 1.30.0 the app installs. It ports `react-canvas-ai`'s preprocessing, its
point-to-input-space mapping and its best-mask pick.

**What it measures, for each build (INT8, FP32, FP16) on each provider (CPU, CoreML):**

| Measure | How |
|---|---|
| Session build | Cold time per graph, and warm time with the CoreML cache present |
| Encoder | Median of 5 runs |
| Decoder | Median and p95 of 50 runs |
| Mask quality | IoU with the PyTorch FP32 mask at each of the 9 points, thresholded at logit 0 |
| Size | File size |

FP16 on CoreML is also tried at `CPUAndGPU` and at `ALL` compute units, as the rules ask.

- **Why outside the workspace:** the model is not registered in `opai` until slice 2, and a harness in the workspace
  would mean adding a crate for a one-off decision.
- **Why Rust and not Python:** the rules require the final ONNX checks in Rust, and Rust with this `ort` and this
  runtime is the exact stack the app ships.

### D8. The decision is a hard stop

Task 4.1 copies the four re-exported files and a `RESULTS.md` to `~/Desktop` and ends the session's work. Task 4.2
runs only after the user answers, and has two branches:

- **Re-exported builds:** upload `dt_losangeles_{encoder,decoder}_{fp32,fp16}.onnx` to
  `vegidio/open-photo-ai/models` after an explicit go-ahead, and verify that the live listing publishes their hashes.
- **INT8 files:** record in this design the exception, why it was chosen and the measured partition count, so that
  slice 2 builds on it knowingly.

### D9. File naming

The pattern is `dt_losangeles_<role>_<precision>.onnx`, the INT8 files' own pattern with only the precision
changed, so the catalogue in slice 2 can treat the role as part of the artifact name, as Osaka does.

### D10. What runs where

| Crate | This slice |
|---|---|
| `opai` | Nothing |
| `gui` | Nothing |
| `cli` | Nothing |

- **`rust-sak`:** not used by the throwaway harness beyond the runtime library it loads. Nothing in it needs
  extending.
- **New crates:** none in the workspace. The harness uses `ort` and `image`, which are the same crates already in the
  dependency tree.

## Risks / Trade-offs

- **[Risk] CoreML still splits SAM into several partitions after reasonable rewrites.**
  → Stop and report the operator and the count with the comparison, rather than ship a split graph. The user's
  decision then accounts for it.
- **[Risk] FP16 keeps so much in FP32 that it is no faster than FP32.**
  → The rules require the FP16 build regardless. The comparison reports it honestly, after the compute-unit variants
  have been tried.
- **[Risk] The checkpoint on Hugging Face differs from what Xenova exported.**
  → The parity task compares the PyTorch masks with the INT8 masks too. Disagreement well beyond quantization noise
  (IoU below about 0.9 at most points) means the wrong checkpoint, and that is checked before going on.
- **[Trade-off] The harness and the export scripts are not committed.**
  → They live in the session scratchpad, and their commands and results are recorded in tasks.md's completion notes.
  If the re-exported build is chosen, slice 2 may bring the export script into the repository as documentation.

## Decision

The user chose the **re-exported FP32 and FP16 builds** (task 4.1). Slice 2 registers these four files:

| File | Size | SHA-256 |
|---|---|---|
| `dt_losangeles_encoder_fp32.onnx` | 28,931,637 B | `57f35937…` |
| `dt_losangeles_encoder_fp16.onnx` | 14,551,765 B | `ad30a080…` |
| `dt_losangeles_decoder_fp32.onnx` | 20,517,047 B | `e5d79bd5…` |
| `dt_losangeles_decoder_fp16.onnx` | 10,307,181 B | `ee7f99da…` |

- **Published:** all four are in `vegidio/open-photo-ai/models`. The user also removed the INT8 pair from that
  folder, so slice 2 must not reference `dt_losangeles_*_int8.onnx`.
- **The FP16 decoder is an accepted quality exception.** Task 2.2 asked for a best-mask IoU of at least 0.98 against
  FP32 at every point on both providers. CPU meets it (min 0.992). CoreML does not: the minimum is 0.818 at pt7, a
  112 px mask with nearly tied scores, and the other 8 points are 0.987–1.0. End to end (FP16 encoder and decoder)
  on CoreML, the minimum is 0.962. None of the FP32-kept variants tried reached 0.98 at pt7 (see task 2.2), and the
  INT8 pair's worst point against PyTorch was 0.691. The user accepted the rule-based FP16 decoder as is.
- **Nodes kept in FP32 in the FP16 decoder (6):** the 3 token-to-image attention `q·kᵀ` MatMuls (output up to
  47,682) and their scaling `Mul`s (about 12k), so that no FP16 tensor crosses 16384. The FP16 encoder keeps no
  node in FP32: its largest intermediate is 53.2, and no contraction exceeds 4096.
- **Measured on CoreML (`ALL`), encoder / click median:** FP32 76 / 4.10 ms, FP16 65 / 3.27 ms, INT8 471 / 15.9 ms.
  The `CPUAndNeuralEngine` compute units are unusable for the FP16 decoder, because its scores collapse. Slice 2
  should not offer that option.

## Platforms and providers

- **Validated:** macOS on Apple Silicon, with the CPU and CoreML providers.
- **Untested here:** CUDA and TensorRT on Windows and Linux, and the CPU provider on x86-64. FP32 and FP16 graphs at
  opset 18 are expected to run there unchanged, but this slice does not measure it.

## Slices

| # | Slice | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `object-removal-1-model` | SlimSAM-77 re-exported at opset 18 (FP32 and FP16), compared with the INT8 pair on CPU and CoreML; the user picks a build, and it is published or the exception is recorded | nothing | **done**: re-exported FP32 and FP16 chosen and published (see Decision) |
| 2 | `object-removal-2-engine` | `opai`: Los Angeles registered; a public interactive-segmentation API that installs with progress, encodes an image once and keeps it, and turns a point into a mask (a port of `react-canvas-ai`'s pre- and post-processing); a mask type in the original photograph's pixels that follows the framing; 1-bit export at 50% coverage | 1 | pending |
| 3 | `object-removal-3-dialog` | `gui`: Object Removal in the add menu (first) and as a list row that changes no output yet; a per-image mask store; the 20a dialog with zoom and pan; Paint and Erase with a brush sized in screen pixels (4–200, default 40); mask colour through GPUI-Kit's `ColorPicker` and opacity (default red, 50%); Clear; undo and redo on the keyboard; the last-used mode, tool, size, colour and opacity remembered in `gui-settings.json`; i18n in every locale | 2 (mask type) | pending |
| 4 | `object-removal-4-auto` | `gui`: the Auto tool. The models are downloaded and loaded when the dialog opens, behind a bottom-left progress chip (20b); hovering previews an outline; clicking adds an object, or in Erase mode removes it | 2, 3 | pending |
