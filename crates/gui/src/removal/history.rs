//! Undo and redo for one opening of the Object Removal dialog, as patches of the tiles each step touched.
//!
//! A step holds, for every 256×256 tile it touched, the tile's bytes before and after. While a stroke runs a tile's
//! *before* is copied the first time the stroke is about to write into it; on release the *after* of every captured
//! tile is copied and the step is pushed. Clear is one step over every tile that held coverage. Undo writes the befores
//! back, redo the afters.
//!
//! Bounded by bytes, not by count ([`BUDGET`]): a full-frame stroke on a 24 MP photograph patches 24 MB twice, and fifty
//! of them held by count would be over 2 GB. The oldest steps go first, and a step larger than the budget on its own is
//! still kept, as the only one. Kit's `UndoHistory` is capped by count and groups by time, so it is not used.

use std::collections::{BTreeMap, VecDeque};

use image::GrayImage;

use super::Region;

/// A tile's edge, in photograph pixels.
pub const TILE: u32 = 256;

/// The most bytes the undo and redo steps may hold together: 256 MiB.
pub const BUDGET: usize = 256 * 1024 * 1024;

/// One tile's bytes, before and after a step.
#[derive(Debug)]
struct Patch {
    before: Vec<u8>,
    after: Vec<u8>,
}

/// One step: the tiles it touched, keyed by tile column and row, and the region they cover.
#[derive(Debug)]
struct Step {
    patches: BTreeMap<(u32, u32), Patch>,
    region: Region,
}

impl Step {
    fn bytes(&self) -> usize {
        self.patches.values().map(|patch| patch.before.len() + patch.after.len()).sum()
    }
}

/// The history of one opening of the dialog.
#[derive(Debug)]
pub struct History {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    /// The befores of the stroke in progress, while one is.
    open: Option<BTreeMap<(u32, u32), Vec<u8>>>,
    /// What `undo` and `redo` hold, in bytes.
    held: usize,
    budget: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::with_budget(BUDGET)
    }
}

impl History {
    /// An empty history holding at most `budget` bytes.
    pub fn with_budget(budget: usize) -> Self {
        Self { undo: VecDeque::new(), redo: Vec::new(), open: None, held: 0, budget }
    }

    /// Whether a stroke is in progress.
    pub fn is_stroking(&self) -> bool {
        self.open.is_some()
    }

    /// Whether there is a step to undo, with no stroke in progress.
    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.is_stroking() && !self.undo.is_empty()
    }

    /// Whether there is a step to redo, with no stroke in progress.
    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.is_stroking() && !self.redo.is_empty()
    }

    /// Starts a stroke. One already in progress is kept.
    pub fn begin(&mut self) {
        self.open.get_or_insert_with(BTreeMap::new);
    }

    /// Before the stroke in progress writes into `region` of `mask`: copies the befores of the tiles in it that the
    /// stroke has not touched yet. Nothing without a stroke in progress.
    pub fn touch(&mut self, mask: &GrayImage, region: Region) {
        let Some(open) = self.open.as_mut() else { return };
        for tile in tiles(region) {
            open.entry(tile).or_insert_with(|| read(mask, tile));
        }
    }

    /// Ends the stroke in progress: copies the afters and pushes it as a step, unless it touched nothing. Answers
    /// whether a step was pushed.
    pub fn end(&mut self, mask: &GrayImage) -> bool {
        let Some(befores) = self.open.take() else { return false };
        let patches: BTreeMap<_, _> = befores
            .into_iter()
            .map(|(tile, before)| (tile, Patch { after: read(mask, tile), before }))
            .filter(|(_, patch)| patch.before != patch.after)
            .collect();
        self.push(patches, mask)
    }

    /// Clears `mask` as one step over every tile that held coverage. Answers the region it cleared, or `None` for a
    /// mask with nothing on it, or while a stroke is in progress.
    pub fn clear(&mut self, mask: &mut GrayImage) -> Option<Region> {
        if self.is_stroking() {
            return None;
        }
        let (columns, rows) = (mask.width().div_ceil(TILE), mask.height().div_ceil(TILE));
        let mut patches = BTreeMap::new();
        for row in 0..rows {
            for column in 0..columns {
                let before = read(mask, (column, row));
                if before.iter().any(|value| *value != 0) {
                    patches.insert((column, row), Patch { after: vec![0; before.len()], before });
                }
            }
        }
        if patches.is_empty() {
            return None;
        }
        let region = covering(&patches, mask);
        let raw: &mut [u8] = mask.as_mut();
        raw.fill(0);
        self.push(patches, mask);
        Some(region)
    }

    /// Undoes the latest step into `mask`. Answers the region it changed, or `None` with nothing to undo or while a
    /// stroke is in progress: a step is never undone half-built.
    pub fn undo(&mut self, mask: &mut GrayImage) -> Option<Region> {
        if self.is_stroking() {
            return None;
        }
        let step = self.undo.pop_back()?;
        for (tile, patch) in &step.patches {
            write(mask, *tile, &patch.before);
        }
        let region = step.region;
        self.redo.push(step);
        Some(region)
    }

    /// Redoes the latest undone step into `mask`. Answers the region it changed, or `None` with nothing to redo or while
    /// a stroke is in progress.
    pub fn redo(&mut self, mask: &mut GrayImage) -> Option<Region> {
        if self.is_stroking() {
            return None;
        }
        let step = self.redo.pop()?;
        for (tile, patch) in &step.patches {
            write(mask, *tile, &patch.after);
        }
        let region = step.region;
        self.undo.push_back(step);
        Some(region)
    }

    /// How many steps can be undone and redone.
    #[cfg(test)]
    fn depth(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    /// Pushes `patches` as a step, which empties the redo steps, then drops the oldest steps over the budget. Answers
    /// whether there was anything to push.
    fn push(&mut self, patches: BTreeMap<(u32, u32), Patch>, mask: &GrayImage) -> bool {
        if patches.is_empty() {
            return false;
        }
        let step = Step { region: covering(&patches, mask), patches };
        self.redo.clear();
        self.held = self.undo.iter().map(Step::bytes).sum::<usize>() + step.bytes();
        self.undo.push_back(step);
        while self.held > self.budget && self.undo.len() > 1 {
            if let Some(oldest) = self.undo.pop_front() {
                self.held -= oldest.bytes();
            }
        }
        true
    }
}

