//! The faces found in each open image and the user's choice among them: `gui_tauri`'s `stores/faces.ts`, re-derived.
//!
//! - [`choice`]: which faces a face recovery restores, as exceptions to `opai`'s default.
//! - this module: per image, the faces found and the choice, kept beside [`Files`] as
//!   [`Enhancements`](crate::enhancements::Enhancements) is and forgotten when the image closes, by any route. Nothing
//!   is persisted.
//!
//! **Where the faces come from.** A face recovery's run detects inside `opai::process` and its answer is recorded here
//! ([`record`]); the options panel asks for the same detection when it opens over an image whose faces are not known
//! yet, so its button does not wait for the chain. Both are `opai`'s one detection, so its run store serves whichever
//! asks second.
//!
//! **The choice belongs to the image, not to the enhancement**: removing a face recovery and adding another keeps it,
//! and an entry on the list stays comparable to the one the add menu made.

pub mod choice;
pub mod dialog;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, EventEmitter, Global, Subscription};
use opai::Face;

pub use choice::FaceChoice;

use crate::enhancements::run;
use crate::images::{Files, backend, files};

/// What is known about one open image's faces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFaces {
    /// The identity of the bytes the faces were found in.
    pub identity: String,
    /// The faces found, in detector order: `None` while not known yet, and empty for a photograph with nobody in it
    /// or whose detection failed.
    pub found: Option<Vec<Face>>,
    /// The user's exceptions to each face's default.
    pub choice: FaceChoice,
}

/// The faces of every open image, keyed by path.
///
/// Keyed by path rather than by identity, as every other piece of per-image state in this crate is, so one rule prunes
/// it: an image no longer in [`Files`] is forgotten. Every writer is GPUI-free and answers whether anything changed,
/// for the caller to notify.
#[derive(Default)]
pub struct Faces {
    images: HashMap<PathBuf, ImageFaces>,
    /// The picker's detections in flight, so the same bytes are never asked about twice at once.
    detecting: HashSet<(PathBuf, String)>,
    _files: Option<Subscription>,
}

/// Asks the shell to open the Select faces dialog over the image at `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPicker(pub PathBuf);

impl EventEmitter<OpenPicker> for Faces {}

impl Faces {
    /// What is known about the faces of the image at `path`, if anything.
    pub fn get(&self, path: &Path) -> Option<&ImageFaces> {
        self.images.get(path)
    }

    /// The faces found in the image at `path` and how many of them its choice keeps, once they are known: what the
    /// row and the panel report.
    pub fn counts(&self, path: &Path) -> Option<(usize, usize)> {
        let image = self.get(path)?;
        let found = image.found.as_deref()?;
        Some((found.len(), image.choice.chosen(found)))
    }

    /// The choice of the image at `path`: the default for one nobody has chosen about.
    pub fn choice(&self, path: &Path) -> FaceChoice {
        self.get(path).map(|image| image.choice.clone()).unwrap_or_default()
    }

    /// Records `found` as the faces of the image at `path` whose bytes are `identity`. Answers whether anything
    /// changed.
    ///
    /// Refused where the path is not open in `files`, or where the open record's identity is not `identity`: the file
    /// was rewritten since, and these faces are not in it. The same faces already recorded change nothing. A record
    /// for other bytes than the stored ones replaces the whole entry, choice included. Otherwise the choice is never
    /// touched: a detection does not write one.
    pub fn record(&mut self, files: &Files, path: &Path, identity: &str, found: Vec<Face>) -> bool {
        let open = files.records().iter().find(|record| record.path == path);
        if open.and_then(|record| record.identity.as_deref()) != Some(identity) {
            return false;
        }
        match self.images.get_mut(path) {
            Some(image) if image.identity == identity => {
                if image.found.as_ref() == Some(&found) {
                    return false;
                }
                image.found = Some(found);
            }
            _ => {
                let image =
                    ImageFaces { identity: identity.to_string(), found: Some(found), choice: FaceChoice::default() };
                self.images.insert(path.to_path_buf(), image);
            }
        }
        true
    }

    /// Writes `choice` as the choice of the image at `path`, whose faces are known. Answers whether anything changed:
    /// an equal choice, or an image with nothing recorded, changes nothing. Only the dialog's Apply calls this.
    pub fn set_choice(&mut self, path: &Path, choice: FaceChoice) -> bool {
        let Some(image) = self.images.get_mut(path) else { return false };
        if image.choice == choice {
            return false;
        }
        image.choice = choice;
        true
    }

    /// Marks the picker's detection of `identity` at `path` as in flight. Answers `false` where one already is.
    pub fn begin_detecting(&mut self, path: &Path, identity: &str) -> bool {
        self.detecting.insert((path.to_path_buf(), identity.to_string()))
    }

