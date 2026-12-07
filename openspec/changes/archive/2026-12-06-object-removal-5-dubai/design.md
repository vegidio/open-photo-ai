## Context

See proposal.md (Why). Facts this design rests on:

- **The checkpoint.** `~/Desktop/lama.ckpt` (410 MB) is the standard **Big-LaMa** Lightning checkpoint:
  - The generator is `ffc_resnet`: 4 input channels, 3 output channels, `ngf` 64, 3 downsamplings and 18 FFC
    residual blocks at `ratio_gin = ratio_gout = 0.75`, with LFU off and a sigmoid output.
  - The generator has 51.06 M parameters, under the `generator.` keys. The discriminator and evaluator weights are
    ignored.
  - Unpickling it needs `pytorch_lightning`.
  - The Fourier transforms are only in the 18 residual blocks (two FFCs each), on the global branch at the
    bottleneck. At a 512 input that is a 64×64 map.
- **The reference pipeline** is `lama/bin/predict.py`:
  - image in [0,1];
  - the mask binarised;
  - input `cat(image·(1−mask), mask)`;
  - output `mask·pred + (1−mask)·image`;
  - padding to a multiple of 8.
- **The spike** (PyTorch 2.7, coremltools 9.0, M2 Max, scripts in the session scratchpad) measured:

  | Case | Backend | Model time |
  |---|---|---|
  | 900×602, whole image | PyTorch CPU / MPS / CoreML GPU | 2,801 / 299 / 225 ms |
  | 3072×4096, whole image | PyTorch CPU | did not finish: 15.6 GB resident, 31 GB swap |
  | 3072×4096, 512² crop | PyTorch CPU / MPS | 1,187 / 152 ms |
  | 3072×4096, 512² crop | CoreML CPU only / all units / CPU+GPU | 893 / 103 / 101 ms |
  | 3072×4096, 512² crop, end to end (grow 16, feather σ6) | PyTorch CPU / CoreML CPU / CoreML all | 1,394 / 1,073 / 354 ms |

  - **Outputs:** CoreML and PyTorch agree to at most 1/255.
  - **Conversion:** coremltools lowered every `rfftn`/`irfftn` to matmuls (432 `matmul`, no FFT op), which is
    evidence that the DFT-as-matmul rewrite (D2) is numerically sound.
  - **Neural Engine:** at FP32, CPU+NE ran no faster than CPU only, so the Neural Engine took nothing. FP16 on the
    Neural Engine is untested.
  - **Pre- and post-processing:** the end-to-end rows spend about 240 ms on them in Python. D5's steps in Rust are
    expected to cost tens of milliseconds; this is an estimate, not a measurement.
  - **Mask growth, at full resolution:**
    - 0 px left a greenish smudge from strap and shadow pixels just outside the mask.
    - 16 px was clean.
    - 32 px garbled the "PARIS" text on a nearby pillow.
    - 48 px erased it.

    16 px at full resolution was about 7.4 px at the model's scale, since the crop was 1112 px.
  - **Feathering:** it was barely visible on that photograph. The user chose a light feather anyway.
  - **A repeating pattern** (a grid of buttons) brought back ghost objects: LaMa's known weakness, not a pipeline
    defect.
- **How `opai` carries a non-scalar input today:**
  - `FaceRecovery` holds `Faces` inside its identity, and its cache tag folds them in.
  - `Operation` is the image carrier.
  - `Family::APPLY_ORDER` is `Family::ALL` without Detection, and `gui` derives its Settings rows and its Autopilot
    lists from it.
- **`Mask`** (`opai::image::mask`, slice 2) is 8-bit coverage at the photograph's own size and orientation, and a
  pixel is covered at ≥ 128. Its module note already names a removal model as a consumer.
- **Face Recovery's feather** (`models/face_recovery/mask.rs`) is a separable Gaussian over a square plane, and it is
  model-tier code.

## Slices

