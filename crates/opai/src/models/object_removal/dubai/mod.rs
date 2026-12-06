//! Dubai: Big-LaMa (`advimman/lama`), exported at a fixed 512x512, removing what a mask covers one region at a time.
//!
//! The model's row, its measured profile, and its pipeline:
//!
//! 1. **Validate.** A mask whose size is not the photograph's is refused before anything is loaded
//!    ([`Model::admit`]); an empty mask returns the photograph at the depth asked for, and opens no session.
//! 2. **Regions** ([`regions`]): the covered pixels' 8-connected components, each in a context box, merged where the
//!    boxes meet, in reading order.
//! 3. **Fit** ([`crop`]): the region's box resized with Catmull-Rom so its longer side is [`VIEW`], the rest of the
//!    view reflected, the padding uncovered.
//! 4. **Grow**: the mask dilated by [`GROWTH`] pixels at the model's scale, so the edge pixels an outline leaves behind
//!    go with the object; read into the view so any covered source pixel covers its target pixel.
//! 5. **Infer**: one pass; the fill read back to the box with Catmull-Rom.
//! 6. **Composite**: through `max(covered, gauss(grown, growth / FEATHER))`, at the run's depth, only where that is
//!    above zero. Nothing outside the box is touched.
//! 7. **Next region**, over the result of the ones before it.
//!
//! Each constant is the one the PyTorch spike measured (design.md, Context and D5): a 512 view was enough for objects
//! up to a large share of a 12-megapixel photograph where full resolution did not fit in memory; no growth left a
//! smudge from strap and shadow pixels just outside the mask, 16 px at full resolution (about 7.4 at the model's scale)
//! was clean, and 32 erased nearby text.

pub(crate) mod crop;
pub(crate) mod regions;

use std::sync::{Arc, OnceLock};

use image::{DynamicImage, ImageBuffer, Rgb};

use super::RemovalMask;
use crate::error::InferenceError;
use crate::models::ArtifactId;
use crate::models::precision::Precision;
use crate::pipeline::session::{NamedInput, NamedOutput};
use crate::pipeline::{Backend, DepthGeneric, Model, Shared, checkpoint, reporter};
use crate::sessions::SessionHandle;
use imaging::tensor::{Channel, Sampler, flattened};
use rust_sak::ai::{CoreMlComputeUnits, Tuning};

use regions::Rect;

/// The side of the square the graph takes and returns.
pub(crate) const VIEW: u32 = 512;

/// How many times its region's longer side the context box is, before the [`VIEW`] minimum.
pub(crate) const CONTEXT: f64 = 2.0;

/// How far the mask is grown, in pixels at the model's scale.
pub(crate) const GROWTH: u32 = 8;

/// The feather's standard deviation is the growth divided by this.
pub(crate) const FEATHER: f32 = 3.0;

/// The growth for a crop whose longer side is `longer` photograph pixels: [`GROWTH`] at the model's scale, so a region
/// shrunk more to fit the view is grown by more of the photograph's pixels. At least one.
pub(crate) fn growth(longer: f64) -> u32 {
    ((f64::from(GROWTH) * longer / f64::from(VIEW)).round_ties_even() as u32).max(1)
}

/// The graph's inputs and output, as it declares them.
const IMAGE: &str = "image";
const MASK: &str = "mask";
const OUTPUT: &str = "output";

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

/// The pipeline Dubai runs `mask` through.
pub(crate) fn pipeline<B: Backend>(
    name: String,
    artifact: ArtifactId,
    profile: Tuning,
    mask: RemovalMask,
) -> Shared<B> {
    Arc::new(Removal { name, artifact: [artifact], profile, mask, regions: OnceLock::new() })
}

/// One removal: the graph, the mask, and the regions planned from it once.
struct Removal {
    name: String,
    artifact: [ArtifactId; 1],
    profile: Tuning,
    mask: RemovalMask,
    regions: OnceLock<Vec<Rect>>,
}

impl Removal {
    /// The regions, planned on first use.
    ///
    /// The mask is decoded to one byte per pixel only while planning, and that plane is dropped as soon as the regions
    /// are known: each region's crop decodes its own rectangle from the runs ([`RemovalMask::window`]), so nothing the
    /// size of the photograph is held between runs or across a run's regions.
    fn regions(&self) -> &[Rect] {
        self.regions
            .get_or_init(|| regions::plan(&self.mask.plane(), self.mask.width(), self.mask.height()))
    }

