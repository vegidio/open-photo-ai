//! The decoded cache and the rendition cache, shared with the blocking threads that fill them, and the slots passing
//! decodes take turns in.

use super::*;

/// How many passing decodes run at once. Each is a whole photograph in memory (a 45-megapixel RAW developed to 16 bits
/// is 270 MB) while it is reduced, and a strip lays out about ten thumbnails at a time, so without a bound a page of
/// RAWs is ten full decodes side by side.
pub(super) const PASSING_DECODES: usize = 2;

/// How often a passing render queued for a slot looks whether it is still wanted.
pub(super) const RECHECK: std::time::Duration = std::time::Duration::from_millis(50);

/// The decoded cache and the rendition cache, shared with the threads that fill them.
#[derive(Debug)]
pub(super) struct Pipeline {
    pub(super) decoded: Decoded,
    pub(super) renditions: Renditions,
    /// The slots passing decodes take turns in.
    pub(super) passing: Slots,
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
pub(super) struct Slots {
    taken: Mutex<usize>,
    freed: Condvar,
    limit: usize,
}

/// One taken slot, given back when dropped.
pub(super) struct Slot<'a>(&'a Slots);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.lock() -= 1;
        self.0.freed.notify_one();
    }
}

impl Slots {
    pub(super) fn new(limit: usize) -> Self {
        Self { taken: Mutex::new(0), freed: Condvar::new(), limit: limit.max(1) }
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, usize> {
        self.taken.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes a slot, blocking until one is free, unless `wanted` is gone first: then `None`, without waiting any longer.
    ///
    /// A waiter cannot be woken by its token being dropped, so it looks again every [`RECHECK`]. A render that stopped
    /// being wanted while it queued therefore gives its thread back within that, rather than once a slot comes free.
    pub(super) fn take_while_wanted(&self, wanted: &Weak<()>) -> Option<Slot<'_>> {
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
    pub(super) fn render_blocking(
        &self,
        path: &Path,
        rendition: &Rendition,
        keep: Keep,
        still_wanted: &Weak<()>,
    ) -> Rendered {
        let job = match self.renditions.claim(rendition) {
            Claim::Ready(image) => return (Some(image), Vec::new()),
            Claim::Produce(job) => job,
        };

        // A passing read of a photograph already held (the canvas's own, under its thumbnail) shares those pixels: it
        // decodes nothing and adds no memory, so it does not queue behind other files' decodes for a slot.
        let held = match keep {
            Keep::Decoded => None,
            Keep::Passing => self.decoded.held(&rendition.identity),
        };

        // Declared before the photograph, so it is given back after the photograph is dropped.
        let _slot = match (keep, &held) {
            (Keep::Passing, None) => match self.passing.take_while_wanted(still_wanted) {
                Some(slot) => Some(slot),
                None => return (None, Vec::new()),
            },
            _ => None,
        };

        // A failure is `opai`'s to record, which names the file and the reason. The job drops unsettled, so nothing is
        // kept and the next request tries again.
        let decoded = match (keep, held) {
            (_, Some(picture)) => Ok(picture),
            (Keep::Decoded, None) => self.decoded.load_blocking(&rendition.identity, path),
            (Keep::Passing, None) => self.decoded.load_passing_blocking(&rendition.identity, path),
        };
        let Ok(picture) = decoded else {
            return (None, Vec::new());
        };

        // The file was rewritten since it was described: these are not the pixels the window was told about, so they
        // are not drawn under that name.
        if picture.identity() != rendition.identity {
            tracing::warn!(target: opai::logging::LOCAL_TARGET, path = %path.display(), "the file changed after it was opened; it is not drawn");
            return (None, Vec::new());
        }
        // A render no longer wanted, because a newer zoom level replaced it while it decoded, reduces nothing and
        // keeps nothing: the job drops unsettled, and a later request for the same rendition makes it.
        if still_wanted.strong_count() == 0 {
            return (None, Vec::new());
        }

        // A framed rendition reduces first and frames the small copy; the identity checked above stays the file's.
        let image = render_image(match rendition.crop {
            None => reduce(picture.pixels(), rendition.bound),
            Some(crop) => reduce_framed(picture.pixels(), crop, rendition.bound),
        });
        drop(picture);
        let evicted = job.keep(&image);
        (Some(image), evicted)
    }

    /// The rendition of an in-memory `picture`, and what the cache evicted to keep it. Blocking.
    ///
    /// Made once per bound: a second request for the same rendition is served from the cache, as a file's is. One whose
    /// `still_wanted` is gone by the time it is to be made makes nothing.
    pub(super) fn render_picture_blocking(
        &self,
        picture: &Picture,
        rendition: &Rendition,
        still_wanted: &Weak<()>,
    ) -> Rendered {
        match self.renditions.claim(rendition) {
            Claim::Ready(image) => (Some(image), Vec::new()),
            Claim::Produce(_) if still_wanted.strong_count() == 0 => (None, Vec::new()),
            Claim::Produce(job) => {
                let image = render_image(reduce(picture.pixels(), rendition.bound));
                let evicted = job.keep(&image);
                (Some(image), evicted)
            }
        }
    }
}
