use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub struct TtlCache {
    entries: Mutex<HashMap<String, (Instant, Value)>>,
    ttl: Duration,
    max_entries: usize,
}

impl TtlCache {
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
            max_entries,
        }
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        let guard = self.entries.lock().ok()?;
        let (at, value) = guard.get(key)?;
        if at.elapsed() < self.ttl {
            Some(value.clone())
        } else {
            None
        }
    }

    pub fn insert(&self, key: String, value: Value) {
        let Ok(mut guard) = self.entries.lock() else {
            return;
        };
        if guard.len() >= self.max_entries {
            guard.retain(|_, (at, _)| at.elapsed() < self.ttl);
        }
        if guard.len() >= self.max_entries {
            if let Some((oldest, _)) = guard
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, (at, _))| (k.clone(), at))
            {
                guard.remove(&oldest);
            }
        }
        guard.insert(key, (Instant::now(), value));
    }

    pub fn invalidate(&self, key: &str) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.remove(key);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
    }

    pub fn prune(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.retain(|_, (at, _)| at.elapsed() < self.ttl);
        }
    }
}

pub struct RuntimeCaches {
    search: TtlCache,
    details: TtlCache,
    chapters: TtlCache,
    pages: TtlCache,
}

impl RuntimeCaches {
    pub fn new() -> Self {
        Self {
            search: TtlCache::new(Duration::from_secs(60), 256),
            details: TtlCache::new(Duration::from_secs(180), 128),
            chapters: TtlCache::new(Duration::from_secs(120), 256),
            pages: TtlCache::new(Duration::from_secs(120), 128),
        }
    }

    pub fn search(&self) -> &TtlCache {
        &self.search
    }

    pub fn details(&self) -> &TtlCache {
        &self.details
    }

    pub fn chapters(&self) -> &TtlCache {
        &self.chapters
    }

    pub fn pages(&self) -> &TtlCache {
        &self.pages
    }

    pub fn clear(&self) {
        self.search.clear();
        self.details.clear();
        self.chapters.clear();
        self.pages.clear();
    }
}

fn caches() -> &'static RuntimeCaches {
    static CACHES: OnceLock<RuntimeCaches> = OnceLock::new();
    CACHES.get_or_init(RuntimeCaches::new)
}

pub fn global() -> &'static RuntimeCaches {
    caches()
}

pub fn invalidate_all() {
    caches().clear();
}