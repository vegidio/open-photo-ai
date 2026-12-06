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
