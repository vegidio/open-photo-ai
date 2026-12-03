//! The reductions already made, so one request is decoded and reduced once.
//!
//! `gui_tauri`'s `renditions.rs` reasoning, holding decoded pixels rather than encoded bytes: GPUI draws a
//! `RenderImage` directly, so there is nothing to encode. `rust-sak`'s `memo` was considered and does not fit: it
//! serialises values and keys them by time to live, so every hit would copy megabytes back out, and it has no byte
//! budget.

use std::sync::Arc;

use gpui_kit::RenderImage;

use super::budgeted::{self, BUDGET, Budgeted, Limits};
use super::crop::Crop;
use super::pixels::weight;

/// What a rendition is: the photograph `identity` names, framed as `crop` describes, reduced so its longest edge is at
/// most `bound` pixels.
///
/// The identity covers every byte of the file, and the framing and the bound are carried in the request, so a key can
/// never come to mean different pixels and there is no invalidation to reason about. `identity` is always the *file's*
/// (or an in-memory result's own): a framed rendition is the same identity under a crop, which is what lets
/// [`Renditions::forget`] let go of every framing of a photograph at once.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Rendition {
    pub identity: String,
    pub bound: u32,
    /// The framing drawn, or `None` for the photograph as it is: the drawer's strip and an enhanced result, which is
    /// already the framed photograph's.
    pub crop: Option<Crop>,
}

/// What fraction of the budget one rendition may take. Without a cap, one rendition of a huge scan could evict every
/// thumbnail to make room for itself and then be evicted by the next.
const LARGEST_SHARE: usize = 4;

/// The most bytes one rendition of the window's cache may weigh: 128 MiB, a quarter of [`BUDGET`]. The canvas never asks
/// for a rendition past it ([`ladder_bound`](super::pixels::ladder_bound)), since one past it is neither kept nor
/// answered.
pub const SHARE: usize = BUDGET / LARGEST_SHARE;

/// The renditions made so far, within [`BUDGET`] (a canvas rendition on a 5K display is about 45 MB, a slice 2
/// thumbnail well under 1 MB), least recently used evicted first once it is exceeded. Failures are not kept, since a
/// file on an ejected drive may come back.
///
/// One request is made once even when several arrive together: the first to [`claim`](Self::claim) it produces it,
/// and the rest wait and take what it produced.
///
/// One rendition over its share of the budget is not kept, and nothing is answered for it: the caller releases what is
/// answered from the sprite atlas at once, before the view has even painted the image, so answering it would release
/// nothing. Its atlas entry lives as long as the window, as every entry did before eviction existed. A rendition only
/// passes its share (128 MiB, about 5800 pixels square) when a pane is over 4096 device pixels on its longest edge,
/// which takes an 8K-class display, so the bound rounds up to 8192, and the photograph is larger than that share as
/// well. That is rare enough to accept rather than track per view.
#[derive(Debug)]
pub struct Renditions {
    cache: Budgeted<Rendition, Arc<RenderImage>>,
}

impl Default for Renditions {
    fn default() -> Self {
        Self::with_budget(BUDGET)
    }
}

/// What [`Renditions::claim`] found: already made, or the job of making it. Settle the job with
/// [`Producing::keep`](budgeted::Producing::keep), which answers the renditions evicted to make room, for the caller to
/// release from GPUI's sprite atlas; dropping it unsettled releases it with nothing kept, so a waiter claims the job
/// itself rather than inheriting a failure.
pub type Claim<'a> = budgeted::Claim<'a, Rendition, Arc<RenderImage>>;

impl Renditions {
    /// A cache of `budget` bytes.
    fn with_budget(budget: usize) -> Self {
        let weight = |image: &Arc<RenderImage>| weight(image);
        Self { cache: Budgeted::new(Limits { budget, largest: budget / LARGEST_SHARE, entries: None, weight }) }
    }

