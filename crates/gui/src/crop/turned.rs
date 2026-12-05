//! The turned preview: a bounded, unframed rendition mirrored and turned on the CPU, because GPUI cannot draw a turned
//! image (`paint_image` emits a sprite with no transformation).
//!
//! [`turn`] is the pixels: the `image` crate's mirrors, then `rust_sak::image::rotate`, over the BGRA bytes GPUI draws.
//! [`Turned`] is the request: on the background executor, latest wins, so a slider drag never queues stale turns.
//! [`warp`] is an in-between frame of an animated action: the draft through the pose's linear map
//! (`rust_sak::image::transform`), and [`Turned`] holds those frames while the cropper's pose moves (design D4).
//!
//! Not through `Rendition { crop: Some(..) }`, which slice 1's `frame` could answer: every slider position would become
//! an entry in the rendition cache's byte budget, evicting the canvas's renditions for angles never asked for again.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, RenderImage, Task};
use image::{DynamicImage, imageops};

use super::geometry::FULL_TURN;
use crate::images::crop::MILLIDEGREES_PER_DEGREE;
use crate::images::pixels::{render_image, rgba_of};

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
        !self.flip_horizontal && !self.flip_vertical && self.millidegrees.rem_euclid(FULL_TURN) == 0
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
    let Some(pixels) = rgba_of(source) else { return source.clone() };
    turn_pixels(Cow::Owned(DynamicImage::ImageRgba8(pixels)), transform)
}

/// [`turn`], from a draft: copied only where a mirror or the lack of a turn needs pixels of its own.
fn turn_draft(draft: &DynamicImage, transform: Transform) -> Arc<RenderImage> {
    turn_pixels(Cow::Borrowed(draft), transform)
}

/// The pixels half of [`turn`]: mirrors in place on owned pixels, then the turn, which reads them borrowed.
fn turn_pixels(pixels: Cow<'_, DynamicImage>, transform: Transform) -> Arc<RenderImage> {
    let pixels = if transform.flip_horizontal || transform.flip_vertical {
        let mut mirrored = pixels.into_owned().into_rgba8();
        if transform.flip_horizontal {
            imageops::flip_horizontal_in_place(&mut mirrored);
        }
        if transform.flip_vertical {
            imageops::flip_vertical_in_place(&mut mirrored);
        }
        Cow::Owned(DynamicImage::ImageRgba8(mirrored))
    } else {
        pixels
    };
    let pixels = if transform.millidegrees == 0 {
        pixels.into_owned().into_rgba8()
    } else {
        let degrees = f64::from(transform.millidegrees) / MILLIDEGREES_PER_DEGREE;
        rust_sak::image::rotate(&pixels, degrees).into_rgba8()
    };
    render_image(pixels)
}

/// `draft` through the 2x2 linear `map` about its centre, onto the expanded canvas `rust_sak::image::transform`
/// draws. Blocking. Blind to the channel order for the same reasons as [`turn`]. Reads the draft in place, so a frame
/// copies nothing but its result.
pub fn warp(draft: &DynamicImage, map: [[f64; 2]; 2]) -> Arc<RenderImage> {
    render_image(rust_sak::image::transform(draft, map).into_rgba8())
}

/// The longest edge of an image's pixels.
fn longest(image: &RenderImage) -> u32 {
    let size = image.size(0);
    size.width.0.max(size.height.0).max(0) as u32
}

/// The longest edge of a draft.
fn longest_draft(draft: &DynamicImage) -> u32 {
    draft.width().max(draft.height())
}

/// The longest edge of the draft a burst of requests is turned from (design D7), and the in-between frames of an
/// animated action are warped from (design D4).
///
/// Kept at 1024 by gui-crop-motion's measurement (`warp_speed`, release build, Apple Silicon): a 1024x1024 draft of
/// `fixtures/test.dat` warped at 0, 12, 45 and 89 degrees by mirror scales of 1, 0.5, 0.05 and -0.7 took a median of
/// 7.0 ms overall (p95 14.5 ms), against a budget of 16 ms. The dearest case, the whole draft unsquashed at 45 degrees,
/// had a median of 14.5 ms; a half squash about 7 ms, and a squash near the mirror's midpoint under 2 ms.
pub const DRAFT_BOUND: u32 = 1024;

