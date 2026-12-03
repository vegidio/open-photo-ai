//! Which of an image's faces a face recovery restores: `gui_tauri`'s `FaceChoice` (`src/faces.rs`) and the rules of
//! `lib/faces.ts`, re-derived for one process.
//!
//! **Exceptions to the default, not a list of faces.** The default is `opai`'s own [`Face::restorable`]: a face small
//! enough for a recovery to add detail is restored, and a larger one is left alone. The choice records only where the
//! user said otherwise, so a detection, however often it runs, never writes one, and a face found again keeps what the
//! user made of it.
//!
//! **Keyed by the face's bounding box.** [`Face::new`] quantizes every coordinate to a hundredth of a pixel, so a
//! re-detection of the same pixels gives equal keys. The reference spells the box as a string only to cross the
//! webview; nothing crosses here, so the key is `opai`'s [`Rect`] itself.

use std::collections::HashSet;

use opai::{Face, Rect};

/// The user's exceptions to [`Face::restorable`] among an image's faces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FaceChoice {
    /// Faces the default would restore and the user turned off.
    skipped: HashSet<Rect>,
    /// Faces the default leaves alone (larger than 512 x 512) and the user turned on.
    restored: HashSet<Rect>,
}

impl FaceChoice {
    /// Whether a face recovery restores `face` under this choice: the user's word where they gave one, and otherwise
    /// the default. The one rule the row's count, the button, the dialog's Apply and the run all go through.
    pub fn keeps(&self, face: &Face) -> bool {
        let key = face.bounding_box();
        !self.skipped.contains(&key) && (self.restored.contains(&key) || face.restorable())
    }

    /// How many of `found` this choice keeps.
    pub fn chosen(&self, found: &[Face]) -> usize {
        found.iter().filter(|face| self.keeps(face)).count()
    }

    /// The choice to hold once the faces `shown` were answered in the picker with `off`, the boxes of the ones left
    /// unchosen: `lib/faces.ts`'s `choiceAfter`.
    ///
    /// Only exceptions to the default are recorded: a face turned off although restorable goes in `skipped`, one
    /// turned on although not goes in `restored`, and a face left as its default goes nowhere. A face not `shown` keeps
    /// its word: it belongs to a framing nobody is at, which is what crop will rely on.
    ///
    /// `None` where the result equals this choice, so an Apply that changed nothing writes nothing and starts no run.
    pub fn after(&self, shown: &[Face], off: &HashSet<Rect>) -> Option<Self> {
        let here: HashSet<Rect> = shown.iter().map(Face::bounding_box).collect();
        let mut next = Self {
            skipped: self.skipped.difference(&here).copied().collect(),
            restored: self.restored.difference(&here).copied().collect(),
        };
        for face in shown {
            let key = face.bounding_box();
            let left = off.contains(&key);
            if left && face.restorable() {
                next.skipped.insert(key);
            }
            if !left && !face.restorable() {
                next.restored.insert(key);
            }
        }
        (next != *self).then_some(next)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashSet;

    use opai::{Confidence, Face, Point, Rect};

    use super::FaceChoice;

    /// A face whose box is `size` x `size` at `(x, y)`.
    pub fn face(x: f32, y: f32, size: f32) -> Face {
        let point = Point::new(x, y);
        Face::new(
            Rect::new(point, Point::new(x + size, y + size)),
            [point; Face::LANDMARKS],
            Confidence::new(0.9).unwrap(),
        )
    }

    fn off(faces: &[&Face]) -> HashSet<Rect> {
        faces.iter().map(|face| face.bounding_box()).collect()
    }

    #[test]
    fn a_face_of_512_square_or_less_is_kept_by_default_and_a_larger_one_is_not() {
        let choice = FaceChoice::default();
        assert!(choice.keeps(&face(0.0, 0.0, 100.0)));
        assert!(choice.keeps(&face(0.0, 0.0, 512.0)), "a face exactly at the square was left alone");
        assert!(!choice.keeps(&face(0.0, 0.0, 513.0)));
        assert_eq!(choice.chosen(&[face(0.0, 0.0, 100.0), face(0.0, 0.0, 600.0), face(9.0, 9.0, 50.0)]), 2);
    }

    #[test]
    fn a_skipped_small_face_and_a_restored_large_face_are_honoured() {
        let (small, large) = (face(10.0, 10.0, 100.0), face(1000.0, 10.0, 900.0));
        let shown = [small, large];

        // The small one turned off, the large one turned on.
        let choice = FaceChoice::default().after(&shown, &off(&[&small])).expect("a change");

        assert!(!choice.keeps(&small));
        assert!(choice.keeps(&large));
        assert_eq!(choice.chosen(&shown), 1);
    }

    #[test]
    fn after_records_only_exceptions_to_the_default() {
        let (small, other, large) = (face(10.0, 10.0, 100.0), face(300.0, 10.0, 80.0), face(1000.0, 10.0, 900.0));

        let choice = FaceChoice::default().after(&[small, other, large], &off(&[&small, &large])).expect("a change");

        assert_eq!(choice.skipped, off(&[&small]));
        assert!(choice.restored.is_empty(), "a large face left off was recorded: {choice:?}");
    }

    #[test]
    fn after_keeps_a_face_that_was_not_shown_as_it_was() {
        let (elsewhere, small) = (face(5.0, 5.0, 40.0), face(10.0, 10.0, 100.0));
        let before = FaceChoice::default().after(&[elsewhere], &off(&[&elsewhere])).unwrap();

        let after = before.after(&[small], &off(&[&small])).expect("a change");

        assert!(!after.keeps(&elsewhere), "a face not shown lost its word");
        assert!(!after.keeps(&small));
    }

    #[test]
    fn after_answers_none_for_an_unchanged_selection() {
        let (small, large) = (face(10.0, 10.0, 100.0), face(1000.0, 10.0, 900.0));
        let shown = [small, large];

        // The defaults, answered as they stand.
        assert_eq!(FaceChoice::default().after(&shown, &off(&[&large])), None);

        let choice = FaceChoice::default().after(&shown, &off(&[&small])).unwrap();
        // The same answer again: the working copy seeded from the choice and applied untouched.
        let seeded: HashSet<Rect> = shown.iter().filter(|face| !choice.keeps(face)).map(Face::bounding_box).collect();
        assert_eq!(choice.after(&shown, &seeded), None);
    }

    #[test]
    fn turning_a_large_face_on_and_off_again_leaves_no_exception() {
        let large = face(1000.0, 10.0, 900.0);
        let on = FaceChoice::default().after(&[large], &HashSet::new()).expect("turned on");
        assert!(on.keeps(&large));

        let back = on.after(&[large], &off(&[&large])).expect("turned off again");

        assert_eq!(back, FaceChoice::default());
    }
}
