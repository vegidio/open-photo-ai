//! What a data pipeline keeps in memory between runs: a small keyed store of live values, computed once per key.

// Owned by the backend rather than by a model, because models own no resource: a model-level `static` would outlive
// `release_sessions` and be shared between two `Opai`s in one process. It holds `dyn Any` so that this module, which
// every family's contract lives beside, never names the one model's type it keeps.
//
// Not `rust-sak::memo`: that stores serialized bytes, so every click would deserialize an 8 MiB encoding. Not the
// disk run cache, for the same reason and a disk write per photograph besides. And not an extension of `rust-sak`:
// the single-flight rules here — a cancellable waiter, a discarded failure — are this crate's run model.

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use crate::error::InferenceError;

/// How many values are kept at most, the least recently used going first.
///
/// One Los Angeles encoding is 8 MiB, so this bounds the store at 32 MiB. The dialog works on one photograph at a time,
/// and four covers going back and forth between open ones.
pub(crate) const CAPACITY: usize = 4;

/// What a data pipeline is handed to keep things in: the store, and the photograph the run is over.
///
/// The photograph's identity is here rather than a key the pipeline composes from its pixels, because two decodes of
/// one file are one photograph and hashing 24 megapixels per click is the cost the store exists to avoid.
#[derive(Clone, Copy)]
pub(crate) struct Keep<'a> {
    /// Where values are kept.
    pub(crate) store: &'a Retained,
    /// The identity of the photograph the run is over. See [`Picture::identity`](crate::Picture::identity).
    pub(crate) identity: &'a str,
}

/// How often a waiter looks at its own cancellation while another caller computes.
const POLL: Duration = Duration::from_millis(10);

/// One key's slot.
enum Slot {
    /// A caller is computing it; everyone else waits.
    Computing,
    /// Computed and kept.
    Ready {
        value: Arc<dyn Any + Send + Sync>,
        /// When it was last handed out, for the idle sweep.
        used: Instant,
        /// A logical clock of the same, for the least-recently-used order — two uses inside one clock tick are still
        /// ordered.
        tick: u64,
    },
}

/// The store's state, behind one lock.
#[derive(Default)]
struct State {
    slots: HashMap<String, Slot>,
    /// The next value of the logical clock.
    tick: u64,
}

/// A keyed store of live values, each computed by one caller however many ask for it at once.
pub(crate) struct Retained {
    state: Mutex<State>,
    /// Woken whenever a computation ends, kept or not.
    changed: Condvar,
    /// How many values are kept at most. Zero keeps nothing, and every caller computes its own.
    capacity: usize,
    /// How many computations were started, for the live checks that count encodes against a real backend.
    #[cfg(test)]
    pub(crate) computed: std::sync::atomic::AtomicUsize,
}

impl std::fmt::Debug for Retained {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Retained").field("kept", &self.len()).field("capacity", &self.capacity).finish()
    }
}

impl Default for Retained {
    fn default() -> Self {
        Self::with_capacity(CAPACITY)
    }
}

/// Empties a slot whose computation did not finish — a failure, a cancellation or a panic — and wakes the waiters, so
/// the next caller computes rather than waiting on nothing.
struct Abandon<'a> {
    store: &'a Retained,
    key: &'a str,
    armed: bool,
}

impl Drop for Abandon<'_> {
    fn drop(&mut self) {
        if self.armed {
            let mut state = self.store.lock();

            if matches!(state.slots.get(self.key), Some(Slot::Computing)) {
                state.slots.remove(self.key);
            }

            drop(state);
            self.store.changed.notify_all();
        }
    }
}

impl Retained {
    /// A store keeping at most `capacity` values.
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            capacity,
            #[cfg(test)]
            computed: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// The store that keeps nothing: every caller computes its own value. What a backend with no store of its own
    /// hands a pipeline.
    pub(crate) fn nothing() -> &'static Arc<Self> {
        static NOTHING: LazyLock<Arc<Retained>> = LazyLock::new(|| Arc::new(Retained::with_capacity(0)));