    /// Marks the picker's detection of `identity` at `path` as over, whatever it answered.
    pub fn end_detecting(&mut self, path: &Path, identity: &str) {
        self.detecting.remove(&(path.to_path_buf(), identity.to_string()));
    }

    /// Forgets the faces and the choice of every image that is no longer open. Answers whether anything was
    /// forgotten. Every remover of [`Files`] reaches this through one rule, so a closed image's faces cannot outlive it.
    pub fn prune(&mut self, files: &Files) -> bool {
        let before = self.images.len();
        let open = |path: &Path| files.records().iter().any(|record| record.path == path);
        self.images.retain(|path, _| open(path));
        self.detecting.retain(|(path, _)| open(path));
        self.images.len() != before
    }
}

/// The window's [`Faces`], as a global handle.
struct OpenFaces(Entity<Faces>);

impl Global for OpenFaces {}

/// Creates the window's [`Faces`], empty, forgetting an image's faces as soon as [`Files`] closes it. Needs
/// [`files::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let faces = cx.new(|cx| Faces {
        _files: Some(cx.observe(&files, |faces: &mut Faces, files, cx| {
            if faces.prune(files.read(cx)) {
                cx.notify();
            }
        })),
        ..Faces::default()
    });
    cx.set_global(OpenFaces(faces));
}

/// The window's [`Faces`]. Panics if [`init`] has not run.
pub fn faces(cx: &App) -> Entity<Faces> {
    cx.global::<OpenFaces>().0.clone()
}

/// Runs `write` on the window's [`Faces`], and tells its observers when it answers that something changed.
pub fn update(cx: &mut App, write: impl FnOnce(&mut Faces) -> bool) {
    faces(cx).update(cx, |faces, cx| {
        if write(faces) {
            cx.notify();
        }
    });
}

/// Records `found` as the faces of the image at `path` whose bytes are `identity`, as [`Faces::record`] decides.
pub fn record(path: &Path, identity: &str, found: Vec<Face>, cx: &mut App) {
    let files = files::files(cx);
    faces(cx).update(cx, |faces, cx| {
        if faces.record(files.read(cx), path, identity, found) {
            cx.notify();
        }
    });
}

/// Asks the shell to open the Select faces dialog over the image at `path`.
pub fn open(path: &Path, cx: &mut App) {
    faces(cx).update(cx, |_, cx| cx.emit(OpenPicker(path.to_path_buf())));
}

