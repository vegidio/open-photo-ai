//! The family's pipeline on a fake backend: what a run touches, what it leaves, and how it reports and stops. Most
//! checks run it as Dubai; the guarantees the `object-removal` spec gives every model of the family run it as each one.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use image::{DynamicImage, ImageBuffer, Luma, Rgb, RgbImage};
use imaging::ChannelDepth;

use super::*;
use crate::error::SessionError;
use crate::image::Mask;
use crate::models::Operation;
use crate::models::object_removal::tests::square;
use crate::models::object_removal::variant::tests::every_variant;
use crate::models::object_removal::{ObjectRemoval, ObjectRemovalVariant, RemovalMask};
use crate::models::precision::FloatPrecision;
use crate::pipeline::Shared;
use crate::pipeline::session::GraphShape;
use crate::pipeline::test_support::stub_backend_runs;
use crate::providers::ExecutionProvider;

/// What one pass was fed.
struct Pass {
    names: Vec<String>,
    shapes: Vec<Vec<usize>>,
    covered: usize,
}

struct FakeSession {
    /// The value every channel of the view is filled with.
    fills: f32,
    passes: Mutex<Vec<Pass>>,
    runs: AtomicUsize,
}

struct Fake;

impl Backend for Fake {
    type Session = FakeSession;
    type Error = std::io::Error;

    async fn acquire(
        &self,
        _artifact: &ArtifactId,
        _profile: &Tuning,
        _requested: ExecutionProvider,
        _interest: &crate::sessions::Interest,
    ) -> Result<SessionHandle<Self::Session>, SessionError> {
        unreachable!("the pipeline is handed its sessions; it never acquires one")
    }

    stub_backend_runs!("a removal takes two named inputs"; run_tile, run_graph, run_named_outputs, run_weighted);

    fn run_named(
        handle: &SessionHandle<Self::Session>,
        inputs: &[NamedInput<'_>],
        outputs: &mut [NamedOutput<'_>],
    ) -> Result<(), Self::Error> {
        let session = handle.session();
        session.runs.fetch_add(1, Ordering::SeqCst);

        let mask = inputs.iter().find(|input| input.name == MASK).expect("the mask is fed");
        session.passes.lock().unwrap().push(Pass {
            names: inputs.iter().map(|input| input.name.to_string()).collect(),
            shapes: inputs.iter().map(|input| input.shape.to_vec()).collect(),
            covered: mask.values.iter().filter(|value| **value == 1.0).count(),
        });

        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].name, OUTPUT);
        assert_eq!(outputs[0].buffer.len(), GraphShape::new(3, 512, 512).len());
        outputs[0].buffer.fill(session.fills);

        Ok(())
    }
}

fn session(fills: f32) -> SessionHandle<FakeSession> {
    SessionHandle::held(
        FakeSession { fills, passes: Mutex::new(Vec::new()), runs: AtomicUsize::new(0) },
        ExecutionProvider::Cpu,
    )
}

fn pipeline(mask: &Mask) -> Shared<Fake> {
    pipeline_of(ObjectRemovalVariant::Dubai(FloatPrecision::Fp32), mask)
}

/// The pipeline `variant` runs over `mask`, through the family's contract seam as an operation reaches it.
fn pipeline_of(variant: ObjectRemovalVariant, mask: &Mask) -> Shared<Fake> {
    match ObjectRemoval::carried(variant, RemovalMask::from(mask)) {
        Operation::ObjectRemoval(removal) => removal.pipeline::<Fake>(),
        other => panic!("built {other:?}"),
    }
}

/// A bright photograph with structure, so a pixel left alone and a pixel filled with black are told apart.
fn photograph(width: u32, height: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
        Rgb([200 + (x % 50) as u8, 180 + (y % 70) as u8, 210 + ((x + y) % 40) as u8])
    }))
}

fn run(
    pipeline: &Shared<Fake>,
    input: &DynamicImage,
    session: &SessionHandle<FakeSession>,
    depth: ChannelDepth,
) -> DynamicImage {
    pipeline
        .run(input, std::slice::from_ref(session), depth, None, &|| false)
        .expect("the run succeeds")
        .image
}

