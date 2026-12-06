//! The live checks: the two published Abu Dhabi graphs, a real ONNX Runtime, through [`Opai::process`], on the CPU and
//! on CoreML.
//!
//! Everything about the family's pipeline is exercised against a fake on every CI platform (`pipeline/tests.rs`). What
//! cannot be is whether the published graphs, fed by that pipeline, remove what the PyTorch reference removed, and
//! whether a generative model with its randomness fixed at export really gives the same pixels every time.
//!
//! # Why they are `#[ignore]`d, and what they need
//!
//! They download the pinned ONNX Runtime and the graphs (about 360 MB for Abu Dhabi, 300 MB more for Dubai), and the
//! rest of the suite is hermetic. They read the photograph, the mask and the reference the export used
//! (`object-removal-7-abu-dhabi`, task 1.1), named by environment variables:
//!
//! - `OPAI_ABUDHABI_PHOTO` and `OPAI_ABUDHABI_MASK`: the 3072x4096 photograph and its mask, white where covered.
//! - `OPAI_ABUDHABI_REFERENCE`: a directory holding `desktop_result.png`, the PyTorch FP32 result for that pair through
//!   the export's Python port of the family's pipeline.
//!
//! Results are written to `OPAI_LIVE_DIR` (the temporary directory by default).
//!
//! ```text
//! OPAI_ABUDHABI_PHOTO=... OPAI_ABUDHABI_MASK=... OPAI_ABUDHABI_REFERENCE=... \
//!     cargo test -p opai abudhabi::live -- --ignored --nocapture --test-threads=1
//! ```
//!
//! # What running it answered
//!
//! Run by hand on an M2 Max (macOS arm64), against the published graphs and ONNX Runtime 1.30.0, in the `test` profile.
//! On the 3072x4096 photograph (one 1118-px region), against the PyTorch FP32 reference over the pixels the run may
//! change, in 1/255; the run time is one warm `Opai::process`:
//!
//! | Build        | Max  | Mean  | Run     |
//! |--------------|------|-------|---------|
//! | FP32 CPU     | 19.0 | 0.208 | 2.09 s  |
//! | FP16 CPU     | 21.0 | 0.231 | 2.23 s  |
//! | FP32 CoreML  | 19.0 | 0.208 | 250 ms  |
//! | FP16 CoreML  | 21.0 | 0.260 | 241 ms  |
//!
//! The FP32 difference is the resampling (`image`'s Catmull-Rom against PIL's) and the JPEG decoders; FP16 adds its
//! own, within the export's acceptance. Two runs were identical, and every pixel beyond the grown and feathered margin
//! was bit-identical to the input, in every case. Dubai and Abu Dhabi over the same mask were each given one region and
//! left the same pixels untouched.
//!
//! `abu_dhabi_gives_the_same_pixels_in_a_new_process` needs none of the variables above: it runs the committed
//! fixture under a square mask, then runs this test binary again as a child process and compares the two results.
//!
//! End to end through `Opai::process` on CoreML, the same photograph, median of 5 warm runs: Abu Dhabi FP32 **253 ms**,
//! Abu Dhabi FP16 **238 ms**, Dubai FP16 **213 ms**.

use std::path::PathBuf;
use std::time::Instant;

use image::{DynamicImage, GrayImage};

use crate::image::{Mask, Picture};
use crate::live_support::{identical, kept_dir, live_application};
use crate::models::Operation;
use crate::models::object_removal::pipeline::growth;
use crate::models::object_removal::tests::square;
use crate::models::object_removal::{ObjectRemoval, RemovalMask, regions};
use crate::models::precision::FloatPrecision;
use crate::providers::ExecutionProvider;
use crate::{Opai, ProcessOptions};

/// `name` from the environment, or a panic saying what to set.
fn required(name: &str, what: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set {name} to {what}; see this module's notes"))
}

