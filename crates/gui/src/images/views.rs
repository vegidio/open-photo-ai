//! How closely each open image is looked at, and which part of it is in view: `gui_tauri`'s `stores/transform.ts` and
//! the geometry in `features/preview/geometry.ts`, re-derived.
//!
//! A [`View`] is a magnification and the point of the photograph drawn at the middle of the pane, as fractions of the
//! photograph, where the reference stores a pane-pixel position. Every pane derives where its plate sits from the same
//! view and its own size, so Side by Side's halves and Split's full-width panes agree with nothing to synchronise, and a
//! view carries across a change of comparison or a resize of the window without bookkeeping.
//!
//! The geometry is pure and takes two sizes: the pane's, and the photograph's fitted size in it (`fit_inside(pane,
//! dimensions, true)`, what is drawn at 1x). [`Views`] keeps one view per open image, beside [`Files`] rather than on
//! its records, since a pan writes at frame rate and everything observing [`Files`] would redraw with it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Bounds, Entity, Global, Pixels, Point, Size, Subscription, point, px, size};

use super::framings::{self, Reframed};
use super::{Files, files};

/// The magnification a photograph is drawn whole at: `ZOOM_MIN`.
pub const ZOOM_MIN: f32 = 1.0;

/// The closest a photograph can be looked at: `ZOOM_MAX`.
pub const ZOOM_MAX: f32 = 8.0;

/// How far one wheel event or one pinch event moves the magnification, whatever its magnitude: `ZOOM_WHEEL_STEP`.
pub const ZOOM_WHEEL_STEP: f32 = 0.05;

/// How far the drawer's − and + buttons move the magnification: `ZOOM_BUTTON_STEP`.
pub const ZOOM_BUTTON_STEP: f32 = 0.5;

/// How closely one photograph is looked at, and which part of it is in the middle of the pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The magnification, in [`ZOOM_MIN`, `ZOOM_MAX`], where 1 is the photograph fitted whole in the pane.
    pub scale: f32,
    /// The point of the photograph drawn at the middle of the pane, as fractions of it in [0, 1].
    pub centre: Point<f32>,
}

impl View {
    /// What an image that has never been magnified reads as: whole, and centred.
    pub const FITTED: Self = Self { scale: ZOOM_MIN, centre: Point { x: 0.5, y: 0.5 } };
}

/// `scale` held to [`ZOOM_MIN`, `ZOOM_MAX`], and to four decimals, so that twenty wheel steps of 0.05 land on 2 rather
/// than a float's breath above it, which would ask for the next level's rendition.
pub fn clamp_scale(scale: f32) -> f32 {
    if !scale.is_finite() {
        return ZOOM_MIN;
    }
    round_scale(scale).clamp(ZOOM_MIN, ZOOM_MAX)
}

/// `scale` to the four decimals the zoom is held to. The rendition level is taken from the same rounding, so a
/// magnification and the level drawn for it never disagree about where 2.0 is.
pub fn round_scale(scale: f32) -> f32 {
    (scale * 10_000.0).round() / 10_000.0
}

/// One axis of [`clamp`]: centred when the photograph is no larger than the pane along it, and otherwise kept so that
/// neither of its edges comes inside the pane.
fn clamp_axis(centre: f32, drawn: f32, pane: f32) -> f32 {
    if drawn <= pane || drawn <= 0.0 || !centre.is_finite() {
        return 0.5;
    }
    let half = pane / (2.0 * drawn);
    centre.clamp(half, 1.0 - half)
}

/// `view` as it can be drawn in `pane`: the scale held to its range, an axis that fits centred, and an axis that
/// overflows kept with no edge of the photograph inside the pane. The reference's `constrain`, in fractions.
pub fn clamp(view: View, fitted: Size<f32>, pane: Size<f32>) -> View {
    let scale = clamp_scale(view.scale);
    View {
        scale,
        centre: point(
            clamp_axis(view.centre.x, fitted.width * scale, pane.width),
            clamp_axis(view.centre.y, fitted.height * scale, pane.height),
        ),
    }
}

