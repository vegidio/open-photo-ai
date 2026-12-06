//! The live checks: the two published Dubai graphs, a real ONNX Runtime, through [`Opai::process`], on the CPU and on
//! CoreML.
//!
//! Everything else about this model is exercised against a fake on every CI platform — the regions, the fit, the
//! growth, the feather, what is left untouched, progress and cancellation. What cannot be is whether the published
//! graphs, fed by this crate's own pipeline, remove what the PyTorch reference removed.
//!
//! # Why they are `#[ignore]`d, and what they need
//!
//! They download the pinned ONNX Runtime and both graphs (about 300 MB), and the rest of the suite is hermetic. They
//! also read references made outside the repository by the export (`object-removal-5-dubai`, task 1.1), named by
//! environment variables:
//!
//! - `OPAI_DUBAI_REFERENCE`: a directory holding `test_result.png`, the PyTorch FP32 result for `fixtures/test.dat`
//!   with the centred rectangle [`synthetic`] makes, through the export's Python port of this pipeline.
//! - `OPAI_DUBAI_PHOTO` and `OPAI_DUBAI_MASK`: the photograph and mask the PyTorch spike timed, for the end-to-end
//!   timing; the result is written to `OPAI_LIVE_DIR` (the temporary directory by default).
//!
//! ```text
//! OPAI_DUBAI_REFERENCE=... cargo test -p opai dubai::live -- --ignored --nocapture --test-threads=1
//! ```
//!
//! # What running it answered
//!
//! Run by hand on an M2 Max (macOS arm64), against the published graphs and ONNX Runtime 1.30.0, in the `test` profile.
//! On `fixtures/test.dat` (640x640, one region at the 512 minimum), against the PyTorch FP32 reference over the pixels
//! the run may change, in 1/255; the run time is one warm `Opai::process`:
//!
//! | Build        | Max  | Mean  | Run     |
//! |--------------|------|-------|---------|
//! | FP32 CPU     | 5.0  | 0.091 | 1.18 s  |
//! | FP16 CPU     | 37.0 | 0.561 | 1.20 s  |
//! | FP32 CoreML  | 5.0  | 0.091 | 105 ms  |
//! | FP16 CoreML  | 35.0 | 0.549 | 99 ms   |
//!
//! The FP32 difference is the resampling (`image`'s Catmull-Rom against PIL's); FP16 adds its own, within the export's
//! acceptance. Every pixel beyond the grown and feathered margin was bit-identical to the input in every run.
//!
//! The spike's photograph (3072x4096, one 1112-px region), FP16 on CoreML end to end through `Opai::process`: a median
//! of **214 ms** over 5 warm runs, against the spike's 354 ms in Python.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use image::{DynamicImage, GenericImageView, GrayImage, Luma};

use crate::ProcessOptions;
use crate::image::{Mask, Picture};
use crate::live_support::{fixture, kept_dir, live_application};
use crate::models::object_removal::ObjectRemoval;
use crate::models::precision::FloatPrecision;
use crate::providers::ExecutionProvider;

/// The centred rectangle the export's reference used: the middle quarter of each side, `[3/8, 5/8)`.
fn synthetic(width: u32, height: u32) -> Mask {
    let mut mask = Mask::new(width, height);
    for y in height * 3 / 8..height * 5 / 8 {
        for x in width * 3 / 8..width * 5 / 8 {
            mask.coverage_mut().put_pixel(x, y, Luma([255]));
        }
    }
    mask
}

/// `name` from the environment, or a panic saying what to set.
fn required(name: &str, what: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set {name} to {what}; see this module's notes"))
}

/// The pixels further than `reach` from every covered pixel of `mask`, which a run must leave exactly as they were.
fn beyond(mask: &Mask, reach: u32) -> Vec<bool> {
    let plane: Vec<u8> = mask.coverage().as_raw().iter().map(|value| u8::from(*value >= 128) * 255).collect();
    imaging::filter::dilate(&plane, mask.width(), mask.height(), reach)
        .iter()
        .map(|value| *value == 0)
        .collect()
}

/// Max and mean absolute difference, in 1/255, over the pixels where `changed` holds.
fn difference(left: &DynamicImage, right: &DynamicImage, changed: &[bool]) -> (f64, f64) {
    let (left, right) = (left.to_rgb8(), right.to_rgb8());
    let (mut max, mut total, mut count) = (0_u8, 0_u64, 0_u64);

    for ((a, b), changed) in left.pixels().zip(right.pixels()).zip(changed) {
        if !*changed {
            continue;
        }
        for (a, b) in a.0.iter().zip(b.0) {
            let difference = a.abs_diff(b);
            max = max.max(difference);
            total += u64::from(difference);
            count += 1;
        }
    }

    (f64::from(max), total as f64 / count.max(1) as f64)
}

