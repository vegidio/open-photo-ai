## Context

See proposal.md (Why). Facts this design rests on:

- **The model (slice 1, Decision).** Four published graphs. The two roles keep the Xenova tensor names, at fixed
  shapes:

  | Graph | Inputs | Outputs |
  |---|---|---|
  | `dt_losangeles_encoder_<p>` | `pixel_values [1,3,1024,1024]` | `image_embeddings`, `image_positional_embeddings`, each `[1,256,64,64]` |
  | `dt_losangeles_decoder_<p>` | `input_points [1,1,1,2]` f32, `input_labels [1,1,1]`, both embeddings | `iou_scores [1,1,3]`, `pred_masks [1,1,3,256,256]` |

  **`input_labels` is INT64** in both published decoders (task 1.1 read it from the graphs; FP32 and FP16 declare
  identical I/O, with every other input and output FLOAT). The runner still builds each input in the dtype the graph
  declares rather than assuming this.
  - **Measured on CoreML (`ALL`), encoder / click:** FP32 76 / 4.10 ms, FP16 65 / 3.27 ms. Every graph is one partition.
  - **`CPUAndNeuralEngine`** makes the FP16 decoder's scores collapse, so it must never be configured.
  - **The FP16 decoder's accepted quality exception:** minimum IoU 0.818 against FP32 on CoreML, at one near-tied point.
- **The reference pipeline** is `react-canvas-ai`'s `internal/sam/` (`preprocess.ts`, `postprocess.ts`, `engine.ts`),
  read in full for this design. The `object-selection` spec restates its behaviour.
- **How `opai` runs a non-image model today:**
  - `Opai::execute(&Picture, &Analysis, ExecuteOptions) -> Executed<Faces>`.
  - It is monomorphised over the sealed `DataOperation` (`sealed::DataModel { type Output; as_subject; pipeline }`),
    but `Analysis` is the only implementor, and its comment records that a second arm "would force a generic bound
    back onto it".
  - A pipeline is a `DataPipeline<B>` (`run(&DynamicImage, &[SessionHandle], progress, cancelled)`).
  - Sessions are acquired through `inference::acquire`, which installs with progress. They are resident, `Arc`-owned,
    and swept 15 minutes after last use.
- **Framing is `gui`'s.** `gui/src/images/crop.rs` keeps `Crop`, `frame` and `cropped` in the front end on purpose.
  The user chose that SAM encodes the **unframed** photograph, so nothing here knows about framing.
- **No front end builds `Detection::new` or matches `Analysis::Detection`.** The `Detection::newyork` /
  `Detection::for_face_recovery()` call sites (27 across the three crates) are the churn.

## Goals / Non-Goals

**Goals:**

- `Opai::execute` generic over the operation, with Los Angeles beside New York in one family.
- A Los Angeles pipeline that reproduces `react-canvas-ai`'s selections, with one encode per photograph shared by every
  click.
- A `Mask` type the dialog (slice 3) and the Auto tool (slice 4) build on unchanged.

**Non-Goals:**

- Brush painting. A stroke is a GUI gesture rasterised in screen-sized brush units, and slice 3 does it on the mask's
  coverage buffer.
- Framing a mask, mapping a click through a framing, or any view. These are slices 3 and 4, in `gui`.
- Several points, box prompts or negative points. The graphs are fixed at one positive point (slice 1, D3). "Remove
  this object" is a subtraction of a positive selection, as in the reference.
- Removing the object (inpainting). No slice of this series does it.
- A CLI command. The engine is in `opai`, so a later change can add one without touching it.

## Decisions

### D1. `Detection<O>`: generic over its result, with constructors as the only door

`Detection` gains a type parameter naming its output: `Detection<Faces>` and `Detection<Silhouette>`. It holds its
`DetectionVariant` and, for `Silhouette`, the point. The fields stay private.

- **Constructors:**
  - `Detection::newyork(p) -> Detection<Faces>`;
  - `Detection::losangeles(p, point) -> Detection<Silhouette>`;
  - `Detection::for_face_recovery() -> Detection<Faces>`.
  - `Detection::new` becomes `pub(crate)`, because no front end calls it and the public form could pair Los Angeles
    with `Faces`.
- **`sealed::DataModel` is implemented for both instantiations,** each with its own `Output` and pipeline arm. So
  `execute(&Detection::losangeles(..))` returns `Executed<Silhouette>` and cannot return anything else. That is the
  data-inference requirement, and it is enforced at compile time.
