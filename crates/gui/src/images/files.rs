//! What the window holds: the images it has open, which one it shows, and which ones are picked.
//!
//! A GPUI entity every region observes.
//! [`Files::close`] and [`Files::close_all`] are the only removers, so the selection never has to survive a file
//! disappearing from under it by any other route.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, Global};

use super::ImageRecord;

/// The window's open images, in the order they were opened, with a current one and a selection.
///
/// Every writer is GPUI-free, so the rules are tested without a window. Regions observe the entity and redraw.
#[derive(Debug, Default)]
pub struct Files {
    records: Vec<ImageRecord>,
    /// Which record the window reports and draws. 0 while nothing is open, which addresses nothing.
    current: usize,
    /// The picked records, by path. By path, not identity: a file whose bytes could not be read has none, and two copies
    /// of one photograph in two folders are two files the user can pick apart.
    picked: HashSet<PathBuf>,
}

impl Files {
    /// Appends what is new in `batch` and makes the first of it current.
    ///
    /// Deduplicated by path against what is open and within the batch, since a drop can carry the same file twice. A
    /// batch that adds nothing leaves everything alone, so opening the same folder twice does not throw the canvas
    /// back to its first photograph. A batch opened into an empty window also picks its first file: a window with one
    /// photograph is then ready to act on it, while files arriving later never revise a selection the user made.
    ///
    /// Answers whether anything changed.
    #[cfg(test)]
    pub fn admit(&mut self, batch: Vec<ImageRecord>) -> bool {
        !self.admit_paths(batch).is_empty()
    }

    /// [`Self::admit`], answering the paths it actually added, in order: what a batch that raced another opening of
    /// the same files really brought in.
    pub fn admit_paths(&mut self, batch: Vec<ImageRecord>) -> Vec<PathBuf> {
        let mut seen: HashSet<PathBuf> = self.records.iter().map(|record| record.path.clone()).collect();
        let added: Vec<ImageRecord> = batch.into_iter().filter(|record| seen.insert(record.path.clone())).collect();

        let Some(first) = added.first() else { return Vec::new() };

        if self.records.is_empty() {
            self.picked = HashSet::from([first.path.clone()]);
        }
        self.current = self.records.len();
        let paths = added.iter().map(|record| record.path.clone()).collect();
        self.records.extend(added);
        paths
    }

    /// `paths` less those already open and those repeated, in the order given: what a batch could add, so a file
    /// opened again is not read and hashed only for [`Self::admit`] to drop it.
    pub fn unopened(&self, paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut seen: HashSet<&Path> = self.records.iter().map(|record| record.path.as_path()).collect();
        let fresh: Vec<bool> = paths.iter().map(|path| seen.insert(path)).collect();
        paths.into_iter().zip(fresh).filter_map(|(path, fresh)| fresh.then_some(path)).collect()
    }

    /// Makes the record at `index` current. Changes nothing else; an index past the end is ignored.
    #[cfg(test)]
    pub fn set_current(&mut self, index: usize) {
        if index < self.records.len() {
            self.current = index;
        }
    }

    /// Makes the open image at `path` current. A path that is not open is ignored.
    ///
    /// What a control drawn for one image asks for: an index captured when the control was drawn names another image
    /// once one before it closes, while the path still names the same.
    pub fn set_current_path(&mut self, path: &Path) {
        if let Some(index) = self.records.iter().position(|record| record.path == path) {
            self.current = index;
        }
    }

    /// Makes the image before the current one current, or the one after it when `forward`, in the order opened: what
    /// Left and Right do on the canvas. Stops at either end rather than wrapping round. Answers whether it moved.
    pub fn step_current(&mut self, forward: bool) -> bool {
        let next = if forward { self.current.checked_add(1) } else { self.current.checked_sub(1) };
        match next.filter(|next| *next < self.records.len()) {
            Some(next) => {
                self.current = next;
                true
            }
            None => false,
        }
    }

    /// Picks an open image that was not picked, or unpicks one that was. A path that is not open is ignored.
    pub fn toggle_picked(&mut self, path: &Path) {
        if !self.records.iter().any(|record| record.path == path) {
            return;
        }
        if !self.picked.remove(path) {
            self.picked.insert(path.to_path_buf());
        }
    }

