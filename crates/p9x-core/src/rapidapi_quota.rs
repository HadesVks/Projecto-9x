use crate::util::atomic_write_json;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RATE_LIMIT_COOLDOWN_SECONDS: f64 = 60.0;
pub const MAX_RATE_LIMIT_COOLDOWN_SECONDS: f64 = 300.0;
pub const DEFAULT_ACTIVE_ROOM_RESERVE: u64 = 25;

/// Logical signer operation tracked in quota telemetry (never logs keys or secrets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignerOperation {
    Start,
    Heartbeat,
    SignSingle,
    SignBatch,
    CacheHit,
    Reconnect,
    RateLimited429,
}

impl SignerOperation {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Heartbeat => "heartbeat",
            Self::SignSingle => "sign_single",
            Self::SignBatch => "sign_batch",
            Self::CacheHit => "cache_hit",
            Self::Reconnect => "reconnect",
            Self::RateLimited429 => "rate_limited_429",
        }
    }
}

/// Admission priority for RapidAPI signer calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignerPriority {
    /// Already live room (heartbeat, renew, reconnect): allowed to draw from reserve.
    ActiveRoom,
    /// New room launch or ad-hoc probe: deferred when remaining quota <= reserve.
    NewRoom,
}

/// Admission policy protecting active LIVE rooms from quota exhaustion and 429 storms.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RapidApiBudgetPolicy {
    pub active_room_reserve: u64,
    pub base_429_backoff_secs: f64,
    pub max_429_backoff_secs: f64,
}

impl Default for RapidApiBudgetPolicy {
    fn default() -> Self {
        let active_room_reserve = std::env::var("P9X_RAPIDAPI_ACTIVE_RESERVE")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(DEFAULT_ACTIVE_ROOM_RESERVE);
        Self {
            active_room_reserve,
            base_429_backoff_secs: RATE_LIMIT_COOLDOWN_SECONDS,
            max_429_backoff_secs: MAX_RATE_LIMIT_COOLDOWN_SECONDS,
        }
    }
}

/// Explicit reason when a signer call is denied by admission control.
#[derive(Debug, Clone, PartialEq)]
pub enum SignerAdmissionDenied {
    RateLimited { wait_secs: f64 },
    ReserveProtected { remaining: u64, reserve: u64 },
    QuotaExhausted,
}

