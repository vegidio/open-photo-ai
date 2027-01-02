//! The live checks of WebGPU: every model, against the CPU at its best precision.
//!
//! A broken WebGPU kernel raises nothing. The session builds, the run finishes, and the photograph is wrong, so the
//! only way to know whether a model's WebGPU settings are right is to compare its result with one that is. Run these
//! after every upgrade of the runtime or its WebGPU plugin, and before changing any model's WebGPU settings:
//!
//! ```text
//! cargo test --release -p opai webgpu_live -- --ignored --nocapture --test-threads=1
//! ```
//!
//! [`MODELS`] narrows the picture check to the codenames it lists, separated by commas. Giving each model a process of
//! its own is worth it after an upgrade: a broken kernel can abort the process. The runtime and the weights are kept
//! between runs, in `OPAI_LIVE_DIR` or the temporary directory; all of them come to about 18 GB, 11 of them Osaka's.
//! Los Angeles, whose result is a silhouette, is checked on WebGPU by its own live check.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use image::DynamicImage;
use imaging::tensor::Sampler;

use crate::image::Mask;
use crate::live_support::{kept_dir, live_application_at, photograph};
use crate::models::filter::{GUARDED, RESCUED};
use crate::models::precision::FloatPrecision;
use crate::models::{
    Bias, ColorBalance, Colorization, Denoise, DenoiseVariant, Detection, FaceRecovery, Faces, Fidelity,
    LightAdjustment, ObjectRemoval, Operation, OsakaPrecision, Scale, Sharpen, SharpenVariant, Strength, Upscale,
};
use crate::providers::ExecutionProvider;
use crate::{ExecuteOptions, Opai, OutputDepth, Picture, ProcessOptions};

/// The application name these install under.
const NAME: &str = "opai-live-webgpu";

/// The environment variable naming the codenames to check, separated by commas. Every one of [`CODENAMES`] without it.
const MODELS: &str = "OPAI_WEBGPU_MODELS";

/// Every model that makes a picture. Kyoto is two graphs, one per native scale.
const CODENAMES: [&str; 22] = [
    "paris",
    "lyon",
    "rio",
    "saopaulo",
    "stockholm",
    "gothenburg",
    "malmo",
    "moscow",
    "petersburg",
    "novgorod",
    "delhi",
    "mumbai",
    "jaipur",
    "athens",
    "santorini",
    "dubai",
    "abudhabi",
    "kyoto2x",
    "kyoto4x",
    "tokyo",
    "saitama",
    "osaka",
];

/// How many warm runs a timing is the median of, and how long they may take together before it settles for fewer.
const RUNS: usize = 7;
const TIMING: Duration = Duration::from_secs(20);

/// What a run of `codename` is given beside the photograph.
struct Given {
    faces: Faces,
    mask: Mask,
}

/// `codename` at each precision it is published at, the best first, with its effect at full.
fn operations(codename: &str, given: &Given) -> Vec<(&'static str, Operation)> {
    let strength = Strength::new(1.0).expect("1 is in range");

    if codename == "osaka" {
        // The fixture at 1.5x is the one 960x960 region the graph takes.
        let scale = Scale::new(1.5).expect("1.5 is in range");
        return vec![
            ("Fp16", Upscale::osaka(OsakaPrecision::Fp16, scale)),
            ("Int8", Upscale::osaka(OsakaPrecision::Int8, scale)),
        ];
    }

    let at = |precision: FloatPrecision| {
        let bias = Bias::new(1.0).expect("1 is in range");
        let twice = Scale::new(2.0).expect("2 is in range");
        let four_times = Scale::new(4.0).expect("4 is in range");

        match codename {
            "paris" => LightAdjustment::paris(precision, bias),
            "lyon" => LightAdjustment::lyon(precision, bias),
            "rio" => ColorBalance::rio(precision, bias),
            "saopaulo" => ColorBalance::saopaulo(precision, bias),
            "stockholm" | "gothenburg" | "malmo" => Operation::Denoise(Denoise::new(
                DenoiseVariant::from_codename(codename, precision.into()).expect("a published variant"),
                strength,
            )),
            "moscow" | "petersburg" | "novgorod" => Operation::Sharpen(Sharpen::new(
                SharpenVariant::from_codename(codename, precision.into()).expect("a published variant"),
                strength,
            )),
            "delhi" => Colorization::delhi(precision),
            "mumbai" => Colorization::mumbai(precision),
            "jaipur" => Colorization::jaipur(precision),
            "athens" => FaceRecovery::athens(precision, given.faces.clone(), Fidelity::new(1.0).expect("in range")),
            "santorini" => FaceRecovery::santorini(precision, given.faces.clone()),
            "dubai" => ObjectRemoval::dubai(precision, &given.mask),
            "abudhabi" => ObjectRemoval::abu_dhabi(precision, &given.mask),
            "kyoto2x" => Upscale::kyoto(precision, twice),
            "kyoto4x" => Upscale::kyoto(precision, four_times),
            "tokyo" => Upscale::tokyo(precision, four_times),
            "saitama" => Upscale::saitama(precision, four_times),
            other => panic!("{other} is not one of CODENAMES"),
        }
    };

    vec![("Fp32", at(FloatPrecision::Fp32)), ("Fp16", at(FloatPrecision::Fp16))]
}

