//! The live checks: the four published Los Angeles graphs, a real ONNX Runtime, `fixtures/test.dat`, on the CPU and
//! on CoreML.
//!
//! Everything else about this model is exercised against fakes on every CI platform — the letterbox, the point
//! mapping, the best-mask pick, the ramp, the upscale, the store's single flight and what the driver keeps. What
//! cannot be is whether the published graphs, fed by this crate's own preprocessing, select what slice 1
//! (`object-removal-1-model`) measured them selecting.
//!
//! # Why they are `#[ignore]`d
//!
//! They download the pinned ONNX Runtime and the four graphs (about 74 MB), and the rest of the suite is hermetic. Run
//! them by hand, on macOS for the CoreML half:
//!
//! ```text
//! cargo test -p opai losangeles::live -- --ignored --nocapture --test-threads=1
//! ```
//!
//! # What they check
//!
//! At slice 1's 9 grid points (1/4, 1/2 and 3/4 of each axis), against FP32 on the CPU, thresholded at half coverage:
//!
//! - every point selects something;
//! - best-mask IoU of at least 0.98 for FP32 on CoreML and FP16 on the CPU, and of at least **0.80 for FP16 on
//!   CoreML** — slice 1's accepted quality exception: its minimum there was 0.818, at a point where two candidates'
//!   scores are near-tied and the FP16 decoder picks the other one;
//! - one encoder run per photograph across the 9 points;
//! - each graph opened as **one** CoreML partition, read from ONNX Runtime's verbose log as slice 1 read it.
//!
//! # What running it answered
//!
//! Run by hand on macOS arm64 (Apple Silicon), against `fixtures/test.dat` (640x640), with the pinned ONNX Runtime
//! 1.30.0, in the `test` profile. Times are end to end through `Opai::prepare` and `Opai::execute`, so an encode
//! includes the resize and normalisation, and a click the driver around the decoder.
//!
//! | Build        | Encode median | Click median | IoU against FP32 CPU, 9 points           |
//! |--------------|---------------|--------------|------------------------------------------|
//! | FP32 CPU     | 574 ms        | 18.7 ms      | 1.000 everywhere                         |
//! | FP16 CPU     | 727 ms        | 22.1 ms      | min 0.988 (point 7)                      |
//! | FP32 CoreML  | 102 ms        | 3.99 ms      | 1.000 everywhere                         |
//! | FP16 CoreML  | 90 ms         | 3.68 ms      | min 0.915 (point 7, slice 1's near tie)  |
//!
//! All four graphs open as one CoreML partition. Against slice 1's graph-only CoreML figures (encode / click: FP32
//! 76 / 4.10 ms, FP16 65 / 3.27 ms), the clicks agree and the encodes carry about 25 ms of preprocessing.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::Opai;
use crate::image::Picture;
use crate::inference::execute::{ExecuteOptions, Executed};
use crate::live_support::{live_application, photograph};
use crate::models::detection::{Detection, DetectionVariant, Silhouette};
use crate::models::{FloatPrecision, Point};
use crate::providers::ExecutionProvider;
use rust_sak::ai::ort::logging::LogLevel;
use rust_sak::ai::{CachePaths, SessionRequest};

/// The fractions of each axis slice 1's grid sits at.
const GRID: [f32; 3] = [0.25, 0.5, 0.75];

/// How many encodes the encoder median is taken over.
const ENCODES: usize = 5;

/// How many times each point is clicked for the click median.
const CLICK_ROUNDS: usize = 5;

/// What one build on one provider selected, and what it cost.
struct Measured {
    silhouettes: Vec<Silhouette>,
    encode_median: Duration,
    click_median: Duration,
}

/// Slice 1's 9 points on a `width × height` photograph.
fn grid(width: u32, height: u32) -> Vec<Point> {
    GRID.iter()
        .flat_map(|fy| GRID.iter().map(move |fx| Point::new(fx * width as f32, fy * height as f32)))
        .collect()
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort_unstable();
    values[values.len() / 2]
}

