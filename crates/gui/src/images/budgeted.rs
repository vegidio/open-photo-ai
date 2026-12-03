//! A byte-budgeted cache whose misses are produced once: what [`Decoded`](super::decoded::Decoded) and
//! [`Renditions`](super::renditions::Renditions) are both built on.
//!
//! The first caller to [`claim`](Budgeted::claim) a missing key produces it, and every other caller asking for that key
//! meanwhile waits and takes what was kept. Kept values are evicted least recently used first once the byte budget, or
//! the entry limit when there is one, is exceeded.

use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Condvar, Mutex, MutexGuard};

/// How many bytes either cache holds at once: 512 MiB.
pub const BUDGET: usize = 512 << 20;

/// What a cache may hold.
#[derive(Debug, Clone, Copy)]
pub struct Limits<V> {
    /// The most bytes held at once.
    pub budget: usize,
    /// The most bytes one value may weigh and still be kept. A heavier one is not kept, and evicts nothing.
    pub largest: usize,
    /// The most values held at once, if bounded.
    pub entries: Option<usize>,
    /// The bytes a value occupies.
    pub weight: fn(&V) -> usize,
}

#[derive(Debug)]
pub struct Budgeted<K, V> {
    state: Mutex<State<K, V>>,
    /// Signalled whenever a key stops being produced, with a value kept or without.
    finished: Condvar,
    limits: Limits<V>,
}

#[derive(Debug)]
struct State<K, V> {
    /// What is held, and the clock reading when each was last used.
    entries: HashMap<K, (V, u64)>,
    /// The held keys by when they were last used, least recently first: what eviction pops from.
    order: BTreeMap<u64, K>,
    /// The sum of the held values' weights.
    bytes: usize,
    /// Ticks once per use. An order, never a time.
    clock: u64,
    /// The keys a thread is producing right now.
    producing: HashSet<K>,
}

impl<K, V> Default for State<K, V> {
    fn default() -> Self {
        Self { entries: HashMap::new(), order: BTreeMap::new(), bytes: 0, clock: 0, producing: HashSet::new() }
    }
}

/// What [`Budgeted::claim`] found.
pub enum Claim<'a, K: Eq + Hash + Clone, V: Clone> {
    /// Already held, and this is it.
    Ready(V),
    /// Nobody else is producing it, so the caller must. The guard releases the claim however the caller leaves.
    Produce(Producing<'a, K, V>),
}

/// The job of producing one key. Settle it with [`keep`](Self::keep) or [`keep_as`](Self::keep_as); dropping it
/// unsettled releases it with nothing kept, so a waiter is never handed a failure.
pub struct Producing<'a, K: Eq + Hash + Clone, V: Clone> {
    cache: &'a Budgeted<K, V>,
    key: K,
    settled: bool,
}

impl<K: Eq + Hash + Clone, V: Clone> Producing<'_, K, V> {
    /// Keeps `value` under the claimed key and wakes everything waiting on it. Answers what was evicted to make room.
    pub fn keep(self, value: &V) -> Vec<V> {
        let key = self.key.clone();
        self.keep_as(key, value)
    }

    /// Keeps `value` under `key`, which may differ from the claimed key, releases the claim and wakes everything
    /// waiting on it. Answers what was evicted to make room.
    pub fn keep_as(mut self, key: K, value: &V) -> Vec<V> {
        self.settled = true;
        self.cache.settle(&self.key, Some((key, value)))
    }
}

impl<K: Eq + Hash + Clone, V: Clone> Drop for Producing<'_, K, V> {
    fn drop(&mut self) {
        if !self.settled {
            self.cache.settle(&self.key, None);
        }
    }
}

impl<K: Eq + Hash + Clone, V: Clone> Budgeted<K, V> {
    pub fn new(limits: Limits<V>) -> Self {
        Self { state: Mutex::default(), finished: Condvar::new(), limits }
    }

    fn lock(&self) -> MutexGuard<'_, State<K, V>> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The value held under `key`, or the job of producing it. A caller that finds another thread producing it waits
    /// for that thread, and if that thread kept nothing, claims the job itself. Blocking.
    pub fn claim<Q>(&self, key: &Q) -> Claim<'_, K, V>
    where
        K: Borrow<Q>,
        Q: ?Sized + Hash + Eq + ToOwned<Owned = K>,
    {
        loop {
            if let Some(claim) = self.claim_once(key) {
                return claim;
            }
        }
    }

