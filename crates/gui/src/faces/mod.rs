//! The faces found in each open image and the user's choice among them.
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
//!
//! **Which pixels they are found in.** The photograph with its masked objects removed, then framed: what a face
//! recovery is applied to and what the window draws. So faces are recorded under [`key`], the framed identity of the
//! removed photograph, and a change to the mask discards them, choice and all, as a face that may have been removed
//! cannot keep a choice.

pub mod choice;
pub mod dialog;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, EventEmitter, Global, Subscription};
use opai::{Face, Operation};

pub use choice::FaceChoice;

use crate::enhancements::run;
use crate::images::crop::Crop;
use crate::images::framings::{self, Framings, Reframed};
use crate::images::{Files, ImageRecord, backend, files};
use crate::removal::store::{self as masks, Masks};

/// The identity faces are recorded under for the file whose bytes are `identity`, with `removal` made and then framed
/// as `crop` describes: the file's identity folded with the removal's cache tag, or the file's own where there is no
/// mask, then framed as [`framings::identity_under`] frames it. A key only: no picture carries it.
pub fn key(identity: &str, removal: Option<&Operation>, crop: Option<Crop>) -> String {
    let removed = match removal {
        Some(removal) => rust_sak::crypto::xxh3_string(&format!("{identity}+{}", removal.cache_tag())),
        None => identity.to_string(),
    };
    framings::identity_under(&removed, crop)
}

/// [`key`] for `record` as `framings` and `masks` hold it now. `None` for a file whose bytes could not be read.
pub fn current_key(record: &ImageRecord, framings: &Framings, masks: &Masks) -> Option<String> {
    Some(key(record.identity.as_deref()?, masks.removal(&record.path), framings.get(&record.path)))
}

/// [`current_key`] under the window's framings and masks.
fn current_key_in(record: &ImageRecord, cx: &App) -> Option<String> {
    current_key(record, framings::framings(cx).read(cx), masks::masks(cx).read(cx))
}

