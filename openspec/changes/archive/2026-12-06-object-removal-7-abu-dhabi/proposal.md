## Why

Dubai (Big-LaMa) is the only Object Removal model. A second inpainter gives the user a choice when Dubai's fill is not
convincing. **Abu Dhabi** is MAT (Mask-Aware Transformer, `fenglinglwb/MAT`) with the Places-512 FullData weights.

A PyTorch spike on the 3072×4096 Desktop photograph used Dubai's own region pipeline. The pipeline and the measurements
are in design.md (Context). The spike found:

- **Better than Dubai:** MAT rebuilt the cushion seam under the removed bag more crisply.
- **Worse than Dubai:** it invented glyphs on a pillow next to printed text.
- **Speed:** a 512² pass took 1.6 s on the CPU and 280 ms on the GPU (MPS).

The user reviewed the results and asked for the model to be added.

## What Changes

- **A second Object Removal model, Abu Dhabi,** at FP32 and FP16: `or_abudhabi_fp32.onnx` and `or_abudhabi_fp16.onnx`.
- **Export MAT to ONNX** from `MAT_Places_512_FullData_G.pth`, at opset 18. The checkpoint is a noise-free conversion
  of MAT's generator.
  - **Same I/O contract as Dubai.** The graph's inputs and output follow Dubai's convention:
    - `image [1,3,512,512]` in [0,1];
    - `mask [1,1,512,512]`, where 1 means remove;
    - output `[1,3,512,512]` in [0,1].

    MAT's [−1,1] range and its "1 = known" mask are converted inside the graph.
  - **Deterministic.** MAT's latent `z`, its noise injection and its two inference-time dropout masks are fixed inside
    the graph, so a run is deterministic.
  - **Project export rules apply:**
    - one CoreML partition;
    - weights in `weight.bin`;
    - `onnx-simplifier`;
    - an FP16 build by the project's overflow rule, with FP32 I/O;
    - tests from Rust on the CPU and on CoreML.
  - **User review gate.** The user reviews the measurements before the files are published. Uploading them to the
    project's Hugging Face `models` folder is the user's step.
- **The region pipeline becomes the family's.** Dubai's regions, crop/fit/grow/feather steps and its `ImagePipeline`
  move from `models/object_removal/dubai/` to the family tier. The project's tier rule requires this now that a second
  model runs them. Both models remove through the same steps, constants included. Dubai's behaviour does not change.
- **The catalogue publishes Abu Dhabi** after Dubai, with the mask parameter.
  - Dubai stays first, and so stays the default where the user has chosen nothing.
  - The catalogue reports fifteen enhancement variants.
- **`gui`:**
  - Settings offers "Abu Dhabi HD" and "Abu Dhabi SD" for Object Removal. These come from the catalogue, so no list is
    edited by hand.
  - The model's description string is added in all 14 locales.
  - The Object Removal row reads "Abu Dhabi, N% removed, HD" for an image whose mask was set under it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `models`:
  - the object removal family has two variants, Dubai and Abu Dhabi, each at FP32 and FP16 only;
  - Abu Dhabi reports a mask parameter and a display name;
  - the catalogue counts fifteen enhancement variants.
- `object-removal`:
  - every model of the family removes through the same regions, view, growth and feathering;
  - Abu Dhabi is deterministic.
- `gui-settings`: Object Removal's default row offers Dubai and Abu Dhabi, and still defaults to Dubai.

## Impact

- **Crates:**
  - **`opai`:**
    - the pipeline moves to the family tier;
    - the `AbuDhabi` variant, its row, profile and artifact names;
    - one arm in the family's model seam;
    - catalogue tests.
  - **`gui`:**
    - the description string in all 14 locales;
    - the counts in the i18n and Settings tests.

    It names no model in code: options, labels and quality all come from the catalogue. Nothing that belongs in `opai`
    is put in a front end.
  - **`cli`:** nothing. It has no removal command.
  - **`imaging`:** nothing. The Gaussian and the dilation already live there.
- **`rust-sak`:**
  - `ai` installs and opens the graph through the existing session path;
  - `crypto` already hashes the mask.

  Nothing needs adding or extending.
- **New crates:** none.
- **Models:** `or_abudhabi_fp32.onnx` (about 250 MB) and `or_abudhabi_fp16.onnx`, uploaded by the user to
  `vegidio/open-photo-ai/models` after approving the measurements. The app lists the folder at runtime, so there are
  no hashes to pin in code.
- **Licence:** the MAT weights are **CC BY-NC 4.0** (non-commercial). The user accepted this for the project.
- **Task estimate:** 13. This is slice 7 of the Object Removal series (design.md, Slices). It depends on slices 5
  and 6, both done.