impl std::fmt::Display for SignerAdmissionDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RateLimited { wait_secs } => write!(
                f,
                "RapidAPI signer rate-limited (429 backoff); pausing requests for {}s",
                (*wait_secs as u64) + 1
            ),
            Self::ReserveProtected { remaining, reserve } => write!(
                f,
                "RapidAPI quota reserve active (remaining={remaining} <= reserve={reserve}); deferring new room to protect active LIVE rooms"
            ),
            Self::QuotaExhausted => write!(
                f,
                "RapidAPI quota exhausted (remaining=0); refusing signer request"
            ),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SignerOpStats {
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub errors: u64,
    #[serde(default)]
    pub total_latency_ms: u64,
    #[serde(default)]
    pub avg_latency_ms: u64,
    #[serde(default)]
    pub max_latency_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RapidApiQuotaData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limited_until: Option<f64>,
    #[serde(default)]
    pub consecutive_429: u32,
    #[serde(default)]
    pub deferred_new_rooms: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub operations: BTreeMap<String, SignerOpStats>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Shared RapidAPI quota meter, admission guard & 429 circuit breaker (`tiktok/logs/rapidapi_quota.json`).
pub struct RapidApiQuotaStore {
    path: PathBuf,
    state: Mutex<RapidApiQuotaData>,
}

impl RapidApiQuotaStore {
    pub fn new(path: PathBuf) -> Self {
        let initial = Self::load_from_disk(&path).unwrap_or_default();
        Self {
            path,
            state: Mutex::new(initial),
        }
    }

    fn load_from_disk(path: &PathBuf) -> Option<RapidApiQuotaData> {
        let text = fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn now_epoch() -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }

    pub fn snapshot(&self) -> RapidApiQuotaData {
        if let Some(disk) = Self::load_from_disk(&self.path) {
            if let Ok(mut guard) = self.state.lock() {
                *guard = disk.clone();
            }
            return disk;
        }
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Check whether a signer call is admitted under current 429 backoff and active-room reserve.
    pub fn check_admission(
        &self,
        priority: SignerPriority,
        policy: &RapidApiBudgetPolicy,
    ) -> Result<(), SignerAdmissionDenied> {
        let snap = self.snapshot();
        let wait = snap.rate_limited_until.unwrap_or(0.0) - Self::now_epoch();
        if wait > 0.0 {
            return Err(SignerAdmissionDenied::RateLimited { wait_secs: wait });
        }

        if let Some(remaining) = snap.remaining {
            if remaining == 0 {
                return Err(SignerAdmissionDenied::QuotaExhausted);
            }
            if priority == SignerPriority::NewRoom && remaining <= policy.active_room_reserve {
                if let Ok(mut guard) = self.state.lock() {
                    guard.deferred_new_rooms = guard.deferred_new_rooms.saturating_add(1);
                    let _ = atomic_write_json(&self.path, &*guard, None);
                }
                return Err(SignerAdmissionDenied::ReserveProtected {
                    remaining,
                    reserve: policy.active_room_reserve,
                });
            }
        }
        Ok(())
    }

    /// Record operation count and latency without storing any credentials or payloads.
    pub fn record_operation(&self, op: SignerOperation, latency_ms: u64, ok: bool) {
        if let Ok(mut guard) = self.state.lock() {
            let entry = guard.operations.entry(op.as_str().to_string()).or_default();
            entry.count = entry.count.saturating_add(1);
            if !ok {
                entry.errors = entry.errors.saturating_add(1);
            }
            entry.total_latency_ms = entry.total_latency_ms.saturating_add(latency_ms);
            entry.avg_latency_ms = entry.total_latency_ms / entry.count.max(1);
            entry.max_latency_ms = entry.max_latency_ms.max(latency_ms);
            guard.updated_at = Some((Self::now_epoch() * 100.0).round() / 100.0);
            let _ = atomic_write_json(&self.path, &*guard, None);
        }
    }

    pub fn update_from_headers(&self, headers: &reqwest::header::HeaderMap, source: &str) {
        let parse_u64 = |name: &str| -> Option<u64> {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
        };
        let limit = parse_u64("x-ratelimit-requests-limit");
        let remaining = parse_u64("x-ratelimit-requests-remaining");
        let reset = parse_u64("x-ratelimit-requests-reset");
        if limit.is_none() && remaining.is_none() && reset.is_none() {
            return;
        }
        if let Ok(mut guard) = self.state.lock() {
            if let Some(v) = limit {
                guard.limit = Some(v);
            }
            if let Some(v) = remaining {
                guard.remaining = Some(v);
            }
            if let Some(v) = reset {
                guard.reset = Some(v);
            }
            guard.updated_at = Some((Self::now_epoch() * 100.0).round() / 100.0);
            guard.source = Some(source.to_string());
            let _ = atomic_write_json(&self.path, &*guard, None);
        }
    }

    pub fn note_rate_limited(&self, seconds: Option<f64>) {
        let policy = RapidApiBudgetPolicy::default();
        let _ = self.note_rate_limited_backoff(seconds, &policy);
    }

    /// Apply coordinated exponential backoff on HTTP 429 and persist `rate_limited_until`.
    pub fn note_rate_limited_backoff(
        &self,
        retry_after_secs: Option<f64>,
        policy: &RapidApiBudgetPolicy,
    ) -> f64 {
        let mut applied_secs = policy.base_429_backoff_secs;
        if let Ok(mut guard) = self.state.lock() {
            let exp_factor = 1_u32.checked_shl(guard.consecutive_429.min(4)).unwrap_or(16) as f64;
            let computed = (policy.base_429_backoff_secs * exp_factor)
                .min(policy.max_429_backoff_secs);
            applied_secs = retry_after_secs
                .map(|r| r.max(computed).min(policy.max_429_backoff_secs))
                .unwrap_or(computed);
            guard.consecutive_429 = guard.consecutive_429.saturating_add(1);
            let target = Self::now_epoch() + applied_secs;
            let current = guard.rate_limited_until.unwrap_or(0.0);
            let until = current.max(target);
            guard.rate_limited_until = Some((until * 100.0).round() / 100.0);

            let entry = guard
                .operations
                .entry(SignerOperation::RateLimited429.as_str().to_string())
                .or_default();
            entry.count = entry.count.saturating_add(1);
            entry.errors = entry.errors.saturating_add(1);
            let _ = atomic_write_json(&self.path, &*guard, None);
        }
        applied_secs
    }

    pub fn clear_rate_limit(&self) {
        if let Ok(mut guard) = self.state.lock()
            && (guard.rate_limited_until.is_some() || guard.consecutive_429 > 0)
        {
            guard.rate_limited_until = None;
            guard.consecutive_429 = 0;
            let _ = atomic_write_json(&self.path, &*guard, None);
        }
    }

    pub fn rate_limit_wait_seconds(&self) -> f64 {
        let snap = self.snapshot();
        let until = snap.rate_limited_until.unwrap_or(0.0);
        let diff = until - Self::now_epoch();
        if diff > 0.0 { diff } else { 0.0 }
    }

    /// JSON telemetry summary safe for API exposure (zero secrets).
    pub fn telemetry_snapshot(&self, policy: &RapidApiBudgetPolicy) -> serde_json::Value {
        let snap = self.snapshot();
        let wait_secs = (snap.rate_limited_until.unwrap_or(0.0) - Self::now_epoch()).max(0.0);
        let reserve_active = snap
            .remaining
            .is_some_and(|r| r <= policy.active_room_reserve);
        serde_json::json!({
            "limit": snap.limit,
            "remaining": snap.remaining,
            "reset": snap.reset,
            "updatedAt": snap.updated_at,
            "source": snap.source,
            "rateLimitWaitSeconds": (wait_secs * 100.0).round() / 100.0,
            "consecutive429": snap.consecutive_429,
            "activeRoomReserve": policy.active_room_reserve,
            "reserveActive": reserve_active,
            "deferredNewRooms": snap.deferred_new_rooms,
            "operations": snap.operations,
        })
    }
}
