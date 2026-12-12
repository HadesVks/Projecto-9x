use chrono::Utc;
use p9x_core::{P9xResult, atomic_write_json};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeAnalyticsTotals {
    #[serde(default)]
    pub subscribers: u64,
    #[serde(default)]
    pub views: u64,
    #[serde(default)]
    pub likes: u64,
    #[serde(default)]
    pub comments: u64,
    #[serde(default)]
    pub videos: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeChannelMetrics {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub subscribers: u64,
    #[serde(default)]
    pub total_views: u64,
    #[serde(default)]
    pub total_likes: u64,
    #[serde(default)]
    pub total_comments: u64,
    #[serde(default)]
    pub avg_views: u64,
    #[serde(default)]
    pub engagement_rate: f64,
    #[serde(default)]
    pub video_count: u64,
    #[serde(default)]
    pub top_video: Option<serde_json::Value>,
    #[serde(default)]
    pub videos: Vec<serde_json::Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeAnalyticsSnapshot {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub from_cache: bool,
    #[serde(default)]
    pub fetched_at: String,
    #[serde(default)]
    pub fetched_at_epoch: f64,
    #[serde(default)]
    pub totals: YouTubeAnalyticsTotals,
    #[serde(default)]
    pub channels: Vec<YouTubeChannelMetrics>,
    #[serde(default)]
    pub auto_tune: Option<serde_json::Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

pub struct YouTubeAnalyticsStore {
    cache_path: PathBuf,
    ttl_sec: f64,
}

impl YouTubeAnalyticsStore {
    pub fn new(cache_path: PathBuf, ttl_sec: f64) -> Self {
        Self {
            cache_path,
            ttl_sec,
        }
    }

    fn now_epoch() -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }

    pub fn load_cached(&self) -> Option<YouTubeAnalyticsSnapshot> {
        let text = fs::read_to_string(&self.cache_path).ok()?;
        let mut snap: YouTubeAnalyticsSnapshot = serde_json::from_str(&text).ok()?;
        snap.from_cache = true;
        Some(snap)
    }

    pub fn is_fresh(&self, snap: &YouTubeAnalyticsSnapshot) -> bool {
        (Self::now_epoch() - snap.fetched_at_epoch) < self.ttl_sec
    }

    pub fn save_snapshot(&self, mut snap: YouTubeAnalyticsSnapshot) -> P9xResult<YouTubeAnalyticsSnapshot> {
        snap.fetched_at = Utc::now().to_rfc3339();
        snap.fetched_at_epoch = Self::now_epoch();
        snap.from_cache = false;
        atomic_write_json(&self.cache_path, &snap, None)?;
        Ok(snap)
    }
}
