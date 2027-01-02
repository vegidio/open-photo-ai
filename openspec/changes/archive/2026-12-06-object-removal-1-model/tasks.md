## 1. FP32 export

- [x] 1.1 Set up a `uv` environment in the session scratchpad with `torch`, `transformers`, `onnx`, `onnxsim`,
      `onnxruntime` and `onnxconverter-common`. Load `Zigeng/SlimSAM-uniform-77` as a Transformers `SamModel`, and
      run it in PyTorch on `fixtures/test.dat` at the 9 grid points, using `react-canvas-ai`'s preprocessing (design
      D1). Check the PyTorch masks against the published INT8 pair's masks at the same points: at most points the IoU
      should be at least 0.9, which proves it is the same checkpoint. Save the PyTorch embeddings, scores and masks as
      the parity reference.
      > Done. `uv` env (torch 2.15, transformers 5.26, onnx 1.23.2, onnxsim 0.8.1, onnxruntime 1.32). `fixtures/test.dat`
      > is 640x640, so it resizes to 1024x1024 with no padding. The 9 points are at 1/4, 1/2 and 3/4 of each axis. INT8 vs
      > PyTorch best-mask IoU: 0.985, 0.872, 0.986, 0.979, 0.862, 0.968, 0.994, 0.691, 0.994 (6/9 >= 0.9). The three misses
      > are a tiny mask (pt4, 224 px at 256²), a different pick among near-tied candidates (pt1, pt7), or both. Same-index
      > IoU on the large masks is 0.93-0.99, so it is the same checkpoint. Reference saved as `ref/torch_fp32.npz`.
- [x] 1.2 Export the vision encoder at opset 18 with the fixed input shape `[1,3,1024,1024]` and the INT8 file's
      tensor names, then run `onnxsim` (design D2–D4). Check against PyTorch on CPU with onnxruntime: the maximum
      absolute error of `image_embeddings` and `image_positional_embeddings` should be below 1e-3. Record the node
      count before and after simplification.
      > Done. Encoder: 3527 nodes before onnxsim, 641 after (with the 1.4 rewrites; 3139 -> 545 before them). Max |d|
      > vs PyTorch: `image_embeddings` 3.6e-6, `image_positional_embeddings` 1.2e-7 (the PE is a folded constant).
      > 28.9 MB.
- [x] 1.3 Export the prompt encoder and mask decoder at opset 18, with fixed shapes (one point) and the INT8 file's
      tensor names, then run `onnxsim`. Check against PyTorch at all 9 points: `iou_scores` should be within 1e-3,
      and the best mask's IoU with the reference should be at least 0.99.
      > Done. Decoder: 453 nodes before onnxsim, 292 after. `iou_scores` max |d| <= 1.3e-5, mask logits max |d| <= 1.9e-3,
      > best-mask IoU 1.0 at all 9 points.
- [x] 1.4 Load each FP32 graph with the CoreML provider (MLProgram) and verbose logging, and read its partition count
      (design D5). Where it is more than 1, fix the export around the unsupported operator and repeat 1.2/1.3's
      parity check. Done when both graphs report exactly 1 partition. Record the operators found and the fixes.
      > Done. Partition counts as first exported: encoder 29, decoder 3. Fixes (monkeypatches applied before export,
      > numerically identical at batch 1):
      > - Encoder window partition/unpartition: 6-D Reshape (CoreML max rank 5) -> drop the fixed batch-1 axis, 5-D.
      > - Encoder decomposed rel-pos: `Einsum` (unsupported) -> two batched `MatMul`s.
      > - Decoder prompt encoder: bool `Unsqueeze`/`Where`, then float `Equal` (both unsupported) -> float labels and an
      >   exact integer indicator `relu(1-(l-v)^2)`. Also the in-place coordinate scaling (`ScatterND`) -> a division.
      >
      > After the fixes: encoder 1 partition, 636/636 nodes; decoder 1 partition, 280/280 nodes.

## 2. FP16 builds

