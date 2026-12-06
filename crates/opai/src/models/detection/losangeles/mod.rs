//! Los Angeles: SlimSAM-77, the object segmenter. A point on a photograph becomes the silhouette of the object under
//! it.
//!
//! Two graphs. The image encoder turns the photograph into two embeddings, once; the prompt decoder turns one point and
//! those embeddings into three candidate masks, per point. The encoding is kept in the backend's store, keyed on the
//! photograph, the encoder and the provider it ran on, so every further point on the photograph runs only the decoder.

// A port of `react-canvas-ai`'s `internal/sam/` — `preprocess.ts`, `postprocess.ts` and `engine.ts` — and only
// that: everything here is SAM's arithmetic and the reference's choices about it, general-purpose to nothing. A run:
//
//   preprocess::map_point     the point into the 1024² frame, or an empty silhouette if it is off the photograph
//   encode                    the kept encoding, or: letterbox + normalise, run the encoder, keep both embeddings
//   run_named                 the decoder, over the point, a positive label and the two embeddings, by name
//   postprocess               the best of three masks, cropped and ramped into low-resolution coverage
//
// The upscale to the photograph's pixels is not here but in `Silhouette`, paid at the size a caller asks for.

#[cfg(test)]
mod live;
pub(crate) mod postprocess;
pub(crate) mod preprocess;
pub(crate) mod silhouette;

use std::sync::Arc;

use image::DynamicImage;

use super::Detection;
use silhouette::Silhouette;

use crate::error::InferenceError;
use crate::models::ArtifactId;
use crate::models::FloatPrecision;
use crate::models::face::Point;
use crate::pipeline::session::{GraphShape, NamedInput, NamedOutput};
use crate::pipeline::{Backend, DataPipeline, Keep, Model, SharedData, SharedPrepare, checkpoint, reporter};
use crate::sessions::SessionHandle;
use rust_sak::ai::Tuning;

/// The two embeddings the encoder returns and the decoder takes, by the names both declare them under.
const EMBEDDINGS: [&str; 2] = ["image_embeddings", "image_positional_embeddings"];

/// The decoder's prompt inputs, by name.
const INPUT_POINTS: &str = "input_points";
const INPUT_LABELS: &str = "input_labels";

/// The decoder's outputs, by name.
const IOU_SCORES: &str = "iou_scores";
const PRED_MASKS: &str = "pred_masks";

/// The shape of each embedding: `[1, 256, 64, 64]`.
const EMBEDDING_SHAPE: [usize; 4] = [1, 256, 64, 64];

/// How many candidate masks the decoder returns per point.
const CANDIDATES: usize = 3;

/// A positive prompt: the point marks what belongs to the object. The reference's `1n`.
const POSITIVE: f32 = 1.0;

/// The fractions a run reports at. The encoder is nearly all of a first run's time; a kept encoding jumps straight
/// past it.
const AFTER_ENCODE: f64 = 0.8;
const AFTER_DECODE: f64 = 1.0;

/// The pipeline running `operation`, as the family's contract seam hands it back.
pub(crate) fn pipeline<B: Backend>(operation: Detection<Silhouette>) -> SharedData<B, Silhouette> {
    Arc::new(LosAngeles::new(operation))
}

/// The pipeline preparing Los Angeles at `precision`, before any point is known.
///
/// Built at a point nothing reads: preparing opens the sessions and encodes, and neither depends on where the photograph
/// will be clicked.
pub(crate) fn preparation<B: Backend>(precision: FloatPrecision) -> SharedPrepare<B> {
    Arc::new(LosAngeles::new(Detection::losangeles(precision, Point::new(0.0, 0.0))))
}

/// What the encoder computed from one photograph: both embeddings, and the size the photograph occupied in the frame.
///
/// About 8 MiB, which is why it is kept live in memory rather than serialized into a store.
pub(crate) struct Encoding {
    /// `image_embeddings`, `[1, 256, 64, 64]`.
    embeddings: Vec<f32>,
    /// `image_positional_embeddings`, `[1, 256, 64, 64]`.
    positional: Vec<f32>,
    /// `(width, height)` of the photograph inside the 1024² frame.
    resized: (u32, u32),
}

/// What becomes of an encoding whose caller was cancelled after the encoder had already run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Finished {
    /// Kept, as a run keeps it: the point was superseded, not the photograph.
    Keep,
    /// Discarded, as a preparation discards it: a cancelled preparation keeps nothing.
    DiscardIfCancelled,
}

