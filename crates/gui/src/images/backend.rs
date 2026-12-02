//! Where the window's images come from and how their pixels are made: the one seam between the views and the platform.
//!
//! The views ask a [`Backend`] to pick files, describe them and render a photograph at a bound. The application installs
//! [`Native`]: `rfd`'s picker, and describing and rendering on the tokio runtime this front end owns. GPUI tests install
//! a scripted one, since a test can neither click a system panel nor wait on threads GPUI's test executor does not see.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, Weak};

use gpui_kit::{App, Global, RenderImage, SharedString, Task};

use super::ImageRecord;
use super::decoded::Decoded;
use super::pixels::{reduce, render_image};
use super::record::describe_all;
use super::renditions::{Claim, Rendition, Renditions};
use crate::runtime;

/// Everything the views need from outside the window.
pub trait Backend: 'static {
    /// Asks the user for image files with the platform's picker, titled `title`, filtered to every format the decoder
    /// opens under the name `filter`. A dismissal and a picker that failed to open are both an empty answer.
    fn pick(&self, title: SharedString, filter: SharedString, cx: &mut App) -> Task<Vec<PathBuf>>;

    /// Describes `paths` off the main thread, ordered by path.
    fn describe(&self, paths: Vec<PathBuf>, cx: &mut App) -> Task<Vec<ImageRecord>>;

    /// The photograph at `path` reduced to `rendition`'s bound, or `None` where it could not be read or decoded. `keep`
    /// says whether a decode made for it is kept for the next request.
    fn render(&self, path: PathBuf, rendition: Rendition, keep: Keep, cx: &mut App) -> Task<Option<Arc<RenderImage>>>;
}

/// Whether a render keeps the photograph it had to decode.
///
/// The decoded cache holds a few entries, sized for the canvas and the miniature sharing one decode. A strip of
/// thumbnails scrolled past would evict that decode many times over, so its reads are *passing*: served from a decode
/// that is already held, and otherwise decoded and let go. Said by the caller rather than inferred from the bound,
/// since the miniature's bound is small too and it must share the canvas's decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Keep the decode: the canvas and the miniature.
    Decoded,
    /// Keep nothing it decoded itself: the drawer's thumbnails.
    Passing,
}

/// The installed [`Backend`].
struct Installed(Rc<dyn Backend>);

impl Global for Installed {}

/// Installs `backend` as the one the views use.
pub fn install(backend: Rc<dyn Backend>, cx: &mut App) {
    cx.set_global(Installed(backend));
}

/// The installed [`Backend`]. Panics if none was installed.
pub fn backend(cx: &App) -> Rc<dyn Backend> {
    cx.global::<Installed>().0.clone()
}

/// The application's backend: the platform's picker, and describing and rendering on the tokio runtime.
#[derive(Default)]
pub struct Native {
    pipeline: Arc<Pipeline>,
}

impl Backend for Native {
    fn pick(&self, title: SharedString, filter: SharedString, cx: &mut App) -> Task<Vec<PathBuf>> {
        let extensions = picker_extensions(&opai::image::input_extensions(), cfg!(target_os = "linux"));
        // No parent window: the panel is a free-standing modal rather than a sheet, as `gui_tauri`'s is.
        let dialog = rfd::AsyncFileDialog::new().set_title(title.as_ref()).add_filter(filter.as_ref(), &extensions);

        // Awaited on GPUI's foreground executor: the panel must be opened on the main thread, which is this one.
        cx.foreground_executor().spawn(async move {
            dialog
                .pick_files()
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        })
    }

    fn describe(&self, paths: Vec<PathBuf>, cx: &mut App) -> Task<Vec<ImageRecord>> {
        let handle = match runtime::handle(cx) {
            Ok(handle) => handle,
            Err(reason) => {
                tracing::error!(%reason, "the chosen files could not be described: there is no async runtime");
                return Task::ready(Vec::new());
            }
        };
        let describing = handle.spawn_blocking(move || describe_all(paths));

        cx.foreground_executor().spawn(async move {
            describing.await.unwrap_or_else(|error| {
                tracing::error!(%error, "the chosen files could not be described");
                Vec::new()
            })
        })
    }