        &NOTHING
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        crate::task::lock(&self.state)
    }

    /// The value kept under `key`, or the one `compute` produces — computed by exactly one caller however many ask
    /// at once.
    ///
    /// - A caller finding the key being computed **waits** for it, and checks its own `cancelled` while it does: a
    ///   waiter that is cancelled returns [`InferenceError::Cancelled`], and the computation it was waiting on goes on
    ///   and is kept.
    /// - A computation that fails, is cancelled or panics is **not** kept, and the next caller computes again —
    ///   including a waiter, which then computes itself.
    ///
    /// # Errors
    ///
    /// What `compute` returns, or [`InferenceError::Cancelled`] for a waiter whose own token was cancelled.
    ///
    /// # Panics
    ///
    /// Where a value of another type is kept under `key`: a key names one kind of value.
    pub(crate) fn get_or_compute<T: Any + Send + Sync>(
        &self,
        key: &str,
        cancelled: &dyn Fn() -> bool,
        compute: impl FnOnce() -> Result<T, InferenceError>,
    ) -> Result<Arc<T>, InferenceError> {
        let mut state = self.lock();

        loop {
            let tick = state.tick;

            match state.slots.get_mut(key) {
                Some(Slot::Ready { value, used, tick: last }) => {
                    (*used, *last) = (Instant::now(), tick);
                    let value = Arc::clone(value);
                    state.tick += 1;

                    return Ok(value.downcast::<T>().expect("a key names one kind of value"));
                }
                Some(Slot::Computing) => {
                    if cancelled() {
                        return Err(InferenceError::Cancelled);
                    }

                    state = self.changed.wait_timeout(state, POLL).unwrap_or_else(|poisoned| poisoned.into_inner()).0;
                }
                None => break,
            }
        }

        // Nothing kept and nobody computing: this caller computes. A store that keeps nothing does not even mark the
        // slot, so concurrent callers each compute their own.
        #[cfg(test)]
        self.computed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

        if self.capacity == 0 {
            drop(state);
            return compute().map(Arc::new);
        }

        state.slots.insert(key.to_string(), Slot::Computing);
        drop(state);

        let mut abandon = Abandon { store: self, key, armed: true };
        let value = Arc::new(compute()?);
        abandon.armed = false;

        let mut state = self.lock();
        let tick = state.tick;
        state.tick += 1;
        state.slots.insert(
            key.to_string(),
            Slot::Ready { value: Arc::clone(&value) as Arc<dyn Any + Send + Sync>, used: Instant::now(), tick },
        );
        self.evict(&mut state);
        drop(state);

        self.changed.notify_all();

        Ok(value)
    }

    /// Drops the least recently used values past the capacity. A slot being computed is never evicted.
    fn evict(&self, state: &mut State) {
        loop {
            let ready = state.slots.values().filter(|slot| matches!(slot, Slot::Ready { .. })).count();

            if ready <= self.capacity {
                return;
            }

            let oldest = state
                .slots
                .iter()
                .filter_map(|(key, slot)| match slot {
                    Slot::Ready { tick, .. } => Some((*tick, key.clone())),
                    Slot::Computing => None,
                })
                .min()
                .map(|(_, key)| key);

            if let Some(key) = oldest {
                state.slots.remove(&key);
            }
        }
    }

    /// Whether a value is kept under `key`.
    #[cfg(test)]
    pub(crate) fn contains(&self, key: &str) -> bool {
        matches!(self.lock().slots.get(key), Some(Slot::Ready { .. }))
    }

    /// How many values are kept.
    pub(crate) fn len(&self) -> usize {
        self.lock().slots.values().filter(|slot| matches!(slot, Slot::Ready { .. })).count()
    }

    /// Drops every kept value. A computation in flight is left to finish and is kept, as a session still in use
    /// outlives an explicit release.
    pub(crate) fn clear(&self) {
        self.lock().slots.retain(|_, slot| matches!(slot, Slot::Computing));
    }

    /// Drops every value last used before `cutoff`.
    pub(crate) fn sweep(&self, cutoff: Instant) {
        self.lock().slots.retain(|_, slot| match slot {
            Slot::Ready { used, .. } => *used >= cutoff,
            Slot::Computing => true,
        });
    }
}