/// The pixels further from every covered pixel of `mask` than `reach` (along both axes), which a run must not touch.
fn beyond(mask: &Mask, reach: u32) -> Vec<bool> {
    let plane: Vec<u8> = mask.coverage().as_raw().iter().map(|value| u8::from(*value >= 128) * 255).collect();
    imaging::filter::dilate(&plane, mask.width(), mask.height(), reach)
        .iter()
        .map(|value| *value == 0)
        .collect()
}

#[test]
fn the_growth_is_eight_pixels_at_the_models_scale() {
    assert_eq!(growth(512.0), 8);
    assert_eq!(growth(1112.0), 17);
    assert_eq!(growth(2048.0), 32);
    assert_eq!(growth(300.0), 5);
    assert_eq!(growth(10.0), 1, "a growth of zero would leave the outline's edge pixels behind");
}

#[test]
fn pixels_beyond_the_grown_and_feathered_margin_are_untouched_at_eight_and_sixteen_bits() {
    // For every model: the spec's "Abu Dhabi leaves the rest of the photograph untouched" as much as Dubai's.
    let input = photograph(900, 700);
    let mask = square(900, 700, (100, 450), 120);
    let untouched = beyond(&mask, 8 + 8);

    for variant in every_variant() {
        let pipeline = pipeline_of(variant, &mask);

        // One region: its box is the 512 minimum, so the growth is 8 and the feather reaches 8 beyond it.
        assert_eq!(pipeline.stages(), 1, "{variant:?}");

        for depth in [ChannelDepth::Eight, ChannelDepth::Sixteen] {
            let output = run(&pipeline, &input, &session(0.0), depth);
            let (expected, got) = (input.to_rgb16(), output.to_rgb16());

            assert_eq!(output.color().bits_per_pixel() / 3, if depth == ChannelDepth::Eight { 8 } else { 16 });
            for (index, (a, b)) in expected.pixels().zip(got.pixels()).enumerate() {
                if untouched[index] {
                    assert_eq!(a, b, "{variant:?} {depth:?}: pixel {index} beyond the margin changed");
                }
            }

            // The upper right quarter, far from the object, is exactly the input.
            for y in 0..350 {
                for x in 450..900 {
                    assert_eq!(expected.get_pixel(x, y), got.get_pixel(x, y), "{variant:?} {depth:?}");
                }
            }
        }
    }
}

#[test]
fn every_covered_pixel_is_wholly_replaced() {
    // The fill is black and the photograph bright, so a covered pixel keeping any of its value would not be zero.
    let input = photograph(900, 700);
    let mask = square(900, 700, (300, 200), 90);
    let output = run(&pipeline(&mask), &input, &session(0.0), ChannelDepth::Eight).to_rgb8();

    for (x, y, pixel) in output.enumerate_pixels() {
        if mask.coverage().get_pixel(x, y).0[0] >= 128 {
            assert_eq!(pixel.0, [0, 0, 0], "({x}, {y}) kept some of its original value");
        }
    }
}

#[test]
fn the_edge_fades_rather_than_stepping() {
    let input = DynamicImage::ImageRgb8(RgbImage::from_pixel(900, 700, Rgb([250, 250, 250])));
    let mask = square(900, 700, (300, 200), 90);
    let output = run(&pipeline(&mask), &input, &session(0.0), ChannelDepth::Sixteen).to_rgb16();

    // Leaving the square rightwards along its middle row: black, then a gradual rise, then the photograph.
    let row: Vec<u16> = (389..420).map(|x| output.get_pixel(x, 245).0[0]).collect();
    assert_eq!(row[0], 0);
    assert!(row.windows(2).all(|pair| pair[0] <= pair[1]), "{row:?}");
    let steps: Vec<u16> = row.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(*steps.iter().max().unwrap() < u16::MAX / 4, "a step between replaced and untouched: {row:?}");
    assert_eq!(*row.last().unwrap(), 250 * 257);
}

