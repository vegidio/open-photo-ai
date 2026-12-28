use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use image::{DynamicImage, RgbImage};
use opai::{ChainFaces, Faces, InferenceError, Picture};

use super::pipeline::Slots;
use super::{Keep, Pipeline, RunOutcome, outcome, picker_extensions};

/// `gui-analytics`: a failure whose text names a file still marks its action's span as failed, with a reason that
/// names none. `opai`'s errors carry the path they failed on.
#[test]
fn a_failures_span_reason_never_names_the_file_its_text_does() {
    use std::path::PathBuf;

    use super::{Detected, ExportOutcome, SuggestError};
    use crate::command::{Ended, Outcome};
    use crate::export::batch::Failure;

    let text = || "failed to read /Users/me/Holiday Photos/a.jpg: No such file or directory".to_string();
    let failures: [Box<dyn Outcome>; 9] = [
        Box::new(RunOutcome::Failed(text())),
        Box::new(Err::<(), _>(SuggestError::Failed(text()))),
        Box::new(Detected(Err(text()))),
        Box::new(ExportOutcome::Failed(Failure::Unreadable)),
        Box::new(ExportOutcome::Failed(Failure::NotReady)),
        Box::new(ExportOutcome::Failed(Failure::Analysis(Some(text())))),
        Box::new(ExportOutcome::Failed(Failure::Analysis(None))),
        Box::new(ExportOutcome::Failed(Failure::Enhance(text()))),
        Box::new(ExportOutcome::Failed(Failure::Write {
            destination: PathBuf::from("/Users/me/out/a.png"),
            message: text(),
        })),
    ];

    for failure in &failures {
        let Ended::Failed(reason) = failure.ended() else { panic!("a failure did not end as failed") };
        assert!(!reason.is_empty());
        assert!(!reason.contains('/') && !reason.contains("Holiday"), "the span's reason names a file: {reason}");
    }
}
use crate::images::Rendition;

fn picture(identity: &str, width: u32, height: u32) -> Picture {
    Picture::new("/enhanced", DynamicImage::ImageRgb8(RgbImage::new(width, height)), identity)
}

fn produced(faces: ChainFaces) -> Result<(Picture, ChainFaces, Vec<Option<opai::TileCount>>), InferenceError> {
    Ok((picture("result", 4, 3), faces, Vec::new()))
}

#[test]
fn a_stop_and_a_shutdown_are_stopped_and_every_other_error_failed() {
    assert!(matches!(outcome(Err(InferenceError::Cancelled), true), RunOutcome::Stopped));
    assert!(matches!(outcome(Err(InferenceError::Shutdown), false), RunOutcome::Stopped));

    let failed = outcome(Err(InferenceError::Untileable { width: 0, height: 0 }), false);
    assert!(matches!(&failed, RunOutcome::Failed(reason) if reason.contains("0x0")), "{failed:?}");
    // A failure that raced a stop is still a failure: the stop did not cause it.
    assert!(matches!(
        outcome(Err(InferenceError::Untileable { width: 0, height: 0 }), true),
        RunOutcome::Failed(_)
    ));
}

#[test]
fn an_analysis_stopped_or_shut_down_is_stopped_and_every_other_error_failed() {
    use super::{SuggestError, suggestion};

    assert_eq!(suggestion(Err(InferenceError::Cancelled), true).unwrap_err(), SuggestError::Stopped);
    assert_eq!(suggestion(Err(InferenceError::Shutdown), false).unwrap_err(), SuggestError::Stopped);
    let failed = suggestion(Err(InferenceError::Untileable { width: 0, height: 0 }), true).unwrap_err();
    assert!(matches!(&failed, SuggestError::Failed(reason) if reason.contains("0x0")), "{failed:?}");

    let answered = || Ok(opai::Suggestions { suggested: vec![opai::Suggestion::Denoise], incomplete: None });
    assert_eq!(suggestion(answered(), true).unwrap_err(), SuggestError::Stopped, "a late answer was applied");
    let applied = suggestion(answered(), false).expect("an answer in time is applied");
    assert_eq!(applied.suggested, [opai::Suggestion::Denoise]);
}

#[test]
fn a_result_that_lands_after_its_token_was_cancelled_is_stopped() {
    assert!(matches!(outcome(produced(ChainFaces::NotAsked), true), RunOutcome::Stopped));
}

#[test]
fn a_result_is_enhanced_and_a_failed_detection_is_carried_beside_it() {
    let RunOutcome::Enhanced { picture, faces_failed, found, .. } = outcome(produced(ChainFaces::NotAsked), false)
    else {
        panic!("a result was not enhanced");
    };
    assert_eq!(picture.identity(), "result");
    assert!(!faces_failed);
    assert_eq!(found, None, "a chain that looked for no faces reported some");

    let failed = outcome(produced(ChainFaces::Failed(InferenceError::Shutdown)), false);
    let RunOutcome::Enhanced { faces_failed, found, .. } = failed else {
        panic!("a result was not enhanced")
    };
    assert!(faces_failed);
    assert_eq!(found, Some(Faces::empty()), "a failed detection is not recorded as nobody");
}

#[test]
fn the_faces_a_run_found_are_carried_out_of_it_in_detector_order() {
    use crate::faces::choice::tests::face;

    let faces = Faces::new([face(50.0, 0.0, 10.0), face(0.0, 0.0, 600.0)]);
    let RunOutcome::Enhanced { faces_failed, found, .. } = outcome(produced(ChainFaces::Found(faces.clone())), false)
    else {
        panic!("a result was not enhanced");
    };
    assert!(!faces_failed);
    assert_eq!(found, Some(faces), "the faces found were not carried, or were reordered");

    let nobody = outcome(produced(ChainFaces::Found(Faces::empty())), false);
    assert!(matches!(nobody, RunOutcome::Enhanced { found: Some(found), .. } if found.is_empty()));
}

#[test]
fn a_pictures_rendition_is_made_once_per_bound_and_then_served_from_the_cache() {
    let pipeline = Pipeline::default();
    let result = picture("result", 800, 600);
    let small = Rendition { identity: "result".into(), bound: 100, crop: None };
    let wanted = Arc::new(());
    let wanted = Arc::downgrade(&wanted);

    let (first, _) = pipeline.render_picture_blocking(&result, &small, &wanted);
    let first = first.expect("the rendition is made");
    assert_eq!(first.size(0).width.0, 100, "the picture was not reduced to the bound");
    let (again, _) = pipeline.render_picture_blocking(&picture("result", 1, 1), &small, &wanted);
    assert_eq!(again.expect("served").id, first.id, "the same bound was made a second time");

    let (larger, _) = pipeline.render_picture_blocking(
        &result,
        &Rendition { identity: "result".into(), bound: 400, crop: None },
        &wanted,
    );
    assert_ne!(larger.expect("made").id, first.id, "another bound was served from the first");
    assert_eq!(pipeline.renditions.forget("result").len(), 2);
}

#[test]
fn a_pictures_rendition_no_longer_wanted_is_not_made() {
    let pipeline = Pipeline::default();
    let rendition = Rendition { identity: "result".into(), bound: 100, crop: None };
    let gone = Arc::downgrade(&Arc::new(()));

    let (image, _) = pipeline.render_picture_blocking(&picture("result", 800, 600), &rendition, &gone);
    assert!(image.is_none(), "a rendition nobody wants was made");
    assert!(pipeline.renditions.forget("result").is_empty(), "a rendition nobody wants was kept");
}