/// The faces New York at `precision` finds on `provider`.
async fn faces(opai: &Opai, source: &Picture, precision: FloatPrecision, provider: ExecutionProvider) -> Faces {
    // Under an identity of its own, since a detection is always cached and one served from there runs on nothing.
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let identity = format!("{}-{}-{}", source.identity(), std::process::id(), CALLS.fetch_add(1, Ordering::Relaxed));
    let source = &Picture::new(source.path(), source.shared_pixels(), identity);
    let options = ExecuteOptions { provider, ..Default::default() };
    let found = opai
        .execute(source, &Detection::newyork(precision), Some(options))
        .await
        .expect("the run finishes");
    assert_eq!(found.providers.actual, [provider], "the detection left {provider}");

    found.value
}

/// The middle quarter of each side covered, on a picture of `source`'s size.
fn centred_mask(source: &Picture) -> Mask {
    let (width, height) = source.dimensions();
    let mut mask = Mask::new(width, height);
    for y in height * 3 / 8..height * 5 / 8 {
        for x in width * 3 / 8..width * 5 / 8 {
            mask.coverage_mut().put_pixel(x, y, image::Luma([255]));
        }
    }
    mask
}

/// What one run made, and how many tiles the divergence guard kept and rescued in it.
struct Run {
    picture: Picture,
    guard: (usize, usize),
    took: Duration,
}

/// Runs `operation` on `provider`, uncached and at 16 bits, and fails where anything else ran it.
async fn run(opai: &Opai, source: &Picture, operation: Operation, provider: ExecutionProvider) -> Run {
    // At 16 bits because 8 would round away the difference between a good result and a very good one.
    let options = ProcessOptions { provider, depth: OutputDepth::Sixteen, cache: false, ..Default::default() };
    let counts = || (GUARDED.load(Ordering::Relaxed), RESCUED.load(Ordering::Relaxed));
    let before = counts();
    let started = Instant::now();

    let enhanced = opai.process(source, &[operation], Some(options)).await.expect("the run finishes");

    let took = started.elapsed();
    let after = counts();
    assert_eq!(enhanced.providers.actual, [provider], "the run left {provider}");

    Run { picture: enhanced.picture, guard: (after.0 - before.0, after.1 - before.1), took }
}

/// The peak signal-to-noise ratio between two pictures of one size, in dB. Infinite where they are identical.
fn psnr(left: &DynamicImage, right: &DynamicImage) -> f64 {
    assert_eq!((left.width(), left.height()), (right.width(), right.height()));
    let (width, height) = (left.width(), left.height());
    let (left, right) = (Sampler::new(left), Sampler::new(right));

    let total: f64 = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| left.rgb(x, y).into_iter().zip(right.rgb(x, y)))
        .map(|(a, b)| ((f64::from(a) - f64::from(b)) / f64::from(u16::MAX)).powi(2))
        .sum();

    -10.0 * (total / (f64::from(width) * f64::from(height) * 3.0)).log10()
}

