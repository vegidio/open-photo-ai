//! Abu Dhabi: MAT, the Mask-Aware Transformer (`fenglinglwb/MAT`), with its Places-512 FullData weights, exported at a
//! fixed 512x512. It runs through the family's pipeline ([`super::pipeline`]); what is Abu Dhabi's own is its graph and
//! the execution-provider profile measured for it.
//!
//! # The graph (`object-removal-7-abu-dhabi`, export tasks 1.1–1.5)
//!
//! - **Weights.** `MAT_Places_512_FullData_G.pth`, a plain `state_dict` of MAT's generator with no `noise_strength` or
//!   `noise_const`: the noise-free conversion other inpainting tools ship, rather than MAT's published `.pkl`.
//! - **Licence.** The weights are **CC BY-NC 4.0** (non-commercial), accepted for this project.
//! - **Contract.** The family's: `image` and `mask` in `[0, 1]` with 1 = remove, `output` in `[0, 1]`. MAT's `[-1, 1]`
//!   range and its 1 = known mask are converted inside the graph.
//! - **Deterministic.** MAT draws a latent, injects noise and calls dropout at inference. The graph holds `ws` from one
//!   latent (seed 240), zero noise, and one draw of both dropout masks (seed 240) as constants, so it has no random op
//!   and a run on one execution provider always gives the same pixels. Another dropout draw would move the fill by
//!   about 5/255 on average; this one was reviewed by the user.

use crate::models::precision::Precision;
use rust_sak::ai::{CoreMlComputeUnits, Tuning};

/// The execution-provider tuning measured for this model.
pub(crate) fn profile(_precision: Precision) -> Tuning {
    Tuning {
        // CoreML on the CPU and GPU, at both precisions. Measured on an M2 Max with ONNX Runtime 1.30.0 (export task
        // 1.5, 512² pass, median of 5):
        //
        // - FP16 on `CPUAndGPU`: 116 ms, 0.15/255 mean over the masked area against PyTorch FP32.
        // - FP16 on `ALL`: 272 ms — part of the graph goes to the Neural Engine and it is 2.3x slower;
        //   `CPUAndNeuralEngine` alone took 1.45 s and drifted to 0.65/255.
        // - FP32 on `CPUAndGPU` and on `ALL`: 125-127 ms either way, with the session building faster on `CPUAndGPU`.
        // - `FastPrediction` specialization and low-precision GPU accumulation changed nothing, so both stay default.
        coreml_compute_units: CoreMlComputeUnits::CpuAndGpu,
        // CUDA and TensorRT were not measured for this model, so they stay on the runtime's defaults.
        ..Tuning::default()
    }
}

#[cfg(test)]
mod live;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::object_removal::ObjectRemovalVariant;
    use crate::models::precision::FloatPrecision;

    #[test]
    fn the_profile_keeps_coreml_off_the_neural_engine_at_both_precisions() {
        // Measured in the export's task 1.5: FP16 on `ALL` ran at 272 ms against 116 ms on `CPUAndGPU`, and FP32 is no
        // faster on `ALL`. Dropping this makes every Abu Dhabi removal on a Mac more than twice as slow.
        for precision in FloatPrecision::ALL {
            let profile = ObjectRemovalVariant::AbuDhabi(precision).profile();

            assert_eq!(profile.coreml_compute_units, CoreMlComputeUnits::CpuAndGpu, "{precision:?}");
            assert_eq!(profile.coreml_specialization, Tuning::default().coreml_specialization, "{precision:?}");
        }
    }
}