- **`Analysis` stays the carrier for keeping, serializing and reporting,** with arms `Detection(Detection<Faces>)` and
  `Selection(Detection<Silhouette>)`. It answers the same five questions, and it is what `Subject::Analysis` holds.
  It no longer implements `DataModel`, because one carrier with two outputs would have to return an enum.
  `From<Detection<_>> for Analysis` covers the call sites that want the carrier.
- **Alternatives rejected:**
  - An `Output` enum. The user ruled it out, and it would make every caller match on a variant they already named.
  - A separate type outside the detection family. The user chose `DetectionVariant`.
  - A runtime refusal of "Los Angeles, faces". This is what `Detection::new` going crate-private avoids.

### D2. The catalogue gains a point parameter

- **The new kind:** `ParameterKind::Point`, named `"point"`, a parameter supplied by a click, with no range.
- **Building a row:** `ParameterValues` gains an optional point. Building Los Angeles without one fails with
  `BuildError::MissingParameter { name: "point" }`, because there is no neutral point to default to, unlike the
  neutral strength the other parameters fall back on.
- **Where a built row goes:** into `Subject::Analysis(Analysis::Selection(..))`.
- **No chooser gains a row in `gui`:** the GUI settings already exclude `Family::Detection`, as their tests assert.

### D3. Artifacts, profile and identity

- **Names:** the graphs are `ArtifactId::suffixed(Detection, "losangeles", "_encoder" | "_decoder", p)`, the same
  pattern Osaka uses. `required_artifacts` lists the encoder, then the decoder.
- **Profile:** CoreML is on the defaults slice 1 measured (MLProgram, `ALL` compute units), and must never use
  `CPUAndNeuralEngine`. A test pins that, with the slice 1 finding as its reason. CUDA and TensorRT stay on the
  defaults, untested here.
- **Cache tag and identity:** a Los Angeles operation's tag carries the point quantised to hundredths, as a `Face`'s
  coordinates are. So two points closer than that compare equal. The tag is used for identity and the log, not for
  the store (D7).

### D4. Module layout