| # | Slice | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `object-removal-1-model` | SlimSAM-77 re-exported at opset 18 (FP32 and FP16), published as Los Angeles | nothing | **done** |
| 2 | `object-removal-2-engine` | `opai`: Los Angeles, generic `Detection<O>`/`execute`, `prepare`, `Silhouette`, `Mask` | 1 | **done** |
| 3 | `object-removal-3-dialog` | `gui`: the Object Removal dialog, a per-image mask, brush, zoom, undo, and a row that changes no output | 2 | **done** |
| 4 | `object-removal-4-auto` | `gui`: the Auto tool, with hover outline and click to add or subtract | 2, 3 | **done** |
| 5 | `object-removal-5-dubai` | Big-LaMa exported as `or_dubai_{fp32,fp16}` and validated on CPU and CoreML. `opai`: the Object Removal family, `ObjectRemoval` carrying the `Mask`, the region/crop/grow/feather pipeline, first in the apply order. `imaging`: Gaussian and max filters. | 2 | **current (this change)** |
| 6 | `object-removal-6-apply` | `gui`: Apply puts an `ObjectRemoval` first in the image's chain, so the row removes the objects; mask edits re-run it; export, preview and the run cache follow; the "changes no output" requirement is replaced; Settings and analytics. Screenshots against the design. | 3, 5 | pending |

## Goals / Non-Goals

**Goals:**

- Two ONNX graphs that obey every project model rule:
  - opset 18;
  - fixed shapes;
  - one CoreML partition;
  - weights in `weight.bin`;
  - a safe FP16 build;
  - `onnx-simplifier`;
  - tested from Rust on CPU and CoreML.
- An `ObjectRemoval` operation a chain can carry, built from a `Mask`, that removes what the mask covers and leaves
  everything else untouched.

**Non-Goals:**

- Any GUI behaviour. Slice 6 does all of it, the row, export and Settings included.
- LaMa's test-time refinement (`refine=True`), which optimises features per image and is far too slow for interactive
  use.
- Removing objects from a mask over the whole photograph at full resolution (see Risks).
- A CLI command. The operation is in `opai`, so one can be added later without touching it.
- Smarter inpainting for repetitive patterns. That is a property of the model.

## Decisions

### D1. Fixed 512×512 graph, two inputs, compositing outside the graph

- **Inputs and output:**
  - `image [1,3,512,512]` in [0,1];
  - `mask [1,1,512,512]` in {0,1};
  - output `[1,3,512,512]` in [0,1], sigmoid.
- **Masking inside the graph.** The graph does `image·(1−mask)` and the concatenation itself, so the runner never
  rebuilds LaMa's input convention.
- **Compositing outside the graph.** The graph does not composite, because D6's feathered alpha is not the binary
  mask.
- **Why 512:**
  - LaMa was trained at 256–512.
  - The spike shows a 512 crop is enough for objects up to a large fraction of the photograph.
  - Full resolution does not fit in memory (Context).
  - 512 is a multiple of 8, so no padding is needed inside the graph.
- **Alternatives rejected:**
  - Dynamic shapes. They make the DFT matrices impossible (D2), and the project prefers fixed shapes.
  - Tiling. LaMa's point is a global receptive field, so tiles would inpaint blind to each other.
  - 1024. Four times the work for a model trained at 512, and the spike showed no need for it.

### D2. FFT as constant DFT matmuls

- **The rewrite.** Each `FourierUnit`'s `rfftn(dim=(-2,-1), norm="ortho")` and `irfftn` are replaced, by a
  monkeypatch applied before export, with matmuls against constant real cosine and sine matrices:
  - along W, a real DFT, 64 → 33 bins;
  - along H, a complex DFT, 64 × 64.

  The inverse weights bins 1–31 twice and bins 0 and 32 once.
- **As shipped: 4 matmuls per unit, not 12.** Forward is `x·[Cw|−Sw]` along W and then `[A;B]·` along H, with the
  real and imaginary parts recombined by slices. The inverse is `·[Ci|Si]` along W and then `[A|−B]·` along H. The
  arithmetic is the same as the 12-matmul form with fewer, larger products (432 → 144 MatMul nodes). Measured in 1.5,
  it is 14% faster on CoreML at both precisions (FP32 109 → 94 ms, FP16 102.5 → 88 ms) and about 3% slower on CPU.
- **Operators CoreML declined, and their rewrites** (76 → 37 → 1 partitions, measured in 1.3):
  - `Gather` on rank-5 data, the re/im split. It is now a rank-4 `Slice` over a reshape with the same layout.
  - `ConvTranspose` with `output_padding`, in the 3 upsamplers. It is now padding 0 followed by `Slice [1:2H+1]`,
    which computes the same thing.
  - `Neg`. The sign is folded into the constant matrix.
