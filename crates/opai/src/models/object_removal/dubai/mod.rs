//! Dubai: Big-LaMa (`advimman/lama`), exported at a fixed 512x512. It runs through the family's pipeline
//! ([`super::pipeline`]); what is Dubai's own is its graph and the execution-provider profile measured for it.

use crate::models::precision::Precision;
use rust_sak::ai::{CoreMlComputeUnits, Tuning};

/// The execution-provider tuning measured for this model.
pub(crate) fn profile(_precision: Precision) -> Tuning {
    Tuning {
        // CoreML off the Neural Engine, at both precisions. Measured on an M2 Max with ONNX Runtime 1.30.0 (export task
        // 1.5, 512² pass, median of 5):
        //
        // - FP16 on `ALL` was the fastest (75-80 ms) and the only **inaccurate** setting: 4.7/255 mean over the masked
        //   area against FP32, where `CPUAndGPU` is 0.63/255 — the Neural Engine path, which `CPUAndNeuralEngine`
        //   alone runs accurately but at 325 ms with a 90 s first compile.
        // - FP16 on `CPUAndGPU`: 88 ms. FP32 on `CPUAndGPU` and on `ALL`: 94 ms either way (an FP32 MLProgram cannot
        //   reach the Neural Engine), with the session building faster on `CPUAndGPU`.
        // - `FastPrediction` specialization made no difference on the GPU, so it stays at the default.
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
        // Measured in the export's task 1.5: FP16 on `ALL` reached 4.7/255 over the masked area against FP32, where
        // `CPUAndGPU` is 0.63/255; FP32 runs no faster on `ALL`. Dropping this ships a visibly worse FP16 removal.
        for precision in FloatPrecision::ALL {
            let profile = ObjectRemovalVariant::Dubai(precision).profile();

            assert_eq!(profile.coreml_compute_units, CoreMlComputeUnits::CpuAndGpu, "{precision:?}");
            assert_eq!(profile.coreml_specialization, Tuning::default().coreml_specialization, "{precision:?}");
        }
    }
}
