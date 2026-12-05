//! What a file becomes when the user names it: `gui_tauri`'s `ImageRecord` and `describe_and_admit`, re-derived.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One image file, described without decoding it: where it is, its identity, dimensions, extension and size.
///
/// Every read can fail on its own, so each fact is `None` where it could not be read rather than a placeholder. The
/// extension comes from the name, not the file, so it survives the file being unreadable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRecord {
    /// Where the file is, as it was handed over.
    pub path: PathBuf,
    /// The XXH3-64 of the whole file: the identity `opai::image::load` gives the decoded picture.
    pub identity: Option<String>,
    /// Width and height in pixels, from the file's header. Both or neither: they come from one probe.
    pub dimensions: Option<(u32, u32)>,
    /// The extension, lowercase and without its dot. Empty where the name has none.
    pub extension: String,
    /// The file's size on disk, in bytes.
    pub size: Option<u64>,
}

impl ImageRecord {
    /// Describes the file at `path` on the calling thread.
    ///
    /// A RAW file is hashed and probed from one read, since both need its whole bytes; anything else is hashed and its
    /// header probed. A failure is not logged here: `opai` records each one, naming the file and the reason.
    pub fn describe(path: &Path) -> Self {
        let (identity, dimensions) = if opai::image::is_raw(path) {
            match opai::image::identify_raw_blocking(path) {
                Ok((identity, info)) => (Some(identity), info.ok().map(|info| (info.width, info.height))),
                Err(_) => (None, None),
            }
        } else {
            (
                opai::image::identity_blocking(path).ok(),
                opai::image::probe_blocking(path).ok().map(|info| (info.width, info.height)),
            )
        };

        Self {
            path: path.to_path_buf(),
            identity,
            dimensions,
            extension: extension_of(path),
            size: std::fs::metadata(path).ok().map(|metadata| metadata.len()),
        }
    }

    /// The file's own name, without its folders: what the navbar shows. Lossy where the name is not UTF-8.
    pub fn name(&self) -> String {
        file_name_lossy(&self.path)
    }

    /// The record of a file whose describe panicked: nothing known about it but its name, so it is listed and drawn as
    /// a file that could not be read, as one whose bytes could not be is.
    fn unreadable(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            identity: None,
            dimensions: None,
            extension: extension_of(path),
            size: None,
        }
    }
}

/// `path`'s last component, or the whole path where it has none, lossily as text.
pub fn file_name_lossy(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// `path`'s extension, lowercase and without its dot, or empty.
pub fn extension_of(path: &Path) -> String {
    path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Describes every path, on as many threads as there are CPUs (never more than files), and orders the records by path.
/// Blocking.
///
/// A worker per CPU pulling from one queue rather than a thread per file, as `gui_tauri` learned: each describe holds a
/// file open, and a thread per file ran past macOS's 256-descriptor default on a large folder. Ordered by path rather
/// than by completion, so the same selection lists the same way twice.
///
/// Each worker runs inside the span current where this is called, the `open_images` or `describe_images` action's, so
/// the library's work for every file is beneath it: a span does not follow work onto another thread by itself.
pub fn describe_all(paths: Vec<PathBuf>) -> Vec<ImageRecord> {
    let workers = workers(paths.len());
    let queue = Mutex::new(paths.into_iter());
    let span = tracing::Span::current();
    let dispatch = tracing::dispatcher::get_default(Clone::clone);

    let mut records: Vec<ImageRecord> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let _dispatch = tracing::dispatcher::set_default(&dispatch);
                    let _entered = span.enter();
                    let mut done = Vec::new();
                    loop {
                        // Its own statement, so the guard drops before the describe rather than living through it.
                        let next = queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner).next();
                        let Some(path) = next else { break done };
                        // Caught per file: a decoder panicking on one malformed header would otherwise take every
                        // record this worker had already finished down with it.
                        let record = std::panic::catch_unwind(|| ImageRecord::describe(&path)).unwrap_or_else(|_| {
                            tracing::error!(path = %path.display(), "describing the file panicked");
                            ImageRecord::unreadable(&path)
                        });
                        done.push(record);
                    }
                })
            })
            .collect();

        handles.into_iter().flat_map(|handle| handle.join().unwrap_or_default()).collect()
    });

    records.sort_by(|left, right| left.path.cmp(&right.path));
    records
}