/// The picker's own detection: asks for the faces of the image at `path` when they are not known yet and none is in
/// flight for its bytes, so the panel's button does not wait for the chain. Nothing is asked before setup is ready.
///
/// An answer is recorded through [`Faces::record`], which refuses an image closed meanwhile. A failure is logged and
/// leaves the faces unknown, so a later opening asks again: the run's own detection is the one that tells the user.
/// It cannot be stopped and draws nothing on the progress chip, as in the reference.
pub fn detect_unknown(path: &Path, cx: &mut App) {
    let files = files::files(cx);
    let open = files.read(cx).records().iter().find(|record| record.path == path);
    let Some(identity) = open.and_then(|record| record.identity.clone()) else { return };
    let faces = faces(cx);
    if faces
        .read(cx)
        .get(path)
        .is_some_and(|image| image.identity == identity && image.found.is_some())
    {
        return;
    }
    let Some(provider) = run::run(cx).read(cx).provider(cx) else { return };
    if !faces.update(cx, |faces, _| faces.begin_detecting(path, &identity)) {
        return;
    }

    tracing::debug!(path = %path.display(), "the faces are detected for the picker");
    let detecting = backend::backend(cx).detect(path.to_path_buf(), identity.clone(), provider, cx);
    let path = path.to_path_buf();
    cx.spawn(async move |cx| {
        let answer = detecting.await;
        cx.update(|cx| {
            self::faces(cx).update(cx, |faces, _| faces.end_detecting(&path, &identity));
            match answer {
                Ok(found) => record(&path, &identity, found.iter().copied().collect(), cx),
                Err(reason) => {
                    tracing::warn!(path = %path.display(), %reason, "the faces could not be detected for the picker");
                }
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;

    use super::choice::tests::face;
    use super::{FaceChoice, Faces, faces};
    use crate::images::files::tests::record as open_record;
    use crate::images::{Files, files};

    const A: &str = "/photos/a.jpg";
    const B: &str = "/photos/b.jpg";

    /// The identity `files::tests::record` gives the file at `path`.
    fn identity(path: &str) -> String {
        open_record(path, 4, 3).identity.unwrap()
    }

    fn setup(cx: &mut TestAppContext) {
        cx.update(|cx| {
            files::init(cx);
            super::init(cx);
        });
        update_files(cx, |files| {
            files.admit(vec![open_record(A, 4, 3), open_record(B, 4, 3)]);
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

    fn record(path: &str, found: Vec<opai::Face>, cx: &mut TestAppContext) {
        cx.update(|cx| super::record(Path::new(path), &identity(path), found, cx));
        cx.run_until_parked();
    }

    /// A choice that skips `skipped`, a small face.
    fn skipping(skipped: opai::Face) -> FaceChoice {
        FaceChoice::default().after(&[skipped], &[skipped.bounding_box()].into()).unwrap()
    }

    fn known(path: &str, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| faces(cx).read(cx).get(Path::new(path)).is_some())
    }

    #[gpui::test]
    fn closing_one_image_drops_its_faces_and_choice_and_keeps_the_others(cx: &mut TestAppContext) {
        setup(cx);
        record(A, vec![face(0.0, 0.0, 10.0)], cx);
        record(B, vec![face(0.0, 0.0, 20.0)], cx);
        cx.update(|cx| super::update(cx, |faces| faces.set_choice(Path::new(A), skipping(face(0.0, 0.0, 10.0)))));

        update_files(cx, |files| files.close(Path::new(A)));

        assert!(!known(A, cx), "a closed image kept its faces");
        assert!(known(B, cx), "another image's faces went with it");
    }

    #[gpui::test]
    fn close_all_drops_every_images_faces(cx: &mut TestAppContext) {
        setup(cx);
        record(A, vec![face(0.0, 0.0, 10.0)], cx);
        record(B, vec![], cx);

        update_files(cx, Files::close_all);

        assert!(!known(A, cx) && !known(B, cx));
    }

    #[gpui::test]
    fn a_record_for_a_closed_path_or_other_bytes_is_dropped(cx: &mut TestAppContext) {
        setup(cx);
        update_files(cx, |files| files.close(Path::new(A)));

        record(A, vec![face(0.0, 0.0, 10.0)], cx);
        assert!(!known(A, cx), "a record for a closed image was kept");

        cx.update(|cx| super::record(Path::new(B), "rewritten", vec![face(0.0, 0.0, 10.0)], cx));
        assert!(!known(B, cx), "a record for bytes that are not the open file's was kept");
    }

    #[gpui::test]
    fn a_record_for_an_open_image_that_is_not_current_is_kept(cx: &mut TestAppContext) {
        setup(cx);
        update_files(cx, |files| files.set_current(0));

        record(B, vec![face(0.0, 0.0, 10.0)], cx);

        assert_eq!(cx.update(|cx| faces(cx).read(cx).counts(Path::new(B))), Some((1, 1)));
    }

    #[gpui::test]
    fn a_second_equal_record_does_not_notify(cx: &mut TestAppContext) {
        setup(cx);
        let notified = Rc::new(Cell::new(0));
        cx.update(|cx| {
            let notified = notified.clone();
            cx.observe(&faces(cx), move |_, _| notified.set(notified.get() + 1)).detach();
        });

        record(A, vec![face(0.0, 0.0, 10.0)], cx);
        record(A, vec![face(0.0, 0.0, 10.0)], cx);

        assert_eq!(notified.get(), 1);
    }

    #[gpui::test]
    fn recording_faces_leaves_an_existing_choice_untouched(cx: &mut TestAppContext) {
        setup(cx);
        let small = face(0.0, 0.0, 10.0);
        record(A, vec![small], cx);
        cx.update(|cx| super::update(cx, |faces| faces.set_choice(Path::new(A), skipping(small))));

        record(A, vec![small, face(50.0, 50.0, 10.0)], cx);

        let choice = cx.update(|cx| faces(cx).read(cx).choice(Path::new(A)));
        assert_eq!(choice, skipping(small));
        assert_eq!(cx.update(|cx| faces(cx).read(cx).counts(Path::new(A))), Some((2, 1)));
    }

    #[gpui::test]
    fn reopening_a_file_starts_with_nothing_held(cx: &mut TestAppContext) {
        setup(cx);
        let small = face(0.0, 0.0, 10.0);
        record(A, vec![small], cx);
        cx.update(|cx| super::update(cx, |faces| faces.set_choice(Path::new(A), skipping(small))));

        update_files(cx, |files| files.close(Path::new(A)));
        update_files(cx, |files| {
            files.admit(vec![open_record(A, 4, 3)]);
        });

        assert!(!known(A, cx), "a reopened image kept its closed faces");
        assert_eq!(cx.update(|cx| faces(cx).read(cx).choice(Path::new(A))), FaceChoice::default());
    }

    #[test]
    fn the_picker_detection_is_asked_once_per_bytes() {
        let mut faces = Faces::default();
        assert!(faces.begin_detecting(Path::new(A), "x"));
        assert!(!faces.begin_detecting(Path::new(A), "x"));
        faces.end_detecting(Path::new(A), "x");
        assert!(faces.begin_detecting(Path::new(A), "x"));
    }
}
