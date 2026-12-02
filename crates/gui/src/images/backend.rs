//! Where the window's images come from and how their pixels are made: the one seam between the views and the platform.
//!
//! The views ask a [`Backend`] to pick files, describe them and render a photograph at a bound. The application installs
//! [`Native`]: `rfd`'s picker, and describing and rendering on the tokio runtime this front end owns. GPUI tests install
//! a scripted one, since a test can neither click a system panel nor wait on threads GPUI's test executor does not see.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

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

    /// The photograph at `path` reduced to `rendition`'s bound, or `None` where it could not be read or decoded.
    fn render(&self, path: PathBuf, rendition: Rendition, cx: &mut App) -> Task<Option<Arc<RenderImage>>>;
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

    fn render(&self, path: PathBuf, rendition: Rendition, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
        let handle = match runtime::handle(cx) {
            Ok(handle) => handle,
            Err(reason) => {
                tracing::error!(%reason, "the photograph could not be drawn: there is no async runtime");
                return Task::ready(None);
            }
        };
        let pipeline = self.pipeline.clone();
        let rendering = handle.spawn_blocking(move || pipeline.render_blocking(&path, &rendition));

        cx.spawn(async move |cx| {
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

/// The decoded cache and the rendition cache, shared with the threads that fill them.
#[derive(Debug, Default)]
struct Pipeline {
    decoded: Decoded,
    renditions: Renditions,
}

impl Pipeline {
    /// The rendition of the file at `path`, and what the cache evicted to keep it. Blocking.
    fn render_blocking(&self, path: &Path, rendition: &Rendition) -> (Option<Arc<RenderImage>>, Vec<Arc<RenderImage>>) {
        let job = match self.renditions.claim(rendition) {
            Claim::Ready(image) => return (Some(image), Vec::new()),
            Claim::Produce(job) => job,
        };

        // A failure is `opai`'s to record, which names the file and the reason. The job drops unsettled, so nothing is
        // kept and the next request tries again.
        let Ok(picture) = self.decoded.load_blocking(&rendition.identity, path) else {
            return (None, Vec::new());
        };

        // The file was rewritten since it was described: these are not the pixels the window was told about, so they
        // are not drawn under that name.
        if picture.identity() != rendition.identity {
            tracing::warn!(path = %path.display(), "the file changed after it was opened; it is not drawn");
            return (None, Vec::new());
        }

        let image = render_image(reduce(picture.pixels(), rendition.bound));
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

    use super::{Backend, Rendition};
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
        /// Every render asked for, in order.
        pub asked: RefCell<Vec<Rendition>>,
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

        fn render(&self, _: PathBuf, rendition: Rendition, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
            let (answer, landed) = async_channel::bounded(1);
            self.0.asked.borrow_mut().push(rendition.clone());
            self.0.pending.borrow_mut().push((rendition, answer));
            cx.foreground_executor().spawn(async move { landed.recv().await.ok().flatten() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::picker_extensions;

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
