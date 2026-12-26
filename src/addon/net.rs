use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

pub(crate) const ADDON_CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
pub(crate) const META_HEDGE_DELAY: Duration = Duration::from_millis(250);

const BREAKER_FAILURE_THRESHOLD: u32 = 2;
const BREAKER_COOLDOWN: Duration = Duration::from_secs(30);
const HEDGE_DEPRIORITIZE_THRESHOLD: u32 = 2;
const HEDGE_DEPRIORITIZE_DURATION: Duration = Duration::from_secs(30);
const MAX_TRACKED_ADDONS: usize = 256;
const MAX_CACHE_ENTRIES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum FetchKind {
    Manifest,
    Directory,
    Catalog,
    Meta,
    Stream,
    ReleaseStream,
    Subtitles,
}

impl FetchKind {
    pub(crate) const fn timeout(self) -> Duration {
        match self {
            Self::Manifest => Duration::from_secs(10),
            Self::Directory => Duration::from_secs(12),
            Self::Catalog => Duration::from_secs(10),
            Self::Meta => Duration::from_secs(8),
            Self::Stream => Duration::from_secs(15),
            Self::ReleaseStream => Duration::from_secs(8),
            Self::Subtitles => Duration::from_secs(7),
        }
    }

    pub(crate) const fn cache_ttl(self) -> Option<Duration> {
        match self {
            Self::Manifest | Self::ReleaseStream => None,
            Self::Directory => Some(Duration::from_secs(300)),
            Self::Catalog => Some(Duration::from_secs(180)),
            Self::Meta => Some(Duration::from_secs(300)),
            Self::Stream => Some(Duration::from_secs(45)),
            Self::Subtitles => Some(Duration::from_secs(60)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BreakerDecision {
    Allow,
    AllowHalfOpenProbe,
    RejectOpen,
}

#[derive(Clone, Debug, Default)]
struct AddonHealth {
    consecutive_failures: u32,
    open_until: Option<Instant>,
    half_open_probe_in_flight: bool,
    slow_hedges: u32,
    deprioritized_until: Option<Instant>,
}

pub(crate) struct CircuitBreaker {
    cooldown: Duration,
    deprioritize_duration: Duration,
    entries: Mutex<HashMap<String, AddonHealth>>,
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self::with_durations(BREAKER_COOLDOWN, HEDGE_DEPRIORITIZE_DURATION)
    }
}

impl CircuitBreaker {
    pub(crate) fn with_durations(cooldown: Duration, deprioritize_duration: Duration) -> Self {
        Self {
            cooldown,
            deprioritize_duration,
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn check(&self, key: &str, now: Instant) -> BreakerDecision {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = guard.get_mut(key) else {
            return BreakerDecision::Allow;
        };
        if let Some(until) = entry.open_until {
            if now < until {
                return BreakerDecision::RejectOpen;
            }
            if entry.half_open_probe_in_flight {
                return BreakerDecision::RejectOpen;
            }
            entry.half_open_probe_in_flight = true;
            return BreakerDecision::AllowHalfOpenProbe;
        }
        BreakerDecision::Allow
    }

    pub(crate) fn health_rank(&self, key: &str, now: Instant) -> u8 {
        let guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = guard.get(key) else {
            return 0;
        };
        if entry.open_until.is_some_and(|until| now < until) || entry.half_open_probe_in_flight {
            2
        } else if entry.deprioritized_until.is_some_and(|until| now < until) {
            1
        } else {
            0
        }
    }

    pub(crate) fn is_open(&self, key: &str, now: Instant) -> bool {
        let guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(key)
            .is_some_and(|entry| entry.open_until.is_some_and(|until| now < until))
    }

    pub(crate) fn record_success(&self, key: &str) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(key) {
            entry.consecutive_failures = 0;
            entry.open_until = None;
            entry.half_open_probe_in_flight = false;
            entry.slow_hedges = 0;
            entry.deprioritized_until = None;
        }
    }

    pub(crate) fn record_reachable_client_error(&self, key: &str) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(key) {
            entry.consecutive_failures = 0;
            entry.open_until = None;
            entry.half_open_probe_in_flight = false;
        }
    }

    pub(crate) fn record_failure(&self, key: &str, is_timeout: bool, now: Instant) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.contains_key(key) && guard.len() >= MAX_TRACKED_ADDONS {
            guard.retain(|_, v| {
                v.open_until.is_some_and(|until| now < until)
                    || v.deprioritized_until.is_some_and(|until| now < until)
            });
            if guard.len() >= MAX_TRACKED_ADDONS {
                guard.clear();
            }
        }
        let entry = guard.entry(key.to_owned()).or_default();
        entry.half_open_probe_in_flight = false;
        if is_timeout {
            entry.consecutive_failures = BREAKER_FAILURE_THRESHOLD;
        } else {
            entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
        }
        if entry.consecutive_failures >= BREAKER_FAILURE_THRESHOLD {
            entry.open_until = Some(now + self.cooldown);
        }
    }

    pub(crate) fn record_hedge_loss(&self, key: &str, now: Instant) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.contains_key(key) && guard.len() >= MAX_TRACKED_ADDONS {
            guard.clear();
        }
        let entry = guard.entry(key.to_owned()).or_default();
        entry.slow_hedges = entry.slow_hedges.saturating_add(1);
        if entry.slow_hedges >= HEDGE_DEPRIORITIZE_THRESHOLD {
            entry.deprioritized_until = Some(now + self.deprioritize_duration);
        }
    }

    pub(crate) fn release_probe(&self, key: &str) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(key) {
            entry.half_open_probe_in_flight = false;
        }
    }

