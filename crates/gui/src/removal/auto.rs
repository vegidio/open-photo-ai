//! The Auto tool's requests, GPUI-free: when a hover point is asked for, which answer is drawn, and the order clicks
//! land in. The canvas drives it with the clock and the pointer, and runs what it hands back.
//!
//! **Hover** ([`Hover`]). A point is due once the pointer has rested for [`REST`]; each move restarts the wait. A point
//! in the same whole photograph pixel as the last one asked for asks for nothing. One request is in flight at a time:
//! a point due while one runs cancels the running one's token and waits in a single pending slot, which a newer point
//! replaces, and starts when the running one ends. Every point asked for takes a new generation, and only the latest
//! generation's answer is drawn, so a point the pointer has left is never outlined afterwards.
//!
//! **Clicks** ([`Clicks`]). Numbered as they are made and released in that order: an answer that arrives early waits
//! for the ones before it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use opai::{CancellationToken, FloatPrecision};

/// The precision Auto selects at: FP32, the build every provider runs. FP16 saves 11 ms on the encode and under 1 ms per
/// click on CoreML, and carries slice 1's accepted quality exception.
pub const PRECISION: FloatPrecision = FloatPrecision::Fp32;

/// How long the pointer rests before the point under it is asked for.
pub const REST: Duration = Duration::from_millis(40);

/// A whole photograph pixel: the one a point lies in.
pub type Pixel = (i64, i64);

/// The whole pixel `point` lies in.
pub fn pixel_of((x, y): (f64, f64)) -> Pixel {
    (x.floor() as i64, y.floor() as i64)
}

/// Whether `point` lies on a `photo`-sized photograph.
pub fn on_photo((x, y): (f64, f64), (width, height): (u32, u32)) -> bool {
    x >= 0.0 && y >= 0.0 && x < f64::from(width) && y < f64::from(height)
}

/// A hover to run: its generation, the photograph point, and the token that stops it.
#[derive(Debug, Clone)]
pub struct Request {
    pub generation: u64,
    pub point: (f64, f64),
    pub cancel: CancellationToken,
}

/// The request running, and what it was for.
#[derive(Debug)]
struct Flight {
    generation: u64,
    cancel: CancellationToken,
}

/// The hover requests of one opening of the dialog. `T` is an answer: a silhouette, in the canvas.
#[derive(Debug)]
pub struct Hover<T> {
    /// The point waiting to rest, and when it will have.
    resting: Option<(Instant, (f64, f64))>,
    /// The pixel last asked for, which a point in it does not ask for again.
    asked: Option<Pixel>,
    /// The newest generation asked for.
    generation: u64,
    flight: Option<Flight>,
    /// The newest point due while a request was running.
    pending: Option<(u64, (f64, f64))>,
    /// The answer drawn, and the pixel it is for.
    shown: Option<(Pixel, T)>,
}

impl<T> Default for Hover<T> {
    fn default() -> Self {
        Self { resting: None, asked: None, generation: 0, flight: None, pending: None, shown: None }
    }
}

impl<T> Hover<T> {
    /// The pointer moved onto the photograph point `point` at `now`: the rest starts again.
    pub fn moved(&mut self, point: (f64, f64), now: Instant) {
        self.resting = Some((now + REST, point));
    }

    /// When the point waiting to rest will have, if one is.
    pub fn deadline(&self) -> Option<Instant> {
        self.resting.map(|(due, _)| due)
    }

    /// At `now`: the request to start, if a point has rested and nothing is running. A rested point while a request
    /// runs cancels it and waits as the pending point.
    pub fn poll(&mut self, now: Instant) -> Option<Request> {
        let (due, point) = self.resting?;
        if now < due {
            return None;
        }
        self.resting = None;
        let pixel = pixel_of(point);
        if self.asked == Some(pixel) {
            return None;
        }
        self.asked = Some(pixel);
        self.generation += 1;
        if let Some(flight) = &self.flight {
            flight.cancel.cancel();
            self.pending = Some((self.generation, point));
            return None;
        }
        Some(self.start(self.generation, point))
    }

    fn start(&mut self, generation: u64, point: (f64, f64)) -> Request {
        let cancel = CancellationToken::new();
        self.flight = Some(Flight { generation, cancel: cancel.clone() });
        Request { generation, point, cancel }
    }