/// `picture` under another identity, so the store encodes it afresh.
fn renamed(picture: &Picture, identity: &str) -> Picture {
    Picture::new(picture.path(), picture.shared_pixels(), identity)
}

/// Runs `precision` on `provider` over the 9 points, and checks the encoder ran once for them.
async fn measure(opai: &Opai, picture: &Picture, precision: FloatPrecision, provider: ExecutionProvider) -> Measured {
    let options = || Some(ExecuteOptions { provider, ..Default::default() });
    let variant = DetectionVariant::LosAngeles(precision);

    // Warm: install and open both graphs, so the encodes below time the encoder rather than a session build.
    let report = opai.prepare(&renamed(picture, "warm"), variant, options()).await.expect("prepared");
    assert_eq!(report.actual, vec![provider], "{precision:?} did not open on {provider}");

    let mut encodes = Vec::with_capacity(ENCODES);
    for round in 0..ENCODES {
        let started = Instant::now();
        opai.prepare(&renamed(picture, &format!("encode-{round}")), variant, options())
            .await
            .expect("prepared");
        encodes.push(started.elapsed());
    }

    // The photograph itself: prepared once, then clicked. Every click after the preparation must find its encoding.
    opai.release_sessions();
    let before = opai.inner.retained.computed.load(std::sync::atomic::Ordering::SeqCst);
    opai.prepare(picture, variant, options()).await.expect("prepared");

    let (width, height) = picture.dimensions();
    let mut silhouettes = Vec::new();
    let mut clicks = Vec::new();

    for round in 0..CLICK_ROUNDS {
        for point in grid(width, height) {
            let selection = Detection::losangeles(precision, point);
            let started = Instant::now();
            let Executed { value, providers } = opai.execute(picture, &selection, options()).await.expect("selected");
            clicks.push(started.elapsed());

            assert_eq!(providers.actual, vec![provider]);
            if round == 0 {
                silhouettes.push(value);
            }
        }
    }

    let encoded = opai.inner.retained.computed.load(std::sync::atomic::Ordering::SeqCst) - before;
    assert_eq!(encoded, 1, "{precision:?} on {provider}: {encoded} encodes for one photograph");

    Measured { silhouettes, encode_median: median(encodes), click_median: median(clicks) }
}

/// Intersection over union of two silhouettes rendered at `width × height` and cut at half coverage. Two empty ones
/// agree.
fn iou(left: &Silhouette, right: &Silhouette, width: u32, height: u32) -> f64 {
    let (left, right) = (left.render(width, height), right.render(width, height));
    let (mut both, mut either) = (0_u64, 0_u64);

    for (l, r) in left.as_raw().iter().zip(right.as_raw()) {
        let (l, r) = (*l >= 128, *r >= 128);
        both += u64::from(l && r);
        either += u64::from(l || r);
    }

    if either == 0 { 1.0 } else { both as f64 / either as f64 }
}

/// Where the installed `artifact` lies under `dir`.
fn installed(dir: &Path, artifact: &str) -> PathBuf {
    let name = format!("{artifact}.onnx");
    let mut pending = vec![dir.to_path_buf()];

    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).expect("readable").flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|file| file == name.as_str()) {
                return path;
            }
        }
    }

    panic!("{name} is not installed under {}", dir.display())
}

