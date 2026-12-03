//! A view's hold on the photograph it draws: it keeps what it shows until the next photograph can be painted, and then
//! changes in one step.
//!
//! `gui_tauri`'s `useSettledFile`, re-derived for the canvas and the sidebar's miniature. The canvas sizes its plates from
//! what it shows, never from the record that is now current, so the old photograph is never drawn to the new one's shape
//! while the new one is being decoded.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{Context, RenderImage, Task};

use super::crop::Crop;
use super::{ImageRecord, Rendition, backend};
use crate::enhancements::run::Held;

/// What a view follows: a file the window has open, under its framing, or an enhanced result held in memory.
pub enum Source<'a> {
    File(&'a ImageRecord, Option<Crop>),
    Result(&'a Held),
}

/// What a view is drawing: the rendition, its pixels, and the photograph's own dimensions, which all change together.
#[derive(Clone)]
pub struct Shown {
    pub rendition: Rendition,
    pub image: Arc<RenderImage>,
    /// The photograph's dimensions as drawn: its framing's, or its record's header where it has none. What the plate's
    /// shape comes from.
    pub dimensions: (u32, u32),
    /// The open image it is a rendition of, whose [`View`](super::views::View) the canvas draws it at, so a photograph
    /// still shown while the next one decodes keeps its own magnification.
    pub path: PathBuf,
}

/// What a view shows and what it is waiting for.
#[derive(Default)]
pub struct Showing {
    shown: Option<Shown>,
    /// The rendition asked for and not yet landed. A result for anything else is dropped.
    wanted: Option<Rendition>,
    rendering: Option<Task<()>>,
    /// The identity and framing whose last render failed. It is not asked for again while it is still the one
    /// followed: a file that cannot be decoded would otherwise be read and decoded again on every refresh (a pick, a
    /// settings change, a resize). A rewritten file has another identity and is tried afresh.
    failed: Option<(String, Option<Crop>)>,
}

impl Showing {
    /// What is drawn now.
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// Follows `record`, framed as `crop` describes, at `bound`: asks for its rendition and keeps drawing what is shown
    /// until the result lands. The plate takes the framing's dimensions.
    ///
    /// - No record, or one with no identity or no dimensions (its bytes or its header could not be read), clears at
    ///   once: the view is empty, with no stale photograph and no spinner, as `gui_tauri` draws it.
    /// - A record already shown under this framing, at this bound or larger, asks for nothing, and drops anything else
    ///   in flight, so choosing one image and back while the other decodes draws the one chosen last. Another framing
    ///   is another rendition: the old one stays drawn until it lands, as on a change of zoom level.
    /// - A result that is not the one last asked for is dropped. A failed render clears, and is not retried while the
    ///   same photograph is followed.
    ///
    /// `slot` finds this hold inside the view `V`, for the result to land in.
    pub fn follow<V: 'static>(
        &mut self,
        record: Option<&ImageRecord>,
        crop: Option<Crop>,
        bound: u32,
        slot: fn(&mut V) -> &mut Self,
        cx: &mut Context<V>,
    ) {
        self.follow_source(record.map(|record| Source::File(record, crop)), bound, slot, cx);
    }

    /// [`Self::follow`] for an enhanced result held in memory, or for nothing: the same rules, its pixels reduced
    /// through [`Backend::render_picture`](backend::Backend::render_picture). Its plate takes the result's own
    /// dimensions, and its view is the photograph's it was made from.
    pub fn follow_result<V: 'static>(
        &mut self,
        held: Option<&Held>,
        bound: u32,
        slot: fn(&mut V) -> &mut Self,
        cx: &mut Context<V>,
    ) {
        self.follow_source(held.map(Source::Result), bound, slot, cx);
    }

    /// Follows `source` at `bound`, by the rules [`Self::follow`] gives.
    fn follow_source<V: 'static>(
        &mut self,
        source: Option<Source<'_>>,
        bound: u32,
        slot: fn(&mut V) -> &mut Self,
        cx: &mut Context<V>,
    ) {
        // Borrowed until a render is actually asked for: this runs on every pan step and every refresh, and nearly
        // always returns early.
        let target = source.and_then(|source| match source {
            Source::File(record, crop) => {
                let dimensions = crop.map_or(record.dimensions?, |crop| (crop.width(), crop.height()));
                Some((&record.path, record.identity.as_deref()?, dimensions, crop, None))
            }
            Source::Result(held) => {
                Some((&held.path, held.picture.identity(), held.picture.dimensions(), None, Some(&held.picture)))
            }
        });
        let Some((path, identity, dimensions, crop, picture)) = target else {
            if self.shown.is_some() || self.wanted.is_some() {
                *self = Self::default();
                cx.notify();
            }
            return;
        };

        let same = |rendition: &Rendition| rendition.identity == identity && rendition.crop == crop;
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| same(&shown.rendition) && shown.rendition.bound >= bound)
        {
            self.wanted = None;
            self.rendering = None;
            return;
        }
        if self.failed.as_ref().is_some_and(|(failed, framing)| failed == identity && *framing == crop) {
            return;
        }
        if self.wanted.as_ref().is_some_and(|wanted| same(wanted) && wanted.bound == bound) {
            return;
        }

        let rendition = Rendition { identity: identity.to_string(), bound, crop };
        let path = path.clone();

        self.wanted = Some(rendition.clone());
        let backend = backend::backend(cx);
        let rendering = match picture {
            Some(picture) => backend.render_picture(picture.clone(), rendition.clone(), cx),
            // The canvas and the miniature follow the same photograph, and share one decode of it.
            None => backend.render(path.clone(), rendition.clone(), backend::Keep::Decoded, cx),
        };
        self.rendering = Some(cx.spawn(async move |view, cx| {
            let image = rendering.await;
            let _ = view.update(cx, |view, cx| {
                let this = slot(view);
                if this.wanted.as_ref() != Some(&rendition) {
                    return;
                }
                this.wanted = None;
                match image {
                    Some(image) => {
                        this.failed = None;
                        this.shown = Some(Shown { rendition, image, dimensions, path });
                    }
                    None => {
                        this.failed = Some((rendition.identity, rendition.crop));
                        this.shown = None;
                    }
                }
                cx.notify();
            });
        }));
    }
}

