//! Each open image's framing, kept in memory beside [`Files`] as [`Views`](super::views::Views) and
//! [`Faces`](crate::faces::Faces) are, and forgotten when the image closes, by any route. Nothing is persisted, as in
//! `gui_tauri`.
//!
//! Not a field of [`ImageRecord`]: the record describes the *file*, and the drawer's strip keeps drawing the file
//! uncropped. Every observer of [`Files`] would also be woken by a framing change.
//!
//! **What a change sets off.** [`set`] emits [`Reframed`] and then notifies, so the effects run in one order:
//! [`Views`](super::views::Views) returns the image to fitted and [`Faces`](crate::faces::Faces) drops what it found
//! (both subscribed to the event), then [`Autopilot`](crate::autopilot::Autopilot) re-asks an analysis in flight and
//! [`Run`](crate::enhancements::run::Run) starts the run the new framing wants (both observing the entity).
//!
//! [`framed_identity`] and [`framed_dimensions`] are what every reader uses, so none of them spells the rule twice.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, EventEmitter, Global, Subscription};

use super::crop::{Crop, identity_of};
use super::{Files, ImageRecord, files};

/// The framing of every open image that has one, keyed by path.
///
/// Every writer is GPUI-free and answers whether anything changed, for the caller to notify, as [`Files`]' do.
#[derive(Default)]
pub struct Framings {
    framings: HashMap<PathBuf, Crop>,
    _files: Option<Subscription>,
}

/// The framing of the image at the path changed: emitted before observers are notified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reframed(pub PathBuf);

impl EventEmitter<Reframed> for Framings {}

impl Framings {
    /// The framing of the image at `path`, or `None` where it has none or is not open.
    pub fn get(&self, path: &Path) -> Option<Crop> {
        self.framings.get(path).copied()
    }

    /// Sets the framing of the image at `path`. Answers whether it changed.
    ///
    /// A framing that changes nothing (no flip, no turn, the origin at zero and the rectangle at least the file's size)
    /// is recorded as none, so dismissing the dialog having changed nothing frames nothing. Refused where the path is
    /// not open in `files`, and a framing is refused for a file whose dimensions could not be read, since there is
    /// nothing to frame it against.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "nothing sets a framing until the Crop/Rotate dialog (gui-crop-3); only tests do"
        )
    )]
    pub fn set(&mut self, files: &Files, path: &Path, crop: Option<Crop>) -> bool {
        let Some(record) = files.record(path) else { return false };
        let crop = match (crop, record.dimensions) {
            (None, _) => None,
            (Some(_), None) => return false,
            (Some(crop), Some(dimensions)) => (!crop.changes_nothing(dimensions)).then_some(crop),
        };
        if self.get(path) == crop {
            return false;
        }
        match crop {
            Some(crop) => self.framings.insert(path.to_path_buf(), crop),
            None => self.framings.remove(path),
        };
        true
    }

    /// Forgets the framing of every image that is no longer open. Answers whether anything was forgotten. Every remover
    /// of [`Files`] reaches this through one rule, so a closed image's framing cannot outlive it.
    pub fn prune(&mut self, files: &Files) -> bool {
        let before = self.framings.len();
        let open = files.open_paths();
        self.framings.retain(|path, _| open.contains(path.as_path()));
        self.framings.len() != before
    }
}

/// The identity of what `record` frames to under `framings`: the file's own where it has no framing, and otherwise the
/// one [`cropped`](super::crop::cropped) gives the framed pixels. `None` for a file whose bytes could not be read.
pub fn framed_identity(record: &ImageRecord, framings: &Framings) -> Option<String> {
    Some(identity_under(record.identity.as_deref()?, framings.get(&record.path)))
}

/// The identity of the file whose bytes are `identity` framed as `crop` describes: its own for no framing. For a reader
/// that recorded the framing it asked with, such as a run, rather than reading it from [`Framings`] now.
pub fn identity_under(identity: &str, crop: Option<Crop>) -> String {
    match crop {
        Some(crop) => identity_of(identity, crop),
        None => identity.to_string(),
    }
}

