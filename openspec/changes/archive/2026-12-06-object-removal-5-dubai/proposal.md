## Why

Slices 1–4 let the user build a mask over a photograph, but nothing removes what it covers: the Object Removal row
reads "Dubai, N% removed" with Dubai a placeholder, and changes no output. This slice delivers Dubai, a LaMa inpainter
(Big-LaMa, `advimman/lama`), as an ONNX model and as an `opai` operation, so that slice 6 only has to put it in the
GUI's chain.

A PyTorch spike on a 3072×4096 photograph established the approach (design.md, Context): full-resolution inference does
not fit in memory, while a 512×512 crop around the mask removes the objects cleanly in about 100 ms of model time on
CoreML. Growing the mask slightly before inpainting removed a seam smudge; growing it too far erased nearby detail.

## What Changes

- **A new model family, Object Removal (`or`),** with one model, **Dubai**, at FP32 and FP16:
  `or_dubai_fp32.onnx` and `or_dubai_fp16.onnx`.
- **Export Big-LaMa to ONNX** from `lama.ckpt`, at opset 18, with a fixed `[1,3,512,512]` image and `[1,1,512,512]`
  mask:
  - The Fourier units' `rfftn`/`irfftn` are rewritten as matrix products with constant DFT matrices, since ONNX
    Runtime's CoreML provider has no `DFT`. The graph must compile to a single CoreML partition.
  - Simplified with `onnx-simplifier`.
  - FP16 keeps its I/O and every node the project's FP16 rule singles out in FP32.
  - Checked on CPU and CoreML from Rust against the PyTorch reference.
  - The user reviews the results before anything is published to Hugging Face.
- **`ObjectRemoval`, an image operation carrying the image's `Mask`**, as `FaceRecovery` carries `Faces`:
  - It is an arm of `Operation` and takes part in chains, ordering and the run cache.
  - **Object Removal is first in `Family::APPLY_ORDER`**, ahead of denoise.
  - Its identity and run cache tag include a content hash of the mask as Dubai sees it (covered or not), so masks
    that differ only below half coverage are one operation.
  - It survives serialization, with the mask carried as a run-length encoding of its covered pixels.
- **The catalogue publishes Dubai** with a parameter of a new kind, **a mask**. It is not a control. Building the row
  without a mask is refused, naming the mask.
- **The removal pipeline** (`object-removal` spec):
  - The mask is split into separate regions, and each region is inpainted in its own 512×512 crop, taken with context
    around it.
  - The mask is grown by 8 px at the model's scale before inference, and the result is blended back through a
    feathered edge. The object itself is always fully replaced.
  - Only pixels within the grown and feathered mask change.
  - The photograph's bit depth is kept.
  - Progress is reported per region, and a run stops between regions when cancelled.
- **The Gaussian feathering Face Recovery uses moves to the `imaging` crate**, because a second family now needs it.
- **Autopilot never suggests Object Removal**: there is no signal for it, and it cannot run without a user's mask.

## Capabilities

### New Capabilities

- `object-removal`: removing what a mask covers from a photograph with Dubai: regions, context crops, mask growth,
  feathered compositing, what stays untouched, depth, empty and mismatched masks, progress and cancellation.

### Modified Capabilities

- `models`: a ninth family, Object Removal, and its variant Dubai, published at FP32 and FP16. The operation carries a
  mask that is part of its identity and run cache tag and survives serialization. The catalogue lists nine families
  and fourteen enhancement variants, and gains a mask parameter kind. A row built without its mask is refused.
- `autopilot`: Object Removal is never suggested.

## Impact

- **Crates:**
  - **`opai`:**
    - the family, variant, operation and catalogue row;
    - the Dubai pipeline;
    - the apply order.
  - **`imaging`:** the separable Gaussian blur and a separable max filter for mask growth, both pixel primitives.
  - **`gui`:** only what adding a family to `Family::APPLY_ORDER` forces to compile. `gui` keeps Object Removal out
    of the Settings default-model rows and Autopilot, as it does Detection. Nothing visible changes. The row stays "changes no output" until slice 6.
  - **`cli`:** only exhaustive-match arms, if the compiler asks for them. There is no CLI command for removal.
  - Every piece of removal logic is in `opai`, because a CLI command could remove objects from a mask image as
    readily as the GUI does.
- **`rust-sak`:**
  - `ai` installs and opens the graph through the existing session path.
  - `crypto::xxh3_bytes` hashes the binarised mask's run-length form for the operation's identity.
  - `image` was considered for the serialized mask (a PNG in memory) and rejected. `opai` has no base64 encoder, so
    the bytes would serialize to JSON as an array of numbers, and the run-length form is both smaller and the
    canonical form being hashed.
  - Nothing needs extending.
- **New crates:** none.
- **Models:** `or_dubai_fp32.onnx` and `or_dubai_fp16.onnx`, uploaded to the project's Hugging Face `models` folder
  only after the user approves the measurements.
- **Task estimate:** 15. This is slice 5 of 6 (design.md, Slices).
