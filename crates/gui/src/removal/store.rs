//! Each open image's mask, kept in memory beside [`Files`] as the framings are, and forgotten when the image closes, by
//! any route. Nothing is persisted.
//!
//! Its own entity, not an entry in [`Enhancements`](crate::enhancements::Enhancements): an enhancement is `Copy` and
//! keyed by family and amount, and a mask is megabytes. The run, the export and face detection read an image's removal
//! from here ([`removal`]), and the run and the faces observe this entity, so a recorded mask change is a change to the
//! image's output. Autopilot does not observe it: a mask never makes Autopilot analyse again.
//!
//! A mask is held at the unframed photograph's size, in its own pixels, as [`opai::Mask`] is. Beside it are kept the
//! share covered, counted once when it is set so the row never scans the mask to draw, the model it was first applied
//! with, and the removal operation built from both, so its digest is computed once per Apply rather than on every
//! evaluation of the run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, AppContext, Entity, EventEmitter, Global, Subscription};
use opai::{Family, Mask, Operation, ParameterValues, Subject, VariantEntry};
use rust_i18n::t;

use crate::images::{Files, files};
use crate::settings;
use crate::settings::enhancements::{ModelChoice, model_options, quality_text_in, resolved};

/// One image's mask, the share of the photograph it covers, and the removal it runs.
#[derive(Debug, Clone)]
pub struct Kept {
    pub mask: Arc<Mask>,
    /// The share of pixels covered, in `[0, 1]`.
    pub covered: f64,
    /// The Object Removal model and precision the image's removal runs at: Settings' default when the image first got
    /// a mask, kept across later edits as an enhancement keeps the model it was added with.
    pub model: ModelChoice,
    /// The model's name, as the catalogue gives it, resolved once when the mask is set.
    model_name: &'static str,
    /// The removal operation built from the mask and the model: what the run, the export and face detection run.
    pub removal: Operation,
}

impl Kept {
    /// The row's line, in the window's language: the model's name, the share removed and the model's quality.
    pub fn line(&self) -> String {
        let quality = quality_text_in(Family::ObjectRemoval, self.model, &rust_i18n::locale());
        coverage_line(self.model_name, self.covered, &quality)
    }
}

/// The name the catalogue gives `model`, never translated, or its codename where the catalogue no longer offers it.
pub fn model_name(model: ModelChoice) -> &'static str {
    model_options(Family::ObjectRemoval)
        .into_iter()
        .find(|option| option.choice == model)
        .map_or(model.codename, |option| option.model)
}

/// The removal `model` runs over `mask`, built through the catalogue's seam as an enhancement's operation is, so this
/// crate never names the model. `None`, logged, where the catalogue refuses it.
fn build(model: ModelChoice, mask: &Mask) -> Option<Operation> {
    let built = VariantEntry::published(Family::ObjectRemoval, model.codename)
        .and_then(|variant| variant.build(model.precision, &ParameterValues::new().with_mask(mask)));
    match built {
        Ok(Subject::Enhancement(operation)) => Some(operation),
        Ok(Subject::Analysis(_)) => {
            tracing::error!(codename = model.codename, "the Object Removal model built an analysis; no mask recorded");
            None
        }
        Err(error) => {
            tracing::error!(%error, "the removal could not be built; no mask recorded");
            None
        }
    }
}

/// The mask of the image at the path was recorded, changed or discarded: emitted before observers are notified. Not
/// emitted when a mask is forgotten because its image closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remasked(pub PathBuf);

impl EventEmitter<Remasked> for Masks {}

/// The mask of every open image that has one, keyed by path.
///
/// Every writer is GPUI-free and answers whether anything changed, for the caller to notify, as [`Files`]' do.
#[derive(Default)]
pub struct Masks {
    masks: HashMap<PathBuf, Kept>,
    _files: Option<Subscription>,
}

impl Masks {
    /// The mask of the image at `path`, or `None` where it has none or is not open.
    pub fn get(&self, path: &Path) -> Option<&Kept> {
        self.masks.get(path)
    }

    /// Whether the image at `path` carries a mask.
    pub fn contains(&self, path: &Path) -> bool {
        self.masks.contains_key(path)
    }

    /// The removal the image at `path` runs, or `None` where it carries no mask.
    pub fn removal(&self, path: &Path) -> Option<&Operation> {
        self.masks.get(path).map(|kept| &kept.removal)
    }