/// How many partitions CoreML takes `model` as, read from ONNX Runtime's verbose log of opening it on this thread.
fn coreml_partitions(opai: &Opai, model: &Path, scratch: &Path) -> usize {
    let environment = rust_sak::ai::environment().expect("the runtime is loaded");
    environment.set_log_level(LogLevel::Verbose);

    let tuning = DetectionVariant::LosAngeles(FloatPrecision::Fp32).profile();
    let cache = CachePaths::under(scratch);
    let request = SessionRequest {
        model,
        providers: &[ExecutionProvider::CoreMl],
        supported: opai.providers(),
        tuning: &tuning,
        cache: &cache,
    };

    let (log, built) = crate::logging::records_of_blocking("trace", || rust_sak::ai::session(&request));
    environment.set_log_level(LogLevel::Warning);
    built.expect("the graph opens on CoreML");

    let marker = "number of partitions supported by CoreML: ";
    let counts: Vec<usize> = log
        .lines()
        .filter_map(|line| line.split_once(marker))
        .filter_map(|(_, rest)| rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
        .collect();

    *counts.last().unwrap_or_else(|| panic!("{} logged no CoreML partition count", model.display()))
}

#[tokio::test]
#[ignore = "downloads the ONNX Runtime and the four Los Angeles graphs; run by hand"]
async fn los_angeles_selects_what_slice_one_measured_on_every_provider() {
    let (root, opai) = live_application("opai-live-losangeles").await;
    let picture = photograph().await;
    let (width, height) = picture.dimensions();
    let coreml = cfg!(target_os = "macos");

    let reference = measure(&opai, &picture, FloatPrecision::Fp32, ExecutionProvider::Cpu).await;
    for (index, silhouette) in reference.silhouettes.iter().enumerate() {
        assert!(!silhouette.is_empty(), "FP32 on the CPU selected nothing at point {index}");
    }

    let mut runs = vec![("FP32 CPU", reference.encode_median, reference.click_median, vec![1.0; 9])];
    let mut cases = vec![(FloatPrecision::Fp16, ExecutionProvider::Cpu, 0.98, "FP16 CPU")];
    if coreml {
        cases.push((FloatPrecision::Fp32, ExecutionProvider::CoreMl, 0.98, "FP32 CoreML"));
        // Slice 1's accepted exception: the FP16 decoder on CoreML, minimum 0.818 at a near-tied point.
        cases.push((FloatPrecision::Fp16, ExecutionProvider::CoreMl, 0.80, "FP16 CoreML"));
    }
    if opai.providers().supports(ExecutionProvider::WebGpu) {
        cases.push((FloatPrecision::Fp32, ExecutionProvider::WebGpu, 0.98, "FP32 WebGPU"));
        cases.push((FloatPrecision::Fp16, ExecutionProvider::WebGpu, 0.80, "FP16 WebGPU"));
    }

    for (precision, provider, threshold, label) in cases {
        let measured = measure(&opai, &picture, precision, provider).await;
        let ious: Vec<f64> = measured
            .silhouettes
            .iter()
            .zip(&reference.silhouettes)
            .map(|(silhouette, reference)| iou(silhouette, reference, width, height))
            .collect();

        for (index, (silhouette, iou)) in measured.silhouettes.iter().zip(&ious).enumerate() {
            assert!(!silhouette.is_empty(), "{label} selected nothing at point {index}");
            assert!(*iou >= threshold, "{label} at point {index}: IoU {iou:.3} below {threshold}");
        }

        runs.push((label, measured.encode_median, measured.click_median, ious));
    }

    println!("\nLos Angeles on fixtures/test.dat ({width}x{height}), 9 points, against FP32 on the CPU:");
    for (label, encode, click, ious) in &runs {
        let ious: Vec<String> = ious.iter().map(|iou| format!("{iou:.3}")).collect();
        println!("  {label:12} encode {encode:>10.2?}  click {click:>9.2?}  IoU [{}]", ious.join(", "));
    }

    if coreml {
        let scratch = root.path().join("partitions");
        for precision in ["fp32", "fp16"] {
            for role in ["encoder", "decoder"] {
                let artifact = format!("dt_losangeles_{role}_{precision}");
                let partitions = coreml_partitions(&opai, &installed(root.path(), &artifact), &scratch);

                println!("  {artifact}: {partitions} CoreML partition(s)");
                assert_eq!(partitions, 1, "{artifact} is split into {partitions} CoreML partitions");
            }
        }
    }
}