    /// The request of `generation` ended with `answer` (`None` for a stop or a failure). Answers whether it is the
    /// latest, and so drawn, and the pending request to start now, if any.
    pub fn landed(&mut self, generation: u64, point: (f64, f64), answer: Option<T>) -> (bool, Option<Request>) {
        if self.flight.as_ref().is_some_and(|flight| flight.generation == generation) {
            self.flight = None;
        }
        let latest = generation == self.generation;
        if latest {
            self.shown = answer.map(|answer| (pixel_of(point), answer));
        }
        let next = match (self.flight.is_none(), self.pending.take()) {
            (true, Some((generation, point))) => Some(self.start(generation, point)),
            (_, pending) => {
                self.pending = pending;
                None
            }
        };
        (latest, next)
    }

    /// The answer drawn, if any.
    pub fn shown(&self) -> Option<&T> {
        self.shown.as_ref().map(|(_, answer)| answer)
    }

    /// The answer drawn, if it is for `pixel`: what a click there uses rather than asking again.
    pub fn shown_at(&self, pixel: Pixel) -> Option<&T> {
        self.shown.as_ref().filter(|(at, _)| *at == pixel).map(|(_, answer)| answer)
    }

    /// Whether a request is running.
    pub fn is_running(&self) -> bool {
        self.flight.is_some()
    }

    /// Forgets the answer drawn, and anything waiting or running: the pointer left the photograph, a pan started, the
    /// tool changed, or the mask changed under the outline. The next rest asks again, even at the same pixel.
    pub fn clear(&mut self) {
        self.resting = None;
        self.pending = None;
        self.asked = None;
        self.shown = None;
        if let Some(flight) = &self.flight {
            flight.cancel.cancel();
        }
        // Whatever is running is now stale.
        self.generation += 1;
    }

    /// Forgets only the answer drawn and the pixel last asked for, so the next rest asks again: the mask changed
    /// under the outline. What is waiting or running goes on.
    pub fn forget_shown(&mut self) {
        self.shown = None;
        self.asked = None;
    }

    /// Cancels whatever is running: the dialog is going.
    pub fn stop(&mut self) {
        self.clear();
    }
}

/// The clicks of one opening of the dialog, released in the order they were made. `T` is a click's answer.
#[derive(Debug)]
pub struct Clicks<T> {
    /// The number the next click takes.
    next: u64,
    /// The number of the next click to release.
    release: u64,
    /// Answers that arrived before the clicks ahead of them.
    answered: BTreeMap<u64, T>,
    /// The tokens of the clicks not yet answered.
    tokens: BTreeMap<u64, CancellationToken>,
}

impl<T> Default for Clicks<T> {
    fn default() -> Self {
        Self { next: 0, release: 0, answered: BTreeMap::new(), tokens: BTreeMap::new() }
    }
}

impl<T> Clicks<T> {
    /// A new click: its number, and the token that stops its request.
    pub fn start(&mut self) -> (u64, CancellationToken) {
        let number = self.next;
        self.next += 1;
        let cancel = CancellationToken::new();
        self.tokens.insert(number, cancel.clone());
        (number, cancel)
    }

    /// Click `number` was answered with `answer`. Answers every click now releasable, in order.
    pub fn answered(&mut self, number: u64, answer: T) -> Vec<T> {
        self.tokens.remove(&number);
        if number >= self.release {
            self.answered.insert(number, answer);
        }
        let mut released = Vec::new();
        while let Some(answer) = self.answered.remove(&self.release) {
            released.push(answer);
            self.release += 1;
        }
        released
    }

    /// Whether a click has not been released yet.
    pub fn is_pending(&self) -> bool {
        self.release < self.next
    }