| Path | Tier | What |
|---|---|---|
| `models/detection/losangeles/mod.rs` | model | the row, profile, sessions, the `DataPipeline` |
| `models/detection/losangeles/preprocess.rs` | model | letterbox, ImageNet normalisation, point mapping |
| `models/detection/losangeles/postprocess.rs` | model | best-mask pick, crop to the unpadded region, logit ramp, bilinear upscale, rim sharpening |
| `models/detection/losangeles/silhouette.rs` | model | `Silhouette` (public, re-exported) |
| `image/mask.rs` | crate image vocabulary | `Mask` (public): coverage, add/subtract, clear, binary export |
| `pipeline/session.rs` | every family | a runner taking several named inputs (today's helpers take one positional input) |
| `pipeline/retained.rs` | every family | the encoding store (D6) |
| `inference/prepare.rs` | orchestration | `Opai::prepare`'s driver |

- **Why `Mask` is under `image/`:** it is a picture-shaped value in the photograph's pixels. It is not one model's
  output, and the future removal family consumes it too.
- **How the two types meet:** `Silhouette::add_to(&mut Mask)` and `subtract_from`. These keep the dependency pointing
  from `models` to `image`.

### D5. The pipeline, step by step (`object-selection` spec)

1. **Encoding.** Get the photograph's encoding from the store (D6), or compute it:
   1. Resize the longer side to 1024 with `image`'s Triangle filter, the filter slice 1's harness validated against.
   2. Normalise each channel into a zeroed 1024² CHW buffer.
   3. Run the encoder.
   4. Keep both embeddings and the resized size.
2. **Point.** Outside `[0,w)×[0,h)`, return an empty `Silhouette` without touching the decoder. Otherwise map it with
   `x · resized_w / w`, which is `imagePointToInputSpace` with the target being the photograph itself.
3. **Cancellation.** Check it, then run the decoder through the multi-input runner, with tensors addressed by name
   only. Pick the highest `iou_scores` entry.
4. **Silhouette.** Crop the chosen logits to `round(256·resized/1024)` and ramp them to `u8` with
   `ceil(127 + logit·16)`, clamped. Record the low-resolution bounds.
   - A `Silhouette` keeps that **low-resolution coverage** (at most 64 KiB), the score, the photograph's size and the
     bounds. It is cheap to produce at pointer rate.
   - `render(width, height)` does the bilinear upscale and the rim sharpening (`gain = mean scale / 1.5`, about
     127.5, only inside the grown bounds). Slice 4 renders the hover outline at display size this way.
   - `add_to` and `subtract_from` render at the mask's size.
   - `bounds()` gives the grown box in the photograph's pixels.

**Ported, not invented.** Each constant (ramp ±8, `ceil` about 127, 1.5 px, a 2 px slack) is named after the reference
constant it copies, and the pure steps are tested against hand-computed values.

### D6. The encoding store: a small store owned by the backend

The store lives in `pipeline/retained.rs`. It is a keyed, in-memory store of `Arc<dyn Any + Send + Sync>`, with a
single flight per key. The `Backend` owns it (`Opai`'s inner, beside `Sessions`), and `DataPipeline::run` gains a
`&Retained` argument, which New York ignores.

- **Key:** picture identity, encoder `ArtifactId` and the provider the encoder session was built on. An encoding from
  one provider is never decoded beside another's.
- **Value:** `Arc<Encoding>`, the two `[1,256,64,64]` f32 tensors (8 MiB) and the resized size.
- **Single flight:**
  - The first caller computes. Concurrent callers for the key block on the same slot; the run is already on a blocking
    thread.
  - A failure, or a cancellation before the encoder ran, empties the slot, so the next caller recomputes.
  - A cancellation that arrives **after** the encoder finished depends on the caller. A run keeps the encoding: its
    point was superseded, not the photograph, and the next point would pay for the same encode again. Its own
    cancellation is then seen at the checkpoint before the decoder. A preparation discards it, because a cancelled
    preparation is a dialog that closed, and it keeps nothing.
  - A waiter whose own token is cancelled stops waiting and returns `Cancelled`. The computation it was waiting on
    continues and is kept. This is the reference's per-caller signal.
- **Lifetime, the same as the sessions':**
  - `Opai::release_sessions` clears it.
  - The existing idle sweep removes entries unused for 15 minutes.
  - The store holds at most **4 photographs** (32 MiB), least recently used first. The dialog works on one photograph
    at a time, and 4 covers going back and forth between open images.
- **Why the backend owns it and the model doesn't:** models own no resource (the layout rule). A model-level `static`
  would outlive `release_sessions` and be shared between test `Opai`s.
- **Why `pipeline/` and not the model directory:** the instance hangs off `Backend`, a contract every family
  implements, and the dependency rule bars `pipeline/` from naming a model type. Holding type-erased values is what
  lets it own one model's data without naming it.
- **Alternatives rejected:**
  - **`rust-sak::memo` (memory tier).** It stores serialized bytes, so every click would deserialize 8 MiB, and hover
    calls at pointer rate.
  - **The disk run cache.** It writes 8 MiB per photograph to disk for a 65–700 ms encode.
  - **Extending `rust-sak`:** a typed in-process object cache is a reasonable general utility, but the single-flight
    semantics here (a cancellable waiter, a discarded failure) are tied to this crate's run model. This stays local;
    nothing is pushed to `rust-sak`.

### D7. `execute` honours a declared "not kept"

`sealed::DataModel` gains `fn kept(&self) -> bool`, defaulting to `true`. `Detection<Silhouette>` returns `false`.
`execute` then decides its `RunCache` as it does for `ExecuteOptions::cache == false`. This is one existing branch,
not a second path. The data-inference requirement records why.

### D8. `Opai::prepare`

The signature is `prepare(&Picture, DetectionVariant, Option<ExecuteOptions>) -> Result<ProviderReport, InferenceError>`.
It takes the **variant** (which carries the precision), not an operation, because no point exists yet when the dialog
opens.

1. Acquire every session through `inference::acquire`, with the same progress reporting, cancellation and install
   path as a run. Install is the head of the bar, and opening is the rest.
2. Call the pipeline's `prepare` hook, a default no-op that Los Angeles overrides to fill the encoding store.

- **For New York,** preparing is install and open, which is useful and free.
- **Ownership:** the handles are dropped when `prepare` returns, and the sessions stay resident under the cache's own
  15-minute rule.
  - A click within that window finds them resident.
  - A click after it rebuilds them, and still finds the encoding if its own sweep has not run. It re-encodes if it
    has. Both are correct, and only slower.
  - `prepare` does not pin anything, because pinning would need a release call that a dialog closing by any route
    would have to remember.

### D9. What runs where

| Crate | This slice |
|---|---|
| `opai` | Everything above |
| `gui` | Call-site updates for `Detection::newyork` / `for_face_recovery` returning `Detection<Faces>` (`.into()` where an `Analysis` or `Subject` is built). No view, no i18n. |
| `cli` | The same call-site updates, nothing else |

- **`rust-sak` features used:**
  - `ai`, through the existing session layer;
  - `image`, for writing the exported mask: `Luma8` PNG, which it encodes losslessly.
- **No new crate.** The resize uses `image`, already a dependency.

### D10. Validation in Rust on CPU and CoreML

The project rule says every ONNX build is tested from Rust on both providers. Live tests, ignored by default like the
existing `inference/live.rs` ones and run with the installed runtime, cover FP32 and FP16 on CPU and on CoreML, on
`fixtures/test.dat` at the 9 grid points of slice 1. Each test asserts:

- every point gives a non-empty silhouette, except where slice 1's reference was empty;
- best-mask IoU against FP32 on CPU, thresholded at 128:
  - FP32 CoreML ≥ 0.98;
  - FP16 CPU ≥ 0.98;
  - FP16 CoreML ≥ 0.80, which is slice 1's accepted exception, stated in the test;
- one encoder run across the 9 points (the store, counted);
- CoreML opened as **one** partition for each graph, read from the session's verbose log as slice 1 did.

There are no stubs: without the models installed, these tests are ignored with that reason (apply guidance).

## Risks / Trade-offs

- **[Risk] The published decoder's `input_labels` dtype differs from the INT8 one.**
  → Task 1 reads it from the graph. The runner builds the tensor from the graph's declared type, never from an
  assumption. Resolved: it is INT64, the same as the INT8 file's.
- **[Risk] Changing the `Detection` constructor's return type breaks the documented public API.**
  → It is marked BREAKING in the proposal. The doctests on `execute` and `DataOperation` are rewritten. Every call
  site is in this workspace.
- **[Risk] Triangle resize differs from a browser canvas by up to 3/255** (slice 1, task 3.1), so masks are not
  bit-identical to `react-canvas-ai`'s.
  → This is the same filter slice 1 measured its IoUs with, and the parity target is the selection, not the bytes.
- **[Trade-off] At most 4 encodings, about 32 MiB, are held outside any memory budget.**
  → Bounded and swept. The sessions themselves stay under the existing session accounting.
- **[Trade-off] Encoding the unframed photograph** gives a tight crop of a very large photograph less of SAM's 1024 px
  for small objects. This was the user's choice (no framing logic in `opai`, and no re-encode on reframe). A later
  change could encode the framed region instead, behind the same API.
- **[Risk] A waiter blocking on another caller's encode holds a blocking-pool thread.**
  → It waits at most one encode (≤ 1 s on CPU), and the pool is sized for whole-image runs.

## Migration Plan

This is a library API change inside one workspace, with no persisted format affected: `Analysis` keeps its
`Detection` arm's serde shape and only gains an arm. Rollback is reverting the change.

## Platforms and providers

- **To be validated in this slice:** macOS on Apple Silicon, with the CPU and CoreML providers (D10).
- **Untested here:** CUDA and TensorRT on Windows and Linux, and the CPU provider on x86-64. The fixed-shape, opset-18
  graphs are expected to run there unchanged. The pure pre- and post-processing tests run on every platform's CI.

## Slices

| # | Slice | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `object-removal-1-model` | SlimSAM-77 re-exported at opset 18 (FP32 and FP16), compared with the INT8 pair on CPU and CoreML. The re-exported builds were chosen and published. | nothing | **done** |
| 2 | `object-removal-2-engine` | `opai`: Los Angeles as a second `DetectionVariant`; a generic `Detection<O>` and `execute`; `prepare` (install with progress, open, encode); the ported pre- and post-processing; one kept encoding per photograph; `Silhouette`; `Mask` in the unframed photograph's pixels, with add, subtract, clear and a binary export at 50% coverage | 1 | **current (this change)** |
| 3 | `object-removal-3-dialog` | `gui`: Object Removal in the add menu (first) and as a list row that changes no output yet; a per-image mask store; the 20a dialog with zoom and pan; Paint and Erase with a brush sized in screen pixels (4–200, default 40); mask colour through GPUI-Kit's `ColorPicker` and opacity (default red, 50%); Clear; undo and redo on the keyboard; the last-used mode, tool, size, colour and opacity remembered in `gui-settings.json`; i18n in every locale. The mask is framed for display through `gui`'s `Crop`. | 2 (`Mask`) | pending |
| 4 | `object-removal-4-auto` | `gui`: the Auto tool. When the dialog opens, `Opai::prepare` downloads and loads the models behind a bottom-left progress chip (20b). Hovering previews an outline (`Silhouette::render`, cancelling superseded points). Clicking adds an object, or in Erase mode subtracts it. Clicks are mapped back through the framing into the photograph's pixels. | 2, 3 | pending |