/// One Los Angeles operation: the two graphs, the settings they open under, the point, and the name a failure is
/// reported in.
pub(crate) struct LosAngeles {
    /// The encoder, then the decoder: the order [`Model::sessions`] asks for them in.
    artifacts: [ArtifactId; 2],
    /// The measured tuning, shared by both graphs.
    profile: Tuning,
    /// The point the object is selected under, in the photograph's pixels.
    point: Point,
    /// The operation's display name, for naming it in a failure.
    name: String,
}

impl LosAngeles {
    fn new(operation: Detection<Silhouette>) -> Self {
        Self {
            artifacts: [operation.encoder(), operation.decoder()],
            profile: operation.profile(),
            point: operation.point(),
            name: operation.display_name(),
        }
    }

    /// The photograph's encoding: the one kept for it, or one computed now and kept.
    ///
    /// Keyed on the photograph's identity, the encoder artifact and the provider the encoder session was built on, so
    /// an encoding from one provider is never decoded beside another's. A failed encode is not kept, and neither is one
    /// cancelled before the encoder ran.
    ///
    /// One cancelled **after** the encoder finished is `finished`'s to decide. A run keeps it: the point was superseded,
    /// not the photograph, and the next point on it would pay for the same encode again. A preparation discards it,
    /// because a cancelled preparation is a dialog that closed and keeps nothing.
    fn encode<B: Backend>(
        &self,
        input: &DynamicImage,
        encoder: &SessionHandle<B::Session>,
        keep: Keep<'_>,
        cancelled: &dyn Fn() -> bool,
        finished: Finished,
    ) -> Result<Arc<Encoding>, InferenceError> {
        let key = format!("{}|{}|{}", keep.identity, self.artifacts[0].as_str(), encoder.provider());

        keep.store.get_or_compute(&key, cancelled, || {
            if cancelled() {
                return Err(InferenceError::Cancelled);
            }

            let presented = preprocess::present(input);
            let side = preprocess::SAM_INPUT_SIZE as usize;
            let length = EMBEDDING_SHAPE.iter().product::<usize>();
            let (mut embeddings, mut positional) = (vec![0.0_f32; length], vec![0.0_f32; length]);

            let mut outputs = [
                NamedOutput { name: EMBEDDINGS[0], buffer: &mut embeddings },
                NamedOutput { name: EMBEDDINGS[1], buffer: &mut positional },
            ];

            // The encoder has one input, `pixel_values`, so it is fed positionally; its two outputs are taken by name.
            B::run_named_outputs(encoder, &presented.tensor, GraphShape::new(3, side, side), &mut outputs)
                .map_err(InferenceError::run(&self.name, 0))?;

            // A preparation stopped while it was encoding keeps nothing; a run keeps what it already paid for, and its
            // own cancellation is seen at the checkpoint before the decoder.
            if finished == Finished::DiscardIfCancelled && cancelled() {
                return Err(InferenceError::Cancelled);
            }

            Ok(Encoding { embeddings, positional, resized: presented.resized })
        })
    }
}

impl<B: Backend> Model<B> for LosAngeles {
    fn required(&self) -> &[ArtifactId] {
        &self.artifacts
    }

    /// The encoder, then the decoder, each under the one profile measured for the model.
    fn sessions(&self) -> Vec<(&ArtifactId, &Tuning)> {
        self.artifacts.iter().map(|artifact| (artifact, &self.profile)).collect()
    }
}

impl<B: Backend> DataPipeline<B> for LosAngeles {
    type Output = Silhouette;