/// How long the requests must stop for before the full source is turned (design D7).
pub const SETTLE: Duration = Duration::from_millis(150);

/// `source` reduced so its longest edge is at most [`DRAFT_BOUND`], never enlarged, kept as pixels the turns and warps
/// read in place. Blocking.
///
/// A triangle filter rather than the renditions' Lanczos3: a draft is on screen for a fraction of a second during a
/// drag, and its cost is paid once per opening.
fn draft_of(source: &RenderImage) -> Arc<DynamicImage> {
    let pixels = DynamicImage::ImageRgba8(rgba_of(source).unwrap_or_default());
    if longest(source) <= DRAFT_BOUND {
        return Arc::new(pixels);
    }
    // `resize` fits inside the square box, so the box bounds whichever edge is longer; BGRA goes through untouched.
    Arc::new(pixels.resize(DRAFT_BOUND, DRAFT_BOUND, imageops::FilterType::Triangle))
}

/// The draft a background step works from: the one made already, or one made now from `source`.
fn with_draft(draft: Option<Arc<DynamicImage>>, source: &RenderImage) -> Arc<DynamicImage> {
    draft.unwrap_or_else(|| draft_of(source))
}

/// A turned image and the longest edge of the picture it was turned from, the source or the draft, which says how many
/// of the source's pixels each of its own is worth.
type Drawn = (Arc<RenderImage>, Transform, u32);

/// An in-between frame of a motion, and the longest edge of the picture it was warped from.
type Frame = (Arc<RenderImage>, u32);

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
/// - **Frames while the pose moves** (design D4). [`Turned::start_motion`] takes what is drawn as the first frame, so
///   the motion's first instant shows the picture as it was rather than the settled result of the action. Each
///   [`Turned::request_frame`] warps the draft through the pose's map on the background executor, one warp at a time
///   and always the latest asked for, so a slow warp lowers the frame rate instead of adding lag. The settled turn
///   still lands in [`Turned::drawn`] as soon as it is made; the cropper draws the frame instead while moving, and
///   [`Turned::frame`] stays up after [`Turned::end_motion`] until the settled turn of the last request has landed.
#[derive(Default)]
pub struct Turned {
    /// The unframed rendition, once it has arrived.
    source: Option<Arc<RenderImage>>,
    /// The source reduced to [`DRAFT_BOUND`], once a burst or a motion has needed it.
    draft: Option<Arc<DynamicImage>>,
    /// What was asked for last, and when.
    wanted: Transform,
    asked: Option<Instant>,
    /// Bumped by every request; a turn landing under an older one is discarded.
    generation: u64,
    /// What is drawn, what it was turned for, and the longest edge of what it was turned from.
    drawn: Option<Drawn>,
    /// The turn in flight, if any. Replacing it cancels the one before.
    task: Option<Task<()>>,
    /// Whether the cropper's pose is moving: frames land only then.
    moving: bool,
    /// The in-between frame drawn while moving, or left up after it until the settled turn lands.
    frame: Option<Frame>,
    /// The latest frame asked for and not yet started, and the last one asked for at all.
    frame_wanted: Option<[[f64; 2]; 2]>,
    frame_asked: Option<[[f64; 2]; 2]>,
    /// The warp loop, while one is running: it takes the latest wanted map each time round.
    frame_task: Option<Task<()>>,
}

