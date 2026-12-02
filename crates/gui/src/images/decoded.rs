//! The photographs most recently decoded, so the canvas and the miniature asking for one file decode it once.
//!
//! `gui_tauri`'s `images/decoded.rs`, re-derived, with one difference: concurrent misses on one photograph share one
//! decode. `gui_tauri` let them each decode, but there the miniature and the canvas asked at different times. Here both
//! follow the window's `Files` and ask in the same instant whenever an image is opened, so without this every opened
//! file would be decoded twice, side by side, at twice the peak memory.

use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard};

use opai::Picture;
use opai::image::ImageIoError;

/// How many decoded photographs are held at once: the one on the canvas and the one the user just came from. The byte
/// budget is what bounds memory; this keeps a run of small pictures from filling it with entries nobody asks for again.
const ENTRIES: usize = 2;

/// How many bytes of decoded pixels are held at once: 512 MiB. Two 45-megapixel JPEGs (135 MB each) fit, and a
/// 45-megapixel RAW developed to 16 bits (270 MB) fits beside one. A picture larger than the whole budget is not kept:
/// pinning that much for a possible second read costs more than decoding it again.
const BUDGET: usize = 512 << 20;

/// The most recently decoded photographs, most recently used first, keyed on the identity the decode computed.
///
/// The key is the identity of the bytes the decode read, never the identity it was asked for, so a file rewritten since
/// it was opened is stored under its new identity and a request for the old one misses and reads the file again.
#[derive(Debug)]
pub struct Decoded {
    state: Mutex<State>,
    /// Signalled whenever a decode finishes, with a picture or without.
    finished: Condvar,
    entries: usize,
    budget: usize,
}

#[derive(Debug, Default)]
struct State {
    /// Most recently used first.
    held: VecDeque<Picture>,
    /// The identities a thread is decoding right now.
    decoding: HashSet<String>,
}

/// Releases a claim on decoding one identity however the decode ends, and wakes whoever waits on it.
struct Decoding<'a> {
    decoded: &'a Decoded,
    identity: &'a str,
}

impl Drop for Decoding<'_> {
    fn drop(&mut self) {
        self.decoded.lock().decoding.remove(self.identity);
        // All, not one: the waiters may be waiting on different photographs.
        self.decoded.finished.notify_all();
    }
}

impl Default for Decoded {
    fn default() -> Self {
        Self::bounded(ENTRIES, BUDGET)
    }
}