    /// Cancels every click not yet answered: the dialog is going.
    pub fn stop(&mut self) {
        self.tokens.values().for_each(CancellationToken::cancel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_sweep_of_twenty_moves_asks_for_one_point_the_last() {
        let start = Instant::now();
        let mut hover = Hover::<()>::default();
        for step in 0..20u64 {
            let now = at(start, step * 10);
            hover.moved((10.0 + step as f64 * 5.0, 20.0), now);
            assert!(hover.poll(now).is_none(), "a point was asked for mid-sweep, at move {step}");
        }
        let last = at(start, 19 * 10);
        assert!(hover.poll(last + REST - Duration::from_millis(1)).is_none(), "asked before the rest");
        assert_eq!(hover.deadline(), Some(last + REST));
        let request = hover.poll(last + REST).expect("the resting point was asked for");
        assert_eq!(request.point, (105.0, 20.0));
        assert!(hover.poll(last + REST * 3).is_none(), "asked twice");
    }

    #[test]
    fn a_point_in_the_pixel_last_asked_for_asks_for_nothing() {
        let start = Instant::now();
        let mut hover = Hover::<()>::default();
        hover.moved((10.2, 20.2), start);
        let request = hover.poll(at(start, 40)).unwrap();
        hover.landed(request.generation, request.point, Some(()));
        hover.moved((10.8, 20.9), at(start, 50));
        assert!(hover.poll(at(start, 100)).is_none(), "the same pixel was asked for again");
        hover.moved((11.1, 20.9), at(start, 110));
        assert!(hover.poll(at(start, 150)).is_some(), "the next pixel was not asked for");
    }

    #[test]
    fn a_new_point_while_one_runs_cancels_it_and_starts_when_it_ends() {
        let start = Instant::now();
        let mut hover = Hover::<&str>::default();
        hover.moved((1.0, 1.0), start);
        let first = hover.poll(at(start, 40)).unwrap();

        hover.moved((50.0, 50.0), at(start, 50));
        assert!(hover.poll(at(start, 90)).is_none(), "a second request ran beside the first");
        assert!(first.cancel.is_cancelled(), "the superseded request was not cancelled");
        assert!(hover.is_running());

        // A third point replaces the second in the pending slot.
        hover.moved((80.0, 80.0), at(start, 100));
        assert!(hover.poll(at(start, 140)).is_none());

        let (latest, next) = hover.landed(first.generation, first.point, None);
        assert!(!latest);
        let next = next.expect("the pending point started when the running one ended");
        assert_eq!(next.point, (80.0, 80.0), "the pending slot kept an older point");
        assert!(!next.cancel.is_cancelled());

        let (latest, next) = hover.landed(next.generation, next.point, Some("object"));
        assert!(latest && next.is_none());
        assert_eq!(hover.shown(), Some(&"object"));
    }

    #[test]
    fn a_stale_generations_answer_is_dropped() {
        let start = Instant::now();
        let mut hover = Hover::<&str>::default();
        hover.moved((1.0, 1.0), start);
        let first = hover.poll(at(start, 40)).unwrap();
        hover.moved((9.0, 9.0), at(start, 50));
        hover.poll(at(start, 90));

        // The first answers anyway, having missed its cancellation.
        let (latest, _) = hover.landed(first.generation, first.point, Some("left behind"));
        assert!(!latest);
        assert_eq!(hover.shown(), None, "an answer for a point the pointer left was drawn");

        // Clearing makes even the running request stale.
        let mut hover = Hover::<&str>::default();
        hover.moved((1.0, 1.0), start);
        let running = hover.poll(at(start, 40)).unwrap();
        hover.clear();
        assert!(running.cancel.is_cancelled());
        let (latest, _) = hover.landed(running.generation, running.point, Some("gone"));
        assert!(!latest && hover.shown().is_none());
    }

    #[test]
    fn clicks_answered_out_of_order_are_released_in_order() {
        let mut clicks = Clicks::<&str>::default();
        let (a, _) = clicks.start();
        let (b, _) = clicks.start();
        let (c, _) = clicks.start();
        assert!(clicks.is_pending());

        assert!(clicks.answered(c, "c").is_empty(), "c was released before a and b");
        assert!(clicks.answered(b, "b").is_empty(), "b was released before a");
        assert_eq!(clicks.answered(a, "a"), ["a", "b", "c"]);
        assert!(!clicks.is_pending());
    }

    #[test]
    fn a_click_on_the_hovered_pixel_reuses_its_answer() {
        let start = Instant::now();
        let mut hover = Hover::<&str>::default();
        hover.moved((30.4, 40.6), start);
        let request = hover.poll(at(start, 40)).unwrap();
        hover.landed(request.generation, request.point, Some("cup"));

        assert_eq!(hover.shown_at(pixel_of((30.9, 40.1))), Some(&"cup"), "a click on the hovered pixel asked again");
        assert_eq!(hover.shown_at(pixel_of((31.0, 40.1))), None, "a click elsewhere reused the hover");
    }

    #[test]
    fn a_point_is_on_the_photograph_only_inside_it() {
        assert!(on_photo((0.0, 0.0), (10, 10)));
        assert!(on_photo((9.99, 9.99), (10, 10)));
        assert!(!on_photo((10.0, 5.0), (10, 10)));
        assert!(!on_photo((-0.1, 5.0), (10, 10)));
    }
}
