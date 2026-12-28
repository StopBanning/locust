//! Recency for two kinds of disposable view cache: the cached drawing of a
//! chunk, and state kept by mounted handlers. The latter must not be replaced
//! under a still-mounted handler even if other views fill the table.
use std::collections::HashMap;
use std::hash::Hash;

pub(crate) struct Kept<K, V> {
    cap: usize,
    clock: u128,
    entries: HashMap<K, (u128, V)>,
}

impl<K: Eq + Hash + Clone, V: Clone> Kept<K, V> {
    pub(crate) fn new(cap: usize) -> Self {
        Self { cap, clock: 0, entries: HashMap::new() }
    }

    pub(crate) fn get(&mut self, key: &K) -> Option<V> {
        let (used, value) = self.entries.get_mut(key)?;
        self.clock += 1;
        *used = self.clock;
        Some(value.clone())
    }

    pub(crate) fn put(&mut self, key: K, value: V) {
        self.clock += 1;
        self.entries.insert(key, (self.clock, value));
    }

    /// The cap can be exceeded only by still-owned view state. Trim on both
    /// hits and misses so once those views depart the next use reclaims it.
    /// A live value is never disconnected from its own callbacks.
    pub(crate) fn trim(&mut self, can_discard: impl Fn(&V) -> bool) {
        while self.entries.len() > self.cap {
            let Some(key) = self.entries.iter().filter(|(_, (_, value))| can_discard(value))
                .min_by_key(|(_, (used, _))| *used).map(|(key, _)| key.clone())
            else { break };
            self.entries.remove(&key);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.clock = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    #[test]
    fn job242_state_with_live_handlers_exceeds_cap_only_until_its_owner_leaves() {
        let mut kept = Kept::new(2);
        let a = Rc::new(1);
        let b = Rc::new(2);
        let c = Rc::new(3);
        for (key,value) in [("a",a.clone()),("b",b.clone()),("c",c.clone())] {
            kept.put(key,value);
            kept.trim(|v| Rc::strong_count(v)==1);
        }
        assert_eq!(kept.entries.len(),3, "all three views are still mounted");
        drop(b);
        let active = kept.get(&"a").unwrap();
        kept.trim(|v| Rc::strong_count(v)==1);
        assert!(Rc::ptr_eq(&active,&a));
        assert_eq!(kept.entries.len(),2);
        assert!(kept.get(&"b").is_none(), "only the departed source is evicted");
        assert!(Rc::ptr_eq(&kept.get(&"c").unwrap(),&c));
    }

    #[test]
    fn job242_reclaim_all_departed_excess_on_the_next_use() {
        let mut kept=Kept::new(2);
        let owners=(0..6).map(Rc::new).collect::<Vec<_>>();
        for value in &owners { kept.put(**value, value.clone()); }
        kept.trim(|v|Rc::strong_count(v)==1);
        assert_eq!(kept.entries.len(),6);
        let keep_one=owners[0].clone();
        drop(owners);
        assert!(Rc::ptr_eq(&kept.get(&0).unwrap(),&keep_one));
        kept.trim(|v|Rc::strong_count(v)==1);
        assert_eq!(kept.entries.len(),2);
        assert!(Rc::ptr_eq(&kept.get(&0).unwrap(),&keep_one));
    }

    #[test]
    fn job242_drawing_cache_evicts_its_least_recently_used_chunk_only() {
        let mut kept = Kept::new(2);
        kept.put(1, "first");
        kept.put(2, "second");
        assert_eq!(kept.get(&1),Some("first"));
        kept.put(3,"next");
        kept.trim(|_|true);
        assert_eq!(kept.entries.len(),2);
        assert_eq!(kept.get(&2),None);
        assert_eq!(kept.get(&1),Some("first"));
        kept.clear();
        assert_eq!(kept.get(&1),None);
    }
}
