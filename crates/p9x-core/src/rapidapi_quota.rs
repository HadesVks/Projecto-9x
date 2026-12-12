use crate::util::atomic_write_json;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RATE_LIMIT_COOLDOWN_SECONDS: f64 = 60.0;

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
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Shared RapidAPI quota meter & 429 circuit breaker (`tiktok/logs/rapidapi_quota.json`).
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
        let secs = seconds.unwrap_or(RATE_LIMIT_COOLDOWN_SECONDS);
        let target = Self::now_epoch() + secs;
        if let Ok(mut guard) = self.state.lock() {
            let current = guard.rate_limited_until.unwrap_or(0.0);
            let until = current.max(target);
            guard.rate_limited_until = Some((until * 100.0).round() / 100.0);
            let _ = atomic_write_json(&self.path, &*guard, None);
        }
    }

    pub fn clear_rate_limit(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.rate_limited_until = None;
            let _ = atomic_write_json(&self.path, &*guard, None);
        }
    }

    pub fn rate_limit_wait_seconds(&self) -> f64 {
        let snap = self.snapshot();
        let until = snap.rate_limited_until.unwrap_or(0.0);
        let diff = until - Self::now_epoch();
        if diff > 0.0 { diff } else { 0.0 }
    }
}
