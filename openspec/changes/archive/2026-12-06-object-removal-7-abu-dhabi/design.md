## Context

See proposal.md (Why). Facts this design rests on:

- **The checkpoint.** `~/Desktop/MAT_Places_512_FullData_G.pth` (251 MB) is a plain `state_dict` for MAT's
  `networks.mat.Generator`:
  - `z_dim = w_dim = 512`, `c_dim = 0`, `img_resolution = 512`;
  - 465 tensors, 62.6 M parameters.

  It has **no `noise_strength` and no `noise_const`** for the 22 decoder `StyleConv`s. It is the noise-free
  conversion that other inpainting tools ship. Loading it needs `strict=False`, with only those keys missing.
- **MAT's own conventions** (`generate_image.py`, `networks/mat.py`):
  - the image is in [−1,1];
  - the mask is **1 for a known pixel, 0 for a hole**;
  - `z ~ N(0,1)` of size 512, sent through the mapping network to `ws`;
  - `truncation_psi = 1`;
  - the output is in [−1,1].

  The custom CUDA ops (`bias_act`, `upfirdn2d`) fall back to reference PyTorch off CUDA.
  `noise_mode="none"` crashes upstream (`UnboundLocalError`). Zeroing every `noise_strength` with
  `noise_mode="const"` is the working way to get zero noise.
- **The spike** (PyTorch 2.x, onnxruntime, M2 Max; `scripts/spike.py` in the session scratchpad):
  - **Setup.** The 3072×4096 Desktop photograph, with a mask covering 1.05% of it in one region, run through Dubai's
    D5 pipeline exactly: context ×2 with a 512 minimum, Catmull-Rom fit, reflect padding, growth 8, feather g/3. The
    region's crop is 1118 px.
  - **Speed** (one 512² pass, median of 5):

    | Model | CPU | GPU |
    |---|---|---|
    | MAT, PyTorch FP32 | 1,621 ms | 280 ms (MPS) |
    | Dubai, ONNX FP32 (as shipped) | 1,164 ms | 95 ms (CoreML `CPUAndGPU`) |

  - **Quality:**
    - MAT rebuilt the cushion seam more crisply than Dubai.
    - It invented glyph-like marks on the pillow under "PARIS", where the bag's handle overlapped it.
    - Dubai left a faint ghost there instead.
  - **What the spike's CPU/MPS gap really was.** The spike found MAT on CPU and on MPS, both FP32, differing by a mean
    of 5.1/255 over the masked area (max 97.7/255), with different glyphs and a different seam. Implementation found
    the cause: MAT calls `F.dropout(mul_map, training=True)` at inference, twice (`mat.py:779` in `FirstStage`, over a
    `[1,256,180]` token map; `mat.py:840` in `SynthesisNet`, over `[1,512,16,16]`). Each run draws a fresh 0/1 mask
    that blends the features with the `ws`-derived `add_n`. Measured on the Desktop region:
    - two CPU runs, different dropout draws: 4.3–5.2/255 masked mean, max ~90–110/255;
    - CPU against MPS with the **same** dropout masks: under 0.05/255.

    So the gap was dropout, not backend numerics. The spike's output cannot be replayed (max 120/255 off). D2 fixes the
    masks, and D4's bounds follow from that.
- **The family today** (slices 5 and 6, done):
  - `ObjectRemoval { variant, mask: RemovalMask }` is the family type. Its identity and tag already include the
    variant's codename and precision.
  - The pipeline (`dubai/mod.rs::Removal`) depends on the variant only through `name`, `artifact` and `profile`.
  - Region planning (`dubai/regions.rs`) and fit/grow/feather (`dubai/crop.rs`) use no Dubai-specific value beyond
    the constants `VIEW`, `CONTEXT`, `GROWTH` and `FEATHER`, which sit in `dubai/mod.rs`.
- **`gui`** builds every Object Removal choice through the catalogue:
  - `settings::enhancements::model_options` provides the options;
  - `removal::store::build` builds the operation;
  - `quality_text_in` provides the HD/SD labels;
  - descriptions come from `enhancements.objectRemoval.models.<codename>`.

  It names Dubai only in tests. `i18n.rs` checks every description key in every locale against a count of 20.

## Slices