/// The real run, on the CPU, of the default denoise over `fixtures/test.dat`, through the native backend's chain.
///
/// Ignored because it needs this machine's installed ONNX Runtime and downloads the denoise model on its first run,
/// which a CI runner has neither the time nor the network for. Run with `cargo test -p gui -- --ignored`.
#[test]
#[ignore = "runs a real model: needs the installed runtime and the denoise model (downloaded on first run)"]
fn a_denoise_on_the_fixture_runs_on_the_cpu_and_keeps_the_sources_dimensions() {
    use opai::{CancellationToken, ExecutionProvider, Family};

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test.dat");
    let identity = opai::image::identity_blocking(&path).expect("the fixture is readable");
    let source = opai::image::load_blocking(&path).expect("the fixture decodes");
    let record = crate::images::ImageRecord {
        path: path.clone(),
        identity: Some(identity.clone()),
        dimensions: Some(source.dimensions()),
        extension: "jpg".into(),
        size: None,
    };
    let enhancement =
        crate::enhancements::new_enhancement(Family::Denoise, &record, &crate::settings::Settings::default())
            .expect("denoise is published");
    let request = super::RunRequest {
        path,
        identity,
        removal: None,
        crop: None,
        operations: vec![enhancement.operation().expect("the default denoise builds")],
        provider: ExecutionProvider::Cpu,
        choice: crate::faces::FaceChoice::default(),
    };

    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let landed = runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        let (mailbox, _inbox) = crate::enhancements::progress::mailbox();
        super::run_chain(opai, Arc::default(), request, mailbox, CancellationToken::new()).await
    });

    let RunOutcome::Enhanced { picture, .. } = landed else {
        panic!("the denoise did not land: {landed:?}")
    };
    assert_eq!(picture.dimensions(), source.dimensions());
}

#[gpui_kit::test]
fn the_scripted_folder_picker_answers_what_was_queued_and_then_a_dismissal(cx: &mut gpui_kit::TestAppContext) {
    let scripted = cx.update(super::scripted::Scripted::install);
    scripted.pick_folder_next(Some("/exports"));

    let picked = cx.update(|cx| super::backend(cx).pick_folder("Select Directory".into(), cx));
    assert_eq!(cx.foreground_executor().block_test(picked), Some(std::path::PathBuf::from("/exports")));
    let dismissed = cx.update(|cx| super::backend(cx).pick_folder("Select Directory".into(), cx));
    assert_eq!(cx.foreground_executor().block_test(dismissed), None);
    assert_eq!(scripted.state().folders_opened.borrow().len(), 2);
}

#[gpui_kit::test]
fn the_scripted_backend_records_each_detection_and_answers_it_on_demand(cx: &mut gpui_kit::TestAppContext) {
    use opai::ExecutionProvider;

    use crate::faces::choice::tests::face;

    let scripted = cx.update(super::scripted::Scripted::install);
    let task = cx.update(|cx| {
        super::backend(cx).detect("/photos/a.jpg".into(), "abc".into(), None, None, ExecutionProvider::Cpu, cx)
    });

    assert_eq!(scripted.detection_count(), 1);
    {
        let asked = &scripted.state().detections.borrow()[0];
        assert_eq!(asked.path, std::path::Path::new("/photos/a.jpg"));
        assert_eq!((asked.identity.as_str(), asked.provider), ("abc", ExecutionProvider::Cpu));
    }
    scripted.answer_detection(Ok(vec![face(1.0, 2.0, 30.0)]));
    let answered = cx.foreground_executor().block_test(task).expect("answered");
    assert_eq!(answered.as_slice(), [face(1.0, 2.0, 30.0)]);
}

/// The picker's real detection over `fixtures/test.dat` on `provider`, through the native backend's path. Not
/// served from the run store, so each provider really executes.
fn detect_on_the_fixture(provider: opai::ExecutionProvider) -> Faces {
    let options = opai::ExecuteOptions { provider, cache: false, ..Default::default() };
    let (path, identity) = fixture();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        super::detect_faces(opai, Arc::default(), path, identity, None, None, options)
            .await
            .expect("the detection ran")
    })
}

/// Ignored for the reason the denoise run above gives: it needs the installed runtime and the detector on disk
/// (downloaded on first run). Run with `cargo test -p gui -- --ignored`.
#[test]
#[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
fn the_picker_finds_a_face_in_the_fixture_on_the_cpu() {
    let faces = detect_on_the_fixture(opai::ExecutionProvider::Cpu);
    assert!(!faces.is_empty(), "no face was found in the fixture");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
fn the_picker_finds_a_face_in_the_fixture_on_coreml() {
    let faces = detect_on_the_fixture(opai::ExecutionProvider::CoreMl);
    assert!(!faces.is_empty(), "no face was found in the fixture");
}

/// The fixture's path and identity.
fn fixture() -> (std::path::PathBuf, String) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test.dat");
    let identity = opai::image::identity_blocking(&path).expect("the fixture is readable");
    (path, identity)
}

/// A framed chain over the fixture on `provider`: a 12-degree turn and a cut, through the default denoise, run
/// through the native backend's chain. Then the same chain over the same framing a second time, which `opai`'s run
/// store serves: no session is built for it and it answers the same picture.
fn framed_run_on_the_fixture(provider: opai::ExecutionProvider) {
    use opai::{CancellationToken, Family, OutputDepth, ProcessOptions};

    let (path, identity) = fixture();
    let framing = crate::images::crop::Crop::new(80, 80, 480, 400, 12_000, false, false).expect("legal");
    let record = crate::images::ImageRecord {
        path: path.clone(),
        identity: Some(identity.clone()),
        dimensions: Some((640, 640)),
        extension: "jpg".into(),
        size: None,
    };
    let enhancement =
        crate::enhancements::new_enhancement(Family::Denoise, &record, &crate::settings::Settings::default())
            .expect("denoise is published");
    let operations = vec![enhancement.operation().expect("the default denoise builds")];
    let request = super::RunRequest {
        path: path.clone(),
        identity: identity.clone(),
        removal: None,
        crop: Some(framing),
        operations: operations.clone(),
        provider,
        choice: crate::faces::FaceChoice::default(),
    };

    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        let pipeline: Arc<Pipeline> = Arc::default();
        let (mailbox, _inbox) = crate::enhancements::progress::mailbox();
        let landed = super::run_chain(opai.clone(), pipeline.clone(), request, mailbox, CancellationToken::new()).await;
        let RunOutcome::Enhanced { picture: first, .. } = landed else {
            panic!("the framed denoise did not land: {landed:?}")
        };
        assert_eq!(first.dimensions(), (480, 400), "the framed run did not land at the framing's dimensions");

        let source = super::load_framed(pipeline, path, identity, Some(framing)).await.expect("the framing loads");
        let options = ProcessOptions { provider, depth: OutputDepth::Eight, ..Default::default() };
        let again = opai.process(&source, &operations, Some(options)).await.expect("the second run lands");
        assert!(again.providers.actual.is_empty(), "the second run built a session: {:?}", again.providers);
        assert_eq!(again.picture.identity(), first.identity(), "the second run was not the first one's result");
    });
}