#[tokio::test]
#[ignore = "needs a GPU, and downloads the runtime and up to 18 GB of weights; run by hand with --ignored"]
async fn webgpu_makes_the_picture_the_cpu_makes() {
    let chosen = std::env::var(MODELS).unwrap_or_else(|_| CODENAMES.join(","));
    let opai = live_application_at(NAME, &kept_dir(NAME)).await;
    let source = photograph().await;
    let given = Given {
        faces: faces(&opai, &source, FloatPrecision::Fp32, ExecutionProvider::Cpu).await,
        mask: centred_mask(&source),
    };
    assert!(!given.faces.is_empty(), "the photograph has no face for the face models to recover");

    println!("\n{:<12}{:<6}{:>10}{:>10}{:>12}{:>12}", "model", "", "WebGPU dB", "CPU dB", "median", "spread");

    for codename in chosen.split(',') {
        let mut reference: Option<Run> = None;

        for (precision, operation) in operations(codename, &given) {
            // What a lower precision costs on its own is the most WebGPU can be asked to reach at it.
            let cpu = run(&opai, &source, operation.clone(), ExecutionProvider::Cpu).await;
            let ceiling = reference
                .as_ref()
                .map_or(f64::INFINITY, |best| psnr(best.picture.pixels(), cpu.picture.pixels()));
            let reference = &*reference.get_or_insert(cpu);

            let first = run(&opai, &source, operation.clone(), ExecutionProvider::WebGpu).await;
            let mut times = Vec::with_capacity(RUNS);
            let started = Instant::now();
            while times.len() < RUNS && (times.is_empty() || started.elapsed() < TIMING) {
                times.push(run(&opai, &source, operation.clone(), ExecutionProvider::WebGpu).await.took);
            }
            times.sort();

            let count = times.len();
            println!(
                "{codename:<12}{precision:<6}{:>10.1}{ceiling:>10.1}{:>10.1}ms{:>10.1}ms",
                psnr(reference.picture.pixels(), first.picture.pixels()),
                times[count / 2].as_secs_f64() * 1e3,
                (times[count * 3 / 4] - times[count / 4]).as_secs_f64() * 1e3,
            );

            // A tile the guard kept or rescued is a diverged one the picture no longer shows.
            assert_eq!(first.guard, reference.guard, "{codename} at {precision} diverged on WebGPU");
        }
    }
}

#[tokio::test]
#[ignore = "needs a GPU, and downloads the runtime and New York's weights; run by hand with --ignored"]
async fn webgpu_finds_the_faces_the_cpu_finds() {
    let opai = live_application_at(NAME, &kept_dir(NAME)).await;
    let source = photograph().await;
    let expected = faces(&opai, &source, FloatPrecision::Fp32, ExecutionProvider::Cpu).await;
    assert!(!expected.is_empty());

    for precision in FloatPrecision::ALL {
        let found = faces(&opai, &source, precision, ExecutionProvider::WebGpu).await;
        assert_eq!(found.len(), expected.len(), "{precision:?} found another number of faces");

        let moved = expected
            .iter()
            .zip(found.iter())
            .flat_map(|(a, b)| a.landmarks().into_iter().zip(b.landmarks()))
            .map(|(a, b)| (a.x - b.x).abs().max((a.y - b.y).abs()))
            .fold(0.0_f32, f32::max);
        println!("New York {precision:?}: {} face(s), landmarks within {moved:.3} px", found.len());
        assert!(moved < 1.0, "{precision:?} moved a landmark by {moved} px");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a GPU, and downloads the runtime and two models' weights; run by hand with --ignored"]
async fn two_models_run_on_webgpu_at_once() {
    // Two runs of one model wait for each other, but two different models share the GPU, in one WebGPU device. The
    // plugin allows that only from 0.5.0 on a runtime that supports it, 1.30.1 being the first of its series; before,
    // it crashed the process or mixed the two up.
    let opai = live_application_at(NAME, &kept_dir(NAME)).await;
    let source = photograph().await;
    let given = Given { faces: Faces::empty(), mask: centred_mask(&source) };
    let best = |codename| operations(codename, &given).swap_remove(0).1;
    let (left, right) = (best("petersburg"), best("saopaulo"));

    let webgpu = ExecutionProvider::WebGpu;
    let alone = [
        run(&opai, &source, left.clone(), webgpu).await.picture,
        run(&opai, &source, right.clone(), webgpu).await.picture,
    ];

    let repeat = |operation: Operation, expected: Picture| {
        let (opai, source) = (opai.clone(), source.clone());
        tokio::spawn(async move {
            for round in 0..20 {
                let made = run(&opai, &source, operation.clone(), webgpu).await.picture;
                let agreement = psnr(expected.pixels(), made.pixels());
                assert!(
                    agreement > 90.0,
                    "round {round} of {operation:?} agrees with its run alone to {agreement:.1} dB"
                );
            }
        })
    };

    let [first, second] = alone;
    let (left, right) = tokio::join!(repeat(left, first), repeat(right, second));
    left.expect("the first model's runs hold");
    right.expect("the second model's runs hold");
}