#[test]
fn the_growth_scales_with_the_region() {
    // A region shrunk about twice as much into the view grows about twice as many photograph pixels.
    fn band(side: u32) -> usize {
        let extent = 3 * side;
        let input = DynamicImage::ImageRgb8(RgbImage::from_pixel(extent, extent, Rgb([250, 250, 250])));
        let mask = square(extent, extent, (side, side), side);
        let output = run(&pipeline(&mask), &input, &session(0.0), ChannelDepth::Sixteen).to_rgb16();

        let y = side + side / 2;
        (2 * side..extent).take_while(|x| output.get_pixel(*x, y).0[0] != 250 * 257).count()
    }

    let (near, far) = (band(500), band(1000));
    let ratio = far as f64 / near as f64;

    assert!((1.7..=2.3).contains(&ratio), "the growth went from {near} to {far} pixels");
}

#[test]
fn a_photograph_smaller_than_the_view_is_removed_at_its_own_size() {
    let input = photograph(300, 200);
    let mask = square(300, 200, (120, 80), 30);
    let session = session(0.0);
    let output = run(&pipeline(&mask), &input, &session, ChannelDepth::Eight);

    assert_eq!((output.width(), output.height()), (300, 200));
    assert_eq!(output.to_rgb8().get_pixel(130, 90).0, [0, 0, 0]);

    let passes = session.session().passes.lock().unwrap().len();
    assert_eq!(passes, 1);
}

#[test]
fn each_pass_is_fed_the_image_and_the_grown_mask_by_name_at_the_view() {
    let mask = square(900, 700, (300, 200), 90);
    let session = session(0.0);
    run(&pipeline(&mask), &photograph(900, 700), &session, ChannelDepth::Eight);

    let passes = session.session().passes.lock().unwrap().drain(..).collect::<Vec<_>>();
    let [pass] = &passes[..] else { panic!("{} passes", passes.len()) };

    assert_eq!(pass.names, ["image", "mask"]);
    assert_eq!(pass.shapes, [vec![1, 3, 512, 512], vec![1, 1, 512, 512]]);
    // The box is the 512 minimum, so the view is the crop at 1:1 and the growth is 8: the 90-px square grown by 8 on
    // each side covers 106 view pixels on a side.
    assert_eq!(pass.covered, 106 * 106);
}

#[test]
fn a_large_photograph_with_a_small_mask_is_one_view_at_the_models_size() {
    // The spec's "A large photograph with a small mask": a 3072x4096 photograph and a mask of about 500x450 are shown
    // to the model as one 512x512 view, whatever the photograph's own size, and the rest of it is left alone.
    let (width, height) = (3072, 4096);
    let mut mask = Mask::new(width, height);
    for y in 1800..2250 {
        for x in 1200..1700 {
            mask.coverage_mut().put_pixel(x, y, Luma([255]));
        }
    }

    let input = photograph(width, height);
    let session = session(0.0);
    let pipeline = pipeline(&mask);
    let output = run(&pipeline, &input, &session, ChannelDepth::Eight);

    let passes = session.session().passes.lock().unwrap().drain(..).collect::<Vec<_>>();
    let [pass] = &passes[..] else { panic!("{} passes", passes.len()) };

    assert_eq!(pipeline.stages(), 1);
    assert_eq!(pass.shapes, [vec![1, 3, 512, 512], vec![1, 1, 512, 512]]);
    assert_eq!((output.width(), output.height()), (width, height));
    assert!(matches!(output, DynamicImage::ImageRgb8(_)), "the run left the depth it was asked for");

    // The region's box is about 2x the grown mask, so everything outside it is untouched.
    let (output, input) = (output.to_rgb8(), input.to_rgb8());
    for (x, y) in [(0, 0), (width - 1, height - 1), (1450, 500), (1450, 3600), (100, 2000), (3000, 2000)] {
        assert_eq!(output.get_pixel(x, y), input.get_pixel(x, y), "({x}, {y}) was touched");
    }
    assert_eq!(output.get_pixel(1450, 2000).0, [0, 0, 0], "the covered centre was not replaced");
}