/// The largest size `image` can be drawn at inside `container`, at its own ratio. Enlarged to fill it when `enlarge`,
/// as the canvas's plates are; never past its own size otherwise, as the miniature's `max-h-36 max-w-full` is. Zero for
/// an empty container or image.
pub fn fit_inside(container: (f32, f32), image: (u32, u32), enlarge: bool) -> (f32, f32) {
    let (width, height) = (image.0 as f32, image.1 as f32);
    if container.0 <= 0.0 || container.1 <= 0.0 || width <= 0.0 || height <= 0.0 {
        return (0.0, 0.0);
    }

    let scale = (container.0 / width).min(container.1 / height);
    let scale = if enlarge { scale } else { scale.min(1.0) };
    (width * scale, height * scale)
}

#[cfg(test)]
mod tests {
    use super::fit_inside;

    /// `fit_inside`, to a thousandth of a pixel.
    fn fit(container: (f32, f32), image: (u32, u32), enlarge: bool) -> (f32, f32) {
        let (width, height) = fit_inside(container, image, enlarge);
        ((width * 1000.0).round() / 1000.0, (height * 1000.0).round() / 1000.0)
    }

    #[test]
    fn a_wide_photograph_fills_the_width_and_a_tall_one_the_height() {
        assert_eq!(fit((400.0, 300.0), (3000, 1000), true), (400.0, 133.333));
        assert_eq!(fit((400.0, 300.0), (1000, 3000), true), (100.0, 300.0));
    }

    #[test]
    fn a_small_photograph_is_enlarged_only_when_asked() {
        assert_eq!(fit_inside((400.0, 300.0), (40, 30), true), (400.0, 300.0));
        assert_eq!(fit_inside((400.0, 300.0), (40, 30), false), (40.0, 30.0));
    }

    #[test]
    fn nothing_to_fit_is_nothing_drawn() {
        assert_eq!(fit_inside((0.0, 300.0), (40, 30), true), (0.0, 0.0));
        assert_eq!(fit_inside((400.0, 300.0), (0, 30), true), (0.0, 0.0));
    }
}