    /// Picks every open image.
    pub fn pick_all(&mut self) {
        self.picked = self.records.iter().map(|record| record.path.clone()).collect();
    }

    /// Unpicks every open image.
    pub fn unpick_all(&mut self) {
        self.picked.clear();
    }

    /// Closes the image at `path`: removes its record and unpicks it. A path that is not open is ignored.
    ///
    /// The current image lands where [`current_after_closing`] puts it, so closing the current image moves forward to
    /// the photograph that followed it, or back to the new last one when it was last.
    pub fn close(&mut self, path: &Path) {
        let Some(removed) = self.records.iter().position(|record| record.path == path) else { return };

        self.records.remove(removed);
        self.picked.remove(path);
        self.current = current_after_closing(removed, self.current, self.records.len());
    }

    /// Closes every open image: nothing is open, picked or current afterwards.
    pub fn close_all(&mut self) {
        self.records.clear();
        self.picked.clear();
        self.current = 0;
    }

    /// Every open image, in the order opened.
    pub fn records(&self) -> &[ImageRecord] {
        &self.records
    }

    /// The image the window reports and draws, or `None` while nothing is open.
    pub fn current(&self) -> Option<&ImageRecord> {
        self.records.get(self.current)
    }

    /// Whether any image is open.
    pub fn has_images(&self) -> bool {
        !self.records.is_empty()
    }

    /// How many open images are picked.
    pub fn picked_count(&self) -> usize {
        self.picked.len()
    }

    /// Whether the image at `path` is picked.
    pub fn is_picked(&self, path: &Path) -> bool {
        self.picked.contains(path)
    }

    /// The open record at `path`, or `None` where it is not open.
    pub fn record(&self, path: &Path) -> Option<&ImageRecord> {
        self.records.iter().find(|record| record.path == path)
    }

    /// The paths of every open image, for a store to forget what was closed in one pass.
    pub fn open_paths(&self) -> HashSet<&Path> {
        self.records.iter().map(|record| record.path.as_path()).collect()
    }
}

/// Which index is current once the record at `removed` has been closed, `remaining` being the count *after* removal:
///
/// | Case | Current afterwards |
/// |---|---|
/// | nothing remains | 0 |
/// | `removed < current` | `current - 1`, since the records below it shifted down |
/// | the index has outrun the list | `remaining - 1`, since the closed record was the last one |
/// | otherwise | unchanged |
///
/// *Unchanged* is what makes closing the current image move forward: the slot keeps its number and the photograph that
/// followed has slid into it, so closing repeatedly walks through what is open.
pub(crate) fn current_after_closing(removed: usize, current: usize, remaining: usize) -> usize {
    if remaining == 0 {
        0
    } else if removed < current {
        current - 1
    } else if current >= remaining {
        remaining - 1
    } else {
        current
    }
}

/// The window's [`Files`], as a global handle every region reads through.
struct OpenFiles(Entity<Files>);

impl Global for OpenFiles {}

/// Creates the window's [`Files`], empty.
pub fn init(cx: &mut App) {
    let files = cx.new(|_| Files::default());
    cx.set_global(OpenFiles(files));
}

/// The window's [`Files`]. Panics if [`init`] has not run.
pub fn files(cx: &App) -> Entity<Files> {
    cx.global::<OpenFiles>().0.clone()
}