/// Ignored for the reason the denoise run above gives. Run with `cargo test -p gui -- --ignored framed`.
#[test]
#[ignore = "runs a real model: needs the installed runtime and the denoise model (downloaded on first run)"]
fn a_framed_run_on_the_fixture_lands_at_the_framing_and_is_served_again_on_the_cpu() {
    framed_run_on_the_fixture(opai::ExecutionProvider::Cpu);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs a real model: needs the installed runtime and the denoise model (downloaded on first run)"]
fn a_framed_run_on_the_fixture_lands_at_the_framing_and_is_served_again_on_coreml() {
    framed_run_on_the_fixture(opai::ExecutionProvider::CoreMl);
}

/// The picker's detection over the fixture framed by a cut that moves the photograph up and left, on `provider`:
/// each face is found where the whole photograph's detection found it, less the cut's origin.
fn framed_detection_on_the_fixture(provider: opai::ExecutionProvider) {
    let options = opai::ExecuteOptions { provider, cache: false, ..Default::default() };
    let whole = detect_on_the_fixture(provider);
    let largest = whole
        .iter()
        .max_by(|a, b| {
            let area = |face: &&opai::Face| {
                let rect = face.bounding_box();
                (rect.max.x - rect.min.x) * (rect.max.y - rect.min.y)
            };
            area(a).total_cmp(&area(b))
        })
        .expect("a face in the whole photograph");
    let face = largest.bounding_box();
    let (left, top) = ((face.min.x / 2.0) as u32, (face.min.y / 2.0) as u32);
    let framing = crate::images::crop::Crop::new(left, top, 640 - left, 640 - top, 0, false, false).expect("legal");

    let (path, identity) = fixture();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let framed = runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        super::detect_faces(opai, Arc::default(), path, identity, None, Some(framing), options)
            .await
            .expect("the framed detection ran")
    });

    let (dx, dy) = (left as f32, top as f32);
    let tolerance = ((face.max.x - face.min.x) * 0.05).max(4.0);
    let moved = framed.iter().map(opai::Face::bounding_box).any(|rect| {
        (rect.min.x - (face.min.x - dx)).abs() <= tolerance
            && (rect.min.y - (face.min.y - dy)).abs() <= tolerance
            && (rect.max.x - (face.max.x - dx)).abs() <= tolerance
            && (rect.max.y - (face.max.y - dy)).abs() <= tolerance
    });
    assert!(
        moved,
        "the face at {face:?} was not found at the framing's coordinates, less ({dx}, {dy}): {framed:?}"
    );
}

#[test]
#[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
fn a_framed_detection_on_the_fixture_reports_framed_coordinates_on_the_cpu() {
    framed_detection_on_the_fixture(opai::ExecutionProvider::Cpu);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs a real model: needs the installed runtime and the detector (downloaded on first run)"]
fn a_framed_detection_on_the_fixture_reports_framed_coordinates_on_coreml() {
    framed_detection_on_the_fixture(opai::ExecutionProvider::CoreMl);
}

#[test]
fn no_more_than_the_limit_hold_a_slot_at_once() {
    let slots = Slots::new(2);
    let (running, most) = (AtomicUsize::new(0), AtomicUsize::new(0));

    let wanted = Arc::new(());
    let token = Arc::downgrade(&wanted);

    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let _slot = slots.take_while_wanted(&token).expect("still wanted");
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(10));
                running.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });

    assert_eq!(most.load(Ordering::SeqCst), 2, "the gate let more through, or never filled");
    assert_eq!(*slots.lock(), 0, "a slot outlived its holder");
}

#[test]
fn a_waiter_no_longer_wanted_gives_up_without_a_slot_coming_free() {
    let slots = Slots::new(1);
    let holder = Arc::new(());
    let _held = slots.take_while_wanted(&Arc::downgrade(&holder)).expect("the gate is empty");

    let wanted = Arc::new(());
    let token = Arc::downgrade(&wanted);
    std::thread::scope(|scope| {
        let waiter = scope.spawn(|| slots.take_while_wanted(&token).is_some());
        std::thread::sleep(std::time::Duration::from_millis(20));
        drop(wanted);
        assert!(!waiter.join().expect("the waiter ran"), "a waiter no longer wanted took a slot");
    });
    assert_eq!(*slots.lock(), 1, "the waiter took the held slot");
}

#[test]
fn a_passing_render_no_longer_wanted_decodes_nothing() {
    let dir = crate::images::record::tests::temp_dir();
    let path = crate::images::record::tests::write_image(dir.path(), "a.png", 8, 6, opai::ImageFormat::Png);
    let identity = opai::image::identity_blocking(&path).expect("readable");
    let rendition = Rendition { identity, bound: 384, crop: None };
    let pipeline = Pipeline::default();

    let gone = Arc::downgrade(&Arc::new(()));
    assert!(pipeline.render_blocking(&path, &rendition, Keep::Passing, &gone).0.is_none());

    let wanted = Arc::new(());
    let (image, _) = pipeline.render_blocking(&path, &rendition, Keep::Passing, &Arc::downgrade(&wanted));
    assert!(image.is_some(), "a wanted render was skipped");
    assert_eq!(*pipeline.passing.lock(), 0, "the render kept its slot");
}

/// A `width` x `height` PNG written to a fresh directory, its identity, and the directory that holds it.
fn photograph(width: u32, height: u32) -> (rust_sak::fs::TempDir, std::path::PathBuf, String) {
    let dir = crate::images::record::tests::temp_dir();
    let path = crate::images::record::tests::write_image(dir.path(), "a.png", width, height, opai::ImageFormat::Png);
    let identity = opai::image::identity_blocking(&path).expect("readable");
    (dir, path, identity)
}

/// The rendition `rendition` of the file at `path`, made through a fresh pipeline or `pipeline`.
fn rendered(pipeline: &Pipeline, path: &std::path::Path, rendition: &Rendition) -> Arc<gpui_kit::RenderImage> {
    let wanted = Arc::new(());
    let (image, _) = pipeline.render_blocking(path, rendition, Keep::Decoded, &Arc::downgrade(&wanted));
    image.expect("the rendition is made")
}

fn size_of(image: &gpui_kit::RenderImage) -> (u32, u32) {
    let size = image.size(0);
    (size.width.0 as u32, size.height.0 as u32)
}

#[test]
fn a_framed_rendition_is_the_framings_shape_within_the_bound() {
    use crate::images::crop::tests::crop;

    let (_dir, path, identity) = photograph(400, 300);
    let pipeline = Pipeline::default();
    let framing = crop(10, 20, 200, 100, 0, true, false);

    let whole = rendered(&pipeline, &path, &Rendition { identity: identity.clone(), bound: 0, crop: Some(framing) });
    assert_eq!(size_of(&whole), (200, 100), "an unbounded framed rendition is not the rectangle's size");

    let bounded = rendered(&pipeline, &path, &Rendition { identity: identity.clone(), bound: 50, crop: Some(framing) });
    assert_eq!(
        size_of(&bounded),
        (50, 25),
        "a bounded framed rendition is not the framing's shape at the bound"
    );

    // A turn: the rectangle is in the turned photograph, and the result is still its shape within the bound.
    let turned = crop(30, 30, 300, 180, 12_000, false, false);
    let image = rendered(&pipeline, &path, &Rendition { identity, bound: 64, crop: Some(turned) });
    let (width, height) = size_of(&image);
    assert!(width <= 64 && height <= 64, "a framed rendition ran past its bound: {width}x{height}");
    assert!((f64::from(width) / f64::from(height) - 300.0 / 180.0).abs() < 0.05, "{width}x{height}");
}