- **Check.** It is numerically equivalent to the FFT at batch 1. The check is FP32 parity with the unpatched PyTorch
  model, max |Δ| ≤ 1e-4 on the output.
- **Why.** ONNX `DFT` (opset 17+) has no CoreML-provider builder. Exporting it as-is would split the graph around 72
  `DFT` nodes, which the project rules forbid. coremltools did the same lowering on its own (Context), so CoreML
  handles the result well.
- **Alternatives rejected:**
  - Keeping `DFT` and accepting partitions. Forbidden by the project rules.
  - A custom op. CoreML could not run it.

### D3. FP16 by the project's rule, with the DFT kept honest

- **As shipped: BatchNorm folded into the convolutions, in both graphs.** The measurement found the risk was not the
  residual stream but the inputs to BatchNorm:
  - Pre-BN conv outputs reach 28k. Keeping them in FP32 by the rule moved the overflow downstream (61k in FP16), and
    the output was unusable (masked mean 159/255).
  - A power-of-two rescale removed the overflow but left 2.9/255.
  - A sensitivity sweep put the remaining error entirely in FP16 BatchNorm.

  Every BatchNorm (152) is therefore folded before export into the linear layers that feed it, across FFC's `Add`
  (bn(a+b) = s·a + s·b + t). The convs then produce normalised outputs directly:
  - the largest intermediate is 440;
  - the rule keeps no node in FP32 but the I/O;
  - FP16 is within 0.63/255 of FP32 on CoreML and 0.65/255 on CPU (masked mean);
  - the folded FP32 graph matches the original to 4.6e-5, and has 1331 nodes instead of 1480.
- **Build.** Measure the FP32 graph's intermediates on CPU over the parity inputs. Every node whose output exceeds
  16384, or that sums over more than 4096 elements, stays FP32. The I/O stays FP32.
- **Expected risk.** The DFT contractions are over 64 elements and orthonormal, so they preserve magnitude. The risk
  is in the residual stream's growth across 18 blocks, which the measurement finds.
- **Acceptance:**
  - no non-finite or > 16384 FP16 intermediate in a CPU run;
  - FP16 vs FP32 output on CPU and CoreML within a mean |Δ| of 2/255 over the masked area, with no visible artefact
    on the reference photographs.
- **Speed.** Whether FP16 is faster is measured, not assumed. FP16 ships either way. The Neural Engine is tried for
  FP16 and kept only if it is faster and correct.

### D4. `ObjectRemoval` carries the mask as an immutable, hashed snapshot

- **What it holds.** `ObjectRemoval { variant: ObjectRemovalVariant, mask: RemovalMask }`, built by
  `ObjectRemoval::dubai(precision, &Mask)`.
- **`RemovalMask`** is the mask as Dubai sees it:
  - its width and height;
  - the **run-length encoding of its covered pixels** (coverage ≥ 128), row-major, alternating uncovered and covered
    runs, starting uncovered;
  - and its XXH3 (`rust_sak::crypto::xxh3_bytes`) over the dimensions and runs.

  It is behind an `Arc`, so cloning an operation, which chains do freely, never copies a mask.
- **Identity.** Equality compares the dimensions and the digest, then the runs only on a digest match. A pointer-equal
  `Arc` short-circuits. `Hash` uses the digest.
- **Two masks that are covered at the same pixels are the same operation,** whatever their sub-128 coverage. They
  produce the same pixels, which is the identity rule. A mask that changes anywhere is a different operation.
- **Cache tag.** `or-dubai-<p>-m<digest>-<w>x<h>`. It is spelled with hyphens, so it is never an artifact name.
- **Serialization.** `{ width, height, runs }`. Deserialization recomputes the digest, and refuses runs that do not
  sum to `width·height`, so a serialized form that could not have been built is refused.