/// How many threads describe a selection of `files`: one per CPU, never more than there are files, never none.
fn workers(files: usize) -> usize {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    cpus.min(files).max(1)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};

    use image::{DynamicImage, RgbImage};
    use rust_sak::fs::TempDir;

    use super::{ImageRecord, describe_all, workers};

    /// A fresh temporary directory, removed when dropped.
    pub fn temp_dir() -> TempDir {
        rust_sak::fs::mk_temp_dir("opai-gui-test").expect("a temporary directory")
    }

    /// Writes a `width` x `height` image to `dir/name` in `format`.
    pub fn write_image(dir: &Path, name: &str, width: u32, height: u32, format: opai::ImageFormat) -> PathBuf {
        let path = dir.join(name);
        let pixels =
            DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 7])));
        opai::image::save_blocking(&pixels, &path, format, None).expect("the fixture is writable");
        path
    }

    #[test]
    fn a_sound_jpeg_is_described_in_full() {
        let dir = temp_dir();
        let path = write_image(dir.path(), "holiday.JPG", 64, 48, opai::ImageFormat::Jpeg);

        let record = ImageRecord::describe(&path);

        assert_eq!(record.path, path);
        assert_eq!(record.dimensions, Some((64, 48)));
        assert_eq!(record.extension, "jpg", "the extension is lowercased and without its dot");
        assert_eq!(record.size, Some(std::fs::metadata(&path).unwrap().len()));
        assert!(record.identity.is_some());
    }

    #[test]
    fn the_identity_is_the_one_the_loaded_image_carries() {
        let dir = temp_dir();
        let path = write_image(dir.path(), "holiday.png", 32, 24, opai::ImageFormat::Png);

        let described = ImageRecord::describe(&path);
        let loaded = opai::image::load_blocking(&path).expect("decodable");

        assert_eq!(described.identity.as_deref(), Some(loaded.identity()));
    }

    #[test]
    fn an_unreadable_header_loses_the_dimensions_and_nothing_else() {
        let dir = temp_dir();
        let path = dir.path().join("truncated.png");
        std::fs::write(&path, b"\x89PNG\r\n\x1a\n and then nothing").unwrap();

        let record = ImageRecord::describe(&path);

        assert_eq!(record.dimensions, None);
        assert!(record.identity.is_some(), "readable bytes have an identity whatever the header says");
        assert!(record.size.is_some());
        assert_eq!(record.extension, "png");
    }

    #[test]
    fn a_missing_file_keeps_only_what_its_name_says() {
        let dir = temp_dir();
        let path = dir.path().join("never-written.jpg");

        let record = ImageRecord::describe(&path);

        assert_eq!((&record.identity, record.dimensions, record.size), (&None, None, None));
        assert_eq!(record.extension, "jpg");
        assert_eq!(record.name(), "never-written.jpg");
    }

    #[test]
    fn a_batch_is_ordered_by_path_whatever_order_it_arrives_in() {
        let dir = temp_dir();
        let paths: Vec<_> = (0..workers(usize::MAX) * 2 + 1)
            .map(|index| {
                write_image(dir.path(), &format!("{index:03}.png"), 8 + index as u32, 8, opai::ImageFormat::Png)
            })
            .collect();

        let forwards = describe_all(paths.clone());
        let backwards = describe_all(paths.iter().rev().cloned().collect());

        assert_eq!(forwards.iter().map(|record| record.path.clone()).collect::<Vec<_>>(), paths);
        assert_eq!(forwards, backwards, "the same selection listed two ways");
        assert!(forwards.iter().all(|record| record.identity.is_some()), "a file was left undescribed");
    }

    #[test]
    fn every_files_work_is_beneath_the_action_that_described_it() {
        use crate::command::{self, Command, Ended, Outcome};

        struct Described(Vec<ImageRecord>);
        impl Outcome for Described {
            fn ended(&self) -> Ended {
                Ended::Finished
            }
        }

        let dir = temp_dir();
        let paths: Vec<_> = (0..4)
            .map(|index| write_image(dir.path(), &format!("{index}.png"), 8, 8, opai::ImageFormat::Png))
            .collect();
        let recording = crate::test_log::Recording::start();
        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("a runtime");

        let described = runtime
            .block_on(command::spawn_blocking(Command::OpenImages, runtime.handle(), move || {
                Described(describe_all(paths))
            }))
            .expect("the describe ran");
        assert_eq!(described.0.len(), 4);

        let seen = recording.recorded();
        let action = seen.spans.iter().find(|span| span.name == "open_images").expect("the action's span");
        let units: Vec<_> = seen.spans.iter().filter(|span| span.target == "opai::unit").collect();
        assert!(!units.is_empty(), "the library opened no span");
        for unit in units {
            let mut parent = unit.parent;
            while let Some(id) = parent.filter(|id| *id != action.id) {
                parent = seen.spans.iter().find(|span| span.id == id).and_then(|span| span.parent);
            }
            assert_eq!(parent, Some(action.id), "`{}` is not beneath the action", unit.name);
        }
    }

    #[test]
    fn a_batch_is_described_by_a_worker_per_cpu_at_most() {
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);

        assert_eq!(workers(0), 1);
        assert_eq!(workers(1), 1);
        assert_eq!(workers(cpus * 50), cpus);
    }
}