#[test]
fn framed_and_unframed_renditions_of_one_file_are_cached_apart() {
    use crate::images::crop::tests::crop;

    let (_dir, path, identity) = photograph(400, 300);
    let pipeline = Pipeline::default();
    let plain = Rendition { identity: identity.clone(), bound: 100, crop: None };
    let framed =
        Rendition { identity: identity.clone(), bound: 100, crop: Some(crop(0, 0, 100, 100, 0, false, false)) };

    let first = rendered(&pipeline, &path, &plain);
    let second = rendered(&pipeline, &path, &framed);

    assert_ne!(first.id, second.id, "a framing was served the unframed rendition");
    assert_eq!(size_of(&first), (100, 75));
    assert_eq!(size_of(&second), (100, 100));
    assert_eq!(rendered(&pipeline, &path, &framed).id, second.id, "a framed rendition was made twice");
    assert_eq!(pipeline.renditions.forget(&identity).len(), 2, "forgetting the file missed one of its framings");
}

#[test]
fn a_bounded_framed_rendition_matches_the_unbounded_one_downscaled() {
    use crate::images::crop::tests::crop;
    use crate::images::pixels::reduce;

    // A smooth gradient, so a reduction taken in either order agrees closely away from the edges.
    let dir = crate::images::record::tests::temp_dir();
    let path = dir.path().join("smooth.png");
    let pixels = DynamicImage::ImageRgb8(RgbImage::from_fn(800, 600, |x, y| {
        image::Rgb([(x * 255 / 800) as u8, (y * 255 / 600) as u8, ((x + y) * 255 / 1400) as u8])
    }));
    opai::image::save_blocking(&pixels, &path, opai::ImageFormat::Png, None).expect("writable");
    let identity = opai::image::identity_blocking(&path).expect("readable");
    let pipeline = Pipeline::default();
    // Wholly inside the turned photograph, so no exposed corner's hard edge is compared across two resamplings.
    let framing = crop(183, 171, 500, 350, 7_000, false, true);

    let full = rendered(&pipeline, &path, &Rendition { identity: identity.clone(), bound: 0, crop: Some(framing) });
    let bounded = rendered(&pipeline, &path, &Rendition { identity, bound: 100, crop: Some(framing) });
    let full = image::RgbaImage::from_raw(500, 350, full.as_bytes(0).expect("one frame").to_vec()).expect("BGRA");
    // `reduce` swizzles, so the full-size rendition's BGRA comes back as RGBA order swapped twice: compare as is.
    let downscaled = reduce(&DynamicImage::ImageRgba8(full), 100);
    let bounded = bounded.as_bytes(0).expect("one frame");

    assert_eq!(bounded.len(), downscaled.as_raw().len(), "the two reductions are not one size");
    let (width, height) = (downscaled.width() as usize, downscaled.height() as usize);
    let mut worst = 0u8;
    for y in 2..height - 2 {
        for x in 2..width - 2 {
            for channel in 0..3 {
                let at = (y * width + x) * 4;
                // `downscaled` is the full rendition's BGRA swizzled once more, so its blue and red are swapped back.
                let other = downscaled.as_raw()[at + [2, 1, 0][channel]];
                worst = worst.max(bounded[at + channel].abs_diff(other));
            }
        }
    }
    assert!(worst <= 8, "the bounded framing strayed from the downscaled full one by {worst}");
}

#[test]
fn a_framed_load_answers_the_framing_and_an_unframed_one_the_file() {
    use crate::images::crop::tests::crop;
    use crate::images::crop::{cropped, identity_of};

    let (_dir, path, identity) = photograph(400, 300);
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let pipeline = Arc::new(Pipeline::default());
    let load = |crop| runtime.block_on(super::load_framed(pipeline.clone(), path.clone(), identity.clone(), crop));
    let framing = crop(10, 20, 120, 90, 12_000, false, true);

    let whole = load(None).expect("the file loads");
    assert_eq!((whole.dimensions(), whole.identity()), ((400, 300), identity.as_str()));

    let framed = load(Some(framing)).expect("the framing loads");
    assert_eq!(framed.dimensions(), (120, 90), "a framed load is not the framing's size");
    assert_eq!(framed.identity(), identity_of(&identity, framing), "a framed load is not named for its framing");
    assert_eq!(framed.pixels(), cropped(&whole, framing).pixels(), "a framed load is not the framed pixels");

    // A file rewritten since it was opened is refused, framed or not.
    let stale = runtime.block_on(super::load_framed(pipeline.clone(), path.clone(), "0".into(), Some(framing)));
    assert!(stale.is_err_and(|reason| reason.contains("changed")), "a rewritten file was framed");
}

#[test]
fn an_unframed_rendition_is_the_plain_reduction() {
    use crate::images::pixels::reduce;

    let (_dir, path, identity) = photograph(400, 300);
    let pipeline = Pipeline::default();

    let image = rendered(&pipeline, &path, &Rendition { identity, bound: 128, crop: None });

    let expected = reduce(opai::image::load_blocking(&path).expect("decodes").pixels(), 128);
    assert_eq!(
        image.as_bytes(0).expect("one frame"),
        expected.as_raw().as_slice(),
        "an unframed rendition changed"
    );
}

// ── Exporting ───────────────────────────────────────────────────────────────────────────────────────────────────

/// What a written file decoded to: its dimensions and colour type.
fn written(path: &std::path::Path) -> ((u32, u32), image::ColorType) {
    let picture = opai::image::load_blocking(path).expect("the written file decodes");
    (picture.dimensions(), picture.pixels().color())
}

fn png_target(destination: std::path::PathBuf, overwrite: bool) -> super::Target {
    super::Target {
        destination,
        format: opai::export::ExportFormat::Png,
        quality: None,
        overwrite,
        metadata: opai::export::MetadataChoice::Keep,
        remove_location: false,
    }
}

/// [`super::write_result`] over `enhanced`, on a fresh runtime, with what it reported.
fn write_now(
    enhanced: Result<Picture, InferenceError>,
    target: &super::Target,
    cancel: &opai::CancellationToken,
) -> (super::ExportOutcome, Vec<super::ExportProgress>) {
    let (mailbox, inbox) = crate::enhancements::progress::mailbox_of();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let outcome = runtime.block_on(super::write_result(enhanced, Vec::new(), target, &mailbox, cancel));
    let reports = std::iter::from_fn(|| inbox.try_wait().then(|| inbox.take()).flatten()).collect();
    (outcome, reports)
}

fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("listed")
        .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_result_is_written_at_its_dimensions_reporting_only_writing_and_numbered_the_second_time() {
    use super::{ExportOutcome, ExportProgress};

    let dir = crate::images::record::tests::temp_dir();
    let out = dir.path().join("a.png");
    let target = png_target(out.clone(), false);
    let token = opai::CancellationToken::new();

    let (first, reports) = write_now(Ok(picture("r", 40, 30)), &target, &token);
    let ExportOutcome::Exported { path, bytes, .. } = first else {
        panic!("not exported: {first:?}")
    };
    assert_eq!(path, out);
    assert_eq!(bytes, std::fs::metadata(&out).expect("on disk").len());
    assert_eq!(written(&out), ((40, 30), image::ColorType::Rgb8));
    assert_eq!(reports, [ExportProgress::Writing], "the write reported something else");

    let (second, _) = write_now(Ok(picture("r", 40, 30)), &target, &token);
    assert!(matches!(&second, ExportOutcome::Exported { path, .. } if *path == dir.path().join("a_1.png")));
}

#[test]
fn a_sixteen_bit_result_is_written_at_sixteen_bits() {
    let dir = crate::images::record::tests::temp_dir();
    let out = dir.path().join("deep.png");
    let deep = Picture::new("/deep", DynamicImage::ImageRgb16(image::ImageBuffer::new(8, 6)), "deep");

    let (outcome, _) = write_now(Ok(deep), &png_target(out.clone(), false), &opai::CancellationToken::new());

    assert!(matches!(outcome, super::ExportOutcome::Exported { .. }), "{outcome:?}");
    assert_eq!(written(&out).1, image::ColorType::Rgb16);
}