/// What is known about one open image's faces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFaces {
    /// The identity of the pixels the faces were found in: the removed, framed photograph's [`key`], which is the
    /// file's own where it has no mask and no framing.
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
    /// The picker's detections in flight, by path and framed identity, so the same pixels are never asked about twice
    /// at once.
    detecting: HashSet<(PathBuf, String)>,
    _files: Option<Subscription>,
    _framings: Option<Subscription>,
    _masks: Option<Subscription>,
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

    /// Records `found` as the faces of the image at `path` whose removed, framed pixels are `identity` ([`key`]).
    /// Answers whether anything changed.
    ///
    /// Refused where the path is not open in `files`, or where the open record, with the mask `masks` holds and framed
    /// as `framings` says, is not `identity`: the file was rewritten since, or the mask or the framing has moved on,
    /// and these faces are not in what is drawn now. The same faces already recorded change nothing. A record for other
    /// pixels than the stored ones replaces the whole entry, choice included. Otherwise the choice is never touched: a
    /// detection does not write one.
    pub fn record(
        &mut self,
        files: &Files,
        framings: &Framings,
        masks: &Masks,
        path: &Path,
        identity: &str,
        found: Vec<Face>,
    ) -> bool {
        let framed = files.record(path).and_then(|record| current_key(record, framings, masks));
        if framed.as_deref() != Some(identity) {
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

    /// Follows the framing of the image at `path` to the pixels `identity` names: the faces found at the previous
    /// framing are dropped, and the choice is kept. Answers whether anything changed.
    ///
    /// The choice keeps its exceptions keyed by a box in the framed photograph, so a face at another framing lands at
    /// other coordinates and takes the default, and coming back to a framing finds its exceptions again: the
    /// `gui-faces` rule that a choice holds for a face "already recorded at any framing".
    pub fn reframe(&mut self, path: &Path, identity: &str) -> bool {
        let Some(image) = self.images.get_mut(path) else { return false };
        if image.identity == identity {
            return false;
        }
        image.identity = identity.to_string();
        image.found = None;
        true
    }

    /// Forgets the faces and the choice of the image at `path` where the pixels they were found in are no longer
    /// `identity`: its mask changed, and a face that may have been removed cannot keep a choice. Answers whether
    /// anything was forgotten.
    pub fn unmask(&mut self, path: &Path, identity: &str) -> bool {
        if self.images.get(path).is_none_or(|image| image.identity == identity) {
            return false;
        }
        self.images.remove(path);
        true
    }

    /// Forgets the faces and the choice of every image that is no longer open. Answers whether anything was
    /// forgotten. Every remover of [`Files`] reaches this through one rule, so a closed image's faces cannot outlive it.
    pub fn prune(&mut self, files: &Files) -> bool {
        let before = self.images.len();
        let open = files.open_paths();
        self.images.retain(|path, _| open.contains(path.as_path()));
        self.detecting.retain(|(path, _)| open.contains(path.as_path()));
        self.images.len() != before
    }
}

/// The window's [`Faces`], as a global handle.
struct OpenFaces(Entity<Faces>);

impl Global for OpenFaces {}

/// Creates the window's [`Faces`], empty, forgetting an image's faces as soon as [`Files`] closes it, the faces found
/// at a framing as soon as it changes, and the faces and the choice as soon as its mask changes. Needs
/// [`files::init`], [`framings::init`] and [`crate::removal::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let framings = framings::framings(cx);
    let masks = masks::masks(cx);
    let faces = cx.new(|cx| Faces {
        _files: Some(cx.observe(&files, |faces: &mut Faces, files, cx| {
            if faces.prune(files.read(cx)) {
                cx.notify();
            }
        })),
        // The faces of the previous framing are not in the new one. The run's own detection, or the picker's while its
        // panel is open, finds them again where an enhancement needs them.
        _framings: Some(cx.subscribe(&framings, |faces: &mut Faces, _, Reframed(path), cx| {
            let Some(identity) = files::files(cx).read(cx).record(path).and_then(|record| current_key_in(record, cx))
            else {
                return;
            };
            if faces.reframe(path, &identity) {
                cx.notify();
            }
        })),
        // A mask recorded, changed or discarded: the faces found before may have been removed.
        _masks: Some(cx.observe(&masks, |faces: &mut Faces, _, cx| {
            let files = files::files(cx);
            let keys: Vec<(PathBuf, String)> = faces
                .images
                .keys()
                .filter_map(|path| Some((path.clone(), current_key_in(files.read(cx).record(path)?, cx)?)))
                .collect();
            let mut changed = false;
            for (path, identity) in keys {
                changed |= faces.unmask(&path, &identity);
            }
            if changed {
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

/// Records `found` as the faces of the image at `path` whose removed, framed pixels are `identity` ([`key`]), as
/// [`Faces::record`] decides.
pub fn record(path: &Path, identity: &str, found: Vec<Face>, cx: &mut App) {
    let files = files::files(cx);
    let framings = framings::framings(cx);
    let masks = masks::masks(cx);
    faces(cx).update(cx, |faces, cx| {
        if faces.record(files.read(cx), framings.read(cx), masks.read(cx), path, identity, found) {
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
/// It cannot be stopped and draws nothing on the progress chip.
pub fn detect_unknown(path: &Path, cx: &mut App) {
    let files = files::files(cx);
    let Some(open) = files.read(cx).record(path).cloned() else { return };
    // The file's bytes, which the backend checks, and the removed, framed pixels', which the faces are recorded under.
    let (Some(source), Some(identity)) = (open.identity.clone(), current_key_in(&open, cx)) else {
        return;
    };
    let crop = framings::get(path, cx);
    let removal = masks::removal(path, cx);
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
    let detecting = backend::backend(cx).detect(path.to_path_buf(), source, removal, crop, provider, cx);
    let path = path.to_path_buf();
    cx.spawn(async move |cx| {
        let answer = detecting.await;
        cx.update(|cx| {
            self::faces(cx).update(cx, |faces, _| faces.end_detecting(&path, &identity));
            match answer {
                Ok(found) => record(&path, &identity, found.iter().copied().collect(), cx),
                Err(reason) => {
                    tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), %reason, "the faces could not be detected for the picker");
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
            crate::images::framings::init(cx);
            crate::removal::store::init(cx);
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

    fn frame(path: &str, framing: Option<crate::images::crop::Crop>, cx: &mut TestAppContext) {
        cx.update(|cx| crate::images::framings::set(Path::new(path), framing, cx));
        cx.run_until_parked();
    }

    fn found(path: &str, cx: &mut TestAppContext) -> Option<Vec<opai::Face>> {
        cx.update(|cx| faces(cx).read(cx).get(Path::new(path)).and_then(|image| image.found.clone()))
    }

    #[gpui::test]
    fn a_new_framing_discards_the_faces_found_and_keeps_the_choice(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;

        setup(cx);
        let small = face(0.0, 0.0, 1.0);
        record(A, vec![small], cx);
        cx.update(|cx| super::update(cx, |faces| faces.set_choice(Path::new(A), skipping(small))));
        record(B, vec![small], cx);

        frame(A, Some(crop(1, 1, 2, 2, 0, true, false)), cx);

        assert_eq!(found(A, cx), None, "the faces found at the previous framing survived it");
        assert_eq!(cx.update(|cx| faces(cx).read(cx).choice(Path::new(A))), skipping(small), "the choice went");
        assert_eq!(found(B, cx), Some(vec![small]), "another image's faces went with the framing");
    }

    #[gpui::test]
    fn a_late_record_for_the_previous_framing_is_refused_and_one_for_the_new_is_kept(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;
        use crate::images::framings::identity_under;

        setup(cx);
        let (before, after) = (Some(crop(1, 1, 2, 2, 0, true, false)), Some(crop(0, 0, 3, 2, 0, false, true)));
        frame(A, before, cx);
        frame(A, after, cx);

        let late = identity_under(&identity(A), before);
        cx.update(|cx| super::record(Path::new(A), &late, vec![face(0.0, 0.0, 1.0)], cx));
        assert_eq!(found(A, cx), None, "faces found at the previous framing were recorded");
        cx.update(|cx| super::record(Path::new(A), &identity(A), vec![face(0.0, 0.0, 1.0)], cx));
        assert_eq!(found(A, cx), None, "faces found in the whole photograph were recorded for a framing");

        let current = identity_under(&identity(A), after);
        cx.update(|cx| super::record(Path::new(A), &current, vec![face(0.0, 0.0, 1.0)], cx));
        assert_eq!(found(A, cx), Some(vec![face(0.0, 0.0, 1.0)]), "faces found at the framing were refused");
    }

    // ── The mask ────────────────────────────────────────────────────────────────────────────────────────────────

    /// Records a 4×3 mask with its first `rows` rows covered on the image at `path`, at Dubai's default.
    fn apply_mask(path: &str, rows: u32, cx: &mut TestAppContext) {
        let mut mask = opai::Mask::new(4, 3);
        for y in 0..rows {
            for x in 0..4 {
                mask.coverage_mut().put_pixel(x, y, image::Luma([255]));
            }
        }
        let default = crate::settings::enhancements::default_model(opai::Family::ObjectRemoval).unwrap();
        cx.update(|cx| {
            let files = files::files(cx);
            crate::removal::store::masks(cx).update(cx, |masks, cx| {
                if masks.set(files.read(cx), Path::new(path), mask, default) {
                    cx.notify();
                }
            })
        });
        cx.run_until_parked();
    }

    /// The key faces of the image at `path` are recorded under now.
    fn current(path: &str, cx: &mut TestAppContext) -> String {
        cx.update(|cx| {
            let record = files::files(cx).read(cx).record(Path::new(path)).cloned().unwrap();
            super::current_key_in(&record, cx).unwrap()
        })
    }

    #[test]
    fn the_key_is_the_files_identity_without_a_mask_and_another_with_one() {
        let mut mask = opai::Mask::new(4, 3);
        mask.coverage_mut().put_pixel(1, 1, image::Luma([255]));
        let removal = opai::ObjectRemoval::dubai(opai::FloatPrecision::Fp32, &mask);

        assert_eq!(super::key("abc", None, None), "abc");
        let masked = super::key("abc", Some(&removal), None);
        assert_ne!(masked, "abc");
        assert_eq!(masked, super::key("abc", Some(&removal.clone()), None), "the key is not stable");
        mask.coverage_mut().put_pixel(2, 1, image::Luma([255]));
        let other = opai::ObjectRemoval::dubai(opai::FloatPrecision::Fp32, &mask);
        assert_ne!(super::key("abc", Some(&other), None), masked, "two masks share a key");
    }

    #[gpui::test]
    fn faces_recorded_under_the_unmasked_key_are_refused_after_a_mask_is_applied(cx: &mut TestAppContext) {
        setup(cx);
        apply_mask(A, 1, cx);

        record(A, vec![face(0.0, 0.0, 10.0)], cx);
        assert!(!known(A, cx), "faces found before the removal were kept");

        let masked = current(A, cx);
        assert_ne!(masked, identity(A));
        cx.update(|cx| super::record(Path::new(A), &masked, vec![face(0.0, 0.0, 10.0)], cx));
        assert_eq!(found(A, cx), Some(vec![face(0.0, 0.0, 10.0)]), "faces under the masked key were refused");
    }

    #[gpui::test]
    fn a_mask_change_discards_the_faces_found_and_resets_the_choice(cx: &mut TestAppContext) {
        setup(cx);
        let small = face(0.0, 0.0, 1.0);
        record(A, vec![small], cx);
        cx.update(|cx| super::update(cx, |faces| faces.set_choice(Path::new(A), skipping(small))));
        record(B, vec![small], cx);

        apply_mask(A, 1, cx);

        assert!(!known(A, cx), "the faces and the choice survived a mask change");
        assert_eq!(cx.update(|cx| faces(cx).read(cx).choice(Path::new(A))), FaceChoice::default());
        assert_eq!(found(B, cx), Some(vec![small]), "another image's faces went with the mask");

        // Recorded again under the masked key, then the mask changes once more: gone again.
        let masked = current(A, cx);
        cx.update(|cx| super::record(Path::new(A), &masked, vec![small], cx));
        assert!(known(A, cx));
        apply_mask(A, 2, cx);
        assert!(!known(A, cx), "an edited mask kept the faces found under the previous one");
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
