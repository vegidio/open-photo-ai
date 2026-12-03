//! The turned preview: a bounded, unframed rendition mirrored and turned on the CPU, because GPUI cannot draw a turned
//! image (`paint_image` emits a sprite with no transformation).
//!
//! [`turn`] is the pixels: the `image` crate's mirrors, then `rust_sak::image::rotate`, over the BGRA bytes GPUI draws.
//! [`Turned`] is the request: on the background executor, latest wins, so a slider drag never queues stale turns.
//!
//! Not through `Rendition { crop: Some(..) }`, which slice 1's `frame` could answer: every slider position would become
//! an entry in the rendition cache's byte budget, evicting the canvas's renditions for angles never asked for again.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, RenderImage, Task};
use image::{DynamicImage, RgbaImage, imageops};

use crate::images::pixels::render_image;

/// What the photograph is drawn under: the two mirrors and the turn, in millidegrees, positive clockwise.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Transform {
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub millidegrees: i32,
}

impl Transform {
    /// Whether it leaves the photograph as it is.
    pub fn is_identity(self) -> bool {
        !self.flip_horizontal && !self.flip_vertical && self.millidegrees.rem_euclid(360_000) == 0
    }
}

/// `source` mirrored and then turned as `transform` says, on the extent `rotate` expands to. Blocking.
///
/// Every step is blind to the channel order, so the BGRA bytes go through as they are: the mirrors move whole pixels,
/// and `rotate`'s bilinear sampler treats the four channels alike and writes zero in the fourth for the exposed corners,
/// which is alpha in BGRA too. With nothing to do it answers `source` itself, so nothing is copied or re-uploaded.
pub fn turn(source: &Arc<RenderImage>, transform: Transform) -> Arc<RenderImage> {
    if transform.is_identity() {
        return source.clone();
    }
    let size = source.size(0);
    let bytes = source.as_bytes(0).map(<[u8]>::to_vec).unwrap_or_default();
    let Some(mut pixels) = RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes) else {
        return source.clone();
    };
    if transform.flip_horizontal {
        imageops::flip_horizontal_in_place(&mut pixels);
    }
    if transform.flip_vertical {
        imageops::flip_vertical_in_place(&mut pixels);
    }
    let pixels = if transform.millidegrees == 0 {
        pixels
    } else {
        let degrees = f64::from(transform.millidegrees) / 1_000.0;
        rust_sak::image::rotate(&DynamicImage::ImageRgba8(pixels), degrees).into_rgba8()
    };
    render_image(pixels)
}

/// The longest edge of the draft a burst of requests is turned from (design D7).
pub const DRAFT_BOUND: u32 = 1024;

/// How long the requests must stop for before the full source is turned (design D7).
pub const SETTLE: Duration = Duration::from_millis(150);

/// `source` reduced so its longest edge is at most [`DRAFT_BOUND`], never enlarged. Blocking.
///
/// A triangle filter rather than the renditions' Lanczos3: a draft is on screen for a fraction of a second during a
/// drag, and its cost is paid once per opening.
fn draft_of(source: &Arc<RenderImage>) -> Arc<RenderImage> {
    let size = source.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    if width.max(height) <= DRAFT_BOUND {
        return source.clone();
    }
    let bytes = source.as_bytes(0).map(<[u8]>::to_vec).unwrap_or_default();
    let Some(pixels) = RgbaImage::from_raw(width, height, bytes) else { return source.clone() };
    // `resize` fits inside the square box, so the box bounds whichever edge is longer; BGRA goes through untouched.
    let reduced = DynamicImage::ImageRgba8(pixels).resize(DRAFT_BOUND, DRAFT_BOUND, imageops::FilterType::Triangle);
    render_image(reduced.into_rgba8())
}