impl Decoded {
    /// A cache of at most `entries` pictures and `budget` bytes.
    fn bounded(entries: usize, budget: usize) -> Self {
        Self { state: Mutex::default(), finished: Condvar::new(), entries, budget }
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
        let claim = {
            let mut state = self.lock();
            let mut waited = false;
            loop {
                if let Some(picture) = Self::take(&mut state, identity) {
                    return Ok(picture);
                }
                if waited && !state.decoding.contains(identity) {
                    // The decode waited on kept nothing: decode alongside rather than claim again, so two waiters do
                    // not queue behind each other for a picture neither will keep.
                    break None;
                }
                // Inserted before the lock is released: that is what makes this a claim rather than a check-then-act.
                if state.decoding.insert(identity.to_string()) {
                    break Some(Decoding { decoded: self, identity });
                }
                waited = true;
                state = self.finished.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };

        let picture = opai::image::load_blocking(path)?;
        self.keep(&picture);
        drop(claim);
        Ok(picture)
    }

    /// The photograph `identity` names, served from a held decode if there is one and otherwise decoded from `path`
    /// and not kept: a *passing* read, for thumbnails. Blocking.
    ///
    /// A hit is not moved to the front, so a strip of thumbnails never changes what the cache would evict next. A miss
    /// takes no claim and waits for none: a decode that is never kept has nothing to share.
    ///
    /// # Errors
    ///
    /// The loader's, for a file that could not be read or decoded.
    pub fn load_passing_blocking(&self, identity: &str, path: &Path) -> Result<Picture, ImageIoError> {
        let held = self.lock().held.iter().find(|picture| picture.identity() == identity).cloned();
        match held {
            Some(picture) => Ok(picture),
            None => opai::image::load_blocking(path),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The photograph held under `identity`, moved to the front.
    #[cfg(test)]
    fn get(&self, identity: &str) -> Option<Picture> {
        Self::take(&mut self.lock(), identity)
    }

    /// The photograph held under `identity` in `state`, moved to the front.
    fn take(state: &mut State, identity: &str) -> Option<Picture> {
        let held = &mut state.held;
        let at = held.iter().position(|picture| picture.identity() == identity)?;
        let picture = held.remove(at)?;
        held.push_front(picture.clone());
        Some(picture)
    }

    /// Holds `picture` at the front, evicting from the back until both bounds hold.
    fn keep(&self, picture: &Picture) {
        if weight(picture) > self.budget {
            return;
        }

        let mut state = self.lock();
        let held = &mut state.held;
        held.retain(|kept| kept.identity() != picture.identity());
        held.push_front(picture.clone());

        let mut total: usize = held.iter().map(weight).sum();
        while held.len() > self.entries || total > self.budget {
            let Some(evicted) = held.pop_back() else { break };
            total -= weight(&evicted);
        }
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

    /// A `width` x `height` RGB picture, `3 * width * height` bytes.
    fn picture(identity: &str, width: u32, height: u32) -> Picture {
        Picture::new("/holiday.jpg", DynamicImage::ImageRgb8(RgbImage::new(width, height)), identity)
    }

    fn held(decoded: &Decoded) -> Vec<String> {
        decoded.lock().held.iter().map(|picture| picture.identity().to_string()).collect()
    }

    #[test]
    fn a_hit_shares_the_pixels_rather_than_copying_them() {
        let decoded = Decoded::default();
        let kept = picture("a", 4, 4);
        decoded.keep(&kept);

        let hit = decoded.get("a").expect("held");

        assert!(Arc::ptr_eq(&hit.shared_pixels(), &kept.shared_pixels()));
        assert!(decoded.get("b").is_none());
    }

    #[test]
    fn the_least_recently_used_goes_past_the_entry_count() {
        let decoded = Decoded::default();
        decoded.keep(&picture("a", 4, 4));
        decoded.keep(&picture("b", 4, 4));
        decoded.get("a");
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
        assert!(decoded.lock().decoding.is_empty(), "a passing read left a claim");
    }

    #[test]
    fn a_miss_while_another_thread_decodes_waits_and_shares_that_decode() {
        let decoded = Decoded::default();
        let claim = {
            assert!(decoded.lock().decoding.insert("a".into()));
            super::Decoding { decoded: &decoded, identity: "a" }
        };

        std::thread::scope(|scope| {
            // A path that does not exist: reading it would fail, so only the shared decode can answer.
            let waiter = scope.spawn(|| decoded.load_blocking("a", std::path::Path::new("/nonexistent/a.jpg")));
            let kept = picture("a", 4, 4);
            decoded.keep(&kept);
            drop(claim);

            let shared = waiter.join().unwrap().expect("the waiter took the shared decode");
            assert!(Arc::ptr_eq(&shared.shared_pixels(), &kept.shared_pixels()), "the waiter decoded again");
        });
        assert!(decoded.lock().decoding.is_empty(), "a claim outlived its decode");
    }

    #[test]
    fn a_waiter_whose_decode_kept_nothing_decodes_for_itself() {
        let decoded = Decoded::default();
        let claim = {
            assert!(decoded.lock().decoding.insert("a".into()));
            super::Decoding { decoded: &decoded, identity: "a" }
        };

        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| decoded.load_blocking("a", std::path::Path::new("/nonexistent/a.jpg")));
            // The decode failed: nothing kept, the claim released.
            drop(claim);

            assert!(waiter.join().unwrap().is_err(), "the waiter did not try the file itself");
        });
        assert!(decoded.lock().decoding.is_empty(), "a failed decode left its claim");
    }
}