/// Where the plate's top-left corner sits in the pane for `view`: the pane's middle less the centre's distance into the
/// photograph drawn at `fitted × scale`.
pub fn offset(view: View, fitted: Size<f32>, pane: Size<f32>) -> Point<Pixels> {
    point(
        px(pane.width / 2.0 - view.centre.x * fitted.width * view.scale),
        px(pane.height / 2.0 - view.centre.y * fitted.height * view.scale),
    )
}

/// `view` magnified to `scale` about `anchor`, a point of the pane: the point of the photograph under the anchor stays
/// under it, then the result is clamped. The wheel and the pinch pass the pointer; the slider and the buttons the pane's
/// middle.
pub fn zoom_about(view: View, scale: f32, anchor: Point<f32>, fitted: Size<f32>, pane: Size<f32>) -> View {
    let now = clamp(view, fitted, pane);
    let scale = clamp_scale(scale);
    let axis = |centre: f32, fitted: f32, pane: f32, anchor: f32| {
        let (drawn_now, drawn) = (fitted * now.scale, fitted * scale);
        if drawn_now <= 0.0 || drawn <= 0.0 {
            return 0.5;
        }
        // The photograph's point under the anchor, as a fraction of it, then the centre that puts it back there.
        let held = (anchor - (pane / 2.0 - centre * drawn_now)) / drawn_now;
        held + (pane / 2.0 - anchor) / drawn
    };
    clamp(
        View {
            scale,
            centre: point(
                axis(now.centre.x, fitted.width, pane.width, anchor.x),
                axis(now.centre.y, fitted.height, pane.height, anchor.y),
            ),
        },
        fitted,
        pane,
    )
}

/// `view` with the photograph moved by `delta` pane pixels, following the pointer, then clamped.
pub fn pan(view: View, delta: Point<f32>, fitted: Size<f32>, pane: Size<f32>) -> View {
    let now = clamp(view, fitted, pane);
    let axis = |centre: f32, fitted: f32, delta: f32| {
        let drawn = fitted * now.scale;
        if drawn <= 0.0 { centre } else { centre - delta / drawn }
    };
    clamp(
        View {
            scale: now.scale,
            centre: point(axis(now.centre.x, fitted.width, delta.x), axis(now.centre.y, fitted.height, delta.y)),
        },
        fitted,
        pane,
    )
}

/// The part of the photograph `pane` shows for `view`, as fractions of the whole photograph: the whole of it, (0, 0, 1,
/// 1), when fitted.
pub fn viewport(view: View, fitted: Size<f32>, pane: Size<f32>) -> Bounds<f32> {
    let view = clamp(view, fitted, pane);
    let axis = |centre: f32, fitted: f32, pane: f32| {
        let drawn = fitted * view.scale;
        if drawn <= 0.0 {
            return (0.0, 1.0);
        }
        let half = pane / (2.0 * drawn);
        ((centre - half).max(0.0), (centre + half).min(1.0))
    };
    let (left, right) = axis(view.centre.x, fitted.width, pane.width);
    let (top, bottom) = axis(view.centre.y, fitted.height, pane.height);
    Bounds::new(point(left, top), size(right - left, bottom - top))
}

/// What the canvas last reported it shows of one photograph, for the sidebar's miniature to outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    /// The photograph the canvas is drawing, which the miniature outlines only while it draws the same one.
    pub path: PathBuf,
    /// The part of it in view, as fractions of it.
    pub bounds: Bounds<f32>,
    /// Its view as drawn: the stored one clamped to the pane. What the drawer zooms from, since it cannot see the pane.
    pub drawn: View,
}

/// One view per open image, keyed by path, and the part of the photograph the canvas last reported in view.
///
/// Keyed by path rather than identity: [`Files`] admits each path once, so a path is unique per open image, and a
/// record whose identity could not be computed still has one. A path that is closed is forgotten ([`Self::prune`]), so
/// reopening the file shows it fitted.
///
/// Every writer is GPUI-free and answers whether anything changed, for the caller to notify, as [`Files`]' do.
#[derive(Default)]
pub struct Views {
    views: HashMap<PathBuf, View>,
    viewport: Option<Viewport>,
    _files: Option<Subscription>,
    _framings: Option<Subscription>,
}