/// The turned photograph the cropper draws, and the one turn being made for it.
///
/// - **Latest wins.** A request bumps the generation and replaces the task. Dropping the old task cancels a turn that
///   has not started; one already running finishes and is discarded on landing, its generation being stale. A drag that
///   outpaces the turn draws the most recent angle that finished, never a backlog.
/// - **Drafts during a burst** (design D7: a 3072-pixel turn measured about 140 ms against a 33 ms budget). A request
///   that arrives within [`SETTLE`] of the one before is turned from a [`DRAFT_BOUND`] draft of the source, made once
///   per source, and the full source is turned once [`SETTLE`] passes with no newer request. A request on its own, a
///   button press, is turned from the full source at once. The drawn image is painted into the same extent either way,
///   so only its sharpness changes.
/// - **Sprites are released.** Each turned image is dropped from GPUI's atlas once it is replaced or the cropper goes
///   away, so a slider drag does not fill the atlas with a few hundred 37 MB textures. The source is never dropped: it
///   is the rendition cache's, and the canvas may be drawing it too.
pub struct Turned {
    /// The unframed rendition, once it has arrived.
    source: Option<Arc<RenderImage>>,
    /// The source reduced to [`DRAFT_BOUND`], once a burst has needed it.
    draft: Option<Arc<RenderImage>>,
    /// What was asked for last, and when.
    wanted: Transform,
    asked: Option<Instant>,
    /// Bumped by every request; a turn landing under an older one is discarded.
    generation: u64,
    /// What is drawn, and what it was turned for.
    drawn: Option<(Arc<RenderImage>, Transform)>,
    /// The turn in flight, if any. Replacing it cancels the one before.
    task: Option<Task<()>>,
}