    /// Records `mask` as the mask of the image at `path`, counting what it covers and building its removal. An empty
    /// mask records none. Refused where the path is not open in `files`, or where the removal cannot be built.
    ///
    /// The model is the one already kept for `path`, or `default` (Settings' Object Removal choice now) on a path with
    /// no mask. Answers whether anything changed: a mask whose removal is the one already kept, same covered pixels
    /// and same model, is not a change, though it is kept.
    pub fn set(&mut self, files: &Files, path: &Path, mask: Mask, default: ModelChoice) -> bool {
        if files.record(path).is_none() {
            return false;
        }
        if mask.is_empty() {
            return self.remove(path);
        }
        let model = self.masks.get(path).map_or(default, |kept| kept.model);
        let Some(removal) = build(model, &mask) else {
            return false;
        };
        let unchanged = self.masks.get(path).is_some_and(|kept| kept.removal == removal);
        let covered = covered(&removal);
        let kept = Kept { mask: Arc::new(mask), covered, model, model_name: model_name(model), removal };
        self.masks.insert(path.to_path_buf(), kept);
        !unchanged
    }

    /// Switches the removal of the image at `path` to `model`, rebuilt over the mask it keeps: the mask and the share it
    /// covers stay. Answers whether anything changed: `model` already kept, a path with no mask, or a model the
    /// catalogue refuses is no change.
    pub fn set_model(&mut self, path: &Path, model: ModelChoice) -> bool {
        let Some(kept) = self.masks.get_mut(path) else {
            return false;
        };
        if kept.model == model {
            return false;
        }
        let Some(removal) = build(model, &kept.mask) else {
            return false;
        };
        kept.model = model;
        kept.model_name = model_name(model);
        kept.removal = removal;
        true
    }

    /// Discards the mask of the image at `path`. Answers whether it had one.
    pub fn remove(&mut self, path: &Path) -> bool {
        self.masks.remove(path).is_some()
    }

    /// Forgets the mask of every image that is no longer open. Answers whether anything was forgotten.
    pub fn prune(&mut self, files: &Files) -> bool {
        let before = self.masks.len();
        let open = files.open_paths();
        self.masks.retain(|path, _| open.contains(path.as_path()));
        self.masks.len() != before
    }
}

/// The share of the photograph `removal`'s mask covers, from the count its mask already holds.
fn covered(removal: &Operation) -> f64 {
    let Operation::ObjectRemoval(removal) = removal else {
        return 0.0;
    };
    let mask = removal.mask();
    let total = u64::from(mask.width()) * u64::from(mask.height());
    if total == 0 {
        return 0.0;
    }
    mask.covered() as f64 / total as f64
}

/// The row's line for a mask covering `covered` of the photograph, removed by `model` at `quality`: the model's name,
/// then a whole percentage, or "< 1%" where that rounds to nothing, then the quality, as every other row ends its line.
pub fn coverage_line(model: &str, covered: f64, quality: &str) -> String {
    match (covered * 100.0).round() as u32 {
        0 => t!("removal.coversLittle", model = model, quality = quality).to_string(),
        percent => t!("removal.covers", model = model, percent = percent, quality = quality).to_string(),
    }
}

/// The window's [`Masks`], as a global handle.
struct OpenMasks(Entity<Masks>);

impl Global for OpenMasks {}

/// Creates the window's [`Masks`], empty, forgetting a mask as soon as [`Files`] closes its image. Needs
/// [`files::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let masks = cx.new(|cx| Masks {
        _files: Some(cx.observe(&files, |masks: &mut Masks, files, cx| {
            if masks.prune(files.read(cx)) {
                cx.notify();
            }
        })),
        ..Masks::default()
    });
    cx.set_global(OpenMasks(masks));
}

/// The window's [`Masks`]. Panics if [`init`] has not run.
pub fn masks(cx: &App) -> Entity<Masks> {
    cx.global::<OpenMasks>().0.clone()
}

/// The mask of the image at `path`, or `None`.
pub fn get(path: &Path, cx: &App) -> Option<Kept> {
    masks(cx).read(cx).get(path).cloned()
}

/// Whether the image at `path` carries a mask.
pub fn contains(path: &Path, cx: &App) -> bool {
    masks(cx).read(cx).contains(path)
}

/// The removal the image at `path` runs, or `None` where it carries no mask: what the run, the export and face
/// detection read.
pub fn removal(path: &Path, cx: &App) -> Option<Operation> {
    masks(cx).read(cx).removal(path).cloned()
}