impl Views {
    /// The view of the image at `path`: [`View::FITTED`] for one never magnified, or not open.
    pub fn get(&self, path: &Path) -> View {
        self.views.get(path).copied().unwrap_or(View::FITTED)
    }

    /// Sets the view of the image at `path`. Answers whether it changed.
    pub fn set(&mut self, path: &Path, view: View) -> bool {
        if self.get(path) == view {
            return false;
        }
        if view == View::FITTED {
            self.views.remove(path);
        } else {
            self.views.insert(path.to_path_buf(), view);
        }
        true
    }

    /// Magnifies the image at `path` to `scale`, clamped, about the middle of the pane: from its view as the canvas last
    /// drew it, so the point drawn in the middle stays there, and the canvas clamps an edge that comes inside the pane.
    /// The stored view is only ever what a user set: a centre the pane clamped is not written back until the user zooms
    /// or pans, as the reference's writers constrain and a resize writes nothing. A step that changes nothing writes
    /// nothing.
    pub fn zoom_to(&mut self, path: &Path, scale: f32) -> bool {
        let from = match &self.viewport {
            Some(viewport) if viewport.path == path => viewport.drawn,
            _ => self.get(path),
        };
        let scale = clamp_scale(scale);
        if scale == from.scale {
            return false;
        }
        self.set(path, View { scale, ..from })
    }

    /// What the canvas last reported it shows.
    pub fn viewport(&self) -> Option<&Viewport> {
        self.viewport.as_ref()
    }

    /// Records what the canvas shows. Answers whether it changed.
    pub fn publish(&mut self, viewport: Option<Viewport>) -> bool {
        if self.viewport == viewport {
            return false;
        }
        self.viewport = viewport;
        true
    }

    /// Forgets the view of every image that is no longer open, and a reported viewport of one. Answers whether anything
    /// was forgotten. Every remover of [`Files`] reaches this through one rule, so a closed image's view cannot outlive
    /// it by any route.
    pub fn prune(&mut self, files: &Files) -> bool {
        let open = files.open_paths();
        let before = self.views.len();
        self.views.retain(|path, _| open.contains(path.as_path()));
        let stale = self.viewport.as_ref().is_some_and(|viewport| !open.contains(viewport.path.as_path()));
        if stale {
            self.viewport = None;
        }
        stale || self.views.len() != before
    }
}

/// The window's [`Views`], as a global handle.
struct OpenViews(Entity<Views>);

impl Global for OpenViews {}

/// Creates the window's [`Views`], empty, forgetting a view as soon as [`Files`] closes its image, and returning an
/// image to fitted as soon as its framing changes. Needs [`files::init`] and [`framings::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let framings = framings::framings(cx);
    let views = cx.new(|cx| Views {
        _files: Some(cx.observe(&files, |views: &mut Views, files, cx| {
            if views.prune(files.read(cx)) {
                cx.notify();
            }
        })),
        // The pan and the zoom were measured against a photograph of another shape. Here, where the framing changes,
        // rather than in the dialog's Apply, so every way a framing can change returns the view to fitted.
        _framings: Some(cx.subscribe(&framings, |views: &mut Views, _, Reframed(path), cx| {
            if views.set(path, View::FITTED) {
                cx.notify();
            }
        })),
        ..Views::default()
    });
    cx.set_global(OpenViews(views));
}

/// The window's [`Views`]. Panics if [`init`] has not run.
pub fn views(cx: &App) -> Entity<Views> {
    cx.global::<OpenViews>().0.clone()
}