impl Turned {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(|this: &mut Self, cx| this.release_drawn(cx)).detach();
        Self {
            source: None,
            draft: None,
            wanted: Transform::default(),
            asked: None,
            generation: 0,
            drawn: None,
            task: None,
        }
    }

    /// The image to draw, and the transform it was turned for: the most recent turn that landed. `None` until the
    /// source has arrived.
    pub fn drawn(&self) -> Option<(&Arc<RenderImage>, Transform)> {
        self.drawn.as_ref().map(|(image, transform)| (image, *transform))
    }

    /// The source arrived: turns it as last asked, from the full source.
    pub fn set_source(&mut self, source: Arc<RenderImage>, cx: &mut Context<Self>) {
        self.source = Some(source);
        self.draft = None;
        self.start(false, cx);
    }

    /// Asks for the photograph turned as `transform` says. Ignored when it is what was asked for last.
    pub fn request(&mut self, transform: Transform, cx: &mut Context<Self>) {
        if transform == self.wanted && (self.task.is_some() || self.drawn.is_some()) {
            return;
        }
        let now = cx.background_executor().now();
        let bursting = self.asked.is_some_and(|asked| now.saturating_duration_since(asked) < SETTLE);
        self.asked = Some(now);
        self.wanted = transform;
        self.start(bursting, cx);
    }

    /// Starts the turn the last request wants, superseding any in flight: from the draft and then, once settled, from
    /// the source where `bursting`, and otherwise from the source at once.
    fn start(&mut self, bursting: bool, cx: &mut Context<Self>) {
        self.generation += 1;
        self.task = None;
        let Some(source) = self.source.clone() else { return };
        let (generation, transform) = (self.generation, self.wanted);
        if transform.is_identity() {
            self.land(generation, transform, source, cx);
            return;
        }
        let draft = self.draft.clone();
        let executor = cx.background_executor().clone();
        self.task = Some(cx.spawn(async move |this, cx| {
            if bursting {
                let from = source.clone();
                let (draft, turned) = executor
                    .spawn(async move {
                        let draft = draft.unwrap_or_else(|| draft_of(&from));
                        let turned = turn(&draft, transform);
                        (draft, turned)
                    })
                    .await;
                let landed = this.update(cx, |this, cx| {
                    this.draft.get_or_insert(draft);
                    this.land(generation, transform, turned, cx);
                });
                if landed.is_err() {
                    return;
                }
                executor.timer(SETTLE).await;
            }
            let turned = executor.spawn(async move { turn(&source, transform) }).await;
            let _ = this.update(cx, |this, cx| this.land(generation, transform, turned, cx));
        }));
    }

    /// A turn landed: drawn if it is the latest one asked for, discarded otherwise.
    fn land(&mut self, generation: u64, transform: Transform, image: Arc<RenderImage>, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        self.release_drawn(cx);
        self.drawn = Some((image, transform));
        cx.notify();
    }

    /// Drops what is drawn from GPUI's atlas, unless it is the source.
    fn release_drawn(&mut self, cx: &mut App) {
        let Some((image, _)) = self.drawn.take() else { return };
        let is_source = self.source.as_ref().is_some_and(|source| Arc::ptr_eq(source, &image));
        if !is_source {
            cx.drop_image(image, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Entity, RenderImage, TestAppContext};
    use image::{Rgba, RgbaImage};

    use super::{Transform, Turned, turn};
    use crate::images::pixels::render_image;

    fn turned(millidegrees: i32) -> Transform {
        Transform { millidegrees, ..Transform::default() }
    }

    fn pixel(image: &RenderImage, x: u32, y: u32) -> [u8; 4] {
        let width = image.size(0).width.0 as usize;
        let at = (y as usize * width + x as usize) * 4;
        image.as_bytes(0).unwrap()[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_turn_has_the_turned_extent_and_transparent_exposed_corners() {
        let source = render_image(RgbaImage::from_pixel(200, 100, Rgba([10, 20, 30, 255])));
        let result = turn(&source, turned(12_000));

        // ceil(200 cos 12 + 100 sin 12) by ceil(200 sin 12 + 100 cos 12).
        let (sin, cos) = 12_f64.to_radians().sin_cos();
        let expected = ((200.0 * cos + 100.0 * sin).ceil() as i32, (200.0 * sin + 100.0 * cos).ceil() as i32);
        assert_eq!((result.size(0).width.0, result.size(0).height.0), expected);
        let (width, height) = (expected.0 as u32, expected.1 as u32);
        for (x, y) in [(0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1)] {
            assert_eq!(pixel(&result, x, y)[3], 0, "the exposed corner at {x},{y} has an alpha");
        }
    }

    #[test]
    fn the_channel_order_survives_a_turn() {
        // Pure blue, as GPUI's BGRA holds it.
        let blue = [255, 0, 0, 255];
        let source = render_image(RgbaImage::from_pixel(40, 30, Rgba(blue)));
        let result = turn(&source, turned(30_000));
        let middle = (result.size(0).width.0 as u32 / 2, result.size(0).height.0 as u32 / 2);
        assert_eq!(pixel(&result, middle.0, middle.1), blue);
    }

    #[test]
    fn a_horizontal_mirror_swaps_the_columns() {
        let (left, right) = ([1, 2, 3, 255], [9, 8, 7, 255]);
        let source = render_image(RgbaImage::from_fn(2, 1, |x, _| Rgba(if x == 0 { left } else { right })));
        let result = turn(&source, Transform { flip_horizontal: true, ..Transform::default() });
        assert_eq!((pixel(&result, 0, 0), pixel(&result, 1, 0)), (right, left));

        let source = render_image(RgbaImage::from_fn(1, 2, |_, y| Rgba(if y == 0 { left } else { right })));
        let result = turn(&source, Transform { flip_vertical: true, ..Transform::default() });
        assert_eq!((pixel(&result, 0, 0), pixel(&result, 0, 1)), (right, left));
    }

    #[test]
    fn nothing_to_do_answers_the_source_itself() {
        let source = render_image(RgbaImage::new(4, 3));
        assert!(Arc::ptr_eq(&turn(&source, Transform::default()), &source));
        assert!(Arc::ptr_eq(&turn(&source, turned(360_000)), &source), "a whole turn copied the source");
    }

    fn setup(cx: &mut TestAppContext) -> (Entity<Turned>, Arc<RenderImage>) {
        let source = render_image(RgbaImage::from_pixel(64, 48, Rgba([1, 2, 3, 255])));
        let turned = cx.new(Turned::new);
        turned.update(cx, |turned, cx| turned.set_source(source.clone(), cx));
        cx.run_until_parked();
        (turned, source)
    }

    fn drawn(turned: &Entity<Turned>, cx: &mut TestAppContext) -> Option<(Arc<RenderImage>, Transform)> {
        turned.read_with(cx, |turned, _| turned.drawn().map(|(image, transform)| (image.clone(), transform)))
    }

    #[gpui::test]
    fn the_source_is_drawn_untouched_until_a_turn_is_asked_for(cx: &mut TestAppContext) {
        let (turned, source) = setup(cx);
        let (image, transform) = drawn(&turned, cx).expect("the source is drawn once it arrives");
        assert!(Arc::ptr_eq(&image, &source));
        assert_eq!(transform, Transform::default());
    }

    #[gpui::test]
    fn three_requests_in_one_frame_land_only_the_third(cx: &mut TestAppContext) {
        let (turned, _) = setup(cx);
        let landed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        cx.update(|cx| {
            let landed = landed.clone();
            cx.observe(&turned, move |_, _| {
                landed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            })
            .detach();
        });

        turned.update(cx, |turned, cx| {
            turned.request(super::tests::turned(1_000), cx);
            turned.request(super::tests::turned(2_000), cx);
            turned.request(super::tests::turned(3_000), cx);
        });
        cx.run_until_parked();

        assert_eq!(drawn(&turned, cx).unwrap().1, super::tests::turned(3_000));
        assert_eq!(landed.load(std::sync::atomic::Ordering::SeqCst), 1, "a superseded turn landed");
    }

    #[gpui::test]
    fn a_stale_turn_is_never_drawn(cx: &mut TestAppContext) {
        let (turned, _) = setup(cx);
        turned.update(cx, |turned, cx| turned.request(super::tests::turned(5_000), cx));
        cx.run_until_parked();
        let current = drawn(&turned, cx).unwrap().0;

        // A turn made for an earlier generation, landing after a newer one was asked for.
        let stale = render_image(RgbaImage::new(7, 7));
        turned.update(cx, |turned, cx| {
            let generation = turned.generation - 1;
            turned.land(generation, super::tests::turned(4_000), stale.clone(), cx);
        });

        let (image, transform) = drawn(&turned, cx).unwrap();
        assert!(Arc::ptr_eq(&image, &current), "a stale turn replaced the current one");
        assert_eq!(transform, super::tests::turned(5_000));
    }

    #[gpui::test]
    fn a_sweep_leaves_at_most_two_turned_images_alive(cx: &mut TestAppContext) {
        let (turned, source) = setup(cx);
        let mut seen: Vec<Weak<RenderImage>> = Vec::new();

        for step in 1..=50 {
            turned.update(cx, |turned, cx| turned.request(super::tests::turned(step * 600), cx));
            // Every other step lands before the next is asked, the rest are superseded in the air.
            if step % 2 == 0 {
                cx.run_until_parked();
                seen.extend(drawn(&turned, cx).map(|(image, _)| Arc::downgrade(&image)));
            }
        }
        cx.run_until_parked();
        seen.extend(drawn(&turned, cx).map(|(image, _)| Arc::downgrade(&image)));

        let alive = seen
            .iter()
            .filter(|image| image.upgrade().is_some_and(|image| !Arc::ptr_eq(&image, &source)))
            .count();
        assert!(alive <= 2, "{alive} turned images outlived the sweep");
        assert_eq!(drawn(&turned, cx).unwrap().1, super::tests::turned(30_000));
    }

    #[gpui::test]
    fn a_burst_draws_drafts_and_then_one_full_size_turn(cx: &mut TestAppContext) {
        let source = render_image(RgbaImage::from_pixel(1600, 1200, Rgba([1, 2, 3, 255])));
        let turned = cx.new(Turned::new);
        turned.update(cx, |turned, cx| turned.set_source(source.clone(), cx));
        cx.run_until_parked();
        let longest = |image: &RenderImage| image.size(0).width.0.max(image.size(0).height.0) as u32;

        // A request on its own is turned from the full source.
        turned.update(cx, |turned, cx| turned.request(super::tests::turned(1_000), cx));
        cx.run_until_parked();
        assert!(longest(&drawn(&turned, cx).unwrap().0) > 1600, "a lone request was turned from the draft");

        // A burst, each request well inside the settle time of the one before: drafts.
        for step in 2..=6 {
            cx.executor().advance_clock(super::SETTLE / 5);
            turned.update(cx, |turned, cx| turned.request(super::tests::turned(step * 1_000), cx));
            cx.run_until_parked();
            let (image, transform) = drawn(&turned, cx).unwrap();
            assert_eq!(transform, super::tests::turned(step * 1_000));
            assert!(longest(&image) <= super::DRAFT_BOUND * 3 / 2, "step {step} drew a full-size turn mid-burst");
        }

        // Settled: one full-size turn of the last request.
        let landed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        cx.update(|cx| {
            let landed = landed.clone();
            cx.observe(&turned, move |_, _| {
                landed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            })
            .detach();
        });
        cx.executor().advance_clock(super::SETTLE);
        cx.run_until_parked();
        let (image, transform) = drawn(&turned, cx).unwrap();
        assert_eq!(transform, super::tests::turned(6_000));
        assert!(longest(&image) > 1600, "the settled turn is still the draft");
        assert_eq!(landed.load(std::sync::atomic::Ordering::SeqCst), 1, "more than one full-size turn landed");
    }

    /// Design D7's measurement: a 3072-pixel source made from `fixtures/test.dat` turned at 1, 12, 45 and 89 degrees, 20
    /// times each. The budget is a median of 33 ms (two frames at 60 Hz) per turn, in a release build.
    ///
    /// `cargo test -p gui --release -- --ignored turn_speed --nocapture`
    #[test]
    #[ignore = "a timing measurement, run by hand in a release build"]
    fn turn_speed() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/test.dat");
        let picture = opai::image::load_blocking(path).expect("fixtures/test.dat decodes");
        let pixels = picture.pixels();
        // Enlarged to the bound when the fixture is smaller, since the measurement is about a source at the bound.
        let (width, height) = (pixels.width(), pixels.height());
        let factor = f64::from(super::super::cropper::CROPPER_BOUND) / f64::from(width.max(height));
        let sized = pixels.resize_exact(
            (f64::from(width) * factor).round() as u32,
            (f64::from(height) * factor).round() as u32,
            image::imageops::FilterType::Triangle,
        );
        let source = render_image(crate::images::pixels::reduce(&sized, 0));
        println!("source: {}x{}", source.size(0).width.0, source.size(0).height.0);

        for degrees in [1, 12, 45, 89] {
            let mut times: Vec<f64> = (0..20)
                .map(|_| {
                    let started = std::time::Instant::now();
                    let result = turn(&source, turned(degrees * 1_000));
                    let elapsed = started.elapsed().as_secs_f64() * 1_000.0;
                    assert!(result.size(0).width.0 > 0);
                    elapsed
                })
                .collect();
            times.sort_by(f64::total_cmp);
            let median = (times[9] + times[10]) / 2.0;
            let p95 = times[18];
            println!("{degrees:>2} degrees: median {median:.1} ms, p95 {p95:.1} ms");
        }

        // The fallback's cost: the draft, made once per source, then each turn from it.
        let started = std::time::Instant::now();
        let draft = super::draft_of(&source);
        println!("draft: {:.1} ms", started.elapsed().as_secs_f64() * 1_000.0);
        for degrees in [1, 12, 45, 89] {
            let mut times: Vec<f64> = (0..20)
                .map(|_| {
                    let started = std::time::Instant::now();
                    let _ = turn(&draft, turned(degrees * 1_000));
                    started.elapsed().as_secs_f64() * 1_000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!(
                "{degrees:>2} degrees from the draft: median {:.1} ms, p95 {:.1} ms",
                (times[9] + times[10]) / 2.0,
                times[18]
            );
        }
    }
}