/// The tiles `region` touches, as column and row.
fn tiles(region: Region) -> impl Iterator<Item = (u32, u32)> {
    let columns = region.left / TILE..region.right.div_ceil(TILE);
    let rows = region.top / TILE..region.bottom.div_ceil(TILE);
    rows.flat_map(move |row| columns.clone().map(move |column| (column, row)))
}

/// The pixels of `tile` within a mask of `mask`'s size.
fn tile_region((column, row): (u32, u32), mask: &GrayImage) -> Region {
    Region {
        left: column * TILE,
        top: row * TILE,
        right: ((column + 1) * TILE).min(mask.width()),
        bottom: ((row + 1) * TILE).min(mask.height()),
    }
}

/// The region every patched tile covers.
fn covering(patches: &BTreeMap<(u32, u32), Patch>, mask: &GrayImage) -> Region {
    patches.keys().map(|tile| tile_region(*tile, mask)).reduce(Region::union).unwrap_or_default()
}

/// A copy of `tile`'s bytes, row by row.
fn read(mask: &GrayImage, tile: (u32, u32)) -> Vec<u8> {
    let region = tile_region(tile, mask);
    let width = mask.width() as usize;
    let raw = mask.as_raw();
    let mut bytes = Vec::with_capacity(region.area());
    for y in region.top..region.bottom {
        let start = y as usize * width;
        bytes.extend_from_slice(&raw[start + region.left as usize..start + region.right as usize]);
    }
    bytes
}