/// The current image's path, while one is open.
pub fn current_path(cx: &App) -> Option<PathBuf> {
    files(cx).read(cx).current().map(|record| record.path.clone())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};

    use super::{Files, ImageRecord, current_after_closing};

    /// A described record for `path`, `width` x `height`, with an identity derived from the path.
    pub fn record(path: &str, width: u32, height: u32) -> ImageRecord {
        ImageRecord {
            path: PathBuf::from(path),
            identity: Some(format!("{:016x}", path.len() * 7919 + width as usize * 31 + height as usize)),
            dimensions: Some((width, height)),
            extension: super::super::record::extension_of(Path::new(path)),
            size: Some(1024),
        }
    }

    fn paths(files: &Files) -> Vec<&str> {
        files.records().iter().map(|record| record.path.to_str().unwrap()).collect()
    }

    fn current(files: &Files) -> Option<&str> {
        files.current().map(|record| record.path.to_str().unwrap())
    }

    #[test]
    fn unopened_leaves_out_what_is_open_and_what_repeats() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3)]);

        let paths = ["/b.jpg", "/a.jpg", "/c.jpg", "/b.jpg"].map(PathBuf::from).to_vec();

        assert_eq!(files.unopened(paths), ["/b.jpg", "/c.jpg"].map(PathBuf::from));
    }

    #[test]
    fn an_empty_window_has_no_current_image_and_nothing_picked() {
        let files = Files::default();

        assert_eq!(current(&files), None);
        assert!(!files.has_images());
        assert_eq!(files.picked_count(), 0);
    }

    #[test]
    fn opening_into_an_empty_window_makes_the_first_current_and_picks_it() {
        let mut files = Files::default();

        assert!(files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]));

        assert_eq!(current(&files), Some("/a.jpg"));
        assert!(files.is_picked(Path::new("/a.jpg")));
        assert_eq!(files.picked_count(), 1);
    }

    #[test]
    fn choosing_by_path_follows_the_image_whatever_closed_before_it() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/c.jpg", 4, 3)]);

        files.set_current_path(Path::new("/c.jpg"));
        assert_eq!(current(&files), Some("/c.jpg"));

        files.set_current_path(Path::new("/gone.jpg"));
        assert_eq!(current(&files), Some("/c.jpg"), "a path not open changed the current image");
    }

    #[test]
    fn stepping_moves_through_the_images_in_order_and_stops_at_either_end() {
        let mut files = Files::default();
        assert!(!files.step_current(true), "an empty window stepped");
        assert!(!files.step_current(false), "an empty window stepped");

        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/c.jpg", 4, 3)]);
        assert!(!files.step_current(false), "stepped back past the first image");
        assert_eq!(current(&files), Some("/a.jpg"));

        assert!(files.step_current(true));
        assert!(files.step_current(true));
        assert_eq!(current(&files), Some("/c.jpg"));
        assert!(!files.step_current(true), "stepped on past the last image");
        assert_eq!(current(&files), Some("/c.jpg"));

        assert!(files.step_current(false));
        assert_eq!(current(&files), Some("/b.jpg"));
    }

    #[test]
    fn a_batch_answers_only_the_paths_it_added() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3)]);

        let added = files.admit_paths(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/b.jpg", 4, 3)]);

        assert_eq!(added, [PathBuf::from("/b.jpg")]);
        assert!(
            files.admit_paths(vec![record("/b.jpg", 4, 3)]).is_empty(),
            "a batch already open added something"
        );
    }

    #[test]
    fn opening_into_a_window_with_images_makes_the_first_new_one_current_and_picks_nothing() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3)]);

        files.admit(vec![record("/b.jpg", 4, 3), record("/c.jpg", 4, 3)]);

        assert_eq!(paths(&files), ["/a.jpg", "/b.jpg", "/c.jpg"]);
        assert_eq!(current(&files), Some("/b.jpg"));
        assert_eq!(files.picked_count(), 1, "files turning up revised the user's selection");
        assert!(files.is_picked(Path::new("/a.jpg")));
    }

    #[test]
    fn a_batch_is_deduplicated_against_what_is_open_and_within_itself() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3)]);

        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/b.jpg", 4, 3)]);

        assert_eq!(paths(&files), ["/a.jpg", "/b.jpg"]);
        assert_eq!(current(&files), Some("/b.jpg"), "the first *new* file is current");
    }

    #[test]
    fn a_batch_of_duplicates_leaves_the_current_image_and_the_selection_alone() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
        files.set_current(1);

        assert!(!files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]));
        assert!(!files.admit(vec![]));

        assert_eq!(current(&files), Some("/b.jpg"));
        assert!(files.is_picked(Path::new("/a.jpg")));
    }

    #[test]
    fn choosing_the_current_image_changes_nothing_else() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);

        files.set_current(1);
        assert_eq!(current(&files), Some("/b.jpg"));
        assert_eq!(paths(&files), ["/a.jpg", "/b.jpg"]);
        assert!(files.is_picked(Path::new("/a.jpg")));

        files.set_current(9);
        assert_eq!(current(&files), Some("/b.jpg"), "an index past the end moved the current image");
    }

    #[test]
    fn the_selection_toggles_picks_all_and_unpicks_all() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/c.jpg", 4, 3)]);

        files.toggle_picked(Path::new("/b.jpg"));
        assert_eq!(files.picked_count(), 2);
        files.toggle_picked(Path::new("/a.jpg"));
        assert!(!files.is_picked(Path::new("/a.jpg")));
        files.toggle_picked(Path::new("/not-open.jpg"));
        assert_eq!(files.picked_count(), 1, "a path that is not open was picked");

        files.pick_all();
        assert_eq!(files.picked_count(), 3);
        files.unpick_all();
        assert_eq!(files.picked_count(), 0);
        assert_eq!(current(&files), Some("/a.jpg"), "the selection moved the current image");
    }

    #[test]
    fn current_after_closing_follows_each_rule() {
        assert_eq!(current_after_closing(0, 0, 0), 0, "nothing remains");
        assert_eq!(current_after_closing(0, 2, 3), 1, "a record below the current one closed");
        assert_eq!(current_after_closing(1, 1, 3), 1, "the current one closed: the next slides into its slot");
        assert_eq!(current_after_closing(3, 3, 3), 2, "the current one closed and it was last");
        assert_eq!(current_after_closing(3, 1, 3), 1, "a record above the current one closed");
    }

    #[test]
    fn closing_the_current_image_moves_to_the_next_or_the_previous_when_last() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/c.jpg", 4, 3)]);
        files.set_current(1);

        files.close(Path::new("/b.jpg"));
        assert_eq!(paths(&files), ["/a.jpg", "/c.jpg"]);
        assert_eq!(current(&files), Some("/c.jpg"));

        files.close(Path::new("/c.jpg"));
        assert_eq!(current(&files), Some("/a.jpg"));

        files.close(Path::new("/a.jpg"));
        assert_eq!(current(&files), None);
        assert!(!files.has_images());
    }

    #[test]
    fn closing_another_image_keeps_the_current_one() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/c.jpg", 4, 3)]);
        files.set_current(1);

        files.close(Path::new("/a.jpg"));
        assert_eq!(current(&files), Some("/b.jpg"), "closing a record before it moved the current image");

        files.close(Path::new("/c.jpg"));
        assert_eq!(current(&files), Some("/b.jpg"), "closing a record after it moved the current image");
    }

    #[test]
    fn closing_a_picked_image_unpicks_only_it() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3), record("/c.jpg", 4, 3)]);
        files.pick_all();

        files.close(Path::new("/b.jpg"));

        assert_eq!(files.picked_count(), 2);
        assert!(files.is_picked(Path::new("/a.jpg")));
        assert!(files.is_picked(Path::new("/c.jpg")));
        assert!(!files.is_picked(Path::new("/b.jpg")));
    }

    #[test]
    fn closing_an_unpicked_image_leaves_the_selection_alone() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);

        files.close(Path::new("/b.jpg"));

        assert_eq!(files.picked_count(), 1);
        assert!(files.is_picked(Path::new("/a.jpg")));
    }

    #[test]
    fn closing_a_path_that_is_not_open_changes_nothing() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
        files.set_current(1);

        files.close(Path::new("/not-open.jpg"));

        assert_eq!(paths(&files), ["/a.jpg", "/b.jpg"]);
        assert_eq!(current(&files), Some("/b.jpg"));
        assert_eq!(files.picked_count(), 1);
    }

    #[test]
    fn closing_all_leaves_nothing_open_picked_or_current() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
        files.set_current(1);
        files.pick_all();

        files.close_all();

        assert!(files.records().is_empty());
        assert_eq!(files.picked_count(), 0);
        assert_eq!(current(&files), None);
        assert!(files.admit(vec![record("/c.jpg", 4, 3)]));
        assert_eq!(current(&files), Some("/c.jpg"), "the index was left pointing past the start");
    }

    #[test]
    fn a_closed_image_can_be_opened_again_and_comes_back_unpicked() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
        files.toggle_picked(Path::new("/b.jpg"));

        files.close(Path::new("/b.jpg"));
        assert_eq!(files.unopened(vec![PathBuf::from("/b.jpg")]), [PathBuf::from("/b.jpg")]);

        files.admit(vec![record("/b.jpg", 4, 3)]);
        assert!(!files.is_picked(Path::new("/b.jpg")));
    }
}