- [x] 2.1 Make the FP16 encoder following design D6:
      1. Expose every intermediate of the FP32 graph and run it on CPU on `fixtures/test.dat`.
      2. Keep in FP32 (Cast in and out) every node whose output exceeds 16384, and every reduction or `MatMul` over
         more than 4096 elements.
      3. Convert the rest, with the input and output nodes kept FP32.

      Check that a CPU run with everything exposed has no non-finite intermediate and none above 16384, and that the
      embeddings match FP32 on CPU and on CoreML. Record which nodes stayed FP32.
      > Done. No node meets the FP32-keep rule: the largest intermediate is 53.2, and no contraction exceeds 4096 (the
      > global-attention `attn@V` contracts over exactly 4096). All 661 FP16 tensors are finite and at most 53.2. Against
      > FP32, `image_embeddings` has cosine 0.999998, max |d| 0.0018 on CPU and 0.0029 on CoreML. 14.6 MB.
- [x] 2.2 Make the FP16 decoder the same way, with the scan run over all 9 points. Check that it has the same absence
      of non-finite or above-16384 intermediates, and that the best mask's IoU with FP32 is at least 0.98 at every
      point on CPU and on CoreML.
      > Done, with the bar NOT met at every point; the user accepted that (see below). Kept FP32 (6 nodes): the 3
      > token-to-image attention `q·kᵀ` MatMuls (|out| up to 47,682) and, so that no FP16 tensor crosses 16384 on the way
      > back, their scaling `Mul`s (about 12k). onnxconverter-common left `/prompt_encoder/Cast` targeting FLOAT under an
      > FP16 output type, so it is retargeted after conversion. Scan: 280 FP16 tensors, all finite, max 11,896.
      > Best-mask IoU against FP32 (FP32 embeddings): CPU min 0.992. CoreML min 0.818, at pt7 (a 112 px mask, scores
      > nearly tied); the other 8 points are 0.987-1.0. End to end (FP16 encoder + decoder) against FP32 on CoreML: min
      > 0.962 at pt4 (25 px), pt7 0.991. Tried, none reaching 0.98 at pt7 on CoreML: keeping the mask head (0.855), the
      > whole post-transformer tail (0.862), the attention Softmax (0.868) or Softmax + attn·V (0.911), each block alone
      > (0.78-0.97), and the whole two-way transformer (174/292 nodes, 0.974). FP32 itself moves pt7 to 0.896 under a
      > 3/255 input rounding change. For comparison, the INT8 pair's worst point against PyTorch is 0.691.
      > **Decision (user):** use the re-exported FP32 and FP16 builds, with this rule-based FP16 decoder.
- [x] 2.3 For all four re-exported graphs, check the single CoreML partition, and check that the compiled CoreML
      cache holds essentially all the weight bytes in `weights/weight.bin`, with `model.mil` at most a few MB. Fix any
      inlining before going on.
      > Done. All four graphs are 1 CoreML partition with every node supported: encoder FP32 636/636, FP16 638/638;
      > decoder FP32 280/280, FP16 294/294. The first compiled cache inlined weights: `model.mil` was 64 MB (encoder)
      > and 61 MB (decoder), against 7.9 and 4.6 MB in `weight.bin`. The cause was ORT's CoreML builder lowering
      > `Gemm(transB=0)` to `linear` and writing the transposed B inline. Fix: store every Gemm weight pre-transposed with
      > `transB=1` (48 in the encoder, 47 in the decoder; `fix_gemm.py`, run by both export scripts). Now `model.mil` /
      > `weight.bin`: encoder FP32 0.42 / 24.5 MB, FP16 0.39 / 12.3 MB; decoder FP32 0.21 / 20.4 MB, FP16 0.20 / 10.2 MB.
      > The encoder's remaining ~4 MB is the constant positional-embedding output, which no node computes.

## 3. Comparison in Rust

- [x] 3.1 Create a scratch cargo binary in the scratchpad (design D7) with `ort =2.0.0-rc.15` (`load-dynamic`) loading
      the app's installed ONNX Runtime 1.30.0, and `image`. Port `react-canvas-ai`'s preprocessing, its point mapping
      and its best-mask pick. Selected by flags: the build (int8, fp32 or fp16) and the provider (cpu, or coreml with
      a compute-units option). Check that it reproduces 1.1's INT8 masks at the 9 points.
      > Done. `bench/` in the scratchpad: `ort =2.0.0-rc.15` (`std`, `load-dynamic`, `api-30`, `coreml`) loading
      > `~/Library/Application Support/io.vinicius.ai/onnx/1.30.0/libonnxruntime.1.30.0.dylib`, and `image =0.25.10`. CoreML
      > is configured with the app's option keys. Flags: `--build`, `--provider`, `--units`. Its resize (`image`
      > Triangle) differs from PIL by up to 3/255, so the PyTorch and INT8 references were regenerated from the harness's
      > own input tensor. It reproduces Python onnxruntime's INT8 masks exactly: IoU 1.0 at all 9 points.