    fn render(&self, path: PathBuf, rendition: Rendition, keep: Keep, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
        let handle = match runtime::handle(cx) {
            Ok(handle) => handle,
            Err(reason) => {
                tracing::error!(%reason, "the photograph could not be drawn: there is no async runtime");
                return Task::ready(None);
            }
        };
        let pipeline = self.pipeline.clone();
        // Alive while the returned task is: a passing render still queued when its task is dropped is not decoded.
        let wanted = Arc::new(());
        let still_wanted = Arc::downgrade(&wanted);
        let rendering = handle.spawn_blocking(move || pipeline.render_blocking(&path, &rendition, keep, &still_wanted));

        cx.spawn(async move |cx| {
            let _wanted = wanted;
            let (image, evicted) = rendering.await.unwrap_or_else(|error| {
                tracing::error!(%error, "the photograph could not be drawn");
                (None, Vec::new())
            });
            // What the cache let go of leaves GPUI's sprite atlas too, so GPU memory follows the cache rather than every
            // image ever drawn. An evicted rendition still on screen is uploaded again on its next paint.
            if !evicted.is_empty() {
                cx.update(|cx| evicted.into_iter().for_each(|image| cx.drop_image(image, None)));
            }
            image
        })
    }
}

/// How many passing decodes run at once. Each is a whole photograph in memory (a 45-megapixel RAW developed to 16 bits
/// is 270 MB) while it is reduced, and a strip lays out about ten thumbnails at a time, so without a bound a page of
/// RAWs is ten full decodes side by side.
const PASSING_DECODES: usize = 2;

/// How often a passing render queued for a slot looks whether it is still wanted.
const RECHECK: std::time::Duration = std::time::Duration::from_millis(50);

/// The decoded cache and the rendition cache, shared with the threads that fill them.
#[derive(Debug)]
struct Pipeline {
    decoded: Decoded,
    renditions: Renditions,
    /// The slots passing decodes take turns in.
    passing: Slots,
}

impl Default for Pipeline {
    fn default() -> Self {
        Self {
            decoded: Decoded::default(),
            renditions: Renditions::default(),
            passing: Slots::new(PASSING_DECODES),
        }
    }
}

/// A counting gate: at most `limit` holders at once, the rest blocked until one leaves.
#[derive(Debug)]
struct Slots {
    taken: Mutex<usize>,
    freed: Condvar,
    limit: usize,
}

/// One taken slot, given back when dropped.
struct Slot<'a>(&'a Slots);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.lock() -= 1;
        self.0.freed.notify_one();
    }
}