    fn run(
        &self,
        input: &DynamicImage,
        sessions: &[SessionHandle<B::Session>],
        keep: Keep<'_>,
        progress: Option<&dyn Fn(f64)>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Silhouette, InferenceError> {
        let report = reporter(progress);
        let size = (input.width(), input.height());

        if size.0 == 0 || size.1 == 0 {
            return Err(InferenceError::Untileable { width: size.0, height: size.1 });
        }

        if cancelled() {
            return Err(InferenceError::Cancelled);
        }

        // Before the encoding: a point off the photograph selects nothing, and pays for nothing.
        let resized = preprocess::resized_size(size.0, size.1);
        let Some(mapped) = preprocess::map_point(self.point, size, resized) else {
            report(AFTER_DECODE);
            return Ok(Silhouette::empty(size));
        };

        let encoding = self.encode::<B>(input, &sessions[0], keep, cancelled, Finished::Keep)?;

        // A superseded point does not pay for the decoder.
        checkpoint(&report, cancelled, AFTER_ENCODE)?;

        let mut scores = [0.0_f32; CANDIDATES];
        let mut masks = vec![0.0_f32; CANDIDATES * postprocess::LOW_RES * postprocess::LOW_RES];

        let inputs = [
            NamedInput { name: INPUT_POINTS, shape: &[1, 1, 1, 2], values: &mapped },
            NamedInput { name: INPUT_LABELS, shape: &[1, 1, 1], values: &[POSITIVE] },
            NamedInput { name: EMBEDDINGS[0], shape: &EMBEDDING_SHAPE, values: &encoding.embeddings },
            NamedInput { name: EMBEDDINGS[1], shape: &EMBEDDING_SHAPE, values: &encoding.positional },
        ];
        let mut outputs = [
            NamedOutput { name: IOU_SCORES, buffer: &mut scores },
            NamedOutput { name: PRED_MASKS, buffer: &mut masks },
        ];

        B::run_named(&sessions[1], &inputs, &mut outputs).map_err(InferenceError::run(&self.name, 0))?;

        let best = postprocess::pick_best(&scores);
        let plane = postprocess::LOW_RES * postprocess::LOW_RES;
        let logits = &masks[best * plane..(best + 1) * plane];

        let low_size = postprocess::cropped_size(encoding.resized);
        let (coverage, bounds) = postprocess::coverage(logits, low_size.0, low_size.1);

        report(AFTER_DECODE);

        Ok(Silhouette::new(size, coverage, low_size, bounds, scores[best]))
    }

    /// Encodes the photograph into the store, so the first point runs only the decoder.
    fn prepare(
        &self,
        input: &DynamicImage,
        sessions: &[SessionHandle<B::Session>],
        keep: Keep<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), InferenceError> {
        if input.width() == 0 || input.height() == 0 {
            return Err(InferenceError::Untileable { width: input.width(), height: input.height() });
        }

        self.encode::<B>(input, &sessions[0], keep, cancelled, Finished::DiscardIfCancelled).map(drop)
    }
}

// Synthetic rather than invented inference, like `newyork::answer_graph`: it stands in for the two graphs' **shapes**
// — two named embeddings from the encoder, three scores and three 256² logit planes from the decoder — so the driver,
// the store and the post-processing are exercised without an ONNX Runtime. Nothing it writes is presented as a
// selection of anything real.
/// Answers the encoder's named-output call with constant embeddings.
#[cfg(test)]
pub(crate) fn answer_encoder(outputs: &mut [NamedOutput<'_>]) {
    for output in outputs.iter_mut() {
        assert!(EMBEDDINGS.contains(&output.name), "the encoder was asked for {}", output.name);
        output.buffer.fill(0.5);
    }
}

/// Answers the decoder: candidate 1 scores highest and is a square of positive logits around the point, the other two
/// are empty.
#[cfg(test)]
pub(crate) fn answer_decoder(inputs: &[NamedInput<'_>], outputs: &mut [NamedOutput<'_>]) {
    let point = inputs.iter().find(|input| input.name == INPUT_POINTS).expect("the point is fed").values;
    let (px, py) = ((point[0] / 4.0) as usize, (point[1] / 4.0) as usize);
    let plane = postprocess::LOW_RES * postprocess::LOW_RES;

    for output in outputs.iter_mut() {
        match output.name {
            IOU_SCORES => output.buffer.copy_from_slice(&[0.2, 0.95, 0.4]),
            PRED_MASKS => {
                output.buffer.fill(-10.0);
                for y in py.saturating_sub(4)..(py + 4).min(postprocess::LOW_RES) {
                    for x in px.saturating_sub(4)..(px + 4).min(postprocess::LOW_RES) {
                        output.buffer[plane + y * postprocess::LOW_RES + x] = 10.0;
                    }
                }
            }
            other => panic!("the decoder was asked for {other}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::models::face::Faces;
    use crate::pipeline::Retained;
    use crate::pipeline::test_support::stub_backend_runs;
    use crate::providers::ExecutionProvider;

    /// What the two graphs were asked, so a test can count encodes and decodes.
    #[derive(Default)]
    struct Log {
        encodes: AtomicUsize,
        decodes: AtomicUsize,
        /// Every label fed to the decoder.
        labels: Mutex<Vec<f32>>,
    }

    struct FakeSession {
        log: Arc<Log>,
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
        ) -> Result<SessionHandle<Self::Session>, crate::error::SessionError> {
            unreachable!("the pipeline is handed its sessions")
        }

        fn run_named_outputs(
            handle: &SessionHandle<Self::Session>,
            input: &[f32],
            input_shape: GraphShape,
            outputs: &mut [NamedOutput<'_>],
        ) -> Result<(), Self::Error> {
            assert_eq!(input.len(), input_shape.len());
            handle.session().log.encodes.fetch_add(1, Ordering::SeqCst);
            answer_encoder(outputs);
            Ok(())
        }

        fn run_named(
            handle: &SessionHandle<Self::Session>,
            inputs: &[NamedInput<'_>],
            outputs: &mut [NamedOutput<'_>],
        ) -> Result<(), Self::Error> {
            let log = &handle.session().log;
            log.decodes.fetch_add(1, Ordering::SeqCst);

            let labels = inputs.iter().find(|input| input.name == INPUT_LABELS).expect("a label is fed");
            log.labels.lock().unwrap().extend_from_slice(labels.values);

            for input in inputs {
                assert_eq!(input.values.len(), input.shape.iter().product::<usize>(), "{}", input.name);
            }

            answer_decoder(inputs, outputs);
            Ok(())
        }

        stub_backend_runs!("Los Angeles takes the two named seams"; run_tile, run_graph, run_weighted);
    }

    fn sessions() -> (Vec<SessionHandle<FakeSession>>, Arc<Log>) {
        let log = Arc::new(Log::default());
        let handle = |log: &Arc<Log>| SessionHandle::held(FakeSession { log: Arc::clone(log) }, ExecutionProvider::Cpu);

        (vec![handle(&log), handle(&log)], log)
    }

    fn photograph() -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_pixel(400, 300, image::Rgb([90, 120, 30])))
    }

    fn at(x: f32, y: f32) -> LosAngeles {
        LosAngeles::new(Detection::losangeles(FloatPrecision::Fp32, Point::new(x, y)))
    }

    fn run(pipeline: &LosAngeles, sessions: &[SessionHandle<FakeSession>], store: &Retained) -> Silhouette {
        DataPipeline::<Fake>::run(pipeline, &photograph(), sessions, Keep { store, identity: "photo" }, None, &|| false)
            .expect("a run")
    }

    #[test]
    fn ten_points_run_the_encoder_once_and_the_decoder_ten_times() {
        let (sessions, log) = sessions();
        let store = Retained::default();

        for index in 0..10 {
            let silhouette = run(&at(20.0 + index as f32 * 30.0, 150.0), &sessions, &store);
            assert!(!silhouette.is_empty(), "point {index} selected nothing");
        }

        assert_eq!(log.encodes.load(Ordering::SeqCst), 1);
        assert_eq!(log.decodes.load(Ordering::SeqCst), 10);
        assert!(log.labels.lock().unwrap().iter().all(|label| *label == POSITIVE), "a point was not positive");
    }

    #[test]
    fn the_best_scored_candidate_is_the_silhouette_and_it_is_in_the_photographs_pixels() {
        let (sessions, _) = sessions();
        let silhouette = run(&at(200.0, 150.0), &sessions, &Retained::default());

        assert_eq!(silhouette.score(), 0.95);
        assert_eq!((silhouette.width(), silhouette.height()), (400, 300));

        let rendered = silhouette.render(400, 300);
        assert!(rendered.get_pixel(200, 150).0[0] >= 128, "the point itself is not covered");
        assert!(rendered.get_pixel(5, 5).0[0] < 128, "a far corner is covered");
    }

    #[test]
    fn a_point_off_the_photograph_is_empty_and_runs_neither_graph() {
        let (sessions, log) = sessions();

        for (x, y) in [(-1.0, 10.0), (400.0, 10.0), (10.0, 300.0)] {
            let silhouette = run(&at(x, y), &sessions, &Retained::default());
            assert!(silhouette.is_empty(), "({x}, {y}) selected something");
        }

        assert_eq!(log.decodes.load(Ordering::SeqCst), 0);
        assert_eq!(log.encodes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_cancelled_run_skips_the_decoder_and_keeps_no_encoding() {
        let (sessions, log) = sessions();
        let store = Retained::default();
        let checks = AtomicUsize::new(0);

        // Cancelled from the second check on — after the first, so the run gets into the encode.
        let outcome = DataPipeline::<Fake>::run(
            &at(200.0, 150.0),
            &photograph(),
            &sessions,
            Keep { store: &store, identity: "photo" },
            None,
            &|| checks.fetch_add(1, Ordering::SeqCst) >= 1,
        );

        assert!(matches!(outcome, Err(InferenceError::Cancelled)), "{outcome:?}");
        assert_eq!(log.decodes.load(Ordering::SeqCst), 0, "a cancelled point paid for the decoder");
        assert_eq!(store.len(), 0, "an encode cancelled before the encoder ran was kept");
    }

    #[test]
    fn a_run_cancelled_after_the_encoder_ran_keeps_the_encoding_and_skips_the_decoder() {
        let (sessions, log) = sessions();
        let store = Retained::default();

        // Cancelled from the moment the encoder has run: the point is superseded, the photograph is not.
        let outcome = DataPipeline::<Fake>::run(
            &at(200.0, 150.0),
            &photograph(),
            &sessions,
            Keep { store: &store, identity: "photo" },
            None,
            &|| log.encodes.load(Ordering::SeqCst) > 0,
        );

        assert!(matches!(outcome, Err(InferenceError::Cancelled)), "{outcome:?}");
        assert_eq!(log.decodes.load(Ordering::SeqCst), 0, "a superseded point paid for the decoder");
        assert_eq!(store.len(), 1, "an encoding the run had already paid for was thrown away");

        run(&at(100.0, 100.0), &sessions, &store);
        assert_eq!(log.encodes.load(Ordering::SeqCst), 1, "the next point encoded again");
    }

    #[test]
    fn a_preparation_cancelled_after_the_encoder_ran_keeps_nothing() {
        let (sessions, log) = sessions();
        let store = Retained::default();

        let outcome = DataPipeline::<Fake>::prepare(
            &at(0.0, 0.0),
            &photograph(),
            &sessions,
            Keep { store: &store, identity: "photo" },
            &|| log.encodes.load(Ordering::SeqCst) > 0,
        );

        assert!(matches!(outcome, Err(InferenceError::Cancelled)), "{outcome:?}");
        assert_eq!(log.encodes.load(Ordering::SeqCst), 1);
        assert_eq!(store.len(), 0, "a cancelled preparation kept its encoding");
    }

    #[test]
    fn prepare_encodes_and_the_first_point_then_only_decodes() {
        let (sessions, log) = sessions();
        let store = Retained::default();
        let pipeline = at(200.0, 150.0);

        DataPipeline::<Fake>::prepare(
            &pipeline,
            &photograph(),
            &sessions,
            Keep { store: &store, identity: "photo" },
            &|| false,
        )
        .expect("prepared");
        assert_eq!(log.encodes.load(Ordering::SeqCst), 1);

        run(&pipeline, &sessions, &store);

        assert_eq!(log.encodes.load(Ordering::SeqCst), 1, "the first point encoded again");
        assert_eq!(log.decodes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn another_photograph_is_encoded_again() {
        let (sessions, log) = sessions();
        let store = Retained::default();

        for identity in ["one", "two"] {
            DataPipeline::<Fake>::run(
                &at(50.0, 50.0),
                &photograph(),
                &sessions,
                Keep { store: &store, identity },
                None,
                &|| false,
            )
            .expect("a run");
        }

        assert_eq!(log.encodes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn the_pipeline_opens_the_encoder_then_the_decoder_under_the_measured_profile() {
        let operation = Detection::losangeles(FloatPrecision::Fp16, Point::new(1.0, 1.0));
        let pipeline = LosAngeles::new(operation);

        assert_eq!(Model::<Fake>::required(&pipeline), &[operation.encoder(), operation.decoder()]);

        let opened = Model::<Fake>::sessions(&pipeline);
        assert_eq!(opened.len(), 2);
        assert_eq!(*opened[0].0, operation.encoder());
        assert_eq!(*opened[1].0, operation.decoder());
        assert!(opened.iter().all(|(_, profile)| **profile == operation.profile()));

        // A face detection is a different instantiation altogether, and New York's pipeline is its own.
        let _: Detection<Faces> = Detection::newyork(FloatPrecision::Fp16);
    }
}