/// Records `mask` for the image at `path`, as [`Masks::set`] decides, at Settings' Object Removal default where the
/// image had no mask, and on a change emits [`Remasked`] and then notifies.
pub fn set(path: &Path, mask: Mask, cx: &mut App) {
    let Some(default) = resolved(&settings::get(cx).models, Family::ObjectRemoval) else {
        tracing::error!("the catalogue publishes no Object Removal model; no mask recorded");
        return;
    };
    let files = files::files(cx);
    masks(cx).update(cx, |masks, cx| {
        if masks.set(files.read(cx), path, mask, default) {
            cx.emit(Remasked(path.to_path_buf()));
            cx.notify();
        }
    });
}

/// Switches the removal of the image at `path` to `model`, as [`Masks::set_model`] decides, and on a change emits
/// [`Remasked`] and then notifies, so the run re-runs the image and face detection looks at the new removed pixels.
/// Settings' default is neither read nor written.
pub fn set_model(path: &Path, model: ModelChoice, cx: &mut App) {
    masks(cx).update(cx, |masks, cx| {
        if masks.set_model(path, model) {
            cx.emit(Remasked(path.to_path_buf()));
            cx.notify();
        }
    });
}

/// Discards the mask of the image at `path`, and if it had one emits [`Remasked`] and notifies. Answers whether it had
/// one.
pub fn remove(path: &Path, cx: &mut App) -> bool {
    masks(cx).update(cx, |masks, cx| {
        let removed = masks.remove(path);
        if removed {
            cx.emit(Remasked(path.to_path_buf()));
            cx.notify();
        }
        removed
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;
    use image::Luma;
    use opai::Mask;

    use super::*;
    use crate::images::{test_admit, test_record};

    const A: &str = "/photos/a.jpg";
    const B: &str = "/photos/b.jpg";

    /// A 100×100 mask with its first `rows` rows covered.
    fn rows(rows: u32) -> Mask {
        let mut mask = Mask::new(100, 100);
        for y in 0..rows {
            for x in 0..100 {
                mask.coverage_mut().put_pixel(x, y, Luma([255]));
            }
        }
        mask
    }

    #[test]
    fn the_line_is_a_whole_percentage_or_less_than_one() {
        assert_eq!(coverage_line("Dubai", 0.25, "HD"), "Dubai, 25% removed, HD");
        assert_eq!(coverage_line("Dubai", 0.996, "HD"), "Dubai, 100% removed, HD");
        assert_eq!(coverage_line("Dubai", 0.0149, "SD"), "Dubai, 1% removed, SD");
        assert_eq!(coverage_line("Dubai", 0.0049, "SD"), "Dubai, < 1% removed, SD");
    }

    /// Dubai at the catalogue's `index`th option: 0 is HD (FP32), 1 is SD (FP16).
    fn dubai(index: usize) -> ModelChoice {
        model_options(Family::ObjectRemoval)[index].choice
    }

    /// `files` with A and B open.
    fn open_files() -> Files {
        let mut files = Files::default();
        files.admit(vec![test_record(A, 100, 100), test_record(B, 100, 100)]);
        files
    }

    #[test]
    fn the_first_mask_takes_the_default_and_a_later_one_keeps_it() {
        let files = open_files();
        let mut masks = Masks::default();

        assert!(masks.set(&files, Path::new(A), rows(25), dubai(0)));
        assert_eq!(masks.get(Path::new(A)).unwrap().model, dubai(0));

        // The default changes; the edited mask keeps the model the image first got.
        assert!(masks.set(&files, Path::new(A), rows(40), dubai(1)));
        let kept = masks.get(Path::new(A)).unwrap();
        assert_eq!(kept.model, dubai(0));
        assert_eq!(kept.removal.precision(), dubai(0).precision);
        assert_eq!(kept.removal.family(), Family::ObjectRemoval);
    }

    #[test]
    fn removing_then_setting_takes_the_new_default() {
        let files = open_files();
        let mut masks = Masks::default();
        masks.set(&files, Path::new(A), rows(25), dubai(0));

        assert!(masks.remove(Path::new(A)));
        assert!(masks.set(&files, Path::new(A), rows(25), dubai(1)));

        assert_eq!(masks.get(Path::new(A)).unwrap().model, dubai(1));
        assert_eq!(masks.get(Path::new(A)).unwrap().removal.precision(), dubai(1).precision);
    }

    #[test]
    fn an_identical_mask_is_no_change_and_a_different_one_is() {
        let files = open_files();
        let mut masks = Masks::default();
        assert!(masks.set(&files, Path::new(A), rows(25), dubai(0)));
        let first = masks.removal(Path::new(A)).cloned();

        assert!(!masks.set(&files, Path::new(A), rows(25), dubai(0)), "the same mask was a change");
        // Coverage below half is not part of the removal, so it is no change either.
        let mut faint = rows(25);
        faint.coverage_mut().put_pixel(0, 80, Luma([100]));
        assert!(!masks.set(&files, Path::new(A), faint, dubai(0)), "a sub-half pixel was a change");
        assert_eq!(masks.removal(Path::new(A)).cloned(), first);

        assert!(masks.set(&files, Path::new(A), rows(26), dubai(0)), "another row covered was no change");
        assert_ne!(masks.removal(Path::new(A)).cloned(), first);
    }

    #[test]
    fn the_line_names_the_kept_model_from_the_catalogue() {
        let files = open_files();
        let mut masks = Masks::default();
        masks.set(&files, Path::new(A), rows(25), dubai(1));

        let kept = masks.get(Path::new(A)).unwrap();
        assert_eq!(kept.model_name, "Dubai");
        assert_eq!(kept.line(), "Dubai, 25% removed, SD");
    }

    #[test]
    fn switching_the_model_rebuilds_the_removal_and_keeps_the_mask() {
        let files = open_files();
        let mut masks = Masks::default();
        masks.set(&files, Path::new(A), rows(25), dubai(0));
        masks.set(&files, Path::new(B), rows(40), dubai(0));
        let before = masks.get(Path::new(A)).unwrap().clone();
        let abu_dhabi_sd = model_options(Family::ObjectRemoval)[3].choice;
        assert_eq!(abu_dhabi_sd.codename, "abudhabi", "the catalogue's fourth option moved");

        assert!(masks.set_model(Path::new(A), abu_dhabi_sd));

        let after = masks.get(Path::new(A)).unwrap();
        assert_eq!(after.model, abu_dhabi_sd);
        assert_ne!(after.removal, before.removal, "the removal was not rebuilt");
        assert_eq!(after.removal.precision(), abu_dhabi_sd.precision);
        assert_eq!(after.covered, before.covered, "the switch changed the coverage");
        assert!(Arc::ptr_eq(&after.mask, &before.mask), "the switch replaced the mask");
        assert_eq!(after.line(), "Abu Dhabi, 25% removed, SD");
        assert_eq!(masks.get(Path::new(B)).unwrap().model, dubai(0), "another image's removal switched");
    }

    #[test]
    fn switching_to_the_kept_model_or_on_a_path_with_no_mask_is_no_change() {
        let files = open_files();
        let mut masks = Masks::default();
        masks.set(&files, Path::new(A), rows(25), dubai(0));
        let before = masks.removal(Path::new(A)).cloned();

        assert!(!masks.set_model(Path::new(A), dubai(0)), "the kept model was a change");
        assert_eq!(masks.removal(Path::new(A)).cloned(), before);
        assert!(!masks.set_model(Path::new(B), dubai(1)), "a path with no mask was a change");
        assert!(!masks.contains(Path::new(B)), "switching made a mask");
    }

    #[test]
    fn a_mask_set_after_a_switch_keeps_the_switched_model() {
        let files = open_files();
        let mut masks = Masks::default();
        masks.set(&files, Path::new(A), rows(25), dubai(0));
        masks.set_model(Path::new(A), dubai(1));

        // The default passed is Dubai HD; the image's switched model wins.
        assert!(masks.set(&files, Path::new(A), rows(40), dubai(0)));
        let kept = masks.get(Path::new(A)).unwrap();
        assert_eq!(kept.model, dubai(1));
        assert_eq!(kept.removal.precision(), dubai(1).precision);
    }

    /// Times [`Masks::set`] on a 6000×4000 mask with three objects, the design's 16 ms budget for doing it on the UI
    /// thread. Release only: `cargo test --release -p gui -- --ignored masks_set_timing --nocapture`.
    #[test]
    #[ignore = "a timing, meaningful in release only"]
    fn masks_set_timing() {
        let mut files = Files::default();
        files.admit(vec![test_record(A, 6000, 4000)]);
        let mut mask = Mask::new(6000, 4000);
        for (left, top, size) in [(500, 400, 900), (2500, 1500, 1200), (4300, 2600, 1000)] {
            for y in top..top + size {
                for x in left..left + size {
                    mask.coverage_mut().put_pixel(x, y, Luma([255]));
                }
            }
        }
        let mut times = Vec::new();
        for attempt in 0..5 {
            let mut masks = Masks::default();
            let mask = mask.clone();
            let started = std::time::Instant::now();
            assert!(masks.set(&files, Path::new(A), mask, dubai(attempt % 2)));
            times.push(started.elapsed());
        }
        times.sort();
        println!("Masks::set on 6000×4000, three objects: median {:?}, all {times:?}", times[2]);
    }

    fn admitted(cx: &mut TestAppContext) -> &mut gpui_kit::VisualTestContext {
        let (_, cx) = crate::app::test_frame(cx);
        test_admit(vec![test_record(A, 100, 100), test_record(B, 100, 100)], cx);
        cx
    }

    #[gpui::test]
    fn a_mask_is_forgotten_when_its_image_closes(cx: &mut TestAppContext) {
        let cx = admitted(cx);
        cx.update(|_, cx| {
            set(Path::new(A), rows(10), cx);
            set(Path::new(B), rows(20), cx);
        });
        assert!(cx.update(|_, cx| contains(Path::new(A), cx)));

        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.close(Path::new(A));
                cx.notify();
            })
        });
        cx.run_until_parked();

        assert!(!cx.update(|_, cx| contains(Path::new(A), cx)), "a closed image kept its mask");
        assert!(cx.update(|_, cx| contains(Path::new(B), cx)), "closing one image took another's mask");
    }

    #[gpui::test]
    fn an_empty_mask_records_none_and_a_closed_path_is_refused(cx: &mut TestAppContext) {
        let cx = admitted(cx);
        cx.update(|_, cx| set(Path::new(A), Mask::new(100, 100), cx));
        assert!(!cx.update(|_, cx| contains(Path::new(A), cx)));
        cx.update(|_, cx| set(Path::new("/photos/never-opened.jpg"), rows(5), cx));
        assert!(!cx.update(|_, cx| contains(Path::new("/photos/never-opened.jpg"), cx)));
    }

    #[gpui::test]
    fn setting_a_mask_wakes_the_run_and_not_autopilot(cx: &mut TestAppContext) {
        let cx = admitted(cx);
        let (run_woken, autopilot_woken) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let _held = cx.update(|_, cx| {
            let run = crate::enhancements::run::run(cx);
            let autopilot = crate::autopilot::autopilot(cx);
            let (first, second) = (run_woken.clone(), autopilot_woken.clone());
            (
                cx.observe(&run, move |_, _| first.set(first.get() + 1)),
                cx.observe(&autopilot, move |_, _| second.set(second.get() + 1)),
            )
        });

        cx.update(|_, cx| set(Path::new(A), rows(30), cx));
        cx.run_until_parked();
        cx.update(|_, cx| remove(Path::new(A), cx));
        cx.run_until_parked();

        assert!(run_woken.get() > 0, "a mask change did not wake the run");
        assert_eq!(autopilot_woken.get(), 0, "a mask change woke Autopilot");
    }

    #[gpui::test]
    fn a_switch_emits_remasked_once_and_leaves_settings_alone(cx: &mut TestAppContext) {
        let cx = admitted(cx);
        cx.update(|_, cx| set(Path::new(A), rows(30), cx));
        cx.run_until_parked();
        let settings_before = cx.update(|_, cx| settings::get(cx).models.get(Family::ObjectRemoval));
        let remasked = Rc::new(Cell::new(0));
        let _held = cx.update(|_, cx| {
            let remasked = remasked.clone();
            cx.subscribe(&masks(cx), move |_, event: &Remasked, _| {
                assert_eq!(event.0, Path::new(A));
                remasked.set(remasked.get() + 1);
            })
        });

        cx.update(|_, cx| set_model(Path::new(A), dubai(1), cx));
        cx.update(|_, cx| set_model(Path::new(A), dubai(1), cx));
        cx.run_until_parked();

        assert_eq!(remasked.get(), 1, "a switch and a repeat did not emit exactly once");
        assert_eq!(cx.update(|_, cx| get(Path::new(A), cx)).unwrap().model, dubai(1));
        let settings_after = cx.update(|_, cx| settings::get(cx).models.get(Family::ObjectRemoval));
        assert_eq!(settings_after, settings_before, "a switch wrote Settings' default");
    }
}