/// Writes `bytes`, as [`read`] copied them, back into `tile`.
fn write(mask: &mut GrayImage, tile: (u32, u32), bytes: &[u8]) {
    let region = tile_region(tile, mask);
    let width = mask.width() as usize;
    let span = (region.right - region.left) as usize;
    let raw: &mut [u8] = mask.as_mut();
    for (index, y) in (region.top..region.bottom).enumerate() {
        let start = y as usize * width + region.left as usize;
        raw[start..start + span].copy_from_slice(&bytes[index * span..(index + 1) * span]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::removal::{Mode, brush};

    /// One stroke from `from` to `to`, recorded.
    fn stroke(history: &mut History, mask: &mut GrayImage, from: (f64, f64), to: (f64, f64)) {
        history.begin();
        let region = brush::bounds(from, to, 20.0, mask.dimensions()).expect("on the mask");
        history.touch(mask, region);
        brush::stroke(mask, from, to, 20.0, Mode::Paint);
        history.end(mask);
    }

    #[test]
    fn undo_and_redo_restore_exact_bytes() {
        let mut mask = GrayImage::new(700, 600);
        let mut history = History::default();
        let empty = mask.clone();
        stroke(&mut history, &mut mask, (10.0, 10.0), (650.0, 500.0));
        let one = mask.clone();
        stroke(&mut history, &mut mask, (600.0, 20.0), (40.0, 580.0));
        let two = mask.clone();

        history.undo(&mut mask);
        assert_eq!(mask, one, "undo did not restore the first stroke exactly");
        history.undo(&mut mask);
        assert_eq!(mask, empty);
        assert_eq!(history.undo(&mut mask), None, "undid past the start");
        history.redo(&mut mask);
        history.redo(&mut mask);
        assert_eq!(mask, two, "redo did not restore both strokes exactly");
    }

    #[test]
    fn a_clear_is_one_step() {
        let mut mask = GrayImage::new(600, 600);
        let mut history = History::default();
        stroke(&mut history, &mut mask, (10.0, 10.0), (500.0, 50.0));
        let painted = mask.clone();

        assert!(history.clear(&mut mask).is_some());
        assert!(mask.as_raw().iter().all(|value| *value == 0));
        assert_eq!(history.clear(&mut mask), None, "an empty mask was cleared as a step");

        history.undo(&mut mask);
        assert_eq!(mask, painted, "undo did not bring back what Clear took");
        assert_eq!(history.depth(), (1, 1));
    }

    #[test]
    fn a_new_step_empties_the_redo_steps() {
        let mut mask = GrayImage::new(300, 300);
        let mut history = History::default();
        stroke(&mut history, &mut mask, (10.0, 10.0), (200.0, 10.0));
        stroke(&mut history, &mut mask, (10.0, 200.0), (200.0, 200.0));
        history.undo(&mut mask);
        assert!(history.can_redo());

        stroke(&mut history, &mut mask, (100.0, 100.0), (150.0, 150.0));

        assert!(!history.can_redo(), "a new stroke left the undone one redoable");
        assert_eq!(history.redo(&mut mask), None);
    }

    #[test]
    fn the_budget_drops_the_oldest_steps_first_and_keeps_one_that_is_too_large() {
        let mut mask = GrayImage::new(256, 256);
        // One tile, before and after: 128 KiB a step. Room for two.
        let mut history = History::with_budget(2 * 2 * 256 * 256);
        let mut states = vec![mask.clone()];
        for row in 0..4 {
            let y = 30.0 + f64::from(row) * 50.0;
            stroke(&mut history, &mut mask, (10.0, y), (240.0, y));
            states.push(mask.clone());
        }
        assert_eq!(history.depth(), (2, 0), "the budget kept the wrong number of steps");
        history.undo(&mut mask);
        history.undo(&mut mask);
        assert_eq!(mask, states[2], "the newest steps were not the ones kept");

        let mut tight = History::with_budget(1);
        let mut mask = GrayImage::new(256, 256);
        stroke(&mut tight, &mut mask, (10.0, 10.0), (200.0, 200.0));
        assert_eq!(tight.depth(), (1, 0), "a step over the budget on its own was dropped");
    }

    #[test]
    fn undo_during_a_stroke_is_refused() {
        let mut mask = GrayImage::new(300, 300);
        let mut history = History::default();
        stroke(&mut history, &mut mask, (10.0, 10.0), (200.0, 10.0));

        history.begin();
        let region = brush::bounds((10.0, 100.0), (200.0, 100.0), 20.0, mask.dimensions()).unwrap();
        history.touch(&mask, region);
        brush::stroke(&mut mask, (10.0, 100.0), (200.0, 100.0), 20.0, Mode::Paint);
        let mid_stroke = mask.clone();

        assert_eq!(history.undo(&mut mask), None, "undo ran in the middle of a stroke");
        assert_eq!(mask, mid_stroke);
        history.end(&mask);
        assert!(history.undo(&mut mask).is_some(), "undo after the release did nothing");
    }

    #[test]
    fn a_stroke_that_changed_nothing_is_no_step() {
        let mask = GrayImage::new(300, 300);
        let mut history = History::default();
        history.begin();
        history.touch(&mask, Region { left: 0, top: 0, right: 10, bottom: 10 });
        assert!(!history.end(&mask));
        assert!(!history.can_undo());
    }
}