#[test]
fn a_stop_seen_after_the_chain_writes_nothing_and_reports_nothing() {
    let dir = crate::images::record::tests::temp_dir();
    let token = opai::CancellationToken::new();
    token.cancel();

    let target = png_target(dir.path().join("a.png"), false);
    let (outcome, reports) = write_now(Ok(picture("r", 4, 3)), &target, &token);
    assert_eq!(outcome, super::ExportOutcome::Stopped);
    assert!(reports.is_empty(), "a stopped export reported {reports:?}");

    let (cancelled, _) = write_now(Err(InferenceError::Cancelled), &target, &opai::CancellationToken::new());
    assert_eq!(cancelled, super::ExportOutcome::Stopped);
    assert!(names_in(dir.path()).is_empty(), "a stopped export left {:?}", names_in(dir.path()));
}

#[test]
fn a_failed_chain_is_the_enhancements_failure_and_writes_nothing() {
    let dir = crate::images::record::tests::temp_dir();
    let target = png_target(dir.path().join("a.png"), false);

    let (outcome, reports) = write_now(
        Err(InferenceError::Untileable { width: 0, height: 0 }),
        &target,
        &opai::CancellationToken::new(),
    );

    let super::ExportOutcome::Failed(crate::export::batch::Failure::Enhance(reason)) = outcome else {
        panic!("not an enhancement failure: {outcome:?}");
    };
    assert!(reason.contains("0x0"), "{reason}");
    assert!(reports.is_empty() && names_in(dir.path()).is_empty());
}

#[test]
fn a_missing_folder_fails_the_write_naming_the_destination_and_is_not_created() {
    use crate::export::batch::Failure;

    let dir = crate::images::record::tests::temp_dir();
    let out = dir.path().join("gone/a.png");

    let (outcome, _) =
        write_now(Ok(picture("r", 4, 3)), &png_target(out.clone(), false), &opai::CancellationToken::new());

    let super::ExportOutcome::Failed(Failure::Write { destination, message }) = outcome else {
        panic!("not a write failure: {outcome:?}");
    };
    assert_eq!(destination, out);
    assert!(!message.is_empty());
    assert!(!dir.path().join("gone").exists(), "the missing folder was created");
}

/// [`super::export_file`] with a real `Opai` and no operations, over the file at `path` framed as `crop`, into
/// `destination` as PNG, under `cancel`.
fn export_for_real(
    path: &std::path::Path,
    crop: Option<crate::images::crop::Crop>,
    destination: std::path::PathBuf,
    cancel: opai::CancellationToken,
) -> (super::ExportOutcome, Vec<super::ExportProgress>) {
    let identity = opai::image::identity_blocking(path).expect("readable");
    let request = super::ExportRequest {
        path: path.to_path_buf(),
        identity,
        removal: None,
        crop,
        operations: Vec::new(),
        provider: opai::ExecutionProvider::Cpu,
        choice: crate::faces::FaceChoice::default(),
        destination,
        format: opai::export::ExportFormat::Png,
        quality: None,
        overwrite: false,
        metadata: opai::export::MetadataChoice::Keep,
        remove_location: false,
    };
    let (mailbox, inbox) = crate::enhancements::progress::mailbox_of();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let outcome = runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        super::export_file(opai, Arc::default(), request, mailbox, cancel).await
    });
    let reports = std::iter::from_fn(|| inbox.try_wait().then(|| inbox.take()).flatten()).collect();
    (outcome, reports)
}

/// Ignored because `Opai::initialize` needs this machine's installed ONNX Runtime (downloaded on first run) and the
/// application's claim, which a running copy of the application holds. No model is needed. Run with
/// `cargo test -p gui -- --ignored export`.
#[test]
#[ignore = "initializes a real Opai: needs the installed runtime, and no running copy of the application"]
fn a_real_export_with_no_operations_writes_the_framed_source_and_numbers_the_second() {
    use crate::images::crop::tests::crop;

    let (dir, path, _) = photograph(400, 300);
    let out = dir.path().join("out.png");
    let framing = crop(10, 20, 120, 90, 0, false, false);

    let (first, reports) = export_for_real(&path, Some(framing), out.clone(), opai::CancellationToken::new());
    assert!(matches!(&first, super::ExportOutcome::Exported { path, .. } if *path == out), "{first:?}");
    assert_eq!(written(&out).0, (120, 90), "the framed source was not what was written");
    assert_eq!(reports, [super::ExportProgress::Writing], "an empty chain reported something besides Writing");

    let (second, _) = export_for_real(&path, Some(framing), out.clone(), opai::CancellationToken::new());
    assert!(
        matches!(&second, super::ExportOutcome::Exported { path, .. } if *path == dir.path().join("out_1.png")),
        "{second:?}"
    );
}

#[test]
#[ignore = "initializes a real Opai: needs the installed runtime, and no running copy of the application"]
fn a_real_export_of_a_sixteen_bit_png_writes_sixteen_bits() {
    let dir = crate::images::record::tests::temp_dir();
    let path = dir.path().join("deep.png");
    let deep = DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(64, 48, image::Rgb([60_000u16, 300, 9])));
    opai::image::save_blocking(&deep, &path, opai::ImageFormat::Png, None).expect("writable");
    let out = dir.path().join("out/deep.png");
    std::fs::create_dir(dir.path().join("out")).expect("a folder");

    let (outcome, _) = export_for_real(&path, None, out.clone(), opai::CancellationToken::new());

    assert!(matches!(outcome, super::ExportOutcome::Exported { .. }), "{outcome:?}");
    assert_eq!(written(&out), ((64, 48), image::ColorType::Rgb16));
}

#[test]
#[ignore = "initializes a real Opai: needs the installed runtime, and no running copy of the application"]
fn a_real_export_stopped_before_it_is_asked_writes_nothing() {
    let (dir, path, _) = photograph(40, 30);
    let out_dir = dir.path().join("out");
    std::fs::create_dir(&out_dir).expect("a folder");
    let cancel = opai::CancellationToken::new();
    cancel.cancel();

    let (outcome, reports) = export_for_real(&path, None, out_dir.join("a.png"), cancel);

    assert_eq!(outcome, super::ExportOutcome::Stopped);
    assert!(reports.is_empty());
    assert!(names_in(&out_dir).is_empty(), "a stopped export left {:?}", names_in(&out_dir));
}

#[gpui_kit::test]
fn the_scripted_backend_records_each_export_passes_its_reports_and_answers_it(cx: &mut gpui_kit::TestAppContext) {
    use super::{ExportOutcome, ExportProgress};

    let scripted = cx.update(super::scripted::Scripted::install);
    let (mailbox, inbox) = crate::enhancements::progress::mailbox_of();
    let cancel = opai::CancellationToken::new();
    let request = super::ExportRequest {
        path: "/p/a.jpg".into(),
        identity: "abc".into(),
        removal: None,
        crop: None,
        operations: Vec::new(),
        provider: opai::ExecutionProvider::Cpu,
        choice: crate::faces::FaceChoice::default(),
        destination: "/out/a.png".into(),
        format: opai::export::ExportFormat::Png,
        quality: None,
        overwrite: false,
        metadata: opai::export::MetadataChoice::Keep,
        remove_location: false,
    };
    let task = cx.update(|cx| super::backend(cx).export(request, mailbox, cancel.clone(), cx));

    assert_eq!(scripted.export_count(), 1);
    scripted.last_export(|asked| assert_eq!(asked.request.destination, std::path::Path::new("/out/a.png")));
    scripted.report_export(ExportProgress::Enhancing(0.3));
    assert_eq!(inbox.take(), Some(ExportProgress::Enhancing(0.3)), "the report did not reach the caller");

    cancel.cancel();
    assert!(scripted.last_export(|asked| asked.cancel.is_cancelled()), "the cancel is not visible");

    let landed = ExportOutcome::Exported { path: "/out/a_1.png".into(), bytes: 12, tiles: Vec::new() };
    scripted.answer_export(landed.clone());
    assert_eq!(cx.foreground_executor().block_test(task), landed);
}

