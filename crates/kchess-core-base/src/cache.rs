use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

use crate::tasks::lock;

pub struct TtlCache<V> {
    entries: Mutex<HashMap<String, Entry<V>>>,
    lifetime: Duration,
    capacity: usize,
}

struct Entry<V> {
    value: V,
    stored: Instant,
    used: Instant,
}

impl<V: Clone> TtlCache<V> {
    pub fn new(lifetime: Duration, capacity: usize) -> TtlCache<V> {
        TtlCache {
            entries: Mutex::new(HashMap::new()),
            lifetime,
            capacity,
        }
    }

    pub fn get(&self, key: &str) -> Option<V> {
        let mut entries = lock(&self.entries);
        let entry = entries.get_mut(key)?;
        if entry.stored.elapsed() >= self.lifetime {
            entries.remove(key);
            return None;
        }
        entry.used = Instant::now();
        Some(entry.value.clone())
    }

    pub fn insert(&self, key: String, value: V) {
        let mut entries = lock(&self.entries);
        if entries.len() >= self.capacity
            && !entries.contains_key(&key)
            && let Some(least_used) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone())
        {
            entries.remove(&least_used);
        }
        let now = Instant::now();
        entries.insert(
            key,
            Entry {
                value,
                stored: now,
                used: now,
            },
        );
    }

    pub fn remove(&self, key: &str) {
        lock(&self.entries).remove(key);
    }

    pub fn clear(&self) {
        lock(&self.entries).clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_entry_lasts_its_lifetime_on_the_paused_clock() {
        let cache = TtlCache::new(Duration::from_secs(60), 4);
        cache.insert("key".into(), 1);
        tokio::time::advance(Duration::from_secs(59)).await;
        assert_eq!(cache.get("key"), Some(1));
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(cache.get("key"), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_cache_lets_the_least_recently_used_entry_go() {
        let cache = TtlCache::new(Duration::from_secs(60), 2);
        cache.insert("first".into(), 1);
        tokio::time::advance(Duration::from_secs(1)).await;
        cache.insert("second".into(), 2);
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(cache.get("first"), Some(1));
        cache.insert("third".into(), 3);
        assert_eq!(cache.get("second"), None);
        assert_eq!(cache.get("first"), Some(1));
        assert_eq!(cache.get("third"), Some(3));
        cache.insert("third".into(), 4);
        assert_eq!(cache.get("first"), Some(1));
        assert_eq!(cache.get("third"), Some(4));
    }

    #[tokio::test]
    async fn an_entry_removed_or_cleared_is_gone() {
        let cache = TtlCache::new(Duration::from_secs(60), 4);
        cache.insert("one".into(), 1);
        cache.insert("two".into(), 2);
        cache.remove("one");
        assert_eq!(cache.get("one"), None);
        assert_eq!(cache.get("two"), Some(2));
        cache.clear();
        assert_eq!(cache.get("two"), None);
    }
}