#[test]
fn progress_is_reported_once_per_region() {
    let mask = {
        let mut mask = square(3000, 2000, (100, 100), 40);
        for y in 1800..1840 {
            for x in 2800..2840 {
                mask.coverage_mut().put_pixel(x, y, Luma([255]));
            }
        }
        mask
    };
    let pipeline = pipeline(&mask);
    let reported = Mutex::new(Vec::new());
    let report = |fraction: f64| reported.lock().unwrap().push(fraction);

    pipeline
        .run(&photograph(3000, 2000), &[session(0.0)], ChannelDepth::Eight, Some(&report), &|| false)
        .expect("the run succeeds");

    assert_eq!(pipeline.stages(), 2);
    assert_eq!(*reported.lock().unwrap(), [0.5, 1.0]);
}

#[test]
fn a_run_cancelled_during_the_first_region_never_starts_the_second() {
    let mut mask = square(3000, 2000, (100, 100), 40);
    for y in 1800..1840 {
        for x in 2800..2840 {
            mask.coverage_mut().put_pixel(x, y, Luma([255]));
        }
    }

    let session = session(0.0);
    let cancelled = || session.session().runs.load(Ordering::SeqCst) >= 1;
    let outcome = pipeline(&mask).run(
        &photograph(3000, 2000),
        std::slice::from_ref(&session),
        ChannelDepth::Eight,
        None,
        &cancelled,
    );

    assert!(matches!(outcome, Err(InferenceError::Cancelled)), "{outcome:?}");
    assert_eq!(session.session().runs.load(Ordering::SeqCst), 1, "the second region's pass started");
}

#[test]
fn an_empty_mask_returns_the_photograph_at_the_depth_asked_for_and_opens_nothing() {
    // For every model: the spec's "Abu Dhabi over an empty mask" as much as Dubai's.
    let mut mask = Mask::new(320, 200);
    mask.coverage_mut().put_pixel(5, 5, Luma([127]));
    let input = photograph(320, 200);

    for variant in every_variant() {
        let pipeline = pipeline_of(variant, &mask);

        assert!(
            Model::<Fake>::sessions(pipeline.as_ref()).is_empty(),
            "{variant:?}: an empty mask asked for a session"
        );
        assert!(
            Model::<Fake>::required(pipeline.as_ref()).is_empty(),
            "{variant:?}: an empty mask asked for a model"
        );
        assert_eq!(pipeline.stages(), 0, "{variant:?}");

        let output = pipeline
            .run(&input, &[], ChannelDepth::Sixteen, None, &|| false)
            .expect("nothing to remove")
            .image;

        assert_eq!(output, DynamicImage::ImageRgb16(input.to_rgb16()), "{variant:?}");
    }
}

#[test]
fn a_mask_of_another_size_is_refused_before_anything_is_loaded_naming_both_sizes() {
    let mask = square(4096, 3072, (10, 10), 10);
    let pipeline = pipeline(&mask);
    let input = DynamicImage::ImageRgb8(ImageBuffer::new(3072, 4096));

    let refused = Model::<Fake>::admit(pipeline.as_ref(), &input).expect_err("the sizes differ");
    assert_eq!(refused.to_string(), "the 4096x3072 mask does not match the 3072x4096 image");
    assert!(matches!(refused, InferenceError::MaskSize { mask: (4096, 3072), image: (3072, 4096) }));

    let session = session(0.0);
    let ran = pipeline.run(&input, std::slice::from_ref(&session), ChannelDepth::Eight, None, &|| false);
    assert!(matches!(ran, Err(InferenceError::MaskSize { .. })));
    assert_eq!(session.session().runs.load(Ordering::SeqCst), 0);

    assert!(Model::<Fake>::admit(pipeline.as_ref(), &DynamicImage::ImageRgb8(ImageBuffer::new(4096, 3072))).is_ok());
}

#[test]
fn two_runs_of_one_operation_are_identical() {
    let mask = square(900, 700, (300, 200), 90);
    let input = photograph(900, 700);

    assert_eq!(
        run(&pipeline(&mask), &input, &session(0.3), ChannelDepth::Eight),
        run(&pipeline(&mask), &input, &session(0.3), ChannelDepth::Eight)
    );
}