#[test]
fn the_linux_picker_matches_every_casing_of_an_extension() {
    assert_eq!(picker_extensions(&["jpg", "dng", "3fr"], true), ["[jJ][pP][gG]", "[dD][nN][gG]", "3[fF][rR]"]);
}

#[test]
fn other_pickers_get_the_decoder_s_extensions_unchanged() {
    let extensions = opai::image::input_extensions();

    assert_eq!(picker_extensions(&extensions, false), extensions);
}

#[test]
fn every_bracketed_extension_still_names_its_own_format() {
    let extensions = opai::image::input_extensions();

    for (pattern, extension) in picker_extensions(&extensions, true).iter().zip(&extensions) {
        let unbracketed: String = pattern.chars().filter(|c| !matches!(c, '[' | ']') && !c.is_uppercase()).collect();
        assert_eq!(&unbracketed, extension, "{pattern} no longer spells {extension}");
    }
}

#[test]
fn the_picker_offers_camera_raw() {
    assert!(
        picker_extensions(&opai::image::input_extensions(), false)
            .iter()
            .any(|extension| extension == "dng")
    );
}

#[gpui_kit::test]
fn the_scripted_backend_answers_a_preparation_with_reports_and_then_a_selection(cx: &mut gpui_kit::TestAppContext) {
    use opai::{CancellationToken, ExecutionProvider, Family, Stage};

    use super::{SelectError, SelectPurpose};
    use crate::enhancements::progress::mailbox;
    use crate::enhancements::progress::tests::report;
    use crate::removal::outline::{test_coverage, test_silhouette};

    let scripted = cx.update(super::scripted::Scripted::install);
    let (reports, inbox) = mailbox();
    let preparing = cx.update(|cx| {
        super::backend(cx).prepare_selection(
            "/photos/a.jpg".into(),
            "abc".into(),
            ExecutionProvider::Cpu,
            reports,
            CancellationToken::new(),
            cx,
        )
    });
    assert_eq!(scripted.preparation_count(), 1);
    scripted.last_preparation(|asked| {
        assert_eq!((asked.identity.as_str(), asked.provider), ("abc", ExecutionProvider::Cpu));
        asked.report(&report(Family::Detection, Stage::Running, 0.5));
    });
    assert!(inbox.try_wait(), "the report did not reach the mailbox");
    assert_eq!(inbox.take().map(|report| report.chain_fraction), Some(0.5));
    scripted.answer_preparation(Ok(()));
    let selector = cx.foreground_executor().block_test(preparing).expect("prepared");

    let selecting = cx.update(|cx| {
        super::backend(cx).select(&selector, (12.5, 7.0), SelectPurpose::Click, CancellationToken::new(), cx)
    });
    scripted.selection(0, |asked| assert_eq!((asked.point, asked.purpose), ((12.5, 7.0), SelectPurpose::Click)));
    let disc = test_silhouette((40, 30), &test_coverage(40, 30, |x, y| (x - 20.0).hypot(y - 15.0) < 8.0));
    scripted.answer_selection(0, Ok(disc.clone()));
    assert_eq!(cx.foreground_executor().block_test(selecting), Ok(disc));

    // A selection dropped unanswered is a cancellation.
    let dropped = cx.update(|cx| {
        super::backend(cx).select(&selector, (1.0, 1.0), SelectPurpose::Hover, CancellationToken::new(), cx)
    });
    scripted.state().selections.borrow_mut().clear();
    assert_eq!(cx.foreground_executor().block_test(dropped), Err(SelectError::Cancelled));
}

/// Automatic selection over `fixtures/test.dat` on `provider`, through the native backend's path: prepared, then the
/// object under the photograph's centre selected.
fn select_on_the_fixture(provider: opai::ExecutionProvider) -> opai::Silhouette {
    use opai::CancellationToken;

    let (path, identity) = fixture();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        let (reports, _inbox) = crate::enhancements::progress::mailbox();
        let selector = super::prepare_selector(
            opai.clone(),
            Arc::default(),
            path,
            identity,
            provider,
            reports,
            CancellationToken::new(),
        )
        .await
        .expect("automatic selection was prepared");
        let (width, height) = selector.picture.dimensions();
        let centre = (f64::from(width) / 2.0, f64::from(height) / 2.0);
        super::select_object(opai, selector, centre, CancellationToken::new())
            .await
            .expect("the object was selected")
    })
}

