//! Small, count-bounded memo tables. Like the still-body cache, a hit is
//! use, and a new entry evicts only the least recently used one. Explicit
//! invalidation remains the caller's decision, never an effect of capacity.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

/// This is a cache, never a place to keep a receipt that cannot be rebuilt.
/// Lookups are O(1); choosing a victim scans only the bounded set on a miss.
pub struct RecentCache<K, V> {
    capacity: usize,
    clock: u128,
    entries: HashMap<K, (u128, V)>,
}

impl<K: Eq + Hash + Clone, V> RecentCache<K, V> {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0);
        Self { capacity, clock: 0, entries: HashMap::new() }
    }

    pub fn get<Q: ?Sized + Hash + Eq>(&mut self, key: &Q) -> Option<&V> where K: Borrow<Q> {
        let (used, value) = self.entries.get_mut(key)?;
        self.clock += 1;
        *used = self.clock;
        Some(value)
    }

    pub fn insert(&mut self, key: K, value: V) {
        self.clock += 1;
        if self.entries.len() >= self.capacity && !self.entries.contains_key(&key)
            && let Some(oldest) = self.entries.iter().min_by_key(|(_, (used, _))| *used).map(|(key, _)| key.clone())
        {
            self.entries.remove(&oldest);
        }
        self.entries.insert(key, (self.clock, value));
    }

    pub fn remove<Q: ?Sized + Hash + Eq>(&mut self, key: &Q) where K: Borrow<Q> {
        self.entries.remove(key);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.clock = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn job242_recent_cache_hits_and_replacements_keep_one_victim_and_explicit_clear() {
        let mut cache = RecentCache::new(3);
        cache.insert("one", 1);
        cache.insert("two", 2);
        cache.insert("three", 3);
        assert_eq!(cache.get("one"), Some(&1));
        cache.insert("four", 4);
        assert_eq!(cache.entries.len(), 3);
        assert_eq!(cache.get("two"), None, "only the least recently used entry goes");
        assert_eq!(cache.get("one"), Some(&1));
        cache.insert("one", 5);
        assert_eq!(cache.entries.len(), 3, "replacing the present value does not evict");
        assert_eq!(cache.get("one"), Some(&5));
        assert_eq!(cache.get("three"), Some(&3));
        assert_eq!(cache.get("four"), Some(&4));
        cache.remove("three");
        assert_eq!(cache.get("three"), None);
        assert_eq!(cache.get("four"), Some(&4));
        cache.clear();
        assert_eq!(cache.get("four"), None);
        assert_eq!(cache.get("one"), None);
    }
}