/// Runs `write` on the window's [`Views`], and tells its observers when it answers that something changed.
pub fn update(cx: &mut App, write: impl FnOnce(&mut Views) -> bool) {
    views(cx).update(cx, |views, cx| {
        if write(views) {
            cx.notify();
        }
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Point, Size, TestAppContext, point, size};

    use super::{
        View, Viewport, Views, ZOOM_MAX, ZOOM_MIN, clamp, clamp_scale, offset, pan, viewport, views, zoom_about,
    };
    use crate::images::files::tests::record;
    use crate::images::{Files, files};

    /// A 1000 x 500 pane with a 1000 x 500 photograph fitted in it: both axes overflow as soon as it is magnified.
    const PANE: Size<f32> = Size { width: 1000.0, height: 500.0 };
    const FILLS: Size<f32> = Size { width: 1000.0, height: 500.0 };
    /// A tall photograph fitted in the same pane: 250 x 500, so its width overflows only past 4x.
    const TALL: Size<f32> = Size { width: 250.0, height: 500.0 };

    fn view(scale: f32, x: f32, y: f32) -> View {
        View { scale, centre: point(x, y) }
    }

    #[track_caller]
    fn assert_near(actual: f32, expected: f32, what: &str) {
        assert!((actual - expected).abs() < 1e-4, "{what}: {actual}, expected {expected}");
    }

    #[track_caller]
    fn assert_view(actual: View, expected: View) {
        assert_near(actual.scale, expected.scale, "scale");
        assert_near(actual.centre.x, expected.centre.x, "centre x");
        assert_near(actual.centre.y, expected.centre.y, "centre y");
    }

    /// Where `at`, a point of the pane, falls on the photograph drawn for `view`, as fractions of it.
    fn photo_point(view: View, at: Point<f32>, fitted: Size<f32>) -> Point<f32> {
        let origin = offset(view, fitted, PANE);
        point(
            (at.x - f32::from(origin.x)) / (fitted.width * view.scale),
            (at.y - f32::from(origin.y)) / (fitted.height * view.scale),
        )
    }

    #[test]
    fn a_scale_is_held_to_its_range_and_to_four_decimals() {
        assert_eq!(clamp_scale(0.2), ZOOM_MIN);
        assert_eq!(clamp_scale(9.0), ZOOM_MAX);
        assert_eq!(clamp_scale(f32::NAN), ZOOM_MIN);
        let twenty_steps = (0..20).fold(1.0_f32, |scale, _| scale + 0.05);
        assert_eq!(clamp_scale(twenty_steps), 2.0);
    }

    #[test]
    fn fitted_is_centred_whatever_its_centre_says() {
        assert_view(clamp(view(1.0, 0.1, 0.9), FILLS, PANE), View::FITTED);
        assert_eq!(offset(View::FITTED, FILLS, PANE), point(gpui_kit::px(0.0), gpui_kit::px(0.0)));
        // The tall photograph's plate is centred in the pane's width at 1x.
        assert_eq!(f32::from(offset(View::FITTED, TALL, PANE).x), 375.0);
    }

    #[test]
    fn an_axis_that_fits_is_centred_and_one_that_overflows_is_kept_inside() {
        // At 2x the tall photograph is 500 wide in a 1000 pane, and 1000 tall in a 500 pane.
        let clamped = clamp(view(2.0, 0.0, 0.0), TALL, PANE);
        assert_view(clamped, view(2.0, 0.5, 0.25));
        // The top edge is at the pane's top, not inside it.
        assert_eq!(f32::from(offset(clamped, TALL, PANE).y), 0.0);
    }

    #[test]
    fn both_axes_overflowing_stop_at_each_edge() {
        let at_end = clamp(view(4.0, 1.0, 1.0), FILLS, PANE);
        assert_view(at_end, view(4.0, 0.875, 0.875));
        let origin = offset(at_end, FILLS, PANE);
        assert_eq!((f32::from(origin.x) + 4000.0, f32::from(origin.y) + 2000.0), (PANE.width, PANE.height));
    }

    #[test]
    fn zooming_about_a_point_keeps_the_photographs_point_under_it() {
        let anchor = point(700.0, 150.0);
        for (from, to) in [(View::FITTED, 1.05), (view(2.0, 0.4, 0.6), 3.5), (view(3.0, 0.5, 0.5), 2.0)] {
            let before = photo_point(clamp(from, FILLS, PANE), anchor, FILLS);
            let zoomed = zoom_about(from, to, anchor, FILLS, PANE);
            assert_near(zoomed.scale, to, "scale");
            let after = photo_point(zoomed, anchor, FILLS);
            assert_near(after.x, before.x, "the point under the anchor moved across");
            assert_near(after.y, before.y, "the point under the anchor moved down");
        }
    }

    #[test]
    fn zooming_about_the_middle_keeps_the_centre_and_zooming_out_clamps_it() {
        let middle = point(PANE.width / 2.0, PANE.height / 2.0);
        assert_view(zoom_about(view(2.0, 0.3, 0.6), 3.0, middle, FILLS, PANE), view(3.0, 0.3, 0.6));
        // At 1.25 the centre can be no nearer an edge than 0.4.
        assert_view(zoom_about(view(4.0, 0.2, 0.8), 1.25, middle, FILLS, PANE), view(1.25, 0.4, 0.6));
        assert_view(zoom_about(view(2.0, 0.3, 0.6), 0.5, middle, FILLS, PANE), View::FITTED);
        assert_near(zoom_about(View::FITTED, 12.0, middle, FILLS, PANE).scale, ZOOM_MAX, "past the end");
    }

    #[test]
    fn a_pan_follows_the_pointer_and_stops_with_the_edge_at_the_pane() {
        let start = view(2.0, 0.5, 0.5);
        // Dragging 100px right moves the 2000px-wide photograph right, so the centre moves left by 100 / 2000.
        let moved = pan(start, point(100.0, -50.0), FILLS, PANE);
        assert_view(moved, view(2.0, 0.45, 0.55));
        let before = offset(start, FILLS, PANE);
        let after = offset(moved, FILLS, PANE);
        assert_eq!((after.x - before.x, after.y - before.y), (gpui_kit::px(100.0), gpui_kit::px(-50.0)));

        let past = pan(start, point(5000.0, -5000.0), FILLS, PANE);
        assert_view(past, view(2.0, 0.25, 0.75));
        let origin = offset(past, FILLS, PANE);
        assert_eq!(origin.x, gpui_kit::px(0.0), "the left edge came inside the pane");
        assert_eq!(f32::from(origin.y) + 1000.0, PANE.height, "the bottom edge came inside the pane");
    }

    #[test]
    fn a_fitted_pan_stays_centred() {
        assert_view(pan(View::FITTED, point(300.0, 200.0), TALL, PANE), View::FITTED);
    }

    #[test]
    fn the_viewport_is_the_whole_photograph_when_fitted_and_the_middle_at_2x() {
        let whole = Bounds::new(point(0.0, 0.0), size(1.0, 1.0));
        assert_eq!(viewport(View::FITTED, FILLS, PANE), whole);
        assert_eq!(viewport(View::FITTED, TALL, PANE), whole);

        assert_eq!(viewport(view(2.0, 0.5, 0.5), FILLS, PANE), Bounds::new(point(0.25, 0.25), size(0.5, 0.5)));
        // At 2x the tall photograph's width still fits: all of it is in view across, half of it down.
        assert_eq!(viewport(view(2.0, 0.5, 0.5), TALL, PANE), Bounds::new(point(0.0, 0.25), size(1.0, 0.5)));
    }

    // ── Views ───────────────────────────────────────────────────────────────────────────────────────────────────────

    #[test]
    fn an_absent_path_reads_fitted_and_writes_answer_whether_they_changed() {
        let mut views = Views::default();
        let path = Path::new("/a.jpg");
        assert_eq!(views.get(path), View::FITTED);

        assert!(views.zoom_to(path, 2.4));
        assert_eq!(views.get(path).scale, 2.4);
        assert!(!views.zoom_to(path, 2.4), "an unchanged scale was written");
        assert!(views.zoom_to(path, 99.0));
        assert!(!views.zoom_to(path, 8.5), "a step past the end changed something");

        assert!(views.set(path, View::FITTED));
        assert_eq!(views.get(path), View::FITTED);
    }

    #[test]
    fn zooming_to_a_scale_starts_from_the_view_as_drawn() {
        let mut views = Views::default();
        let path = Path::new("/a.jpg");
        // Stored at a centre the pane clamps: it draws 0.25 across, where the stored 0.1 would put an edge inside.
        views.set(path, view(2.0, 0.1, 0.5));
        let drawn = view(2.0, 0.25, 0.5);
        views.publish(Some(Viewport { path: path.into(), bounds: viewport(drawn, FILLS, PANE), drawn }));

        assert!(views.zoom_to(path, 3.0));
        assert_view(views.get(path), view(3.0, 0.25, 0.5));

        // At the end, a step that changes no scale writes nothing, even though the drawn centre differs from the stored.
        views.set(path, view(8.0, 0.01, 0.5));
        views.publish(Some(Viewport {
            path: path.into(),
            bounds: viewport(drawn, FILLS, PANE),
            drawn: view(8.0, 0.0625, 0.5),
        }));
        assert!(!views.zoom_to(path, 8.5), "+ at 8x wrote a view");
        assert_view(views.get(path), view(8.0, 0.01, 0.5));

        // Another image's report is not used.
        assert!(views.zoom_to(Path::new("/b.jpg"), 2.0));
        assert_view(views.get(Path::new("/b.jpg")), view(2.0, 0.5, 0.5));
    }

    #[test]
    fn pruning_forgets_the_views_and_the_viewport_of_closed_images() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
        let mut views = Views::default();
        views.zoom_to(Path::new("/a.jpg"), 2.0);
        views.zoom_to(Path::new("/b.jpg"), 3.0);
        let shown = Viewport {
            path: "/a.jpg".into(),
            bounds: Bounds::new(point(0.25, 0.25), size(0.5, 0.5)),
            drawn: view(2.0, 0.5, 0.5),
        };
        views.publish(Some(shown));

        assert!(!views.prune(&files), "nothing was closed");
        files.close(Path::new("/a.jpg"));
        assert!(views.prune(&files));
        assert_eq!(views.get(Path::new("/a.jpg")), View::FITTED);
        assert_eq!(views.viewport(), None, "a closed image's viewport outlived it");
        assert_eq!(views.get(Path::new("/b.jpg")).scale, 3.0);

        files.close_all();
        assert!(views.prune(&files));
        assert_eq!(views.get(Path::new("/b.jpg")), View::FITTED);
    }

    #[gpui::test]
    fn a_new_framing_returns_its_image_to_fitted_and_leaves_the_others(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;
        use crate::images::framings;

        cx.update(|cx| {
            files::init(cx);
            framings::init(cx);
            super::init(cx);
            files::files(cx).update(cx, |files, cx| {
                files.admit(vec![record("/a.jpg", 40, 30), record("/b.jpg", 40, 30)]);
                cx.notify();
            });
        });
        let (a, b) = (Path::new("/a.jpg"), Path::new("/b.jpg"));
        let panned = view(3.0, 0.3, 0.7);
        cx.update(|cx| super::update(cx, |views| views.set(a, panned) | views.set(b, panned)));

        cx.update(|cx| framings::set(a, Some(crop(2, 2, 20, 20, 5_000, false, false)), cx));
        cx.run_until_parked();

        let read = |cx: &mut TestAppContext, path: &Path| cx.update(|cx| views(cx).read(cx).get(path));
        assert_eq!(read(cx, a), View::FITTED, "a reframed image kept a view measured against another shape");
        assert_eq!(read(cx, b), panned, "a framing set on one image moved another's view");

        // Clearing the framing is a change of shape too.
        cx.update(|cx| super::update(cx, |views| views.set(a, panned)));
        cx.update(|cx| framings::set(a, None, cx));
        cx.run_until_parked();
        assert_eq!(read(cx, a), View::FITTED);
    }

    #[gpui::test]
    fn closing_an_image_and_reopening_it_reads_fitted(cx: &mut TestAppContext) {
        cx.update(|cx| {
            files::init(cx);
            crate::images::framings::init(cx);
            super::init(cx);
        });
        let path = Path::new("/a.jpg");
        let admit = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                files::files(cx).update(cx, |files, cx| {
                    files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
                    cx.notify();
                })
            })
        };
        let read = |cx: &mut TestAppContext, path: &Path| cx.update(|cx| views(cx).read(cx).get(path));

        let closers: [fn(&mut Files); 2] = [|files| files.close(Path::new("/a.jpg")), Files::close_all];
        for close in closers {
            admit(cx);
            cx.update(|cx| super::update(cx, |views| views.zoom_to(path, 4.0)));
            assert_eq!(read(cx, path).scale, 4.0);

            cx.update(|cx| {
                files::files(cx).update(cx, |files, cx| {
                    close(files);
                    cx.notify();
                })
            });
            cx.run_until_parked();
            admit(cx);

            assert_eq!(read(cx, path), View::FITTED, "a reopened image kept its closed view");
        }
    }
}