    /// Refuses a photograph whose size is not the mask's.
    fn check(&self, width: u32, height: u32) -> Result<(), InferenceError> {
        let mask = (self.mask.width(), self.mask.height());

        if mask == (width, height) {
            return Ok(());
        }

        Err(InferenceError::MaskSize { mask, image: (width, height) })
    }
}

impl<B: Backend> Model<B> for Removal {
    /// The graph, or nothing for an empty mask: a run that removes nothing installs and opens nothing.
    fn required(&self) -> &[ArtifactId] {
        if self.mask.is_empty() { &[] } else { &self.artifact }
    }

    fn sessions(&self) -> Vec<(&ArtifactId, &Tuning)> {
        if self.mask.is_empty() { Vec::new() } else { vec![(&self.artifact[0], &self.profile)] }
    }

    fn admit(&self, input: &DynamicImage) -> Result<(), InferenceError> {
        self.check(input.width(), input.height())
    }
}

impl DepthGeneric for Removal {
    /// One model pass per region.
    fn stages(&self) -> usize {
        if self.mask.is_empty() { 0 } else { self.regions().len() }
    }

    fn run_at<T: Channel, B: Backend>(
        &self,
        input: &DynamicImage,
        sessions: &[SessionHandle<B::Session>],
        progress: Option<&dyn Fn(f64)>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ImageBuffer<Rgb<T>, Vec<T>>, InferenceError>
    where
        Rgb<T>: image::Pixel<Subpixel = T>,
    {
        let (width, height) = (input.width(), input.height());
        self.check(width, height)?;

        if width == 0 || height == 0 {
            return Err(InferenceError::Untileable { width, height });
        }

        let report = reporter(progress);
        let mut canvas = flattened::<T>(&Sampler::new(input), width, height);

        if self.mask.is_empty() {
            report(1.0);
            return Ok(canvas);
        }

        let regions = self.regions();
        let view = VIEW as usize;

        let mut image = vec![0.0_f32; 3 * view * view];
        let mut mask = vec![0.0_f32; view * view];
        let mut output = vec![0.0_f32; 3 * view * view];

        for (index, region) in regions.iter().enumerate() {
            if cancelled() {
                return Err(InferenceError::Cancelled);
            }

            let size = (region.width(), region.height());
            let crop = crop::Plane::from_fn(size.0, size.1, |x, y| {
                Rgb(canvas.get_pixel(region.x0 + x, region.y0 + y).0.map(Channel::to_unit))
            });

            let covered = self.mask.window((region.x0, region.y0), (region.x1, region.y1));

            let growth = growth(f64::from(size.0.max(size.1)));
            let grown = imaging::filter::dilate(&covered, size.0, size.1, growth);

            let fitted = crop::fitted(size.0, size.1);
            crop::image_tensor(&crop, fitted, &mut image);
            crop::mask_tensor(&grown, size, fitted, &mut mask);

            B::run_named(
                &sessions[0],
                &[
                    NamedInput { name: IMAGE, shape: &[1, 3, view, view], values: &image },
                    NamedInput { name: MASK, shape: &[1, 1, view, view], values: &mask },
                ],
                &mut [NamedOutput { name: OUTPUT, buffer: &mut output }],
            )
            .map_err(InferenceError::run(&self.name, index))?;

            let fill = crop::fill(&output, fitted, size);
            let alpha = crop::alpha(&covered, &grown, size, growth);

            for (offset, weight) in alpha.iter().enumerate() {
                if *weight <= 0.0 {
                    continue;
                }

                let (x, y) = (offset as u32 % size.0, offset as u32 / size.0);
                let (original, filled) = (crop.get_pixel(x, y).0, fill.get_pixel(x, y).0);
                let blended =
                    std::array::from_fn(|channel| weight * filled[channel] + (1.0 - weight) * original[channel]);

                canvas.put_pixel(region.x0 + x, region.y0 + y, Rgb(blended.map(T::from_unit)));
            }

            checkpoint(&report, cancelled, (index + 1) as f64 / regions.len() as f64)?;
        }

        Ok(canvas)
    }
}

#[cfg(test)]
mod live;
#[cfg(test)]
mod tests;