/// Ignored for the reason the detection above gives: it needs the installed runtime and Los Angeles on disk
/// (downloaded on first run). Run with `cargo test -p gui -- --ignored select`.
#[test]
#[ignore = "runs a real model: needs the installed runtime and Los Angeles (downloaded on first run)"]
fn a_selection_at_the_fixtures_centre_finds_an_object_on_the_cpu() {
    let silhouette = select_on_the_fixture(opai::ExecutionProvider::Cpu);
    assert!(!silhouette.is_empty(), "nothing was selected at the fixture's centre");
    let framing = crate::images::crop::Framing::of((silhouette.width(), silhouette.height()), None);
    let outline = crate::removal::outline::outline(&silhouette, framing);
    println!(
        "the fixture's centre object, bounds {:?}, outlines in {} rings and {} vertices",
        silhouette.bounds(),
        outline.rings.len(),
        outline.vertices()
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs a real model: needs the installed runtime and Los Angeles (downloaded on first run)"]
fn a_selection_at_the_fixtures_centre_finds_an_object_on_coreml() {
    let silhouette = select_on_the_fixture(opai::ExecutionProvider::CoreMl);
    assert!(!silhouette.is_empty(), "nothing was selected at the fixture's centre");
}

// ── Removal before framing ──────────────────────────────────────────────────────────────────────────────────────────

/// The fractions a run with a removal (or without, for `removal: false`) and `operations` enhancements draws, when the
/// removal and the chain each report `0, 0.25, .., 1`: the removal's mapped, then the chain's, unless the removal is
/// the whole run.
fn drawn(removal: bool, operations: usize) -> Vec<f64> {
    let stages = super::Stages::new(removal, operations);
    let steps = [0.0, 0.25, 0.5, 0.75, 1.0];
    let mut fractions = Vec::new();
    if removal {
        fractions.extend(steps.map(|fraction| stages.removal_fraction(fraction)));
    }
    if !stages.removal_alone() {
        fractions.extend(steps.map(|fraction| stages.chain_fraction(fraction)));
    }
    fractions
}

#[test]
fn the_shared_fraction_never_decreases_and_reaches_one_once() {
    for (removal, operations) in [(true, 0), (true, 3), (false, 3)] {
        let fractions = drawn(removal, operations);
        assert!(
            fractions.windows(2).all(|pair| pair[1] >= pair[0]),
            "removal {removal}, k = {operations}: the fraction went back: {fractions:?}"
        );
        assert_eq!(
            fractions.iter().filter(|fraction| **fraction == 1.0).count(),
            1,
            "removal {removal}, k = {operations}: 1 was not reached exactly once: {fractions:?}"
        );
        assert_eq!(fractions.last(), Some(&1.0));
    }
    // One share each: with three enhancements, the removal's end is a quarter of the way.
    let stages = super::Stages::new(true, 3);
    assert_eq!(stages.removal_fraction(1.0), 0.25);
    assert_eq!(stages.chain_fraction(0.0), 0.25);
    assert_eq!(stages.chain_fraction(1.0 / 3.0), 0.5);
    // No removal: the chain's reports pass as they are.
    assert_eq!(super::Stages::new(false, 3).chain_fraction(0.4), 0.4);
}

#[test]
fn a_load_with_no_removal_is_the_framed_load_under_the_same_identities() {
    use crate::images::crop::tests::crop;

    let (_dir, path, identity) = photograph(400, 300);
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let pipeline = Arc::new(Pipeline::default());
    for framing in [None, Some(crop(10, 20, 120, 90, 12_000, false, true))] {
        let source = runtime
            .block_on(super::load_source(pipeline.clone(), path.clone(), identity.clone(), None, framing))
            .expect("the source loads");
        let framed = runtime
            .block_on(super::load_framed(pipeline.clone(), path.clone(), identity.clone(), framing))
            .expect("the framing loads");
        assert_eq!(source.identity(), framed.identity(), "{framing:?}: the identity changed with no removal");
        assert_eq!(source.pixels(), framed.pixels(), "{framing:?}: the pixels changed with no removal");
    }
}

/// A mask over a 120-pixel square in the middle of the 640×640 fixture.
fn fixture_mask() -> opai::Mask {
    let mut mask = opai::Mask::new(640, 640);
    for y in 260..380 {
        for x in 260..380 {
            mask.coverage_mut().put_pixel(x, y, image::Luma([255]));
        }
    }
    mask
}

/// A [`super::Removal`] of [`fixture_mask`] by Dubai FP32 on `provider`, at 8 bits, whose reports' stages are pushed
/// onto `stages`.
fn removing(
    opai: &opai::Opai,
    provider: opai::ExecutionProvider,
    stages: Arc<std::sync::Mutex<Vec<opai::Stage>>>,
) -> super::Removal {
    super::Removal {
        opai: opai.clone(),
        operation: opai::ObjectRemoval::dubai(opai::FloatPrecision::Fp32, &fixture_mask()),
        options: opai::ProcessOptions {
            provider,
            on_progress: Some(Arc::new(move |report: &opai::InferenceProgress| {
                stages.lock().unwrap().push(report.stage.clone());
            })),
            ..Default::default()
        },
    }
}

/// Two framings of the masked fixture on `provider`: the first removes the objects, under an identity other than the
/// unremoved framing's; the second is served the removal from `opai`'s run store, so Dubai reports only `Cached`.
fn removal_on_the_fixture(provider: opai::ExecutionProvider) {
    use crate::images::crop::Crop;

    let (path, identity) = fixture();
    let first = Crop::new(100, 100, 400, 360, 15_000, false, false).expect("legal");
    let second = Crop::new(150, 120, 380, 300, 0, true, false).expect("legal");
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        let pipeline: Arc<Pipeline> = Arc::default();
        let load = |removal, crop| super::load_source(pipeline.clone(), path.clone(), identity.clone(), removal, crop);

        let stages = Arc::default();
        let removed = load(Some(removing(&opai, provider, Arc::clone(&stages))), Some(first)).await.expect("removed");
        let unremoved = load(None, Some(first)).await.expect("loaded");
        assert_eq!(removed.dimensions(), unremoved.dimensions(), "the removal changed the framing's size");
        assert_ne!(removed.identity(), unremoved.identity(), "the removed framing kept the unremoved identity");

        let again: Arc<std::sync::Mutex<Vec<opai::Stage>>> = Arc::default();
        let reframed = load(Some(removing(&opai, provider, Arc::clone(&again))), Some(second)).await.expect("removed");
        assert_eq!(reframed.dimensions(), (380, 300));
        let again = again.lock().unwrap();
        assert!(!again.is_empty(), "the second removal reported nothing");
        assert!(
            again.iter().all(|stage| matches!(stage, opai::Stage::Cached)),
            "the second framing ran Dubai again: {again:?}"
        );
    });
}

/// Ignored: it runs Dubai, which needs the installed runtime and the model on disk (downloaded on first run). Run with
/// `cargo test -p gui -- --ignored removal_on_the_fixture`.
#[test]
#[ignore = "runs a real model: needs the installed runtime and Dubai (downloaded on first run)"]
fn removal_on_the_fixture_is_made_once_for_two_framings_on_the_cpu() {
    removal_on_the_fixture(opai::ExecutionProvider::Cpu);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs a real model: needs the installed runtime and Dubai (downloaded on first run)"]
fn removal_on_the_fixture_is_made_once_for_two_framings_on_coreml() {
    removal_on_the_fixture(opai::ExecutionProvider::CoreMl);
}

/// A run whose token is cancelled by the time its removal answers stops there: the chain after it never reports, and
/// the run is stopped rather than failed. Cancelled before it starts, which `opai` notices before Dubai runs, so the
/// mailbox's latest report, if any, is the removal's.
#[test]
#[ignore = "initializes a real Opai: needs the installed runtime, and no running copy of the application"]
fn removal_on_the_fixture_cancelled_during_the_removal_stops_before_the_chain() {
    use opai::Family;

    let (path, identity) = fixture();
    let record = crate::images::ImageRecord {
        path: path.clone(),
        identity: Some(identity.clone()),
        dimensions: Some((640, 640)),
        extension: "jpg".into(),
        size: None,
    };
    let denoise = crate::enhancements::new_enhancement(Family::Denoise, &record, &crate::settings::Settings::default())
        .expect("denoise is published");
    let cancel = opai::CancellationToken::new();
    cancel.cancel();
    let request = super::RunRequest {
        path,
        identity,
        removal: Some(opai::ObjectRemoval::dubai(opai::FloatPrecision::Fp32, &fixture_mask())),
        crop: None,
        operations: vec![denoise.operation().expect("the default denoise builds")],
        provider: opai::ExecutionProvider::Cpu,
        choice: crate::faces::FaceChoice::default(),
    };
    let (mailbox, inbox) = crate::enhancements::progress::mailbox();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let landed = runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        super::run_chain(opai, Arc::default(), request, mailbox, cancel).await
    });

    assert!(matches!(landed, RunOutcome::Stopped), "a run cancelled during its removal was {landed:?}");
    let latest = inbox.try_wait().then(|| inbox.take()).flatten();
    assert!(
        latest.is_none_or(|report| report.subject.family() == Family::ObjectRemoval),
        "the chain after the removal reported"
    );
}

// ── 5.1: a masked photograph through the native backend ────────────────────────────────────────────────────────────

/// [`fixture_mask`] with one more covered pixel, chosen from the clock, so `opai`'s run store has never seen it and
/// Dubai really runs on the provider under test.
fn unseen_mask() -> opai::Mask {
    let mut mask = fixture_mask();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos();
    mask.coverage_mut().put_pixel(380 + nanos % 40, 300 + (nanos / 40) % 40, image::Luma([255]));
    mask
}

/// The smallest rectangle holding every pixel of `framed` (a framed mask) at or above 1, grown by `margin`: what is
/// "near the mask" in the framed photograph.
fn near(framed: &image::GrayImage, margin: u32) -> Option<(u32, u32, u32, u32)> {
    let covered = framed.enumerate_pixels().filter(|(_, _, value)| value.0[0] > 0);
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    let mut any = false;
    for (x, y, _) in covered {
        any = true;
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
    }
    any.then(|| (left.saturating_sub(margin), top.saturating_sub(margin), right + margin, bottom + margin))
}