- [x] 3.2 Run the full matrix:
      - builds INT8, FP32 and FP16;
      - providers CPU and CoreML, with FP16 also tried at CoreML `CPUAndGPU` and `ALL`.

      Measure:
      - session build time, cold and warm;
      - encoder median of 5 runs;
      - decoder median and p95 of 50 runs;
      - the best mask's IoU with PyTorch FP32 at each of the 9 points;
      - file sizes.

      Check that every run finishes, and that the results table is written to `RESULTS.md` in the scratchpad, with
      the machine, the runtime version and the date.
      > Done. Seven runs (INT8, FP32 and FP16 on CPU and CoreML `ALL`, plus FP16 on CoreML `CPUAndGPU`); all finished
      > and produced results. INT8 on CoreML intermittently aborts at process exit, after printing
      > (`recursive_mutex lock failed`, ONNX Runtime shutdown order). CoreML medians, encoder / click: FP32 76 / 4.10 ms,
      > FP16 65 / 3.27 ms, INT8 471 / 15.9 ms. Mean / min IoU against PyTorch: FP32 1.000 / 1.000, FP16 0.987 / 0.912,
      > INT8 0.927 / 0.722. Table in `RESULTS.md` (scratchpad), with the machine, runtime 1.30.0 and the date.
- [x] 3.3 If FP16 on CoreML is slower than FP32, try at least two further things (for example a different FP32-kept
      set, or MLProgram against NeuralNetwork) and add the outcome to `RESULTS.md`. The FP16 builds ship regardless.
      Check that `RESULTS.md` states what was tried and the effect of each.
      > Done; condition not met. FP16 on CoreML is faster than FP32 (encoder 65 vs 76 ms, click 3.27 vs 4.10 ms), so no
      > further variants were required. `RESULTS.md` records the variants that were run anyway: `CPUAndGPU` against
      > `ALL` (same speed, faster cold build) and `CPUAndNeuralEngine` (unusable: the FP16 decoder's scores collapse).

## 4. Decision and publishing

- [x] 4.1 Copy `dt_losangeles_{encoder,decoder}_{fp32,fp16}.onnx` and `RESULTS.md` to `~/Desktop`, then **stop and ask
      the user** whether to use the re-exported builds or the INT8 pair. Check that the files are on the Desktop and
      that their SHA-256 matches the scratchpad copies. Record the answer in this task's completion note.
      > Done. The four files and `RESULTS.md` are on `~/Desktop`, each SHA-256 matching its scratchpad copy:
      > encoder FP32 `57f35937…`, encoder FP16 `ad30a080…`, decoder FP32 `e5d79bd5…`, decoder FP16 `ee7f99da…`.
      > **Answer (user):** use the re-exported FP32 and FP16 builds.
      > The scratchpad also holds the export scripts (`export_enc.py`, `export_dec.py`, `patches.py`, `fix_gemm.py`,
      > `fp16.py`) and the harness (`bench/`); it may be cleared.

- [x] 4.2 Act on the decision (design D8):
      - **Re-exported:** after an explicit go-ahead, upload the four files to `vegidio/open-photo-ai/models` on
        Hugging Face. Check that the live listing (`/api/models/vegidio/open-photo-ai/tree/main/models`) names all
        four, with SHA-256 values matching the local files.
      - **INT8:** add a "Decision" section to design.md recording the exception: the INT8 pair is used, why, and
        the partition count measured on CoreML. Update the Slices table so slice 2 knows which build it registers.
      > Done (re-exported branch). The user uploaded the four files. The live listing
      > (`/api/models/vegidio/open-photo-ai/tree/main/models`) names all four, and each LFS SHA-256 matches its local
      > file: encoder FP32 `57f35937…` (28,931,637 B), encoder FP16 `ad30a080…` (14,551,765 B), decoder FP32 `e5d79bd5…`
      > (20,517,047 B), decoder FP16 `ee7f99da…` (10,307,181 B). The INT8 pair no longer appears in the listing.