impl Turned {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(|this: &mut Self, cx| {
            this.release_drawn(cx);
            this.release_frame(cx);
        })
        .detach();
        Self::default()
    }

    /// The image to draw, and the transform it was turned for: the most recent turn that landed. `None` until the
    /// source has arrived.
    pub fn drawn(&self) -> Option<(&Arc<RenderImage>, Transform)> {
        self.drawn.as_ref().map(|(image, transform, _)| (image, *transform))
    }

    /// The in-between frame to draw, and the longest edge of the picture it was warped from: while moving, and after
    /// it until the settled turn of the last request lands.
    pub fn frame(&self) -> Option<(&Arc<RenderImage>, u32)> {
        self.frame.as_ref().map(|(image, base)| (image, *base))
    }

    /// Whether the drawn image is the settled turn of the last request.
    pub fn is_settled(&self) -> bool {
        self.drawn.as_ref().is_some_and(|(_, transform, _)| *transform == self.wanted)
    }

    /// The cropper's pose started moving. What is drawn becomes the first frame, unless a motion already left one up:
    /// a second action carries on from the frame on screen, never from a settled turn that landed in the meantime.
    pub fn start_motion(&mut self) {
        self.moving = true;
        if self.frame.is_none() {
            self.frame = self.drawn.as_ref().map(|(image, _, base)| (image.clone(), *base));
        }
    }

    /// The pose stopped moving. No further frame lands; the last one stays up until the settled turn has landed.
    pub fn end_motion(&mut self, cx: &mut Context<Self>) {
        if !self.moving {
            return;
        }
        self.moving = false;
        self.frame_wanted = None;
        self.frame_asked = None;
        if self.is_settled() {
            self.release_frame(cx);
        }
    }

    /// Asks for an in-between frame: the draft through `map`. Ignored unless moving, and when it is the map asked for
    /// last. One warp runs at a time; a request made while one runs replaces any other waiting behind it.
    pub fn request_frame(&mut self, map: [[f64; 2]; 2], cx: &mut Context<Self>) {
        if !self.moving || self.frame_asked == Some(map) {
            return;
        }
        self.frame_asked = Some(map);
        self.frame_wanted = Some(map);
        if self.frame_task.is_none() && self.source.is_some() {
            self.frame_task = Some(self.warp_loop(cx));
        }
    }

    /// Warps the latest wanted map, lands it, and goes round again until nothing is wanted. Started on the foreground
    /// and reading the wanted map only once it runs, so a burst of requests in one frame warps the last of them alone.
    fn warp_loop(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, _| {
                    let map = this.frame_wanted.take()?;
                    Some((map, this.source.clone()?, this.draft.clone()))
                });
                let Ok(Some((map, source, draft))) = next else { break };
                let (draft, warped) = executor
                    .spawn(async move {
                        let draft = with_draft(draft, &source);
                        let warped = warp(&draft, map);
                        (draft, warped)
                    })
                    .await;
                let landed = this.update(cx, |this, cx| {
                    let base = longest_draft(&draft);
                    this.draft.get_or_insert(draft);
                    this.land_frame(warped, base, cx);
                });
                if landed.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, _| this.frame_task = None);
        })
    }

    /// A frame landed: drawn while moving, discarded once the motion has ended.
    fn land_frame(&mut self, image: Arc<RenderImage>, base: u32, cx: &mut Context<Self>) {
        if !self.moving {
            cx.drop_image(image, None);
            return;
        }
        self.release_frame(cx);
        self.frame = Some((image, base));
        cx.notify();
    }

    /// Drops the frame from GPUI's atlas, unless the source or the drawn image is the same picture.
    fn release_frame(&mut self, cx: &mut App) {
        let Some((image, _)) = self.frame.take() else { return };
        if !self.shared(&image) {
            cx.drop_image(image, None);
        }
    }

    /// Whether `image` is the source, the drawn image or the frame, which another holder may still draw.
    fn shared(&self, image: &Arc<RenderImage>) -> bool {
        let same = |other: Option<&Arc<RenderImage>>| other.is_some_and(|other| Arc::ptr_eq(other, image));
        same(self.source.as_ref())
            || same(self.drawn.as_ref().map(|(drawn, _, _)| drawn))
            || same(self.frame.as_ref().map(|(frame, _)| frame))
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
            let base = longest(&source);
            self.land(generation, transform, source, base, cx);
            return;
        }
        let draft = self.draft.clone();
        let executor = cx.background_executor().clone();
        self.task = Some(cx.spawn(async move |this, cx| {
            if bursting {
                let from = source.clone();
                let (draft, turned) = executor
                    .spawn(async move {
                        let draft = with_draft(draft, &from);
                        let turned = turn_draft(&draft, transform);
                        (draft, turned)
                    })
                    .await;
                let landed = this.update(cx, |this, cx| {
                    let base = longest_draft(&draft);
                    this.draft.get_or_insert(draft);
                    this.land(generation, transform, turned, base, cx);
                });
                if landed.is_err() {
                    return;
                }
                executor.timer(SETTLE).await;
            }
            let base = longest(&source);
            let turned = executor.spawn(async move { turn(&source, transform) }).await;
            let _ = this.update(cx, |this, cx| this.land(generation, transform, turned, base, cx));
        }));
    }

    /// A turn landed: drawn if it is the latest one asked for, discarded otherwise. Once a motion has ended, the settled
    /// turn of the last request replaces the frame left up.
    fn land(
        &mut self,
        generation: u64,
        transform: Transform,
        image: Arc<RenderImage>,
        base: u32,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        self.release_drawn(cx);
        self.drawn = Some((image, transform, base));
        if !self.moving && self.is_settled() {
            self.release_frame(cx);
        }
        cx.notify();
    }

    /// Drops what is drawn from GPUI's atlas, unless the source or the frame is the same picture.
    fn release_drawn(&mut self, cx: &mut App) {
        let Some((image, _, _)) = self.drawn.take() else { return };
        if !self.shared(&image) {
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
            turned.land(generation, super::tests::turned(4_000), stale.clone(), 7, cx);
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

    // gui-crop-motion, 4.1

    fn mirrored_halfway(sx: f64) -> [[f64; 2]; 2] {
        [[sx, 0.0], [0.0, 1.0]]
    }

    fn frame_size(turned: &Entity<Turned>, cx: &mut TestAppContext) -> Option<(i32, i32)> {
        turned
            .read_with(cx, |turned, _| turned.frame().map(|(image, _)| (image.size(0).width.0, image.size(0).height.0)))
    }

    #[gpui::test]
    fn a_motion_starts_on_the_picture_drawn_and_a_burst_of_frames_lands_only_the_latest(cx: &mut TestAppContext) {
        let (turned, source) = setup(cx);
        turned.update(cx, |turned, _| turned.start_motion());
        let first = turned.read_with(cx, |turned, _| turned.frame().map(|(image, _)| image.clone()));
        assert!(
            Arc::ptr_eq(&first.expect("no first frame"), &source),
            "the motion did not start on what was drawn"
        );

        let landed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        cx.update(|cx| {
            let landed = landed.clone();
            cx.observe(&turned, move |_, _| {
                landed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            })
            .detach();
        });
        turned.update(cx, |turned, cx| {
            turned.request_frame(mirrored_halfway(0.75), cx);
            turned.request_frame(mirrored_halfway(0.5), cx);
            turned.request_frame(mirrored_halfway(0.25), cx);
        });
        cx.run_until_parked();

        // 64 wide at a quarter of its width is 16.
        assert_eq!(frame_size(&turned, cx), Some((16, 48)), "the latest frame is not the one drawn");
        assert_eq!(landed.load(std::sync::atomic::Ordering::SeqCst), 1, "a superseded frame landed");
    }

    #[gpui::test]
    fn a_sweep_of_frames_leaves_at_most_two_turned_images_alive(cx: &mut TestAppContext) {
        let (turned, source) = setup(cx);
        turned.update(cx, |turned, cx| {
            turned.request(super::tests::turned(90_000), cx);
            turned.start_motion();
        });
        let mut seen: Vec<Weak<RenderImage>> = Vec::new();
        for step in 1..=40 {
            let sx = 1.0 - f64::from(step) / 20.0;
            turned.update(cx, |turned, cx| turned.request_frame(mirrored_halfway(sx), cx));
            if step % 2 == 0 {
                cx.run_until_parked();
                let frame = turned.read_with(cx, |turned, _| turned.frame().map(|(image, _)| image.clone()));
                seen.extend(frame.map(|image| Arc::downgrade(&image)));
            }
        }
        cx.run_until_parked();
        let drawn = drawn(&turned, cx).map(|(image, _)| image);

        let alive = seen.iter().filter_map(Weak::upgrade).filter(|image| !Arc::ptr_eq(image, &source)).count();
        assert!(alive <= 2, "{alive} frames outlived the sweep");
        let settled = drawn.expect("the settled turn landed");
        assert_eq!(settled.size(0).width.0, 48, "the settled turn is not the quarter turn");
    }

    #[gpui::test]
    fn the_last_frame_stays_up_until_the_settled_turn_lands(cx: &mut TestAppContext) {
        let (turned, _) = setup(cx);
        turned.update(cx, |turned, cx| {
            turned.start_motion();
            turned.request_frame(mirrored_halfway(0.5), cx);
        });
        cx.run_until_parked();
        assert!(frame_size(&turned, cx).is_some());

        // The motion ends before the settled turn of a newer request lands: the frame stays.
        turned.update(cx, |turned, cx| {
            turned.request(super::tests::turned(90_000), cx);
            turned.end_motion(cx);
        });
        assert!(frame_size(&turned, cx).is_some(), "the frame went before the settled turn landed");
        assert!(!turned.read_with(cx, |turned, _| turned.is_settled()));

        cx.run_until_parked();
        assert_eq!(frame_size(&turned, cx), None, "the frame outlived the settled turn");
        assert!(turned.read_with(cx, |turned, _| turned.is_settled()));

        // And no frame lands once the motion has ended.
        turned.update(cx, |turned, cx| turned.request_frame(mirrored_halfway(0.3), cx));
        cx.run_until_parked();
        assert_eq!(frame_size(&turned, cx), None, "a frame landed after the motion");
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
                    let _ = super::turn_draft(&draft, turned(degrees * 1_000));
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

    /// gui-crop-motion's measurement (design D4): the in-between warp of a draft of `fixtures/test.dat` at
    /// [`DRAFT_BOUND`](super::DRAFT_BOUND), through the pose's map at several angles and mirror scales, 20 times each.
    /// The draft bound is 1024 if the median warp is at most 16 ms (one frame at 60 Hz), otherwise 768.
    ///
    /// `cargo test -p gui --release -- --ignored warp_speed --nocapture`
    #[test]
    #[ignore = "a timing measurement, run by hand in a release build"]
    fn warp_speed() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/test.dat");
        let picture = opai::image::load_blocking(path).expect("fixtures/test.dat decodes");
        let pixels = picture.pixels();
        // Enlarged to the bound when the fixture is smaller, since the measurement is about a draft at the bound.
        let (width, height) = (pixels.width(), pixels.height());
        let factor = f64::from(super::DRAFT_BOUND) / f64::from(width.max(height));
        let sized = pixels.resize_exact(
            (f64::from(width) * factor).round() as u32,
            (f64::from(height) * factor).round() as u32,
            image::imageops::FilterType::Triangle,
        );
        let draft = image::DynamicImage::ImageRgba8(crate::images::pixels::reduce(&sized, 0));
        println!("draft: {}x{}", draft.width(), draft.height());

        let mut all = Vec::new();
        for degrees in [0.0_f64, 12.0, 45.0, 89.0] {
            for (sx, sy) in [(1.0, 1.0), (0.5, 1.0), (0.05, 1.0), (-0.7, -0.7)] {
                // The map the cropper asks for: only the turn and the mirror take part in it.
                let map = crate::crop::pose::Pose {
                    degrees,
                    mirror: (sx, sy),
                    centre: (0.0, 0.0),
                    scale: 1.0,
                    rect: gpui_kit::Bounds::default(),
                }
                .linear_map();
                let mut times: Vec<f64> = (0..20)
                    .map(|_| {
                        let started = std::time::Instant::now();
                        let result = super::warp(&draft, map);
                        let elapsed = started.elapsed().as_secs_f64() * 1_000.0;
                        assert!(result.size(0).width.0 > 0);
                        elapsed
                    })
                    .collect();
                times.sort_by(f64::total_cmp);
                println!(
                    "{degrees:>2} degrees, scale ({sx:>5}, {sy:>5}): median {:.1} ms, p95 {:.1} ms",
                    (times[9] + times[10]) / 2.0,
                    times[18]
                );
                all.extend(times);
            }
        }
        all.sort_by(f64::total_cmp);
        println!("overall: median {:.1} ms, p95 {:.1} ms", all[all.len() / 2], all[all.len() * 95 / 100]);
    }
}