| # | Slice | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `object-removal-1-model` | SlimSAM-77 re-exported at opset 18 (FP32 and FP16), published as Los Angeles | nothing | **done** |
| 2 | `object-removal-2-engine` | `opai`: Los Angeles, generic `Detection<O>`/`execute`, `prepare`, `Silhouette`, `Mask` | 1 | **done** |
| 3 | `object-removal-3-dialog` | `gui`: the Object Removal dialog, a per-image mask, brush, zoom, undo, and a row that changes no output | 2 | **done** |
| 4 | `object-removal-4-auto` | `gui`: the Auto tool, with hover outline and click to add or subtract | 2, 3 | **done** |
| 5 | `object-removal-5-dubai` | Big-LaMa as `or_dubai_{fp32,fp16}`; `opai`: the family, `ObjectRemoval` carrying the `Mask`, the region pipeline, first in the apply order; `imaging`: Gaussian and max filters | 2 | **done** |
| 6 | `object-removal-6-apply` | `gui`: Apply puts the removal first in the chain; re-runs, export, preview, run cache, Settings and analytics | 3, 5 | **done** |
| 7 | `object-removal-7-abu-dhabi` | MAT as `or_abudhabi_{fp32,fp16}`, validated on CPU and CoreML; the region pipeline promoted to the family tier; the Abu Dhabi variant; Settings and its description in all 14 locales | 5, 6 | **current (this change)** |

## Goals / Non-Goals

**Goals:**

- Two ONNX graphs that obey every project model rule:
  - opset 18;
  - fixed shapes;
  - one CoreML partition;
  - weights in `weight.bin`;
  - `onnx-simplifier`;
  - a measured FP16 build;
  - tested from Rust on CPU and CoreML.

  The graphs keep Dubai's I/O contract, so the Rust pipeline needs no change per model.
- One family pipeline both models run, with Dubai's results unchanged.

**Non-Goals:**

- A larger view than 512, or a second pass at a higher scale. MAT was trained at 512, and Dubai's decision stands
  (slice 5, D1).
- A per-image model picker in the Object Removal dialog. The model comes from the Settings default when an image first
  gets a mask, as it does today (`gui-object-removal`, "A removal keeps the model it was first applied with").
- Suppressing MAT's invented text. That is a property of the model. The user saw it and accepted it.
- Making Abu Dhabi the default. Dubai stays first: it is about 3× faster on the GPU, and it did not invent text.
- CUDA and TensorRT tuning.

## Decisions

### D1. The graph takes Dubai's contract, and converts MAT's conventions inside it

- **Inputs and output.** `image [1,3,512,512]` in [0,1], `mask [1,1,512,512]` in {0,1} with 1 = remove, and
  `output [1,3,512,512]` in [0,1]. The names are `image`, `mask` and `output`.
- **The export wrapper** computes, in this order:
  1. `known = 1 − mask`;
  2. `x = image·2 − 1`;
  3. `G.synthesis(x, known, ws, noise_mode="const")`;
  4. `(y + 1) / 2`, clamped to [0,1].
- **Why.** The Rust pipeline sends exactly these tensors to Dubai. Matching them makes the pipeline model-agnostic
  (D3), with no per-model input adapter in Rust. The extra element-wise ops cost nothing measurable.
- **Alternative rejected:** MAT's native I/O with a Rust adapter. That would be a second contract in the family's
  seam 2, for arithmetic the graph does for free.

### D2. Determinism: `ws` is a constant, and noise is zero

- **`ws`.** `z` is drawn once at export time (`torch.Generator().manual_seed(240)`, as in the spike) and run through
  the mapping network. The resulting `ws` is stored as a graph constant, so the mapping network is not in the graph
  at all. `c_dim = 0`, so there is no label input.
- **Noise.** Every `noise_strength` is set to 0 before export. The checkpoint has none, so this is the model as
  shipped. `noise_const` buffers are zero as well, so `onnxsim` folds the noise `Add`s away.
- **Dropout.** Both inference-time dropout masks (Context) are drawn once at export time, in call order, from
  `torch.Generator().manual_seed(240)` (`torch.rand(shape) >= 0.5`, scaled by 2 as `F.dropout` does), and stored as
  graph constants. This is one real sample of the mode MAT was trained and published in. Replacing dropout with its
  expectation (a flat 0.5 blend) was rejected: MAT never ran that way, though it looked about the same in the probe.
- **What this gives.** The graph has no random op. A run is deterministic per execution provider, which the
  `object-removal` determinism requirement asks for.
- **Alternatives rejected:**
  - `z` as a graph input. That gives the user no benefit and a seed to persist and hash.
  - `RandomNormal` in the graph. That is non-deterministic and breaks the run cache.

### D3. The region pipeline moves to the family tier, unchanged

| From | To |
|---|---|
| `dubai/regions.rs` | `object_removal/regions.rs` |
| `dubai/crop.rs` | `object_removal/crop.rs` |
| `dubai/mod.rs::{Removal, pipeline, growth, VIEW, CONTEXT, GROWTH, FEATHER, IMAGE, MASK, OUTPUT}` | `object_removal/pipeline.rs` |
| `dubai/tests.rs` (fake-backend pipeline tests) | `object_removal/pipeline/tests.rs` |