- **Empty masks.** An empty mask is a legitimate operation (one run), as an empty `Faces` is.
- **Alternatives rejected:**
  - Holding the 8-bit `Mask`. Comparing and hashing 12 MB would happen on every identity check, and sub-threshold
    coverage would split identities that produce the same pixels.
  - A PNG in serde. Context: there is no base64 encoder, and it is larger.
  - Carrying a `Silhouette`. The user chose the `Mask`, which includes brush strokes and every selected object.

### D5. The removal pipeline

For a picture P and a mask M:

1. **Validate.** If M's size is not P's size, refuse the run before anything is loaded. If M is empty, return P at
   the requested depth without opening a session.
2. **Regions.**
   - Find the covered pixels' 8-connected components.
   - Give each component a **context box**: its bounding box grown by the growth margin (step 4), then by a context
     factor of 2 on its longer side, with a minimum of 512 px, clamped to P.
   - Merge components whose context boxes intersect, and repeat until nothing changes.
   - Each merged group is one **region**. Regions are processed in reading order (top, then left).
   - Two far-apart objects are thus two crops at full detail, rather than one crop the size of the photograph.
3. **Crop and fit.**
   - The region's crop is its context box.
   - It is resized with Catmull-Rom so that its longer side is 512.
   - The shorter side is padded by reflection to 512, with the padding uncovered in the mask.
   - A photograph smaller than 512 is scaled up the same way.
4. **Grow.**
   - **G = 8 px at the model's scale.** That is `g = round(8 · crop_longer / 512)` in crop pixels, so it scales with
     the object.
   - The binary mask is dilated within the crop by a separable square max filter of radius `g`.
   - The model's mask is the grown mask resized to 512, where any covered source pixel makes the target covered, so
     a thin stroke survives the downscale.
5. **Infer.** One Dubai pass. Then remove the padding and resize the output back to the crop's size with Catmull-Rom,
   clamped to [0,1].
6. **Composite.**
   - `alpha = max(binary, gauss(grown, σ = g/3))`.
   - `out = alpha·fill + (1−alpha)·crop`, at the run's depth `T`. It is written into the working picture only where
     `alpha > 0`.
   - The original object is therefore always fully replaced, the feather lies only in the grown margin and just
     outside it, and no pixel outside the crop is touched.
7. **Next region.** The next region reads the working picture, so the regions compose.

- **Progress and cancellation.** Progress is reported as regions done out of regions. Cancellation is checked between
  regions and before each inference, as Face Recovery checks between faces.
- **Ported, not invented.** The constants (512, context 2.0, growth 8, σ = g/3, threshold 128) are named after the
  measurement that chose them.
- **Resampling filter.** Catmull-Rom is the spike's bicubic. The parity task checks it against the spike's output.

### D6. Pixel primitives move to `imaging`

- **Gaussian blur.** Face Recovery's separable Gaussian is generalised from a square to width×height and moves to
  `imaging` (`imaging::filter::gaussian`). Face Recovery calls it there, and its tests keep its output bit-identical.
- **Max filter.** A new separable square max filter (`imaging::filter::dilate`) joins it.
- **Why `imaging`.** The tier rule: a second family calling a model-tier file promotes it, and pixel primitives no
  model owns live in `imaging`.

### D7. Family, variant, artifacts, profile and order

- **Family.** `Family::ObjectRemoval`, prefix `or`, display name "Object Removal", serde `object_removal`.
- **Variant.** `ObjectRemovalVariant::Dubai(FloatPrecision)`, codename `dubai`, display "Dubai (FP16)". It resolves
  to one artifact, `or_dubai_<p>`.
- **Order.** `Family::ALL` gains it **right after Detection**, so `APPLY_ORDER` begins with Object Removal:
  - The mask is in the photograph's coordinates, so removal must run before anything that resizes. That is the same
    reason Face Recovery runs before Upscale.
  - It runs before Denoise, so denoise never cleans an object that is then removed, and the fill is denoised with
    its surroundings.
  - It is not first in `ALL`, which must begin with the never-applied Detection, a constant its own `assert!` checks.
- **Profile (as measured in 1.5: `CPUAndGPU`, `Default`, both precisions; FP16 on `ALL` fails accuracy at 4.7/255, the
  Neural Engine alone takes 325 ms).** CoreML MLProgram, with compute units chosen by measurement in the export tasks (`ALL` vs
  `CPUAndGPU` vs `CPUAndNeuralEngine` at FP16). A test pins the choice, with the measurement as its reason. CUDA and
  TensorRT stay on the defaults, untested.

