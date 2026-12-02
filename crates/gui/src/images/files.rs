//! What the window holds: the images it has open, which one it shows, and which ones are picked.
//!
//! `gui_tauri`'s `stores/files.ts`, re-derived: the rules are its, the shape is a GPUI entity every region observes.
//! Closing images arrives with the file options menu.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, Global};

use super::ImageRecord;

/// The window's open images, in the order they were opened, with a current one and a selection.
///
/// Every writer is GPUI-free, so the rules are tested without a window. Regions observe the entity and re-render.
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
    pub fn admit(&mut self, batch: Vec<ImageRecord>) -> bool {
        let mut seen: HashSet<PathBuf> = self.records.iter().map(|record| record.path.clone()).collect();
        let added: Vec<ImageRecord> = batch.into_iter().filter(|record| seen.insert(record.path.clone())).collect();

        let Some(first) = added.first() else { return false };

        if self.records.is_empty() {
            self.picked = HashSet::from([first.path.clone()]);
        }
        self.current = self.records.len();
        self.records.extend(added);
        true
    }

    /// `paths` less those already open and those repeated, in the order given: what a batch could add, so a file
    /// opened again is not read and hashed only for [`Self::admit`] to drop it.
    pub fn unopened(&self, paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut seen: HashSet<&Path> = self.records.iter().map(|record| record.path.as_path()).collect();
        let fresh: Vec<bool> = paths.iter().map(|path| seen.insert(path)).collect();
        paths.into_iter().zip(fresh).filter_map(|(path, fresh)| fresh.then_some(path)).collect()
    }

    /// Makes the record at `index` current. Changes nothing else; an index past the end is ignored.
    pub fn set_current(&mut self, index: usize) {
        if index < self.records.len() {
            self.current = index;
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

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};

    use super::{Files, ImageRecord};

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
}