- **What stays model-tier.** `dubai/` keeps its `profile()` and the measurement prose behind it, plus `live.rs`, which
  runs the real graph. `abudhabi/` gets the same two.
- **Seam 2** (contract → pipeline) stays one arm. It calls `pipeline::pipeline::<B>(name, artifact, profile, mask)`
  for every variant, because both models share one contract.
- **Seam 1** is the variant → profile/row match. It gains one arm per variant.
- **When.** The move is a pure refactor, done and tested before Abu Dhabi is written, as the tier rule requires.
  Dubai's moved tests pass unchanged, and its live parity test still passes.
- **Alternative rejected:** Abu Dhabi importing `super::dubai::crop`. That is a cross-model import, which the module
  layout forbids.

### D4. FP16 by the project's rule, judged against MAT's own sensitivity

- **Build.**
  1. Run the FP32 graph on CPU over the references with every intermediate exposed.
  2. Keep in FP32, with Cast in and out, every node whose output exceeds 16384 or that sums over more than 4096
     elements (ReduceSum/ReduceMean/GlobalAveragePool/MatMul contractions).
  3. Keep the I/O in FP32.
  4. Run `onnxsim`.
- **Candidates already visible in the code:**
  - **Attention.** The masked-attention bias is −100, which FP16 represents exactly. The window contractions are over
    at most a few hundred elements.
  - **Style modulation.** `get_style_code` and the demodulation in the decoder are reductions over the channels. The
    measurement decides.
  - **The mask path.** It updates the mask through `clamp(sum(...), 0, 1)` thresholds on the input mask alone. The
    sums are small integers, exact in FP16, so it should not flip. The exposed-tensor run checks the updated masks
    match FP32 bit for bit, and any that differ go to FP32.
- **Acceptance:**
  - **Overflow.** No non-finite value and no FP16 intermediate above 16384 in a CPU run.
  - **Parity.** FP32 ONNX on CPU against PyTorch on CPU is the tight check: max |Δ| ≤ 1e-3. The two run the same
    arithmetic on the same backend.
  - **Cross-backend and FP16.** FP32 on CoreML against CPU, and FP16 against FP32, use Dubai's bound: a mean |Δ| over
    the masked area of at most 2/255. The outputs are also shown to the user, with no new visible artefact allowed.
    With dropout fixed (D2), MAT's CPU and MPS agree to under 0.05/255 (Context), so the bound is not loosened for
    MAT. If FP16 cannot meet it, the work stops and the numbers go to the user.
- **Speed.** Whether FP16 is faster is measured. At least two things are tried to speed it up (compute units, fewer
  nodes kept in FP32 where the overflow check still passes). FP16 ships either way.

### D5. CoreML partitions

- **Expected friction:**
  - `torch.roll` exports as `Slice` + `Concat`, which the provider supports.
  - Window partition and reverse are rank-6 `Reshape`/`Transpose`, and the CoreML provider caps rank at 5.
  - `F.interpolate(mode='linear')` on a 3-D tensor (`mat.py:782`).
  - Rank-5 `Gather`, which slice 5 also found.
- **Fixes.** Each declined op is rewritten in the export patch until exactly 1 partition remains:
  - rank-6 reshapes are folded into two rank-4 or rank-5 steps;
  - `linear` interpolation is expressed as `bilinear` on a 4-D view.

  Each rewrite is checked by FP32 parity with the unpatched model, at max |Δ| ≤ 1e-4.
- **Weights.** The compiled cache's `weight.bin` must hold about 250 MB, and `model.mil` must be a few MB at most.
  If `ws` (a 512-wide constant per layer) or the attention biases are inlined as huge literals, they are moved to
  initializers.

### D6. Variant, artifacts, profile and order

- **Variant.** `ObjectRemovalVariant::AbuDhabi(FloatPrecision)`:
  - codename `abudhabi` (one word, as `saopaulo` and `losangeles` are);
  - label "Abu Dhabi", so the display name is "Abu Dhabi (FP16)";
  - artifact `or_abudhabi_<p>`;
  - parameters `&MASK_PARAMETER`.
- **Order.** `variant::ALL` becomes `[DUBAI, ABU_DHABI]`. Dubai stays first, so it stays the default where the user has
  chosen nothing.
- **Constructor.** `ObjectRemoval::abu_dhabi(precision, &Mask)`, matching `dubai`. `gui` keeps building through the
  catalogue and names neither.
- **Profile.** CoreML MLProgram, with compute units chosen in the measurement task (`ALL`, `CPUAndGPU`, and
  `CPUAndNeuralEngine` at FP16). A test pins the choice, with the measurement as its reason.