### D8. The catalogue's mask parameter

- **Parameter kind.** `ParameterKind::Mask`, named `"mask"`, with no range. It is not a control, like `Point`.
- **Building the row.** `ParameterValues` gains an optional mask. Building Dubai without one fails with
  `BuildError::MissingParameter { name: "mask" }`; with one, it produces `Subject::Enhancement(Operation::ObjectRemoval(..))`.
- **Autopilot.** It has no signal for Object Removal and never suggests it. A test pins that the set of families it
  can suggest excludes it.

### D9. What `gui` and `cli` change in this slice

Only what compiles from the new family, with no visible change:

- `gui`'s Settings default-model rows and its Autopilot family lists skip Object Removal, as they skip Detection.
- Any exhaustive `match` gains an arm that does what the Detection arm does.
- `gui`'s Settings test that `ENHANCEMENTS` equals `APPLY_ORDER` is updated to the filtered order.

Slice 6 decides whether Settings offers a Dubai precision.

### Module layout

| Path | Tier | What |
|---|---|---|
| `models/object_removal/mod.rs` | family | `ObjectRemoval`, `RemovalMask`, identity, tag, serde |
| `models/object_removal/variant.rs` | family | `ObjectRemovalVariant`, catalogue rows |
| `models/object_removal/dubai/mod.rs` | model | profile, the `ImagePipeline` |
| `models/object_removal/dubai/regions.rs` | model | components, context boxes, merging |
| `models/object_removal/dubai/crop.rs` | model | fit to 512, grow, composite |
| `imaging/src/filter.rs` | crate | separable Gaussian and max filter |

### Sessions and memory

- **Session.** One resident session per (artifact, provider), acquired through `inference::acquire` and swept 15
  minutes after last use, like every other single-graph model. Dubai keeps nothing per photograph between runs.
- **Peak working memory** is the picture at depth `T` plus, per region at most:
  - a crop of side ≤ the photograph's shorter side, in f32;
  - its alpha;
  - the 512² tensors.

  The crop is released before the next region. There is no full-resolution float plane.
- **Planning (step 2)** decodes the mask to one byte per pixel and keeps two rows of connected-component labels. That
  plane is dropped once the regions are known; only the regions are kept. Each region's crop decodes its own
  rectangle of the mask directly from the run-length form.

### Validation coverage

- **Validated against:** macOS on Apple Silicon (M2 Max), on CPU and on CoreML (MLProgram) at FP32 and FP16.
- **Untested:** CUDA, TensorRT, DirectML, Linux and Windows. They are on the provider defaults.

## Risks / Trade-offs

- **[A mask spanning much of the photograph is inpainted at 512 and enlarged, so the fill is soft]** → The spike
  measured this only for a ~1% mask. Accept for this slice, and record the softness. LaMa's own answer, refinement,
  is too slow. A later change could add a second pass at a higher scale.
- **[Repeating patterns bring back ghost objects]** → A model limitation, seen on the button grid. No mitigation here.
- **[Growth erases detail near a small object]** → Growth is 8 px at the model's scale, the smallest value that cleaned
  the seam in the spike. It is not exposed to the user in this slice.
- **[FP16 overflows in the residual stream]** → D3's measurement keeps those nodes in FP32. If FP16 still fails the
  acceptance, the task records why and the closest-passing build ships, per the project rule that FP16 must ship.
- **[ORT's CoreML provider declines an op that coremltools accepted]**, for example reflection `Pad` modes or a
  `Gather` → The partition task reads the provider's verbose log and rewrites the op, as slice 1 did. The task is
  done only at one partition.
- **[Connected components on a 12 MP mask cost time]** → A single union-find pass over `u8` is linear. The tests
  bound it on a 4096² mask.
- **[The new family ripples into `gui` through `APPLY_ORDER`]** → D9 keeps it to compile-level filters, checked by
  `gui`'s existing Settings and Autopilot tests.

## Migration Plan

- Nothing is persisted with the new family.
- Upgrading only adds a family. Older settings files have no Object Removal key and read leniently, as today.
- Rolling back is removing the family. Nothing outside the chain refers to it.
