## Why

Object Removal's Auto tool turns a click on the photograph into the outline of the object under it. Slice 1 settled
the model: SlimSAM-77, published as **Los Angeles** in four files, `dt_losangeles_{encoder,decoder}_{fp32,fp16}.onnx`.
Nothing in `opai` can run it yet, and nothing can hold a mask. Slices 3 and 4 (the dialog and the Auto tool) both
need these, so this slice puts the engine and the mask type in `opai` before any GUI work starts.

## What Changes

- **Los Angeles joins the detection family** as `DetectionVariant::LosAngeles(FloatPrecision)`, beside New York. Its
  two graphs resolve to `dt_losangeles_encoder_<p>` and `dt_losangeles_decoder_<p>`. The catalogue lists it, with one
  parameter of a new kind, **a point on the photograph**, which is supplied by a click rather than by a control.
- **BREAKING (public API):** `Detection` becomes generic over its result, and so does `Opai::execute`:
  - `Detection::newyork(p)` returns `Detection<Faces>`, and executing it returns `Faces` as before.
  - `Detection::losangeles(p, point)` returns `Detection<Silhouette>`, and executing it returns the object under the
    point.
  - `Opai::execute` takes any `DataOperation` and returns `Executed<O::Output>`, so the result type still follows
    from the model being named.
  - `Analysis` stays the carrier for storing, serializing and reporting an analysis, and gains a second arm.
  - `Detection::newyork` no longer returns `Analysis` directly; `.into()` gives one.
- **Interactive segmentation, a port of `react-canvas-ai`'s pipeline:**
  - The photograph is letterboxed into 1024×1024 and normalised with the ImageNet statistics.
  - The click is mapped into that frame.
  - The best of the three masks is picked by its IoU score.
  - The logits are cropped to the unpadded region and ramped into 8-bit coverage, whose half level is logit 0.
  - The result is upscaled bilinearly and its edge sharpened back to about 1.5 px.
- **The photograph is encoded once and the encoding is kept:**
  - Every click on the same photograph runs only the decoder.
  - Concurrent requests for the same encoding share one encoder run.
  - The encoding is dropped with the sessions: on release, or 15 minutes after its last use.
- **`Opai::prepare`** installs a detection variant's graphs, with progress, and opens their sessions. For Los Angeles
  it also encodes the photograph, so the Auto tool's first click pays only for the decoder (slice 4's progress chip).
- **A click's result is not stored in the run cache.** A decoder pass (about 3–4 ms on CoreML) is cheaper than a
  store round trip, and hover previews produce a stream of single-use points. New York's faces are still stored.
- **`Mask`:**
  - It holds 8-bit coverage at the original photograph's own pixel size and orientation, so it is unaffected by
    framing. SAM encodes the unframed photograph, and `gui` frames the mask for display just as it frames the
    pixels.
  - A silhouette can be added to it or subtracted from it, and it can be cleared.
  - It **exports as a binary black-and-white image**: a pixel is white where its coverage is at least half (≥ 128).
    The image is 8-bit grayscale holding only 0 and 255, which the existing encoders write as PNG.

## Capabilities

### New Capabilities

- `object-selection`: turning a point on a photograph into the silhouette of the object under it with Los Angeles
  (preprocessing, point mapping, best-mask choice, coverage and its upscaling), keeping one encoding per photograph,
  preparing ahead of the first click, and the `Mask` a selection is accumulated into and exported from.

### Modified Capabilities

- `models`: the detection family gains Los Angeles. Detection produces faces from New York and a silhouette from
  Los Angeles. The catalogue publishes a point-kind parameter, and a row requiring a point is built with one.
- `data-inference`: the result type is generic over the operation, with a second binding (Los Angeles → silhouette).
  An operation may declare that its result is not kept, and a Los Angeles click declares exactly that.

## Impact

- **Crates:**
  - **`opai`:** the variant, the generic `Detection` and `execute`, `prepare`, the Los Angeles pipeline, the
    encoding store, `Silhouette` and `Mask`, and their docs.
  - **`gui` and `cli`:** only the call sites the `Detection::newyork` return type moves (`.into()` where an
    `Analysis` is wanted). No user-visible change; the dialog is slice 3 and the Auto tool slice 4.
  - Everything is in `opai` because both front ends could use it: a CLI could cut a mask from a point as readily as
    the dialog does.
- **`rust-sak`:**
  - `ai` opens and installs the graphs, through the existing session and install path.
  - `image` writes the exported mask.
  - `memo` was considered for the encoding store and rejected (see design.md D6). It stores serialized bytes, so
    every click would deserialize the 8 MiB encoding. The store has to hold the live tensors.
  - Nothing in `rust-sak` needs extending.
- **New crates:** none.
- **Models:** the four Los Angeles files already published in slice 1. Nothing is uploaded.
- **Task estimate:** 13. This is slice 2 of 4 (see design.md, Slices).