impl Slots {
    fn new(limit: usize) -> Self {
        Self { taken: Mutex::new(0), freed: Condvar::new(), limit: limit.max(1) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, usize> {
        self.taken.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes a slot, blocking until one is free, unless `wanted` is gone first: then `None`, without waiting any longer.
    ///
    /// A waiter cannot be woken by its token being dropped, so it looks again every [`RECHECK`]. A render that stopped
    /// being wanted while it queued therefore gives its thread back within that, rather than once a slot comes free.
    fn take_while_wanted(&self, wanted: &Weak<()>) -> Option<Slot<'_>> {
        let mut taken = self.lock();
        loop {
            if wanted.strong_count() == 0 {
                // A slot may have been freed for this waiter: pass the wake-up on to one that still wants it.
                self.freed.notify_one();
                return None;
            }
            if *taken < self.limit {
                *taken += 1;
                return Some(Slot(self));
            }
            taken = self.freed.wait_timeout(taken, RECHECK).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }
}

impl Pipeline {
    /// The rendition of the file at `path`, and what the cache evicted to keep it. Blocking.
    ///
    /// A passing render takes one of [`PASSING_DECODES`] slots for its decode and reduction, and gives it back once the
    /// photograph is let go. One whose `still_wanted` goes while it queues, because the thumbnail that asked scrolled
    /// away, leaves the queue and decodes nothing.
    fn render_blocking(
        &self,
        path: &Path,
        rendition: &Rendition,
        keep: Keep,
        still_wanted: &Weak<()>,
    ) -> (Option<Arc<RenderImage>>, Vec<Arc<RenderImage>>) {
        let job = match self.renditions.claim(rendition) {
            Claim::Ready(image) => return (Some(image), Vec::new()),
            Claim::Produce(job) => job,
        };

        // Declared before the photograph, so it is given back after the photograph is dropped.
        let _slot = match keep {
            Keep::Decoded => None,
            Keep::Passing => match self.passing.take_while_wanted(still_wanted) {
                Some(slot) => Some(slot),
                None => return (None, Vec::new()),
            },
        };

        // A failure is `opai`'s to record, which names the file and the reason. The job drops unsettled, so nothing is
        // kept and the next request tries again.
        let decoded = match keep {
            Keep::Decoded => self.decoded.load_blocking(&rendition.identity, path),
            Keep::Passing => self.decoded.load_passing_blocking(&rendition.identity, path),
        };
        let Ok(picture) = decoded else {
            return (None, Vec::new());
        };

        // The file was rewritten since it was described: these are not the pixels the window was told about, so they
        // are not drawn under that name.
        if picture.identity() != rendition.identity {
            tracing::warn!(path = %path.display(), "the file changed after it was opened; it is not drawn");
            return (None, Vec::new());
        }

        let image = render_image(reduce(picture.pixels(), rendition.bound));
        drop(picture);
        let evicted = job.keep(&image);
        (Some(image), evicted)
    }
}

/// The extensions the picker filters on, spelled so any casing matches when `any_case` is set.
///
/// GTK matches filter globs case-sensitively, so on Linux each letter becomes a bracket class (`dng` → `[dD][nN][gG]`)
/// and a camera's `L1041576.DNG` is offered too. macOS turns extensions into UTTypes and Windows has no bracket
/// classes; both already match any casing, so they get the list unchanged.
pub fn picker_extensions(extensions: &[&str], any_case: bool) -> Vec<String> {
    extensions
        .iter()
        .map(|extension| {
            if !any_case {
                return (*extension).to_string();
            }
            extension
                .chars()
                .map(|c| {
                    let (lower, upper) = (c.to_ascii_lowercase(), c.to_ascii_uppercase());
                    if lower == upper { c.to_string() } else { format!("[{lower}{upper}]") }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod scripted {
    //! A [`Backend`] a GPUI test scripts: what the picker answers, what describing answers, and when each render lands.

    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;

    use gpui_kit::{App, RenderImage, SharedString, Task};
    use image::RgbaImage;

    use super::{Backend, Keep, Rendition};
    use crate::images::ImageRecord;
    use crate::images::pixels::render_image;

    /// Where a pending render's answer goes.
    type Answer = async_channel::Sender<Option<Arc<RenderImage>>>;

    /// The scripted backend. Clone it to keep a handle after installing it.
    #[derive(Clone, Default)]
    pub struct Scripted(Rc<State>);

    #[derive(Default)]
    pub struct State {
        /// What the next pick answers. Empty is a dismissal.
        pub picked: RefCell<Vec<PathBuf>>,
        /// The titles and filter names the picker was opened with.
        pub opened: RefCell<Vec<(SharedString, SharedString)>>,
        /// The record each path describes to. A path with none is described with nothing known.
        pub records: RefCell<HashMap<PathBuf, ImageRecord>>,
        /// Every batch described, in order.
        pub described: RefCell<Vec<Vec<PathBuf>>>,
        /// Renders asked for and not yet answered.
        pub pending: RefCell<Vec<(Rendition, Answer)>>,
        /// Every render asked for, in order, with whether it keeps its decode.
        pub asked: RefCell<Vec<(Rendition, Keep)>>,
    }

    impl Scripted {
        /// Installs a fresh scripted backend and answers a handle to it.
        pub fn install(cx: &mut App) -> Self {
            let scripted = Self::default();
            super::install(Rc::new(scripted.clone()), cx);
            scripted
        }

        /// Makes `records` describable, by their paths.
        pub fn know(&self, records: impl IntoIterator<Item = ImageRecord>) {
            let mut known = self.0.records.borrow_mut();
            for record in records {
                known.insert(record.path.clone(), record);
            }
        }

        /// Makes the next pick answer `paths`.
        pub fn pick_next(&self, paths: impl IntoIterator<Item = impl Into<PathBuf>>) {
            *self.0.picked.borrow_mut() = paths.into_iter().map(Into::into).collect();
        }

        pub fn state(&self) -> &State {
            &self.0
        }

        /// Answers every pending render of `identity` with a `width` x `height` image, or with a failure for `None`.
        pub fn land(&self, identity: &str, size: Option<(u32, u32)>) {
            let mut pending = self.0.pending.borrow_mut();
            pending.retain(|(rendition, answer)| {
                if rendition.identity != identity {
                    return true;
                }
                let image = size.map(|(width, height)| render_image(RgbaImage::new(width, height)));
                let _ = answer.try_send(image);
                false
            });
        }

        /// The identities with a render still pending.
        pub fn waiting(&self) -> Vec<String> {
            self.0.pending.borrow().iter().map(|(rendition, _)| rendition.identity.clone()).collect()
        }
    }

    impl Backend for Scripted {
        fn pick(&self, title: SharedString, filter: SharedString, _: &mut App) -> Task<Vec<PathBuf>> {
            self.0.opened.borrow_mut().push((title, filter));
            Task::ready(std::mem::take(&mut *self.0.picked.borrow_mut()))
        }

        fn describe(&self, paths: Vec<PathBuf>, _: &mut App) -> Task<Vec<ImageRecord>> {
            self.0.described.borrow_mut().push(paths.clone());
            let known = self.0.records.borrow();
            let mut records: Vec<_> = paths
                .into_iter()
                .map(|path| {
                    known.get(&path).cloned().unwrap_or_else(|| ImageRecord {
                        extension: crate::images::record::extension_of(&path),
                        path,
                        identity: None,
                        dimensions: None,
                        size: None,
                    })
                })
                .collect();
            records.sort_by(|left, right| left.path.cmp(&right.path));
            Task::ready(records)
        }

        fn render(&self, _: PathBuf, rendition: Rendition, keep: Keep, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
            let (answer, landed) = async_channel::bounded(1);
            self.0.asked.borrow_mut().push((rendition.clone(), keep));
            self.0.pending.borrow_mut().push((rendition, answer));
            cx.foreground_executor().spawn(async move { landed.recv().await.ok().flatten() })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{Keep, Pipeline, Slots, picker_extensions};
    use crate::images::Rendition;

    #[test]
    fn no_more_than_the_limit_hold_a_slot_at_once() {
        let slots = Slots::new(2);
        let (running, most) = (AtomicUsize::new(0), AtomicUsize::new(0));

        let wanted = Arc::new(());
        let token = Arc::downgrade(&wanted);

        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let _slot = slots.take_while_wanted(&token).expect("still wanted");
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    running.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });

        assert_eq!(most.load(Ordering::SeqCst), 2, "the gate let more through, or never filled");
        assert_eq!(*slots.lock(), 0, "a slot outlived its holder");
    }

    #[test]
    fn a_waiter_no_longer_wanted_gives_up_without_a_slot_coming_free() {
        let slots = Slots::new(1);
        let holder = Arc::new(());
        let _held = slots.take_while_wanted(&Arc::downgrade(&holder)).expect("the gate is empty");

        let wanted = Arc::new(());
        let token = Arc::downgrade(&wanted);
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| slots.take_while_wanted(&token).is_some());
            std::thread::sleep(std::time::Duration::from_millis(20));
            drop(wanted);
            assert!(!waiter.join().expect("the waiter ran"), "a waiter no longer wanted took a slot");
        });
        assert_eq!(*slots.lock(), 1, "the waiter took the held slot");
    }

    #[test]
    fn a_passing_render_no_longer_wanted_decodes_nothing() {
        let dir = crate::images::record::tests::temp_dir();
        let path = crate::images::record::tests::write_image(dir.path(), "a.png", 8, 6, opai::ImageFormat::Png);
        let identity = opai::image::identity_blocking(&path).expect("readable");
        let rendition = Rendition { identity, bound: 384 };
        let pipeline = Pipeline::default();

        let gone = Arc::downgrade(&Arc::new(()));
        assert!(pipeline.render_blocking(&path, &rendition, Keep::Passing, &gone).0.is_none());

        let wanted = Arc::new(());
        let (image, _) = pipeline.render_blocking(&path, &rendition, Keep::Passing, &Arc::downgrade(&wanted));
        assert!(image.is_some(), "a wanted render was skipped");
        assert_eq!(*pipeline.passing.lock(), 0, "the render kept its slot");
    }

    #[test]
    fn the_linux_picker_matches_every_casing_of_an_extension() {
        assert_eq!(picker_extensions(&["jpg", "dng", "3fr"], true), ["[jJ][pP][gG]", "[dD][nN][gG]", "3[fF][rR]"]);
    }

    #[test]
    fn other_pickers_get_the_decoder_s_extensions_unchanged() {
        let extensions = opai::image::input_extensions();

        assert_eq!(picker_extensions(&extensions, false), extensions);
    }

    #[test]
    fn every_bracketed_extension_still_names_its_own_format() {
        let extensions = opai::image::input_extensions();

        for (pattern, extension) in picker_extensions(&extensions, true).iter().zip(&extensions) {
            let unbracketed: String =
                pattern.chars().filter(|c| !matches!(c, '[' | ']') && !c.is_uppercase()).collect();
            assert_eq!(&unbracketed, extension, "{pattern} no longer spells {extension}");
        }
    }

    #[test]
    fn the_picker_offers_camera_raw() {
        assert!(
            picker_extensions(&opai::image::input_extensions(), false)
                .iter()
                .any(|extension| extension == "dng")
        );
    }
}