    pub(crate) fn reset_key(&self, key: &str) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(key);
    }

    #[cfg(test)]
    pub(crate) fn clear(&self) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    kind: FetchKind,
    url: String,
}

struct CacheEntry {
    value: Arc<Value>,
    expires_at: Instant,
    last_used: Instant,
}

struct InFlight {
    state: Mutex<Option<Result<Arc<Value>, String>>>,
    condvar: Condvar,
}

#[derive(Default)]
struct CacheState {
    entries: HashMap<CacheKey, CacheEntry>,
    in_flight: HashMap<CacheKey, Arc<InFlight>>,
}

pub(crate) struct ResponseCache {
    max_entries: usize,
    ttl_override: Option<Duration>,
    state: Mutex<CacheState>,
}

impl Default for ResponseCache {
    fn default() -> Self {
        Self::new(MAX_CACHE_ENTRIES, None)
    }
}

struct InFlightGuard<'a> {
    cache: &'a ResponseCache,
    key: CacheKey,
    slot: Arc<InFlight>,
    completed: bool,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        {
            let mut guard = self.cache.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard
                .in_flight
                .get(&self.key)
                .is_some_and(|existing| Arc::ptr_eq(existing, &self.slot))
            {
                guard.in_flight.remove(&self.key);
            }
        }
        let mut slot_guard = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
        if slot_guard.is_none() {
            *slot_guard = Some(Err("Add-on request interrupted".to_owned()));
        }
        self.slot.condvar.notify_all();
    }
}

impl ResponseCache {
    pub(crate) fn new(max_entries: usize, ttl_override: Option<Duration>) -> Self {
        Self {
            max_entries: max_entries.max(1),
            ttl_override,
            state: Mutex::new(CacheState::default()),
        }
    }

    fn effective_ttl(&self, kind: FetchKind) -> Option<Duration> {
        let base = kind.cache_ttl()?;
        Some(self.ttl_override.unwrap_or(base))
    }

    pub(crate) fn get_cached(&self, kind: FetchKind, url: &str, now: Instant) -> Option<Arc<Value>> {
        self.effective_ttl(kind)?;
        let key = CacheKey {
            kind,
            url: url.to_owned(),
        };
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let valid = guard
            .entries
            .get(&key)
            .is_some_and(|entry| entry.expires_at > now);
        if valid {
            let entry = guard.entries.get_mut(&key)?;
            entry.last_used = now;
            return Some(Arc::clone(&entry.value));
        }
        guard.entries.remove(&key);
        None
    }

    pub(crate) fn fetch_or_coalesce(
        &self,
        kind: FetchKind,
        url: &str,
        bypass_cache: bool,
        fetcher: impl FnOnce() -> Result<Value, String>,
    ) -> Result<Arc<Value>, String> {
        let Some(ttl) = (!bypass_cache).then(|| self.effective_ttl(kind)).flatten() else {
            return fetcher().map(Arc::new);
        };
        let key = CacheKey {
            kind,
            url: url.to_owned(),
        };
        let waiter_or_leader = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let hit = guard
                .entries
                .get_mut(&key)
                .filter(|entry| entry.expires_at > now)
                .map(|entry| {
                    entry.last_used = now;
                    Arc::clone(&entry.value)
                });
            if let Some(value) = hit {
                return Ok(value);
            }
            guard.entries.remove(&key);
            if let Some(existing) = guard.in_flight.get(&key) {
                Err(Arc::clone(existing))
            } else {
                let slot = Arc::new(InFlight {
                    state: Mutex::new(None),
                    condvar: Condvar::new(),
                });
                guard.in_flight.insert(key.clone(), Arc::clone(&slot));
                Ok(slot)
            }
        };

        let slot = match waiter_or_leader {
            Ok(slot) => slot,
            Err(existing) => {
                let mut result_guard = existing.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(res) = result_guard.as_ref() {
                        return res.clone();
                    }
                    result_guard = existing
                        .condvar
                        .wait(result_guard)
                        .unwrap_or_else(|e| e.into_inner());
                }
            }
        };

        let mut in_flight_guard = InFlightGuard {
            cache: self,
            key: key.clone(),
            slot: Arc::clone(&slot),
            completed: false,
        };
        let fetched = fetcher().map(Arc::new);
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard
                .in_flight
                .get(&key)
                .is_some_and(|existing| Arc::ptr_eq(existing, &slot))
            {
                guard.in_flight.remove(&key);
            }
            if let Ok(value) = &fetched {
                let now = Instant::now();
                if guard.entries.len() >= self.max_entries {
                    guard.entries.retain(|_, entry| entry.expires_at > now);
                }
                while guard.entries.len() >= self.max_entries {
                    let oldest_key = guard
                        .entries
                        .iter()
                        .min_by_key(|(_, entry)| entry.last_used)
                        .map(|(k, _)| k.clone());
                    let Some(evict) = oldest_key else {
                        break;
                    };
                    guard.entries.remove(&evict);
                }
                guard.entries.insert(
                    key,
                    CacheEntry {
                        value: Arc::clone(value),
                        expires_at: now + ttl,
                        last_used: now,
                    },
                );
            }
        }
        {
            let mut slot_guard = slot.state.lock().unwrap_or_else(|e| e.into_inner());
            *slot_guard = Some(fetched.clone());
            slot.condvar.notify_all();
        }
        in_flight_guard.completed = true;
        fetched
    }

    pub(crate) fn invalidate(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.entries.clear();
    }
}