    /// As [`claim`](Self::claim), except that a caller who waited for another thread that then kept nothing gets
    /// `None` rather than claiming the job itself: it produces alongside, so two waiters do not queue behind each other
    /// for a value neither will keep. Blocking.
    pub fn claim_once<Q>(&self, key: &Q) -> Option<Claim<'_, K, V>>
    where
        K: Borrow<Q>,
        Q: ?Sized + Hash + Eq + ToOwned<Owned = K>,
    {
        let mut state = self.lock();
        let mut waited = false;
        loop {
            if let Some(value) = state.touch(key) {
                return Some(Claim::Ready(value));
            }
            if waited && !state.producing.contains(key) {
                return None;
            }
            // Inserted before the lock is released: that is what makes this a claim rather than a check-then-act.
            if state.producing.insert(key.to_owned()) {
                return Some(Claim::Produce(Producing { cache: self, key: key.to_owned(), settled: false }));
            }
            waited = true;
            state = self.finished.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// The value held under `key`, without marking it used: a read that never changes what is evicted next.
    pub fn peek<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: ?Sized + Hash + Eq,
    {
        self.lock().entries.get(key).map(|(value, _)| value.clone())
    }

    /// The value held under `key`, marked used.
    #[cfg(test)]
    pub fn get<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: ?Sized + Hash + Eq,
    {
        self.lock().touch(key)
    }

    /// Keeps `value` under `key` outside any claim, evicting until the limits hold. Answers what was evicted.
    pub fn insert(&self, key: K, value: &V) -> Vec<V> {
        self.lock().keep(key, value, &self.limits)
    }

    /// Removes every held value whose key `chosen` picks, whatever its recency. Answers what was removed. A key being
    /// produced right now is not affected: what its producer keeps afterwards is kept.
    pub fn forget(&self, chosen: impl Fn(&K) -> bool) -> Vec<V> {
        let mut state = self.lock();
        let doomed: Vec<K> = state.entries.keys().filter(|key| chosen(key)).cloned().collect();
        let mut removed = Vec::with_capacity(doomed.len());
        for key in doomed {
            if let Some((value, used)) = state.entries.remove(&key) {
                state.order.remove(&used);
                state.bytes -= (self.limits.weight)(&value);
                removed.push(value);
            }
        }
        removed
    }

    /// Releases the claim on `claimed`, keeping a value if there is one, wakes every waiter, and answers what was
    /// evicted.
    fn settle(&self, claimed: &K, kept: Option<(K, &V)>) -> Vec<V> {
        let evicted = {
            let mut state = self.lock();
            state.producing.remove(claimed);
            kept.map(|(key, value)| state.keep(key, value, &self.limits)).unwrap_or_default()
        };
        // All, not one: the waiters may be waiting on different keys.
        self.finished.notify_all();
        evicted
    }

    /// The held keys, most recently used first.
    #[cfg(test)]
    pub fn held_by_recency(&self) -> Vec<K> {
        self.lock().order.values().rev().cloned().collect()
    }

    /// Whether no key is being produced.
    #[cfg(test)]
    pub fn none_producing(&self) -> bool {
        self.lock().producing.is_empty()
    }
}

impl<K: Eq + Hash + Clone, V: Clone> State<K, V> {
    /// The value held under `key`, marked used now.
    fn touch<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: ?Sized + Hash + Eq,
    {
        self.clock += 1;
        let now = self.clock;
        let (value, used) = self.entries.get_mut(key)?;
        let before = std::mem::replace(used, now);
        let value = value.clone();
        if let Some(stored) = self.order.remove(&before) {
            self.order.insert(now, stored);
        }
        Some(value)
    }

    /// Keeps `value` under `key`, replacing what was held there, then evicts the least recently used until the limits
    /// hold. Answers what was replaced and evicted. A value over [`Limits::largest`] is not kept and evicts nothing.
    fn keep(&mut self, key: K, value: &V, limits: &Limits<V>) -> Vec<V> {
        let size = (limits.weight)(value);
        if size > limits.largest {
            return Vec::new();
        }

        self.clock += 1;
        let now = self.clock;
        let mut evicted = Vec::new();

        if let Some((previous, used)) = self.entries.insert(key.clone(), (value.clone(), now)) {
            self.order.remove(&used);
            self.bytes -= (limits.weight)(&previous);
            evicted.push(previous);
        }
        self.order.insert(now, key);
        self.bytes += size;

        while self.bytes > limits.budget || limits.entries.is_some_and(|entries| self.entries.len() > entries) {
            let Some((_, oldest)) = self.order.pop_first() else { break };
            if let Some((value, _)) = self.entries.remove(&oldest) {
                self.bytes -= (limits.weight)(&value);
                evicted.push(value);
            }
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::{Budgeted, Claim, Limits};

    /// A cache of strings weighing their length.
    fn cache(budget: usize, largest: usize, entries: Option<usize>) -> Budgeted<String, String> {
        Budgeted::new(Limits { budget, largest, entries, weight: String::len })
    }

    #[test]
    fn the_least_recently_used_is_evicted_first() {
        let cache = cache(9, 9, None);
        cache.insert("a".into(), &"aaa".into());
        cache.insert("b".into(), &"bbb".into());
        cache.insert("c".into(), &"ccc".into());
        cache.get("a");

        let evicted = cache.insert("d".into(), &"ddd".into());

        assert_eq!(evicted, ["bbb"]);
        assert_eq!(cache.held_by_recency(), ["d", "a", "c"]);
    }

    #[test]
    fn the_entry_limit_evicts_as_the_budget_does() {
        let cache = cache(100, 100, Some(2));
        cache.insert("a".into(), &"a".into());
        cache.insert("b".into(), &"b".into());
        cache.insert("c".into(), &"c".into());

        assert_eq!(cache.held_by_recency(), ["c", "b"]);
    }

    #[test]
    fn a_value_over_the_largest_is_not_kept_and_evicts_nothing() {
        let cache = cache(10, 4, None);
        cache.insert("a".into(), &"aaaa".into());

        assert!(cache.insert("huge".into(), &"hhhhh".into()).is_empty());
        assert_eq!(cache.held_by_recency(), ["a"]);
    }

    #[test]
    fn a_peek_does_not_change_what_is_evicted_next() {
        let cache = cache(100, 100, None);
        cache.insert("a".into(), &"a".into());
        cache.insert("b".into(), &"b".into());

        assert_eq!(cache.peek("a").as_deref(), Some("a"));
        assert_eq!(cache.held_by_recency(), ["b", "a"]);
    }

    #[test]
    fn a_value_can_be_kept_under_another_key_than_the_one_claimed() {
        let cache = cache(100, 100, None);
        let Some(Claim::Produce(job)) = cache.claim_once("asked") else { panic!("nothing was held") };

        job.keep_as("read".into(), &"value".into());

        assert_eq!(cache.held_by_recency(), ["read"]);
        assert!(cache.none_producing(), "the claim on the key asked for was not released");
    }

    #[test]
    fn a_waiter_whose_producer_kept_nothing_claims_or_not_as_asked() {
        let cache = cache(100, 100, None);
        let Some(Claim::Produce(job)) = cache.claim_once("a") else { panic!("nothing was held") };

        std::thread::scope(|scope| {
            let once = scope.spawn(|| cache.claim_once("a").is_none());
            // Let the waiter reach its wait, then fail.
            std::thread::sleep(std::time::Duration::from_millis(50));
            drop(job);
            assert!(once.join().unwrap(), "a waiter that asked not to claim claimed");
        });

        let Some(Claim::Produce(job)) = cache.claim_once("a") else { panic!("nothing was held") };
        std::thread::scope(|scope| {
            let claiming = scope.spawn(|| matches!(cache.claim("a"), Claim::Produce(_)));
            std::thread::sleep(std::time::Duration::from_millis(50));
            drop(job);
            assert!(claiming.join().unwrap(), "a waiter did not claim the job its producer dropped");
        });
    }
}