/// Starts the background task that drops values left unused, on the sessions' own schedule: every
/// [`SWEEP_INTERVAL`](crate::sessions::SWEEP_INTERVAL), anything unused for [`IDLE_LIFE`](crate::sessions::IDLE_LIFE).
///
/// Holds a [`Weak`], so the task ends when the application it belongs to is dropped.
pub(crate) fn spawn_sweeper(store: &Arc<Retained>) {
    let store = Arc::downgrade(store);

    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(crate::sessions::SWEEP_INTERVAL);
        ticker.tick().await;

        loop {
            ticker.tick().await;

            let Some(store) = Weak::upgrade(&store) else { break };

            if let Some(cutoff) = Instant::now().checked_sub(crate::sessions::IDLE_LIFE) {
                store.sweep(cutoff);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;

    fn never() -> bool {
        false
    }

    #[test]
    fn a_value_is_computed_once_and_then_served() {
        let store = Retained::default();
        let runs = AtomicUsize::new(0);

        for _ in 0..3 {
            let value = store
                .get_or_compute("a", &never, || {
                    runs.fetch_add(1, Ordering::SeqCst);
                    Ok(7_u32)
                })
                .expect("computed");

            assert_eq!(*value, 7);
        }

        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn two_concurrent_callers_share_one_computation() {
        let store = Arc::new(Retained::default());
        let runs = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(std::sync::Barrier::new(2));

        let callers: Vec<_> = (0..2)
            .map(|_| {
                let (store, runs, started) = (Arc::clone(&store), Arc::clone(&runs), Arc::clone(&started));

                thread::spawn(move || {
                    started.wait();
                    store
                        .get_or_compute("photo", &never, || {
                            runs.fetch_add(1, Ordering::SeqCst);
                            thread::sleep(Duration::from_millis(100));
                            Ok(String::from("encoding"))
                        })
                        .expect("computed")
                })
            })
            .collect();

        for caller in callers {
            assert_eq!(*caller.join().expect("no panic"), "encoding");
        }

        assert_eq!(runs.load(Ordering::SeqCst), 1, "two callers computed the same key");
    }

    #[test]
    fn a_failed_computation_is_not_kept_and_the_next_caller_recomputes() {
        let store = Retained::default();

        let failed = store.get_or_compute::<u32>("a", &never, || Err(InferenceError::Cancelled));
        assert!(matches!(failed, Err(InferenceError::Cancelled)));
        assert!(!store.contains("a"), "a failure was kept");

        let value = store.get_or_compute("a", &never, || Ok(3_u32)).expect("recomputed");
        assert_eq!(*value, 3);
    }

    #[test]
    fn a_panicking_computation_is_not_kept() {
        let store = Retained::default();

        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = store.get_or_compute::<u32>("a", &never, || panic!("the encoder fell over"));
        }));

        assert!(outcome.is_err());
        assert_eq!(*store.get_or_compute("a", &never, || Ok(5_u32)).expect("recomputed"), 5);
    }

    #[test]
    fn a_cancelled_waiter_returns_cancelled_and_the_computation_is_kept() {
        let store = Arc::new(Retained::default());
        let computing = Arc::new(std::sync::Barrier::new(2));

        let computer = {
            let (store, computing) = (Arc::clone(&store), Arc::clone(&computing));

            thread::spawn(move || {
                store.get_or_compute("photo", &never, || {
                    computing.wait();
                    thread::sleep(Duration::from_millis(150));
                    Ok(1_u8)
                })
            })
        };

        computing.wait();
        let stop = AtomicBool::new(false);
        let waiter = thread::scope(|scope| {
            let waiting = scope.spawn(|| store.get_or_compute("photo", &|| stop.load(Ordering::SeqCst), || Ok(2_u8)));
            thread::sleep(Duration::from_millis(30));
            stop.store(true, Ordering::SeqCst);
            waiting.join().expect("no panic")
        });

        assert!(matches!(waiter, Err(InferenceError::Cancelled)), "the waiter did not stop");
        assert_eq!(*computer.join().expect("no panic").expect("computed"), 1);
        assert!(store.contains("photo"), "the computation the waiter left was not kept");
    }

    #[test]
    fn the_least_recently_used_value_goes_first() {
        let store = Retained::with_capacity(2);

        store.get_or_compute("a", &never, || Ok(1_u8)).unwrap();
        store.get_or_compute("b", &never, || Ok(2_u8)).unwrap();
        // `a` is used again, so `b` is now the oldest.
        store.get_or_compute("a", &never, || Ok(9_u8)).unwrap();
        store.get_or_compute("c", &never, || Ok(3_u8)).unwrap();

        assert!(store.contains("a"));
        assert!(!store.contains("b"), "the least recently used value survived");
        assert!(store.contains("c"));
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn the_default_store_keeps_four() {
        let store = Retained::default();

        for key in ["a", "b", "c", "d", "e"] {
            store.get_or_compute(key, &never, || Ok(0_u8)).unwrap();
        }

        assert_eq!(store.len(), 4);
        assert!(!store.contains("a"));
    }

    #[test]
    fn clearing_and_sweeping_drop_what_is_kept() {
        let store = Retained::default();
        store.get_or_compute("a", &never, || Ok(1_u8)).unwrap();

        store.clear();
        assert!(!store.contains("a"), "a release kept a value");

        store.get_or_compute("a", &never, || Ok(1_u8)).unwrap();
        store.sweep(Instant::now() - Duration::from_secs(60));
        assert!(store.contains("a"), "a value used just now was swept");

        store.sweep(Instant::now() + Duration::from_secs(1));
        assert!(!store.contains("a"), "a value unused since the cutoff survived the sweep");
    }

    #[test]
    fn the_store_that_keeps_nothing_computes_every_time() {
        let runs = AtomicUsize::new(0);

        for _ in 0..2 {
            Retained::nothing()
                .get_or_compute("a", &never, || {
                    runs.fetch_add(1, Ordering::SeqCst);
                    Ok(0_u8)
                })
                .unwrap();
        }

        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert_eq!(Retained::nothing().len(), 0);
    }
}
