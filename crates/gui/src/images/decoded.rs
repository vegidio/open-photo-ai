//! The photographs most recently decoded, so the canvas and the miniature asking for one file decode it once.
//!
//! Concurrent misses on one photograph share one decode. The miniature and the canvas both follow the window's `Files`
//! and ask in the same instant whenever an image is opened, so without this every opened file would be decoded twice,
//! side by side, at twice the peak memory.

use std::path::Path;

use opai::Picture;
use opai::image::ImageIoError;

use super::budgeted::{BUDGET, Budgeted, Claim, Limits};

/// How many decoded photographs are held at once: the one on the canvas and the one the user just came from. The byte
/// budget is what bounds memory; this keeps a run of small pictures from filling it with entries nobody asks for again.
const ENTRIES: usize = 2;

/// The most recently decoded photographs, keyed on the identity the decode computed, within [`BUDGET`]: two
/// 45-megapixel JPEGs (135 MB each) fit, and a 45-megapixel RAW developed to 16 bits (270 MB) fits beside one. A
/// picture larger than the whole budget is not kept: pinning that much for a possible second read costs more than
/// decoding it again.
///
/// The key is the identity of the bytes the decode read, never the identity it was asked for, so a file rewritten since
/// it was opened is stored under its new identity and a request for the old one misses and reads the file again.
#[derive(Debug)]
pub struct Decoded {
    cache: Budgeted<String, Picture>,
}

impl Default for Decoded {
    fn default() -> Self {
        Self::bounded(ENTRIES, BUDGET)
    }
}

impl Decoded {
    /// A cache of at most `entries` pictures and `budget` bytes.
    fn bounded(entries: usize, budget: usize) -> Self {
        Self { cache: Budgeted::new(Limits { budget, largest: budget, entries: Some(entries), weight }) }
    }

    /// The photograph `identity` names, decoded from `path` if it is not held. Blocking.
    ///
    /// A caller that finds another thread already decoding `identity` waits for it and takes what it kept. If that
    /// decode failed, or kept nothing (a picture over the budget, or a file rewritten under a new identity), the waiter
    /// decodes for itself, so a failure is never inherited and an outsized picture is decoded the same way as before.
    ///
    /// # Errors
    ///
    /// The loader's, for a file that could not be read or decoded. Nothing is kept for a failure.
    pub fn load_blocking(&self, identity: &str, path: &Path) -> Result<Picture, ImageIoError> {
        // Without a claim, the decode waited on kept nothing: decode alongside rather than claim again, so two waiters
        // do not queue behind each other for a picture neither will keep.
        let claim = match self.cache.claim_once(identity) {
            Some(Claim::Ready(picture)) => return Ok(picture),
            Some(Claim::Produce(job)) => Some(job),
            None => None,
        };

        let picture = opai::image::load_blocking(path)?;
        let read = picture.identity().to_string();
        match claim {
            Some(job) => job.keep_as(read, &picture),
            None => self.cache.insert(read, &picture),
        };
        Ok(picture)
    }

    /// The photograph `identity` names, served from a held decode if there is one and otherwise decoded from `path`
    /// and not kept: a *passing* read, for thumbnails. Blocking.
    ///
    /// A hit is not marked used, so a strip of thumbnails never changes what the cache would evict next. A miss takes no
    /// claim and waits for none: a decode that is never kept has nothing to share.
    ///
    /// # Errors
    ///
    /// The loader's, for a file that could not be read or decoded.
    pub fn load_passing_blocking(&self, identity: &str, path: &Path) -> Result<Picture, ImageIoError> {
        match self.cache.peek(identity) {
            Some(picture) => Ok(picture),
            None => opai::image::load_blocking(path),
        }
    }

    /// The photograph `identity` names if a decode of it is held, without marking it used: what a passing read checks
    /// before it queues for a decode slot, since a held photograph costs no decode and no memory to share.
    pub fn held(&self, identity: &str) -> Option<Picture> {
        self.cache.peek(identity)
    }

    /// Holds `picture` under its own identity, evicting until both bounds hold.
    #[cfg(test)]
    fn keep(&self, picture: &Picture) {
        self.cache.insert(picture.identity().to_string(), picture);
    }
}