    /// The rendition if already made, or the job of making it. A caller that finds another thread making it waits for
    /// that thread instead of making it a second time. Blocking.
    pub fn claim(&self, rendition: &Rendition) -> Claim<'_> {
        self.cache.claim(rendition)
    }

    /// Removes every rendition of the photograph `identity` names, at every bound, leaving every other photograph's.
    /// Answers what was removed, for the caller to release from GPUI's sprite atlas.
    pub fn forget(&self, identity: &str) -> Vec<Arc<RenderImage>> {
        self.cache.forget(|rendition| rendition.identity == identity)
    }

    /// What is kept, for the tests.
    #[cfg(test)]
    fn kept(&self) -> std::collections::HashSet<Rendition> {
        self.cache.held_by_recency().into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use image::RgbaImage;

    use super::{Claim, Rendition, Renditions};
    use crate::images::pixels::render_image;

    fn rendition(identity: &str, bound: u32) -> Rendition {
        Rendition { identity: identity.into(), bound, crop: None }
    }

    /// Makes `rendition` through the cache as a `side` x `side` image, counting how many times it was made.
    fn make(renditions: &Renditions, rendition: &Rendition, side: u32, made: &AtomicUsize) -> Vec<usize> {
        match renditions.claim(rendition) {
            Claim::Ready(_) => Vec::new(),
            Claim::Produce(job) => {
                made.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(50));
                job.keep(&render_image(RgbaImage::new(side, side))).iter().map(|image| image.id.0).collect()
            }
        }
    }

    #[test]
    fn two_concurrent_requests_make_the_rendition_once() {
        let renditions = Renditions::default();
        let made = AtomicUsize::new(0);
        let both = Barrier::new(2);
        let key = rendition("a", 100);

        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    both.wait();
                    make(&renditions, &key, 10, &made);
                });
            }
        });

        assert_eq!(made.load(Ordering::SeqCst), 1, "the second request made it again");
        assert!(matches!(renditions.claim(&key), Claim::Ready(_)));
    }

    #[test]
    fn a_failed_production_is_not_kept_and_the_next_request_makes_it() {
        let renditions = Renditions::default();
        let key = rendition("a", 100);

        match renditions.claim(&key) {
            Claim::Produce(job) => drop(job),
            Claim::Ready(_) => panic!("nothing was made yet"),
        }

        assert!(
            matches!(renditions.claim(&key), Claim::Produce(_)),
            "a failure was kept, or the claim was not freed"
        );
    }

    #[test]
    fn the_budget_evicts_the_least_recently_used_and_reports_it() {
        // Each 10x10 rendition is 400 bytes: four fit in 1600, and 400 is exactly the largest share it keeps.
        let renditions = Renditions::with_budget(1600);
        let made = AtomicUsize::new(0);
        make(&renditions, &rendition("a", 1), 10, &made);
        make(&renditions, &rendition("b", 1), 10, &made);
        make(&renditions, &rendition("c", 1), 10, &made);
        make(&renditions, &rendition("d", 1), 10, &made);
        // Touch `a`, so `b` is the least recently used.
        assert!(matches!(renditions.claim(&rendition("a", 1)), Claim::Ready(_)));

        let evicted = make(&renditions, &rendition("e", 1), 10, &made);

        assert_eq!(evicted.len(), 1, "one rendition had to go");
        let kept = renditions.kept();
        assert!(!kept.contains(&rendition("b", 1)), "the least recently used was kept");
        assert_eq!(kept, HashSet::from(["a", "c", "d", "e"].map(|identity| rendition(identity, 1))));
    }

    #[test]
    fn a_rendition_over_its_share_of_the_budget_is_not_kept() {
        // A 20x20 rendition is 1600 bytes, over a quarter of 4000.
        let renditions = Renditions::with_budget(4000);
        let made = AtomicUsize::new(0);

        make(&renditions, &rendition("small", 1), 10, &made);
        make(&renditions, &rendition("huge", 1), 20, &made);

        assert_eq!(renditions.kept(), HashSet::from([rendition("small", 1)]));
    }

    #[test]
    fn forgetting_a_photograph_removes_every_bound_of_it_and_nothing_else() {
        let renditions = Renditions::default();
        let made = AtomicUsize::new(0);
        for key in [rendition("a", 100), rendition("a", 200), rendition("b", 100)] {
            make(&renditions, &key, 10, &made);
        }

        let removed = renditions.forget("a");

        assert_eq!(removed.len(), 2, "not every bound of the photograph was answered");
        assert_eq!(renditions.kept(), HashSet::from([rendition("b", 100)]));
        assert!(renditions.forget("a").is_empty(), "a second forget found something");
        assert!(
            matches!(renditions.claim(&rendition("a", 100)), Claim::Produce(_)),
            "a forgotten bound is still served"
        );
    }

    #[test]
    fn the_same_photograph_at_two_bounds_is_two_renditions() {
        let renditions = Renditions::default();
        let made = AtomicUsize::new(0);

        make(&renditions, &rendition("a", 100), 10, &made);
        make(&renditions, &rendition("a", 200), 10, &made);

        assert_eq!(made.load(Ordering::SeqCst), 2);
    }
}
