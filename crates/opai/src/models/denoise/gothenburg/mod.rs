//! Gothenburg: a Restormer denoiser — the execution-provider profile measured for it. The denoising it runs is the
//! shared [`filter`](crate::models::filter), with no guard.

// Deleting the model is deleting this directory plus the arms in `DenoiseVariant` that name it.
//
// `profile`'s figures were measured against a re-export that fixes two CoreML incompatibilities in the stock
// Restormer graph, worth -58.6% per tile combined (and without them FP16 is 57% slower than FP32):
//
// - 88 `ReduceL2` (from `F.normalize` in attention, 2 per block x 44 blocks): CoreML has no builder for it, so it's
//   rewritten as `Pow`/`ReduceSum`/`Sqrt`/`Clip`/`Div`, which it does support.
// - 6 `Reshape` + 3 `Transpose` (from the three `Conv` + `PixelUnshuffle(2)` downsample layers): these decompose to
//   rank-6 ops CoreML refuses, and a rank-5 rewrite doesn't help either since ORT's own builders reject it too.
//   Instead the pixel-unshuffle is folded into the convolution itself, by scattering its 3x3 kernel into a zeroed
//   4x4 kernel per output offset and running at stride 2 — reproducing the shuffle exactly in one node.
//
// Both rewrites are exact in real arithmetic (1.4e-06 vs. the stock architecture on the same checkpoint).

use crate::models::precision::Precision;
use crate::providers::profile::{cpu_and_gpu_at_fp16, with_webgpu_fp32_products_at_fp16};
use rust_sak::ai::Tuning;

/// The execution-provider tuning measured for this model, at the precision it carries: CoreML off the Neural Engine
/// at FP16, and the provider defaults at FP32.
pub(crate) fn profile(precision: Precision) -> Tuning {
    // Ported from the reference's `gothenburg.go` (not re-measured here, unlike Paris/Lyon) — acceptable since a
    // wrong CoreML-only, FP16-only setting only costs speed, never a wrong image.
    //
    // Kept off the Neural Engine at FP16, same as Moscow/Novgorod: all three share this Restormer backbone, whose
    // op mix (layer norm, reshape/transpose around channel-attention matmuls) isn't Neural-Engine-friendly, and
    // CoreML routes it there anyway by default.
    //
    // Measured on an M2 Max, macOS 26.6, ORT 1.26, per 256x256 tile, against the re-export above:
    //
    //   MLComputeUnits          FP32               FP16
    //   ALL (default)           142.5ms            179.4ms
    //   CPUAndGPU               142.7ms  (+0.1%)   133.3ms  (-25.7%)
    //   CPUAndNeuralEngine      959.5ms  (+571%)   292.7ms  (+46.7%)
    //
    // Not declared at FP32 (+0.1% there — CoreML bars FP32 from the Neural Engine anyway, so both configs compile
    // to one session).
    //
    // Sequential execution mode gains nothing at either precision (-0.4% FP32, +2.9% FP16): CoreML fuses this graph
    // into one node, leaving the inter-op pool nothing to schedule. Fast-prediction and low-precision GPU
    // accumulation measured within spread and are left at defaults.
    //
    // Re-measuring this model requires first confirming its graph is still a single CoreML partition — without the
    // two rewrites above it's 48, and every figure here would then reflect partition handoff, not compute units.
    //
    // WebGPU sums matrix products in FP32 at FP16 as correctness, not tuning. The channel-attention `q·kᵀ` product is a
    // sum over every pixel of the tile, which the plugin takes in FP16 unless told otherwise. On `fixtures/test.dat`,
    // end to end against the CPU at FP32, that leaves the photograph at 53 dB and this brings it to 78 dB. It
    // replaced a list of 22 nodes left to the CPU, which reached 69 dB and took 9% longer. Measured on an M2 Max
    // against the WebGPU plugin 0.6.0 and ONNX Runtime 1.30.1, by `models::webgpu_live`. FP32 needs nothing.
    with_webgpu_fp32_products_at_fp16(cpu_and_gpu_at_fp16(precision), precision)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::models::denoise::DenoiseVariant;
    use crate::models::precision::FloatPrecision;

    #[test]
    fn gothenburg_adds_webgpus_fp32_products_to_the_shared_fp16_profile() {
        // Asked through the variant rather than of `profile` directly, because the variant's match is the half a
        // refactor can break. What the shared profile holds is pinned once, beside it in `providers::profile`.
        assert_eq!(
            DenoiseVariant::Gothenburg(FloatPrecision::Fp16).profile(),
            with_webgpu_fp32_products_at_fp16(cpu_and_gpu_at_fp16(Precision::Fp16), Precision::Fp16)
        );
        assert_eq!(DenoiseVariant::Gothenburg(FloatPrecision::Fp32).profile(), cpu_and_gpu_at_fp16(Precision::Fp32));
    }
}