/// The photograph and its mask.
async fn photograph() -> (Picture, Mask) {
    let photo = required("OPAI_ABUDHABI_PHOTO", "the photograph the export used");
    let mask_path = required("OPAI_ABUDHABI_MASK", "its mask, white where covered");

    let picture: Picture = crate::image::load(&photo).await.expect("the photograph decodes");
    let coverage: GrayImage = image::open(&mask_path).expect("the mask decodes").to_luma8();
    assert_eq!(coverage.dimensions(), picture.dimensions(), "the mask is not the photograph's size");

    let mut mask = Mask::new(coverage.width(), coverage.height());
    mask.coverage_mut().as_mut().copy_from_slice(coverage.as_raw());

    (picture, mask)
}

/// For every pixel, whether a run may change it: within twice its region's growth of a covered pixel — the growth,
/// then the feather, which reaches one growth further — and inside the region's box.
fn reachable(mask: &Mask) -> Vec<bool> {
    let removal = RemovalMask::from(mask);
    let (width, height) = (mask.width(), mask.height());
    let mut reachable = vec![false; width as usize * height as usize];

    for region in regions::plan(&removal.plane(), width, height) {
        let reach = 2 * growth(f64::from(region.width().max(region.height())));
        let covered = removal.window((region.x0, region.y0), (region.x1, region.y1));
        let grown = imaging::filter::dilate(&covered, region.width(), region.height(), reach);

        for (offset, value) in grown.iter().enumerate() {
            if *value != 0 {
                let (x, y) = (offset as u32 % region.width(), offset as u32 / region.width());
                reachable[((region.y0 + y) * width + region.x0 + x) as usize] = true;
            }
        }
    }

    reachable
}