#[tokio::test]
#[ignore = "downloads the ONNX Runtime and both Dubai graphs, and reads OPAI_DUBAI_REFERENCE; run by hand"]
async fn dubai_removes_what_the_pytorch_reference_removed_on_the_cpu_and_on_coreml() {
    let reference_dir = required("OPAI_DUBAI_REFERENCE", "the directory holding the PyTorch reference test_result.png");
    let reference = image::open(reference_dir.join("test_result.png")).expect("the reference decodes");

    let (_root, opai) = live_application("opai-live-dubai").await;
    let picture = crate::image::load(&fixture()).await.expect("the fixture decodes");
    let (width, height) = picture.dimensions();
    let mask = synthetic(width, height);

    // The region is the 512 minimum, so the growth is 8 and the feather reaches 8 beyond it.
    let untouched = beyond(&mask, 8 + 8);
    let changed: Vec<bool> = untouched.iter().map(|untouched| !untouched).collect();

    let mut cases = vec![
        (FloatPrecision::Fp32, ExecutionProvider::Cpu, 1.0),
        (FloatPrecision::Fp16, ExecutionProvider::Cpu, 2.0),
    ];
    if cfg!(target_os = "macos") {
        cases.push((FloatPrecision::Fp32, ExecutionProvider::CoreMl, 1.0));
        cases.push((FloatPrecision::Fp16, ExecutionProvider::CoreMl, 2.0));
    }

    println!("\nDubai on fixtures/test.dat ({width}x{height}), centred rectangle, against PyTorch FP32 (1/255):");
    for (precision, provider, bound) in cases {
        let chain = [ObjectRemoval::dubai(precision, &mask)];
        let options = || Some(ProcessOptions { provider, cache: false, ..Default::default() });

        // Warm: install and open the graph, so the timed run times the removal.
        opai.process(&picture, &chain, options()).await.expect("the removal runs");
        let started = Instant::now();
        let enhanced = opai.process(&picture, &chain, options()).await.expect("the removal runs");
        let took = started.elapsed();

        assert_eq!(enhanced.providers.actual, vec![provider], "{precision:?} did not run on {provider}");
        let output = enhanced.picture.pixels();
        assert_eq!(output.dimensions(), (width, height));

        let input = picture.pixels().to_rgb8();
        let produced = output.to_rgb8();
        for (index, (a, b)) in input.pixels().zip(produced.pixels()).enumerate() {
            if untouched[index] {
                assert_eq!(a, b, "{precision:?} on {provider} changed pixel {index}, beyond the margin");
            }
        }

        let (max, mean) = difference(output, &reference, &changed);
        println!("  {precision:?} {provider:6}  max {max:5.1}  mean {mean:.3}  run {took:.2?}");
        assert!(mean <= bound, "{precision:?} on {provider}: mean {mean:.3}/255 against PyTorch, above {bound}");

        let path = kept_dir("dubai").join(format!("test_{precision:?}_{provider}.png").to_lowercase());
        output.save(&path).expect("the result is written");
    }
}

#[tokio::test]
#[ignore = "downloads the ONNX Runtime and both Dubai graphs, and reads OPAI_DUBAI_PHOTO and OPAI_DUBAI_MASK; run by hand"]
async fn the_spikes_photograph_end_to_end_on_coreml() {
    let photo = required("OPAI_DUBAI_PHOTO", "the photograph the spike timed");
    let mask_path = required("OPAI_DUBAI_MASK", "its mask, white where covered");

    let (_root, opai) = live_application("opai-live-dubai-photo").await;
    let picture: Picture = crate::image::load(&photo).await.expect("the photograph decodes");
    let coverage: GrayImage = image::open(&mask_path).expect("the mask decodes").to_luma8();
    let mut mask = Mask::new(coverage.width(), coverage.height());
    mask.coverage_mut().as_mut().copy_from_slice(coverage.as_raw());

    let provider = if cfg!(target_os = "macos") { ExecutionProvider::CoreMl } else { ExecutionProvider::Cpu };
    let chain = [ObjectRemoval::dubai(FloatPrecision::Fp16, &mask)];
    let options = || Some(ProcessOptions { provider, cache: false, ..Default::default() });

    opai.process(&picture, &chain, options()).await.expect("the removal runs");

    let mut times: Vec<Duration> = Vec::new();
    let mut last = None;
    for _ in 0..5 {
        let started = Instant::now();
        last = Some(opai.process(&picture, &chain, options()).await.expect("the removal runs"));
        times.push(started.elapsed());
    }
    times.sort_unstable();

    let enhanced = last.expect("five runs");
    let path = kept_dir("dubai").join("photograph_removed.png");
    enhanced.picture.pixels().save(&path).expect("the result is written");

    println!(
        "\nDubai FP16 on {provider}, {}x{}, end to end through Opai::process: median {:.0?} over 5 (the spike: 354 ms). \
         Written to {}",
        picture.dimensions().0,
        picture.dimensions().1,
        times[2],
        path.display()
    );
}