### D7. What `gui` changes

- **Strings.** `enhancements.objectRemoval.models.abudhabi` is added to all 14 locale files. It describes MAT's strength
  plainly: large holes filled with structure continued from the surroundings. It is written per language, not
  machine-padded. `i18n.rs`'s description count goes from 20 to 21.
- **Tests.** The Settings dialog test expects four options: Dubai HD, Dubai SD, Abu Dhabi HD and Abu Dhabi SD.
  A test checks that saving Abu Dhabi SD writes `"object_removal": "abudhabi_fp16"`.
- **No layout code.** The model tray and the Settings row already render N options from the catalogue. The visible
  result is checked by screenshot against the "Open Photo AI" design artifact.

### Module layout

| Path | Tier | What |
|---|---|---|
| `models/object_removal/mod.rs` | family | `ObjectRemoval`, `RemovalMask`, identity, tag, serde, seam 2 |
| `models/object_removal/variant.rs` | family | `ObjectRemovalVariant`, rows, seam 1 |
| `models/object_removal/pipeline.rs` (+ `pipeline/tests.rs`) | family | the `ImagePipeline` and its constants |
| `models/object_removal/regions.rs` | family | components, context boxes, merging |
| `models/object_removal/crop.rs` | family | fit to 512, mask downscale, fill, alpha |
| `models/object_removal/dubai/` | model | `profile`, `live.rs` |
| `models/object_removal/abudhabi/` | model | `profile`, `live.rs` |

### Crates and dependencies

- **Crates:**
  - `opai`: everything in D3 and D6.
  - `gui`: strings and tests only (D7).
  - `cli` and `imaging`: untouched.
- **`rust-sak`:** `ai` provides sessions, providers and installation through the existing path; `crypto` provides the
  mask digest. There are no gaps, and nothing is extended.
- **New Rust crates:** none.
- **Python tools (export only, in the session scratchpad, never shipped):** `torch`, `onnx`, `onnxsim`,
  `onnxruntime`, `onnxconverter-common`, `timm`, `easydict` and `requests` (MAT's imports), and the MAT repository.

### Sessions and memory

- **Ownership and lifetime.** Each (artifact, provider) has one resident session, acquired through the existing session
  path when a removal first runs, and swept 15 minutes after its last use. This is the same as Dubai.
- **Two models resident.** Dubai and Abu Dhabi are separate artifacts, so a user who switches models can briefly hold
  both: about 200 MB and 250 MB of FP32 weights. That is within the pool budgets the other single-graph families
  already use. No budget changes.
- **Per-run memory** is Dubai's (slice 5, Sessions and memory): one region's crop, its alpha and the 512² tensors.
  There is no full-resolution float plane.

### Validation coverage

- **Validated against:** macOS on Apple Silicon (M2 Max), CPU and CoreML (MLProgram), FP32 and FP16.
- **Untested:** CUDA, TensorRT, DirectML, Linux and Windows. They use the provider defaults.

## Risks / Trade-offs

- **[MAT draws random dropout masks at inference]** → D2 fixes one seeded draw as constants. The fill is one sample
  of MAT's behaviour; another draw would move glyphs and seams by about 5/255 on average. Each backend is
  deterministic, so the run cache stays valid.
- **[Invented text near printed text]** → This is a property of the model, accepted by the user. Dubai stays the
  default.
- **[The CoreML provider declines rank-6 window ops]** → D5's rewrites. The partition task is done only at 1
  partition.
- **[Abu Dhabi on CoreML is slower than Dubai (spike: 280 ms on MPS vs 95 ms)]** → It is acceptable for an interactive
  removal of a few regions. The number is recorded, and the faster model stays the default.
- **[The noise-free checkpoint differs from MAT's published `.pkl`]** → It is the file the user chose and reviewed.
  Documented in the model's directory.
- **[Licence: CC BY-NC 4.0]** → Accepted by the user. Recorded in the proposal and in the model's module note.
- **[Moving the pipeline changes Dubai by accident]** → D3 is a separate, earlier task. The moved fake-backend tests
  and Dubai's live parity test must pass before Abu Dhabi is added.

## Migration Plan

- Nothing persisted changes shape. A settings file naming `dubai_*` reads as before, and `abudhabi_*` becomes a
  readable choice.
- **Rolling back:** remove the variant. A stored `abudhabi_*` choice then fails to resolve and falls back to the
  default, as an unpublished choice already does (`gui-settings`).
- **Publishing.** The user uploads `or_abudhabi_fp32.onnx` and `or_abudhabi_fp16.onnx` to
  `vegidio/open-photo-ai/models` after the decision checkpoint. Until then, choosing Abu Dhabi fails at install with
  the existing "model not available" path.