/// Max and mean absolute difference, in 1/255, over the pixels where `within` holds.
fn difference(left: &DynamicImage, right: &DynamicImage, within: &[bool]) -> (f64, f64) {
    let (left, right) = (left.to_rgb8(), right.to_rgb8());
    let (mut max, mut total, mut count) = (0_u8, 0_u64, 0_u64);

    for ((a, b), within) in left.pixels().zip(right.pixels()).zip(within) {
        if !*within {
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

/// Asserts `output` equals `input` at every pixel no run may reach.
fn untouched_beyond(input: &DynamicImage, output: &DynamicImage, reachable: &[bool], what: &str) {
    let (input, output) = (input.to_rgb8(), output.to_rgb8());
    assert_eq!(input.dimensions(), output.dimensions(), "{what} changed the size");

    for (index, (a, b)) in input.pixels().zip(output.pixels()).enumerate() {
        if !reachable[index] {
            assert_eq!(a, b, "{what} changed pixel {index}, beyond the grown and feathered margin");
        }
    }
}

/// How many model passes `operation` makes over `picture`: one per region.
fn passes(operation: &Operation) -> usize {
    match operation {
        Operation::ObjectRemoval(removal) => removal.pipeline::<Opai>().stages(),
        other => panic!("{other:?} is not a removal"),
    }
}

#[tokio::test]
#[ignore = "downloads the ONNX Runtime and both Abu Dhabi graphs, and reads OPAI_ABUDHABI_*; run by hand"]
async fn abu_dhabi_removes_what_the_pytorch_reference_removed_on_the_cpu_and_on_coreml() {
    let reference_dir = required("OPAI_ABUDHABI_REFERENCE", "the directory holding desktop_result.png");
    let reference = image::open(reference_dir.join("desktop_result.png")).expect("the reference decodes");

    let (_root, opai) = live_application("opai-live-abudhabi").await;
    let (picture, mask) = photograph().await;
    let (width, height) = picture.dimensions();
    let reachable = reachable(&mask);

    let mut cases = vec![
        (FloatPrecision::Fp32, ExecutionProvider::Cpu, 1.0),
        (FloatPrecision::Fp16, ExecutionProvider::Cpu, 2.0),
    ];
    if cfg!(target_os = "macos") {
        cases.push((FloatPrecision::Fp32, ExecutionProvider::CoreMl, 1.0));
        cases.push((FloatPrecision::Fp16, ExecutionProvider::CoreMl, 2.0));
    }

    println!(
        "\nAbu Dhabi on the photograph ({width}x{height}), against PyTorch FP32 over the reachable pixels (1/255):"
    );
    for (precision, provider, bound) in cases {
        let chain = [ObjectRemoval::abu_dhabi(precision, &mask)];
        let options = || Some(ProcessOptions { provider, cache: false, ..Default::default() });

        // Warm: install and open the graph, so the timed run times the removal.
        let first = opai.process(&picture, &chain, options()).await.expect("the removal runs");
        let started = Instant::now();
        let second = opai.process(&picture, &chain, options()).await.expect("the removal runs");
        let took = started.elapsed();

        assert_eq!(second.providers.actual, vec![provider], "{precision:?} did not run on {provider}");
        assert!(
            identical(first.picture.pixels(), second.picture.pixels()),
            "{precision:?} on {provider}: two runs of one operation differ"
        );

        let output = second.picture.pixels();
        untouched_beyond(picture.pixels(), output, &reachable, &format!("{precision:?} on {provider}"));

        let (max, mean) = difference(output, &reference, &reachable);
        println!("  {precision:?} {provider:6}  max {max:5.1}  mean {mean:.3}  run {took:.2?}");
        assert!(mean <= bound, "{precision:?} on {provider}: mean {mean:.3}/255 against PyTorch, above {bound}");

        let path = kept_dir("abudhabi").join(format!("photograph_{precision:?}_{provider}.png").to_lowercase());
        output.save(&path).expect("the result is written");
    }
}

#[tokio::test]
#[ignore = "downloads the ONNX Runtime and the Dubai and Abu Dhabi graphs, and reads OPAI_ABUDHABI_*; run by hand"]
async fn dubai_and_abu_dhabi_change_the_same_pixels() {
    // The `object-removal` spec's "Two models change the same pixels".
    let (_root, opai) = live_application("opai-live-two-models").await;
    let (picture, mask) = photograph().await;
    let reachable = reachable(&mask);

    let provider = if cfg!(target_os = "macos") { ExecutionProvider::CoreMl } else { ExecutionProvider::Cpu };
    let dubai = ObjectRemoval::dubai(FloatPrecision::Fp16, &mask);
    let abu_dhabi = ObjectRemoval::abu_dhabi(FloatPrecision::Fp16, &mask);

    assert_eq!(passes(&dubai), passes(&abu_dhabi), "the two models were given different regions");
    assert!(passes(&dubai) > 0);

    let mut results = Vec::new();
    for operation in [dubai, abu_dhabi] {
        let options = Some(ProcessOptions { provider, cache: false, ..Default::default() });
        let enhanced = opai
            .process(&picture, std::slice::from_ref(&operation), options)
            .await
            .expect("the removal runs");
        untouched_beyond(picture.pixels(), enhanced.picture.pixels(), &reachable, &operation.display_name());
        results.push(enhanced.picture.pixels().to_rgb8());
    }

    // Beyond the margin both equal the photograph, so they equal each other; inside it the fills differ.
    let inside = reachable.iter().filter(|reachable| **reachable).count();
    let differing = results[0].pixels().zip(results[1].pixels()).filter(|(a, b)| a != b).count();
    assert!(differing > 0 && differing <= inside, "{differing} pixels differ, {inside} reachable");

    println!(
        "\nDubai and Abu Dhabi FP16 on {provider}: {} region(s) each, {differing} of {inside} reachable pixels filled \
         differently, every other pixel untouched by both",
        passes(&ObjectRemoval::dubai(FloatPrecision::Fp16, &mask))
    );
}

#[tokio::test]
#[ignore = "downloads the ONNX Runtime and the Dubai and Abu Dhabi graphs, and reads OPAI_ABUDHABI_*; run by hand"]
async fn the_photograph_end_to_end_on_coreml_against_dubai() {
    let (_root, opai) = live_application("opai-live-abudhabi-timing").await;
    let (picture, mask) = photograph().await;
    let provider = if cfg!(target_os = "macos") { ExecutionProvider::CoreMl } else { ExecutionProvider::Cpu };

    println!("\nEnd to end through Opai::process on {provider}, median of 5 warm runs:");
    for operation in [
        ObjectRemoval::abu_dhabi(FloatPrecision::Fp32, &mask),
        ObjectRemoval::abu_dhabi(FloatPrecision::Fp16, &mask),
        ObjectRemoval::dubai(FloatPrecision::Fp16, &mask),
    ] {
        let chain = [operation.clone()];
        let options = || Some(ProcessOptions { provider, cache: false, ..Default::default() });
        opai.process(&picture, &chain, options()).await.expect("the removal runs");

        let mut times = Vec::new();
        let mut last = None;
        for _ in 0..5 {
            let started = Instant::now();
            last = Some(opai.process(&picture, &chain, options()).await.expect("the removal runs"));
            times.push(started.elapsed());
        }
        times.sort_unstable();

        let name = operation.display_name();
        let path =
            kept_dir("abudhabi").join(format!("photograph_{}.jpg", name.replace([' ', '(', ')'], "").to_lowercase()));
        last.expect("five runs").picture.pixels().to_rgb8().save(&path).expect("the result is written");
        println!("  {name:18} {:>8.0?}  -> {}", times[2], path.display());
    }
}

/// Set by [`abu_dhabi_gives_the_same_pixels_in_a_new_process`] on the child it starts: where the child writes its
/// result.
const CHILD_OUTPUT: &str = "OPAI_ABUDHABI_CHILD_OUTPUT";

/// The committed fixture under a square mask, removed by Abu Dhabi FP32 on the CPU, in a runtime of this process's own.
async fn fixture_removed() -> DynamicImage {
    let (_root, opai) = live_application("opai-live-abudhabi-process").await;
    let picture = crate::live_support::photograph().await;
    let (width, height) = picture.dimensions();
    let mask = square(width, height, (width / 3, height / 3), width.min(height) / 5);

    let chain = [ObjectRemoval::abu_dhabi(FloatPrecision::Fp32, &mask)];
    let options = Some(ProcessOptions { provider: ExecutionProvider::Cpu, cache: false, ..Default::default() });
    let enhanced = opai.process(&picture, &chain, options).await.expect("the removal runs");

    assert_eq!(enhanced.providers.actual, vec![ExecutionProvider::Cpu]);
    enhanced.picture.pixels().clone()
}

#[tokio::test]
#[ignore = "downloads the ONNX Runtime and the Abu Dhabi FP32 graph twice, and starts a second process; run by hand"]
async fn abu_dhabi_gives_the_same_pixels_in_a_new_process() {
    // The `object-removal` spec's "A run in a new process": the graph holds its latent and dropout masks as constants,
    // so nothing drawn at run time, in this process or the next, may move the fill.
    let output = fixture_removed().await;

    // In the child: write the result where the parent asked, and stop.
    if let Some(path) = std::env::var_os(CHILD_OUTPUT) {
        output.save(PathBuf::from(path)).expect("the child's result is written");
        return;
    }

    // In the parent: run this same test again in a fresh process, with its own runtime and its own session.
    let child_output = kept_dir("abudhabi").join("process_child.png");
    let _ = std::fs::remove_file(&child_output);
    let test = format!(
        "{}::abu_dhabi_gives_the_same_pixels_in_a_new_process",
        module_path!().split_once("::").unwrap().1
    );

    let status = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args([test.as_str(), "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env(CHILD_OUTPUT, &child_output)
        .status()
        .expect("the child process starts");
    assert!(status.success(), "the child process failed: {status}");

    let other = image::open(&child_output).expect("the child wrote its result");
    assert!(identical(&output, &other), "Abu Dhabi gave different pixels in a new process");
    println!(
        "\nAbu Dhabi FP32 on the CPU: identical in this process and in a new one ({})",
        child_output.display()
    );
}