/// The bytes a picture's pixels occupy.
fn weight(picture: &Picture) -> usize {
    picture.pixels().as_bytes().len()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use image::{DynamicImage, RgbImage};
    use opai::Picture;

    use super::{Decoded, ENTRIES};
    use crate::images::budgeted::{Claim, Producing};

    /// A `width` x `height` RGB picture, `3 * width * height` bytes.
    fn picture(identity: &str, width: u32, height: u32) -> Picture {
        Picture::new("/holiday.jpg", DynamicImage::ImageRgb8(RgbImage::new(width, height)), identity)
    }

    fn held(decoded: &Decoded) -> Vec<String> {
        decoded.cache.held_by_recency()
    }

    /// Claims decoding `identity`, as a thread that started decoding it would.
    fn claim<'a>(decoded: &'a Decoded, identity: &str) -> Producing<'a, String, Picture> {
        match decoded.cache.claim_once(identity) {
            Some(Claim::Produce(job)) => job,
            _ => panic!("{identity} was already held or claimed"),
        }
    }

    #[test]
    fn a_hit_shares_the_pixels_rather_than_copying_them() {
        let decoded = Decoded::default();
        let kept = picture("a", 4, 4);
        decoded.keep(&kept);

        let hit = decoded.cache.get("a").expect("held");

        assert!(Arc::ptr_eq(&hit.shared_pixels(), &kept.shared_pixels()));
        assert!(decoded.cache.get("b").is_none());
    }

    #[test]
    fn the_least_recently_used_goes_past_the_entry_count() {
        let decoded = Decoded::default();
        decoded.keep(&picture("a", 4, 4));
        decoded.keep(&picture("b", 4, 4));
        decoded.cache.get("a");
        decoded.keep(&picture("c", 4, 4));

        assert_eq!(held(&decoded), ["c", "a"]);
    }

    #[test]
    fn a_picture_larger_than_the_budget_is_not_kept_and_the_budget_evicts() {
        // 4x4 is 48 bytes and 5x5 is 75, against 100.
        let decoded = Decoded::bounded(ENTRIES, 100);
        decoded.keep(&picture("a", 4, 4));
        decoded.keep(&picture("huge", 6, 6));
        assert_eq!(held(&decoded), ["a"]);

        decoded.keep(&picture("b", 5, 5));
        assert_eq!(held(&decoded), ["b"], "two pictures over the byte budget were both kept");
    }

    #[test]
    fn a_passing_read_is_served_from_a_held_decode_without_reordering_it() {
        let decoded = Decoded::default();
        let kept = picture("a", 4, 4);
        decoded.keep(&kept);
        decoded.keep(&picture("b", 4, 4));

        // A path that does not exist: only the held decode can answer.
        let hit = decoded.load_passing_blocking("a", std::path::Path::new("/nonexistent/a.jpg")).expect("held");

        assert!(Arc::ptr_eq(&hit.shared_pixels(), &kept.shared_pixels()), "the held decode was not shared");
        assert_eq!(held(&decoded), ["b", "a"], "a passing read changed what is evicted next");
    }

    #[test]
    fn a_passing_read_keeps_nothing_it_decoded_itself() {
        let dir = crate::images::record::tests::temp_dir();
        let path = crate::images::record::tests::write_image(dir.path(), "a.png", 8, 6, opai::ImageFormat::Png);
        let identity = opai::image::identity_blocking(&path).expect("readable");
        let decoded = Decoded::default();
        decoded.keep(&picture("canvas", 4, 4));

        let read = decoded.load_passing_blocking(&identity, &path).expect("decodable");

        assert_eq!(read.identity(), identity);
        assert_eq!(held(&decoded), ["canvas"], "the passing decode was kept, or evicted the canvas's");
        assert!(decoded.cache.none_producing(), "a passing read left a claim");
    }

    #[test]
    fn a_miss_while_another_thread_decodes_waits_and_shares_that_decode() {
        let decoded = Decoded::default();
        let claim = claim(&decoded, "a");

        std::thread::scope(|scope| {
            // A path that does not exist: reading it would fail, so only the shared decode can answer.
            let waiter = scope.spawn(|| decoded.load_blocking("a", std::path::Path::new("/nonexistent/a.jpg")));
            let kept = picture("a", 4, 4);
            decoded.keep(&kept);
            drop(claim);

            let shared = waiter.join().unwrap().expect("the waiter took the shared decode");
            assert!(Arc::ptr_eq(&shared.shared_pixels(), &kept.shared_pixels()), "the waiter decoded again");
        });
        assert!(decoded.cache.none_producing(), "a claim outlived its decode");
    }

    #[test]
    fn a_waiter_whose_decode_kept_nothing_decodes_for_itself() {
        let decoded = Decoded::default();
        let claim = claim(&decoded, "a");

        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| decoded.load_blocking("a", std::path::Path::new("/nonexistent/a.jpg")));
            // The decode failed: nothing kept, the claim released.
            drop(claim);

            assert!(waiter.join().unwrap().is_err(), "the waiter did not try the file itself");
        });
        assert!(decoded.cache.none_producing(), "a failed decode left its claim");
    }
}