/// The dimensions of what `record` frames to under `framings`: the framing's where it has one, and otherwise the
/// file's. `None` for a file whose header could not be read.
pub fn framed_dimensions(record: &ImageRecord, framings: &Framings) -> Option<(u32, u32)> {
    let dimensions = record.dimensions?;
    Some(framings.get(&record.path).map_or(dimensions, |crop| (crop.width(), crop.height())))
}

/// The window's [`Framings`], as a global handle.
struct OpenFramings(Entity<Framings>);

impl Global for OpenFramings {}

/// Creates the window's [`Framings`], empty, forgetting a framing as soon as [`Files`] closes its image. Needs
/// [`files::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let framings = cx.new(|cx| Framings {
        _files: Some(cx.observe(&files, |framings: &mut Framings, files, cx| {
            if framings.prune(files.read(cx)) {
                cx.notify();
            }
        })),
        ..Framings::default()
    });
    cx.set_global(OpenFramings(framings));
}

/// The window's [`Framings`]. Panics if [`init`] has not run.
pub fn framings(cx: &App) -> Entity<Framings> {
    cx.global::<OpenFramings>().0.clone()
}

/// The framing of the image at `path`, or `None`.
pub fn get(path: &Path, cx: &App) -> Option<Crop> {
    framings(cx).read(cx).get(path)
}

/// Sets the framing of the image at `path`, as [`Framings::set`] decides, and on a change emits [`Reframed`] and then
/// notifies.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing sets a framing until the Crop/Rotate dialog (gui-crop-3); only tests do"
    )
)]
pub fn set(path: &Path, crop: Option<Crop>, cx: &mut App) {
    let files = files::files(cx);
    framings(cx).update(cx, |framings, cx| {
        if framings.set(files.read(cx), path, crop) {
            cx.emit(Reframed(path.to_path_buf()));
            cx.notify();
        }
    });
}

/// [`framed_identity`] of `record` under the window's framings.
pub fn identity(record: &ImageRecord, cx: &App) -> Option<String> {
    framed_identity(record, framings(cx).read(cx))
}