/// The run of `request` through the native backend's chain.
async fn run_now(opai: &opai::Opai, pipeline: &Arc<Pipeline>, request: super::RunRequest) -> Picture {
    let (mailbox, _inbox) = crate::enhancements::progress::mailbox();
    let cancel = opai::CancellationToken::new();
    match super::run_chain(opai.clone(), pipeline.clone(), request, mailbox, cancel).await {
        RunOutcome::Enhanced { picture, .. } => picture,
        other => panic!("the run did not land: {other:?}"),
    }
}

/// The masked fixture framed by a 15° turn whose cut crosses the mask, run through the native backend on `provider`:
///
/// - the result has the framing's size, and differs from the unmasked run where the mask is;
/// - every pixel more than 48 px from the framed mask matches the unmasked run of the same framing within 1/255;
/// - a second framing is served the removal from the run store: Dubai reports only `Cached`;
/// - an export of a 16-bit copy at 16 bits writes a 16-bit file with the region changed.
fn masked_fixture_through_the_backend(provider: opai::ExecutionProvider) {
    use crate::images::crop::{Crop, cropped};

    let (path, identity) = fixture();
    let mask = unseen_mask();
    let removal = opai::ObjectRemoval::dubai(opai::FloatPrecision::Fp32, &mask);
    // A cut whose left edge, at x = 300 before the turn, runs through the 260..380 square.
    let framing = Crop::new(300, 140, 300, 360, 15_000, false, false).expect("a legal framing");
    let request = |removal: Option<opai::Operation>| super::RunRequest {
        path: path.clone(),
        identity: identity.clone(),
        removal,
        crop: Some(framing),
        operations: Vec::new(),
        provider,
        choice: crate::faces::FaceChoice::default(),
    };

    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        let pipeline: Arc<Pipeline> = Arc::default();

        let masked = run_now(&opai, &pipeline, request(Some(removal.clone()))).await;
        let unmasked = run_now(&opai, &pipeline, request(None)).await;
        assert_eq!(masked.dimensions(), (framing.width(), framing.height()), "the result is not the framing's size");
        assert_eq!(masked.dimensions(), unmasked.dimensions());

        let coverage = Picture::new("/mask", DynamicImage::ImageLuma8(mask.coverage().clone()), "mask");
        let framed_mask = cropped(&coverage, framing).pixels().to_luma8();
        let (left, top, right, bottom) = near(&framed_mask, 48).expect("the cut keeps part of the mask");
        let (masked_rgb, unmasked_rgb) = (masked.pixels().to_rgb8(), unmasked.pixels().to_rgb8());
        let (mut far, mut worst, mut changed) = (0usize, 0u8, 0usize);
        for (x, y, pixel) in masked_rgb.enumerate_pixels() {
            let other = unmasked_rgb.get_pixel(x, y);
            let difference = pixel.0.iter().zip(other.0).map(|(a, b)| a.abs_diff(b)).max().unwrap();
            if (left..=right).contains(&x) && (top..=bottom).contains(&y) {
                changed += usize::from(framed_mask.get_pixel(x, y).0[0] >= 128 && difference > 8);
            } else {
                far += 1;
                worst = worst.max(difference);
            }
        }
        assert!(far > 10_000, "too few pixels far from the mask to compare: {far}");
        assert!(worst <= 1, "a pixel far from the mask changed by {worst}/255");
        assert!(changed > 100, "the masked region was not changed: {changed} pixels");

        // Another framing reuses the removal.
        let stages = Arc::default();
        let mut again = removing(&opai, provider, Arc::clone(&stages));
        again.operation = removal.clone();
        let second = Crop::new(200, 200, 300, 300, 0, true, false).expect("legal");
        super::load_source(pipeline.clone(), path.clone(), identity.clone(), Some(again), Some(second))
            .await
            .expect("the second framing loads");
        let stages = stages.lock().unwrap();
        assert!(
            !stages.is_empty() && stages.iter().all(|stage| matches!(stage, opai::Stage::Cached)),
            "{stages:?}"
        );
    });

    // A 16-bit copy of the fixture, exported with its removal at 16 bits.
    let dir = crate::images::record::tests::temp_dir();
    let sixteen = dir.path().join("sixteen.png");
    let source = opai::image::load_blocking(&path).expect("the fixture decodes");
    DynamicImage::ImageRgb16(source.pixels().to_rgb16())
        .save(&sixteen)
        .expect("the 16-bit copy is written");
    let sixteen_identity = opai::image::identity_blocking(&sixteen).expect("readable");
    let destination = dir.path().join("exported.png");
    let request = super::ExportRequest {
        path: sixteen.clone(),
        identity: sixteen_identity,
        removal: Some(removal),
        crop: Some(framing),
        operations: Vec::new(),
        provider,
        choice: crate::faces::FaceChoice::default(),
        destination: destination.clone(),
        format: opai::export::ExportFormat::Png,
        quality: None,
        overwrite: true,
        metadata: opai::export::MetadataChoice::Keep,
        remove_location: false,
    };
    let (mailbox, _inbox) = crate::enhancements::progress::mailbox_of();
    let outcome = runtime.block_on(async {
        let opai = opai::Opai::initialize(opai::APP_NAME, None).await.expect("opai initializes");
        super::export_file(opai, Arc::default(), request, mailbox, opai::CancellationToken::new()).await
    });
    assert!(matches!(outcome, super::ExportOutcome::Exported { .. }), "the export failed: {outcome:?}");
    let ((width, height), color) = written(&destination);
    assert_eq!((width, height), (framing.width(), framing.height()));
    // A turned framing has transparent corners, so the file carries alpha.
    assert_eq!(
        color.bytes_per_pixel() / color.channel_count(),
        2,
        "the export was not written at 16 bits: {color:?}"
    );

    let exported = opai::image::load_blocking(&destination).expect("decodes").pixels().to_rgb16();
    let unremoved = cropped(&opai::image::load_blocking(&sixteen).expect("decodes"), framing).pixels().to_rgb16();
    let framed_mask = square_framed(framing);
    let changed = exported
        .enumerate_pixels()
        .filter(|(x, y, pixel)| {
            framed_mask.get_pixel(*x, *y).0[0] >= 128
                && pixel.0.iter().zip(unremoved.get_pixel(*x, *y).0).any(|(a, b)| a.abs_diff(b) > 8 * 257)
        })
        .count();
    assert!(changed > 100, "the exported region was not changed: {changed} pixels");
}

/// [`fixture_mask`] framed as `framing`: where the square lands in the framed photograph.
fn square_framed(framing: crate::images::crop::Crop) -> image::GrayImage {
    let coverage = Picture::new("/mask", DynamicImage::ImageLuma8(fixture_mask().coverage().clone()), "mask");
    crate::images::crop::cropped(&coverage, framing).pixels().to_luma8()
}

/// Ignored: it runs Dubai, which needs the installed runtime and the model on disk (downloaded on first run). Run with
/// `cargo test -p gui -- --ignored masked_fixture`.
#[test]
#[ignore = "runs a real model: needs the installed runtime and Dubai (downloaded on first run)"]
fn masked_fixture_through_the_backend_on_the_cpu() {
    masked_fixture_through_the_backend(opai::ExecutionProvider::Cpu);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs a real model: needs the installed runtime and Dubai (downloaded on first run)"]
fn masked_fixture_through_the_backend_on_coreml() {
    masked_fixture_through_the_backend(opai::ExecutionProvider::CoreMl);
}
