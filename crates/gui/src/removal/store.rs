//! Each open image's mask, kept in memory beside [`Files`] as the framings are, and forgotten when the image closes, by
//! any route. Nothing is persisted.
//!
//! Its own entity, not an entry in [`Enhancements`](crate::enhancements::Enhancements): an enhancement builds an
//! `opai::Operation` and `opai` has no removal family yet. So the run and Autopilot, which observe the enhancements and
//! the framings, never observe this, and a mask changes no output by construction.
//!
//! A mask is held at the unframed photograph's size, in its own pixels, as [`opai::Mask`] is. The share covered is
//! counted once, when it is set, so the row never scans the mask to draw.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, AppContext, Entity, Global, Subscription};
use opai::Mask;
use rust_i18n::t;

use crate::images::{Files, files};

/// The level at and above which a pixel counts as covered, as [`Mask::is_empty`] counts it.
const COVERED: u8 = 128;

/// One image's mask, and the share of the photograph it covers.
#[derive(Debug, Clone)]
pub struct Kept {
    pub mask: Arc<Mask>,
    /// The share of pixels covered, in `[0, 1]`.
    pub covered: f64,
}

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

    /// Records `mask` as the mask of the image at `path`, counting what it covers. An empty mask records none. Refused
    /// where the path is not open in `files`. Answers whether anything changed.
    pub fn set(&mut self, files: &Files, path: &Path, mask: Mask) -> bool {
        if files.record(path).is_none() {
            return false;
        }
        if mask.is_empty() {
            return self.remove(path);
        }
        let covered = covered(&mask);
        self.masks.insert(path.to_path_buf(), Kept { mask: Arc::new(mask), covered });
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

/// The share of `mask`'s pixels that are covered.
pub fn covered(mask: &Mask) -> f64 {
    let raw = mask.coverage().as_raw();
    if raw.is_empty() {
        return 0.0;
    }
    raw.iter().filter(|value| **value >= COVERED).count() as f64 / raw.len() as f64
}

/// The model that will remove what a mask covers, as the row names it. A placeholder: Dubai is not implemented yet,
/// and the change that adds it takes the name from its catalogue entry instead.
pub const REMOVAL_MODEL: &str = "Dubai";

/// The row's line for a mask covering `covered` of the photograph: the model, then a whole percentage, or "< 1%"
/// where that rounds to nothing.
pub fn coverage_line(covered: f64) -> String {
    match (covered * 100.0).round() as u32 {
        0 => t!("removal.coversLittle", model = REMOVAL_MODEL).to_string(),
        percent => t!("removal.covers", model = REMOVAL_MODEL, percent = percent).to_string(),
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

/// Records `mask` for the image at `path`, as [`Masks::set`] decides, and notifies on a change.
pub fn set(path: &Path, mask: Mask, cx: &mut App) {
    let files = files::files(cx);
    masks(cx).update(cx, |masks, cx| {
        if masks.set(files.read(cx), path, mask) {
            cx.notify();
        }
    });
}

/// Discards the mask of the image at `path`, and notifies if it had one.
pub fn remove(path: &Path, cx: &mut App) {
    masks(cx).update(cx, |masks, cx| {
        if masks.remove(path) {
            cx.notify();
        }
    });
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
    fn covered_counts_the_pixels_at_half_coverage_or_more() {
        let mut mask = rows(25);
        // Under the threshold, so not counted.
        mask.coverage_mut().put_pixel(0, 50, Luma([127]));
        assert!((covered(&mask) - 0.25).abs() < 1e-12);
        assert_eq!(covered(&Mask::new(10, 10)), 0.0);
    }

    #[test]
    fn the_line_is_a_whole_percentage_or_less_than_one() {
        assert_eq!(coverage_line(0.25), "Dubai, 25% removed");
        assert_eq!(coverage_line(0.996), "Dubai, 100% removed");
        assert_eq!(coverage_line(0.0149), "Dubai, 1% removed");
        assert_eq!(coverage_line(0.0049), "Dubai, < 1% removed");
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
    fn setting_a_mask_wakes_neither_the_run_nor_autopilot(cx: &mut TestAppContext) {
        let cx = admitted(cx);
        let woken = Rc::new(Cell::new(0));
        let _held = cx.update(|_, cx| {
            let run = crate::enhancements::run::run(cx);
            let autopilot = crate::autopilot::autopilot(cx);
            let (first, second) = (woken.clone(), woken.clone());
            (
                cx.observe(&run, move |_, _| first.set(first.get() + 1)),
                cx.observe(&autopilot, move |_, _| second.set(second.get() + 1)),
            )
        });

        cx.update(|_, cx| set(Path::new(A), rows(30), cx));
        cx.run_until_parked();
        cx.update(|_, cx| remove(Path::new(A), cx));
        cx.run_until_parked();

        assert_eq!(woken.get(), 0, "a mask change woke the run or Autopilot");
    }
}