/// [`framed_dimensions`] of `record` under the window's framings.
pub fn dimensions(record: &ImageRecord, cx: &App) -> Option<(u32, u32)> {
    framed_dimensions(record, framings(cx).read(cx))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;
    use image::{DynamicImage, RgbImage};
    use opai::Picture;

    use super::{Framings, framed_dimensions, framed_identity, framings};
    use crate::images::crop::cropped;
    use crate::images::crop::tests::crop;
    use crate::images::files::tests::record;
    use crate::images::{Files, files};

    const A: &str = "/photos/a.jpg";
    const B: &str = "/photos/b.jpg";

    fn setup(cx: &mut TestAppContext) {
        cx.update(|cx| {
            files::init(cx);
            super::init(cx);
        });
        update_files(cx, |files| {
            files.admit(vec![record(A, 40, 30), record(B, 40, 30)]);
        });
    }

    fn update_files(cx: &mut TestAppContext, write: impl FnOnce(&mut Files)) {
        cx.update(|cx| {
            files::files(cx).update(cx, |files, cx| {
                write(files);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    fn set(path: &str, framing: Option<crate::images::crop::Crop>, cx: &mut TestAppContext) {
        cx.update(|cx| super::set(Path::new(path), framing, cx));
        cx.run_until_parked();
    }

    fn get(path: &str, cx: &mut TestAppContext) -> Option<crate::images::crop::Crop> {
        cx.update(|cx| super::get(Path::new(path), cx))
    }

    #[gpui::test]
    fn a_framing_of_the_whole_photograph_unturned_and_unmirrored_records_none(cx: &mut TestAppContext) {
        setup(cx);

        set(A, Some(crop(0, 0, 40, 30, 0, false, false)), cx);
        assert_eq!(get(A, cx), None, "a framing that changes nothing was recorded");
        set(A, Some(crop(0, 0, 400, 300, 0, false, false)), cx);
        assert_eq!(get(A, cx), None, "a rectangle past the photograph from its origin changes nothing too");

        // Each of these changes something, so each is recorded.
        for framing in [
            crop(0, 0, 40, 30, 0, true, false),
            crop(0, 0, 40, 30, 1, false, false),
            crop(1, 0, 39, 30, 0, false, false),
            crop(0, 0, 40, 29, 0, false, false),
        ] {
            set(A, Some(framing), cx);
            assert_eq!(get(A, cx), Some(framing));
        }

        set(A, None, cx);
        assert_eq!(get(A, cx), None, "clearing a framing kept it");
    }

    #[gpui::test]
    fn closing_an_image_drops_its_framing_and_keeps_the_others(cx: &mut TestAppContext) {
        setup(cx);
        set(A, Some(crop(1, 1, 10, 10, 0, false, false)), cx);
        set(B, Some(crop(2, 2, 10, 10, 0, false, false)), cx);

        update_files(cx, |files| files.close(Path::new(A)));

        assert_eq!(get(A, cx), None, "a closed image kept its framing");
        assert_eq!(get(B, cx), Some(crop(2, 2, 10, 10, 0, false, false)), "another image's framing went with it");

        // Reopened, it starts unframed.
        update_files(cx, |files| {
            files.admit(vec![record(A, 40, 30)]);
        });
        assert_eq!(get(A, cx), None);
    }

    #[gpui::test]
    fn close_all_drops_every_framing(cx: &mut TestAppContext) {
        setup(cx);
        set(A, Some(crop(1, 1, 10, 10, 0, false, false)), cx);
        set(B, Some(crop(2, 2, 10, 10, 0, false, false)), cx);

        update_files(cx, Files::close_all);

        assert!(cx.update(|cx| framings(cx).read(cx).framings.is_empty()), "a framing outlived Close all");
    }

    #[gpui::test]
    fn a_framing_for_a_closed_path_is_refused(cx: &mut TestAppContext) {
        setup(cx);
        update_files(cx, |files| files.close(Path::new(A)));

        set(A, Some(crop(1, 1, 10, 10, 0, false, false)), cx);

        assert_eq!(get(A, cx), None, "a framing was recorded for an image that is not open");
        assert!(
            !Framings::default().set(&Files::default(), Path::new(A), None),
            "clearing a closed path changed"
        );
    }

    #[gpui::test]
    fn an_equal_framing_set_twice_notifies_once(cx: &mut TestAppContext) {
        setup(cx);
        let (notified, emitted) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        cx.update(|cx| {
            let notified = notified.clone();
            cx.observe(&framings(cx), move |_, _| notified.set(notified.get() + 1)).detach();
            let emitted = emitted.clone();
            cx.subscribe(&framings(cx), move |_, _: &super::Reframed, _| emitted.set(emitted.get() + 1))
                .detach();
        });

        set(A, Some(crop(1, 1, 10, 10, 0, false, false)), cx);
        set(A, Some(crop(1, 1, 10, 10, 0, false, false)), cx);

        assert_eq!((notified.get(), emitted.get()), (1, 1));
    }

    #[test]
    fn the_framed_identity_is_the_one_the_framed_pixels_carry() {
        let open = record(A, 40, 30);
        let mut files = Files::default();
        files.admit(vec![open.clone()]);
        let mut framings = Framings::default();
        let source = Picture::new(
            A,
            DynamicImage::ImageRgb8(RgbImage::from_fn(40, 30, |x, y| image::Rgb([x as u8, y as u8, 7]))),
            open.identity.clone().unwrap(),
        );

        assert_eq!(framed_identity(&open, &framings), open.identity, "an unframed image is not the file itself");
        assert_eq!(framed_dimensions(&open, &framings), Some((40, 30)));

        let framing = crop(3, 4, 20, 10, 12_000, true, false);
        assert!(framings.set(&files, Path::new(A), Some(framing)));

        assert_eq!(framed_identity(&open, &framings).as_deref(), Some(cropped(&source, framing).identity()));
        assert_eq!(framed_dimensions(&open, &framings), Some((20, 10)));
    }
}
