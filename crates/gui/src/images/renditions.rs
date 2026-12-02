//! The reductions already made, so one request is decoded and reduced once.
//!
//! `gui_tauri`'s `renditions.rs` reasoning, holding decoded pixels rather than encoded bytes: GPUI draws a
//! `RenderImage` directly, so there is nothing to encode. `rust-sak`'s `memo` was considered and does not fit: it
//! serialises values and keys them by time to live, so every hit would copy megabytes back out, and it has no byte
//! budget.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use gpui_kit::RenderImage;

use super::pixels::weight;

/// What a rendition is: the photograph `identity` names, reduced so its longest edge is at most `bound` pixels.
///
/// The identity covers every byte of the file and the bound is carried in the request, so a key can never come to mean
/// different pixels and there is no invalidation to reason about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Rendition {
    pub identity: String,
    pub bound: u32,
}

/// How many bytes of renditions are kept: 512 MiB. A canvas rendition on a 5K display is about 45 MB, a slice 2
/// thumbnail well under 1 MB.
const BUDGET: usize = 512 << 20;

/// What fraction of the budget one rendition may take. Without a cap, one rendition of a huge scan could evict every
/// thumbnail to make room for itself and then be evicted by the next.
const LARGEST_SHARE: usize = 4;

/// The renditions made so far, least recently used evicted first once the byte budget is exceeded. Failures are not
/// kept, since a file on an ejected drive may come back.
///
/// One request is made once even when several arrive together: the first to [`claim`](Self::claim) it produces it,
/// and the rest wait and take what it produced.
#[derive(Debug)]
pub struct Renditions {
    kept: Mutex<Kept>,
    /// Signalled whenever a request stops being produced, with a rendition or without.
    finished: Condvar,
    budget: usize,
}

#[derive(Debug, Default)]
struct Kept {
    /// What has been made, and the clock reading when each was last handed out.
    entries: HashMap<Rendition, (Arc<RenderImage>, u64)>,
    /// The sum of the entries' weights.
    bytes: usize,
    /// Ticks once per read and per insert. An order, never a time.
    clock: u64,
    /// The requests a thread is producing right now.
    producing: HashSet<Rendition>,
}

impl Default for Renditions {
    fn default() -> Self {
        Self::with_budget(BUDGET)
    }
}

/// What [`Renditions::claim`] found.
pub enum Claim<'a> {
    /// Already made, and this is it.
    Ready(Arc<RenderImage>),
    /// Nobody else is making it, so the caller must. The guard releases the claim however the caller leaves.
    Produce(Producing<'a>),
}

/// The job of producing one request. Settle it with [`Producing::keep`]; dropping it unsettled releases it with nothing
/// kept, so a waiter claims the job itself rather than inheriting a failure.
pub struct Producing<'a> {
    renditions: &'a Renditions,
    rendition: Rendition,
    settled: bool,
}

impl Producing<'_> {
    /// Keeps `image` for this request and wakes everything waiting on it. Answers the renditions evicted to make room,
    /// which the caller releases from GPUI's sprite atlas.
    pub fn keep(mut self, image: &Arc<RenderImage>) -> Vec<Arc<RenderImage>> {
        self.settled = true;
        self.renditions.settle(&self.rendition, Some(image))
    }
}

impl Drop for Producing<'_> {
    fn drop(&mut self) {
        if !self.settled {
            self.renditions.settle(&self.rendition, None);
        }
    }
}

impl Renditions {
    /// A cache of `budget` bytes.
    fn with_budget(budget: usize) -> Self {
        Self { kept: Mutex::default(), finished: Condvar::new(), budget }
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The rendition if already made, or the job of making it. A caller that finds another thread making it waits for
    /// that thread instead of making it a second time. Blocking.
    pub fn claim(&self, rendition: &Rendition) -> Claim<'_> {
        let mut kept = self.lock();

        loop {
            kept.clock += 1;
            let now = kept.clock;

            if let Some((image, used)) = kept.entries.get_mut(rendition) {
                *used = now;
                return Claim::Ready(image.clone());
            }

            // Inserted before the lock is released: that is what makes this a claim rather than a check-then-act.
            if kept.producing.insert(rendition.clone()) {
                return Claim::Produce(Producing { renditions: self, rendition: rendition.clone(), settled: false });
            }

            kept = self.finished.wait(kept).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// Releases a claim, keeping `image` if there is one, wakes every waiter, and answers what was evicted.
    fn settle(&self, rendition: &Rendition, image: Option<&Arc<RenderImage>>) -> Vec<Arc<RenderImage>> {
        let evicted = {
            let mut kept = self.lock();
            kept.producing.remove(rendition);
            image.map(|image| self.keep(&mut kept, rendition.clone(), image)).unwrap_or_default()
        };
        // All, not one: the waiters may be waiting on different requests.
        self.finished.notify_all();
        evicted
    }

    /// Keeps `image` under `rendition`, evicting the least recently used until the budget holds again, and answers what
    /// was evicted.
    ///
    /// One rendition over its share of the budget is not kept, and nothing is answered for it: the caller releases what
    /// is answered from the sprite atlas at once, before the view has even painted the image, so answering it would
    /// release nothing. Its atlas entry lives as long as the window, as every entry did before eviction existed. A
    /// rendition only passes its share (128 MiB, about 5800 pixels square) when a pane is over 4096 device pixels on its
    /// longest edge, which takes an 8K-class display, so the bound rounds up to 8192, and the photograph is larger than
    /// that share as well. That is rare enough to accept rather than track per view.
    fn keep(&self, kept: &mut Kept, rendition: Rendition, image: &Arc<RenderImage>) -> Vec<Arc<RenderImage>> {
        let size = weight(image);
        if size > self.budget / LARGEST_SHARE {
            return Vec::new();
        }

        kept.clock += 1;
        let now = kept.clock;
        let mut evicted = Vec::new();

        if let Some((previous, _)) = kept.entries.insert(rendition, (image.clone(), now)) {
            kept.bytes -= weight(&previous);
            evicted.push(previous);
        }
        kept.bytes += size;

        if kept.bytes > self.budget {
            let mut by_recency: Vec<_> = kept.entries.iter().map(|(key, (_, used))| (*used, key.clone())).collect();
            by_recency.sort_unstable_by_key(|(used, _)| *used);

            for (_, key) in by_recency {
                if kept.bytes <= self.budget {
                    break;
                }
                if let Some((image, _)) = kept.entries.remove(&key) {
                    kept.bytes -= weight(&image);
                    evicted.push(image);
                }
            }
        }
        evicted
    }

    /// What is kept, for the tests.
    #[cfg(test)]
    fn kept(&self) -> HashSet<Rendition> {
        self.lock().entries.keys().cloned().collect()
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
        Rendition { identity: identity.into(), bound }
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
    fn the_same_photograph_at_two_bounds_is_two_renditions() {
        let renditions = Renditions::default();
        let made = AtomicUsize::new(0);

        make(&renditions, &rendition("a", 100), 10, &made);
        make(&renditions, &rendition("a", 200), 10, &made);

        assert_eq!(made.load(Ordering::SeqCst), 2);
    }
}
