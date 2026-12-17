use chrono::Utc;
use futures_util::future::join_all;
use p9x_core::{
    IsolatedCommandSpec, P9xError, P9xResult, WorkerRuntime, WorkerStage, YtDlpRuntime,
    atomic_write_json, global_resource_budget, run_isolated_command_with_manager,
};
use regex::Regex;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

pub const DEFAULT_ANALYTICS_CHANNELS: &[&str] = &["hades", "angel", "itskacks"];
pub const DEFAULT_ANALYTICS_TTL_SEC: f64 = 600.0;
pub const DEFAULT_ANALYTICS_MAX_VIDEOS: usize = 12;
pub const DEFAULT_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const DEFAULT_YOUTUBE_API_BASE: &str = "https://www.googleapis.com/youtube/v3";

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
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
    #[serde(default, skip_serializing_if = "is_false")]
    pub stale: bool,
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
    pub top_video: Option<Value>,
    #[serde(default)]
    pub videos: Vec<Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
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
    pub auto_tune: Option<Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

/// Configuration for the native Rust YouTube Analytics collector.
#[derive(Debug, Clone)]
pub struct YouTubeAnalyticsConfig {
    pub project_root: PathBuf,
    pub accounts_path: PathBuf,
    pub auto_tune_path: Option<PathBuf>,
    pub oauth_token_url: String,
    pub youtube_api_base: String,
    pub ytdlp_bin_override: Option<PathBuf>,
    pub node_bin_override: Option<PathBuf>,
    pub max_concurrency: usize,
    pub http_timeout_sec: u64,
    pub ytdlp_timeout_sec: u64,
    pub default_channels: Vec<String>,
}

impl Default for YouTubeAnalyticsConfig {
    fn default() -> Self {
        let kids_base = PathBuf::from("/home/hades/youtube_shorts_basura");
        Self {
            project_root: PathBuf::from("/home/hades/Proyectos/Projecto-9x"),
            accounts_path: kids_base.join("config/youtube_accounts.json"),
            auto_tune_path: Some(kids_base.join("data/auto_tune_state.json")),
            oauth_token_url: DEFAULT_OAUTH_TOKEN_URL.to_string(),
            youtube_api_base: DEFAULT_YOUTUBE_API_BASE.to_string(),
            ytdlp_bin_override: None,
            node_bin_override: None,
            max_concurrency: 3,
            http_timeout_sec: 15,
            ytdlp_timeout_sec: 45,
            default_channels: DEFAULT_ANALYTICS_CHANNELS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

impl YouTubeAnalyticsConfig {
    pub fn for_paths(project_root: PathBuf, kids_shorts_base_dir: &Path) -> Self {
        Self {
            project_root,
            accounts_path: kids_shorts_base_dir.join("config/youtube_accounts.json"),
            auto_tune_path: Some(kids_shorts_base_dir.join("data/auto_tune_state.json")),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
struct AccountEntry {
    youtube_channel_id: String,
    youtube_handle: String,
    channel_name: String,
    subscriber_count: Option<u64>,
    client_id: String,
    client_secret: String,
    refresh_token: String,
    access_token: String,
    oauth_expired: bool,
}

impl AccountEntry {
    fn from_value(v: &Value) -> Self {
        let str_field = |key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_string()
        };
        let subscriber_count = v.get("subscriber_count").and_then(|n| {
            n.as_u64()
                .or_else(|| n.as_i64().filter(|&i| i >= 0).map(|i| i as u64))
                .or_else(|| n.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        });
        Self {
            youtube_channel_id: str_field("youtube_channel_id"),
            youtube_handle: str_field("youtube_handle"),
            channel_name: str_field("channel_name"),
            subscriber_count,
            client_id: str_field("client_id"),
            client_secret: str_field("client_secret"),
            refresh_token: str_field("refresh_token"),
            access_token: str_field("access_token"),
            oauth_expired: v
                .get("oauth_expired")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    fn has_oauth_credentials(&self) -> bool {
        if self.oauth_expired {
            return false;
        }
        !self.access_token.is_empty()
            || (!self.client_id.is_empty()
                && !self.client_secret.is_empty()
                && !self.refresh_token.is_empty())
    }

    fn has_public_target(&self) -> bool {
        !self.youtube_channel_id.is_empty() || !self.youtube_handle.is_empty()
    }
}

#[derive(Debug, Clone)]
struct FetchedChannelData {
    source: String,
    subscriber_count: Option<u64>,
    channel_title: String,
    channel_id: String,
    videos: Vec<Value>,
}

#[derive(Debug, Clone)]
enum FetchFailureKind {
    Timeout,
    QuotaOrAuth,
    Other,
}

#[derive(Debug, Clone)]
struct FetchFailure {
    kind: FetchFailureKind,
    message: String,
}

pub struct YouTubeAnalyticsStore {
    cache_path: PathBuf,
    ttl_sec: f64,
    config: YouTubeAnalyticsConfig,
    http: reqwest::Client,
}

impl YouTubeAnalyticsStore {
    pub fn new(cache_path: PathBuf, ttl_sec: f64) -> Self {
        Self::with_config(cache_path, ttl_sec, YouTubeAnalyticsConfig::default())
    }

    pub fn with_config(
        cache_path: PathBuf,
        ttl_sec: f64,
        config: YouTubeAnalyticsConfig,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.http_timeout_sec.max(3)))
            .user_agent("Projecto9x-YouTubeAnalytics/3.0")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            cache_path,
            ttl_sec,
            config,
            http,
        }
    }

    pub fn config(&self) -> &YouTubeAnalyticsConfig {
        &self.config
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

    pub fn save_snapshot(
        &self,
        mut snap: YouTubeAnalyticsSnapshot,
    ) -> P9xResult<YouTubeAnalyticsSnapshot> {
        snap.fetched_at = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        snap.fetched_at_epoch = Self::now_epoch();
        snap.from_cache = false;
        atomic_write_json(&self.cache_path, &snap, None)?;
        Ok(snap)
    }

    /// Returns fresh cached analytics if valid and `force_refresh` is false;
    /// otherwise refreshes all configured channels with bounded concurrency.
    pub async fn get_or_refresh(
        &self,
        force_refresh: bool,
        max_videos: usize,
    ) -> P9xResult<YouTubeAnalyticsSnapshot> {
        let prev_cached = self.load_cached();
        if !force_refresh
            && let Some(cached) = prev_cached.as_ref()
            && !cached.channels.is_empty()
            && self.is_fresh(cached)
        {
            return Ok(cached.clone());
        }

        let max_videos = max_videos.clamp(1, 50);
        let prev_by_id: HashMap<String, YouTubeChannelMetrics> = prev_cached
            .map(|snap| {
                snap.channels
                    .into_iter()
                    .map(|ch| (ch.id.to_lowercase(), ch))
                    .collect()
            })
            .unwrap_or_default();

        let accounts = self.load_accounts();
        let channel_keys = self.ordered_channel_keys(&accounts);
        let semaphore = Arc::new(Semaphore::new(self.config.max_concurrency.max(1)));

        let futs = channel_keys.into_iter().map(|ch_key| {
            let acc = accounts.get(&ch_key).cloned().unwrap_or_default();
            let prev = prev_by_id.get(&ch_key.to_lowercase()).cloned();
            let sem = semaphore.clone();
            async move {
                let _permit = sem.acquire_owned().await.ok();
                self.collect_channel_stats(&ch_key, &acc, prev.as_ref(), max_videos)
                    .await
            }
        });

        let outcomes = join_all(futs).await;
        let mut channels = Vec::with_capacity(outcomes.len());
        let mut ok_count = 0usize;
        let mut timeout_errors = 0usize;
        let mut total_errors = 0usize;
        let mut error_summaries = Vec::new();

        for (metrics, failure) in outcomes {
            if metrics.ok {
                ok_count += 1;
            } else if let Some(fail) = failure {
                total_errors += 1;
                if matches!(fail.kind, FetchFailureKind::Timeout) {
                    timeout_errors += 1;
                }
                error_summaries.push(format!("{}: {}", metrics.id, fail.message));
            }
            channels.push(metrics);
        }

        if force_refresh && ok_count == 0 && total_errors > 0 {
            let detail = error_summaries.join(" | ");
            if timeout_errors == total_errors {
                return Err(P9xError::ServiceUnavailable(format!(
                    "La analítica de YouTube excedió el tiempo permitido: {detail}"
                )));
            }
            return Err(P9xError::BadGateway(format!(
                "No se pudo refrescar la analítica de YouTube: {detail}"
            )));
        }

        let totals = compute_totals(&channels);
        let auto_tune = compute_and_save_auto_tune(&channels, self.config.auto_tune_path.as_deref());
        let snapshot = YouTubeAnalyticsSnapshot {
            ok: true,
            from_cache: false,
            fetched_at: Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            fetched_at_epoch: Self::now_epoch(),
            totals,
            channels,
            auto_tune: Some(auto_tune),
            extra: HashMap::new(),
        };

        self.save_snapshot(snapshot)
    }

    fn load_accounts(&self) -> HashMap<String, AccountEntry> {
        let Ok(text) = fs::read_to_string(&self.config.accounts_path) else {
            return HashMap::new();
        };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) else {
            return HashMap::new();
        };
        map.into_iter()
            .filter_map(|(k, v)| {
                if v.is_object() {
                    Some((k, AccountEntry::from_value(&v)))
                } else {
                    None
                }
            })
            .collect()
    }

    fn ordered_channel_keys(&self, accounts: &HashMap<String, AccountEntry>) -> Vec<String> {
        let mut keys = self.config.default_channels.clone();
        let mut extras: Vec<String> = accounts
            .iter()
            .filter(|(k, acc)| {
                !keys.iter().any(|existing| existing.eq_ignore_ascii_case(k))
                    && (acc.has_public_target() || acc.has_oauth_credentials())
            })
            .map(|(k, _)| k.clone())
            .collect();
        extras.sort();
        keys.extend(extras);
        keys
    }

    async fn collect_channel_stats(
        &self,
        ch_key: &str,
        acc: &AccountEntry,
        prev_cached: Option<&YouTubeChannelMetrics>,
        max_videos: usize,
    ) -> (YouTubeChannelMetrics, Option<FetchFailure>) {
        let fallback_name = if acc.channel_name.is_empty() {
            title_case(ch_key)
        } else {
            acc.channel_name.clone()
        };

        if !acc.has_public_target() && !acc.has_oauth_credentials() {
            let err = FetchFailure {
                kind: FetchFailureKind::Other,
                message: "Canal sin youtube_channel_id ni handle configurado.".into(),
            };
            return (
                degraded_channel_metrics(ch_key, &fallback_name, acc, prev_cached, &err.message),
                Some(err),
            );
        }

        let mut oauth_error: Option<FetchFailure> = None;
        if acc.has_oauth_credentials() {
            match self.fetch_channel_via_oauth(ch_key, acc, max_videos).await {
                Ok(fetched) => {
                    return (
                        build_ok_channel_metrics(ch_key, &fallback_name, acc, fetched),
                        None,
                    );
                }
                Err(fail) => {
                    tracing::warn!(
                        channel = ch_key,
                        "YouTube Data API v3 falló ({}); intentando fallback yt-dlp si aplica",
                        fail.message
                    );
                    oauth_error = Some(fail);
                }
            }
        }

        if acc.has_public_target() {
            match self
                .fetch_channel_via_ytdlp(ch_key, &acc.youtube_channel_id, &acc.youtube_handle, max_videos)
                .await
            {
                Ok(fetched) => {
                    let mut metrics = build_ok_channel_metrics(ch_key, &fallback_name, acc, fetched);
                    if let Some(ref oauth_fail) = oauth_error {
                        metrics.extra.insert(
                            "oauthFallbackReason".into(),
                            Value::String(oauth_fail.message.clone()),
                        );
                    }
                    return (metrics, None);
                }
                Err(ytdlp_fail) => {
                    let combined = match oauth_error {
                        Some(of) => FetchFailure {
                            kind: match (&of.kind, &ytdlp_fail.kind) {
                                (FetchFailureKind::Timeout, FetchFailureKind::Timeout) => {
                                    FetchFailureKind::Timeout
                                }
                                (FetchFailureKind::QuotaOrAuth, _) => FetchFailureKind::QuotaOrAuth,
                                _ => ytdlp_fail.kind,
                            },
                            message: format!("OAuth: {}; yt-dlp: {}", of.message, ytdlp_fail.message),
                        },
                        None => ytdlp_fail,
                    };
                    return (
                        degraded_channel_metrics(
                            ch_key,
                            &fallback_name,
                            acc,
                            prev_cached,
                            &combined.message,
                        ),
                        Some(combined),
                    );
                }
            }
        }

        let fail = oauth_error.unwrap_or_else(|| FetchFailure {
            kind: FetchFailureKind::Other,
            message: "No se pudieron obtener métricas del canal.".into(),
        });
        (
            degraded_channel_metrics(ch_key, &fallback_name, acc, prev_cached, &fail.message),
            Some(fail),
        )
    }

    async fn fetch_channel_via_oauth(
        &self,
        ch_key: &str,
        acc: &AccountEntry,
        max_videos: usize,
    ) -> Result<FetchedChannelData, FetchFailure> {
        let budget = global_resource_budget();
        let job_name = format!("youtube_analytics.oauth.{ch_key}");
        let mut captured_failure: Option<FetchFailure> = None;
        let res = budget
            .measure_external_stage(WorkerStage::Discovery, &job_name, async {
                let inner: Result<FetchedChannelData, FetchFailure> = async {
                    let mut access_token = acc.access_token.clone();
                    if access_token.is_empty() {
                        access_token = self.refresh_oauth_token(acc).await?;
                    }

                    let ch_resp = match self
                        .fetch_oauth_channel_info(&access_token, &acc.youtube_channel_id)
                        .await
                    {
                        Ok(v) => v,
                        Err(fail)
                            if matches!(fail.kind, FetchFailureKind::QuotaOrAuth)
                                && fail.message.contains("401")
                                && !acc.refresh_token.is_empty()
                                && !acc.client_id.is_empty()
                                && !acc.client_secret.is_empty() =>
                        {
                            access_token = self.refresh_oauth_token(acc).await?;
                            self.fetch_oauth_channel_info(&access_token, &acc.youtube_channel_id)
                                .await?
                        }
                        Err(fail) => return Err(fail),
                    };

                    let item = ch_resp
                        .get("items")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .ok_or_else(|| FetchFailure {
                            kind: FetchFailureKind::Other,
                            message: "YouTube Data API v3 devolvió 0 canales para esta cuenta.".into(),
                        })?;

                    let resolved_id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or(&acc.youtube_channel_id)
                        .to_string();
                    let channel_title = item
                        .pointer("/snippet/title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let subscriber_count = item
                        .pointer("/statistics/subscriberCount")
                        .and_then(parse_json_u64);
                    let uploads_playlist = item
                        .pointer("/contentDetails/relatedPlaylists/uploads")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);

                    let videos = if let Some(playlist_id) = uploads_playlist {
                        self.fetch_oauth_playlist_videos(&access_token, &playlist_id, max_videos)
                            .await?
                    } else {
                        Vec::new()
                    };

                    Ok(FetchedChannelData {
                        source: "youtube_data_api_v3".into(),
                        subscriber_count,
                        channel_title,
                        channel_id: resolved_id,
                        videos,
                    })
                }
                .await;

                match inner {
                    Ok(data) => Ok(data),
                    Err(fail) => {
                        let msg = fail.message.clone();
                        captured_failure = Some(fail);
                        Err(P9xError::BadGateway(msg))
                    }
                }
            })
            .await;

        match res {
            Ok(data) => Ok(data),
            Err(err) => Err(captured_failure.unwrap_or_else(|| FetchFailure {
                kind: FetchFailureKind::Other,
                message: err.to_string(),
            })),
        }
    }

    async fn refresh_oauth_token(&self, acc: &AccountEntry) -> Result<String, FetchFailure> {
        if acc.client_id.is_empty() || acc.client_secret.is_empty() || acc.refresh_token.is_empty() {
            return Err(FetchFailure {
                kind: FetchFailureKind::QuotaOrAuth,
                message: "Credenciales OAuth incompletas para renovar access_token.".into(),
            });
        }
        let resp = self
            .http
            .post(&self.config.oauth_token_url)
            .form(&[
                ("client_id", acc.client_id.as_str()),
                ("client_secret", acc.client_secret.as_str()),
                ("refresh_token", acc.refresh_token.as_str()),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await
            .map_err(classify_reqwest_error)?;

        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let reason = body
                .get("error_description")
                .or_else(|| body.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("token refresh failed");
            return Err(classify_http_status(status, reason));
        }

        body.get("access_token")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| FetchFailure {
                kind: FetchFailureKind::QuotaOrAuth,
                message: "Respuesta OAuth sin access_token válido.".into(),
            })
    }

    async fn fetch_oauth_channel_info(
        &self,
        access_token: &str,
        channel_id: &str,
    ) -> Result<Value, FetchFailure> {
        let base = self.config.youtube_api_base.trim_end_matches('/');
        let url = format!("{base}/channels");
        let mut req = self
            .http
            .get(&url)
            .bearer_auth(access_token)
            .query(&[("part", "snippet,statistics,contentDetails")]);
        if !channel_id.is_empty() {
            req = req.query(&[("id", channel_id)]);
        } else {
            req = req.query(&[("mine", "true")]);
        }
        let resp = req.send().await.map_err(classify_reqwest_error)?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let reason = extract_google_error(&body);
            return Err(classify_http_status(status, &reason));
        }
        Ok(body)
    }

    async fn fetch_oauth_playlist_videos(
        &self,
        access_token: &str,
        playlist_id: &str,
        max_videos: usize,
    ) -> Result<Vec<Value>, FetchFailure> {
        let base = self.config.youtube_api_base.trim_end_matches('/');
        let pl_resp = self
            .http
            .get(format!("{base}/playlistItems"))
            .bearer_auth(access_token)
            .query(&[
                ("part", "contentDetails"),
                ("playlistId", playlist_id),
                ("maxResults", &max_videos.to_string()),
            ])
            .send()
            .await
            .map_err(classify_reqwest_error)?;
        let pl_status = pl_resp.status();
        let pl_body: Value = pl_resp.json().await.unwrap_or(Value::Null);
        if !pl_status.is_success() {
            return Err(classify_http_status(pl_status, &extract_google_error(&pl_body)));
        }

        let ids: Vec<String> = pl_body
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|it| {
                        it.pointer("/contentDetails/videoId")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(ToOwned::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        let ids_joined = ids.join(",");
        let vid_resp = self
            .http
            .get(format!("{base}/videos"))
            .bearer_auth(access_token)
            .query(&[
                ("part", "snippet,statistics,contentDetails"),
                ("id", ids_joined.as_str()),
            ])
            .send()
            .await
            .map_err(classify_reqwest_error)?;
        let vid_status = vid_resp.status();
        let vid_body: Value = vid_resp.json().await.unwrap_or(Value::Null);
        if !vid_status.is_success() {
            return Err(classify_http_status(
                vid_status,
                &extract_google_error(&vid_body),
            ));
        }

        let mut videos = Vec::new();
        if let Some(items) = vid_body.get("items").and_then(Value::as_array) {
            for item in items {
                let vid = item
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if vid.is_empty() {
                    continue;
                }
                let views = item
                    .pointer("/statistics/viewCount")
                    .and_then(parse_json_u64)
                    .unwrap_or(0);
                let likes = item
                    .pointer("/statistics/likeCount")
                    .and_then(parse_json_u64)
                    .unwrap_or(0);
                let comments = item
                    .pointer("/statistics/commentCount")
                    .and_then(parse_json_u64)
                    .unwrap_or(0);
                let eng_rate = calc_engagement_rate(views, likes, comments);
                let title = truncate_chars(
                    item.pointer("/snippet/title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim(),
                    120,
                );
                let thumbnail = item
                    .pointer("/snippet/thumbnails/high/url")
                    .or_else(|| item.pointer("/snippet/thumbnails/default/url"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"));
                let published_at = item
                    .pointer("/snippet/publishedAt")
                    .and_then(Value::as_str)
                    .map(|s| s.chars().take(10).collect::<String>())
                    .unwrap_or_default();
                let duration_sec = item
                    .pointer("/contentDetails/duration")
                    .and_then(Value::as_str)
                    .map(parse_iso8601_duration_sec)
                    .unwrap_or(0);

                videos.push(json!({
                    "id": vid,
                    "title": title,
                    "url": format!("https://www.youtube.com/shorts/{vid}"),
                    "thumbnail": thumbnail,
                    "views": views,
                    "likes": likes,
                    "comments": comments,
                    "engagementRate": eng_rate,
                    "durationSec": duration_sec,
                    "publishedAt": published_at,
                }));
            }
        }
        Ok(videos)
    }

    async fn fetch_channel_via_ytdlp(
        &self,
        ch_key: &str,
        channel_id: &str,
        handle: &str,
        max_videos: usize,
    ) -> Result<FetchedChannelData, FetchFailure> {
        let runtime = YtDlpRuntime::resolve_with_overrides(
            &self.config.project_root,
            self.config.ytdlp_bin_override.as_deref(),
            self.config.node_bin_override.as_deref(),
        )
        .map_err(|e| FetchFailure {
            kind: FetchFailureKind::Other,
            message: format!("Toolchain yt-dlp no disponible: {e}"),
        })?;

        let clean_handle = if handle.is_empty() || handle.starts_with('@') {
            handle.to_string()
        } else {
            format!("@{handle}")
        };
        let url = if !channel_id.is_empty() {
            format!("https://www.youtube.com/channel/{channel_id}/shorts")
        } else {
            format!("https://www.youtube.com/{clean_handle}/shorts")
        };

        let args = vec![
            "--js-runtimes".to_string(),
            runtime.js_runtime_arg.clone(),
            "--dump-single-json".to_string(),
            "--playlist-end".to_string(),
            max_videos.to_string(),
            "--no-warnings".to_string(),
            "--ignore-errors".to_string(),
            "--skip-download".to_string(),
            url,
        ];
        let mut spec = IsolatedCommandSpec::new(
            runtime.ytdlp_bin,
            args,
            WorkerStage::Discovery,
            format!("youtube_analytics.ytdlp.{ch_key}"),
            Duration::from_secs(self.config.ytdlp_timeout_sec.max(1)),
        )
        .with_runtime(WorkerRuntime::Python);
        spec.current_dir = Some(self.config.project_root.clone());
        spec.capture_output = true;

        let result = run_isolated_command_with_manager(global_resource_budget(), spec)
            .await
            .map_err(|e| {
                let msg = e.to_string();
                let lower = msg.to_lowercase();
                if lower.contains("timeout") || lower.contains("excedió") || lower.contains("tiempo") {
                    FetchFailure {
                        kind: FetchFailureKind::Timeout,
                        message: "Timeout consultando canal YouTube con yt-dlp".into(),
                    }
                } else {
                    FetchFailure {
                        kind: FetchFailureKind::Other,
                        message: format!("Error ejecutando yt-dlp: {msg}"),
                    }
                }
            })?;

        let stdout_str = String::from_utf8_lossy(&result.stdout);
        let stderr_str = String::from_utf8_lossy(&result.stderr);
        let raw = stdout_str.trim();
        if raw.is_empty() {
            let err_text = if stderr_str.trim().is_empty() {
                "Sin respuesta de YouTube".to_string()
            } else {
                truncate_chars(stderr_str.trim(), 200)
            };
            return Err(FetchFailure {
                kind: FetchFailureKind::Other,
                message: err_text,
            });
        }

        let data: Value = serde_json::from_str(raw).map_err(|e| FetchFailure {
            kind: FetchFailureKind::Other,
            message: format!("JSON inválido desde yt-dlp: {e}"),
        })?;

        let subs = data.get("channel_follower_count").and_then(parse_json_u64);
        let channel_title = data
            .get("channel")
            .or_else(|| data.get("uploader"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        let mut videos = Vec::new();
        if let Some(entries) = data.get("entries").and_then(Value::as_array) {
            for e in entries {
                if !e.is_object() {
                    continue;
                }
                let vid = e
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if vid.is_empty() {
                    continue;
                }
                let views = e.get("view_count").and_then(parse_json_u64).unwrap_or(0);
                let likes = e.get("like_count").and_then(parse_json_u64).unwrap_or(0);
                let comments = e.get("comment_count").and_then(parse_json_u64).unwrap_or(0);
                let mut up_date = e
                    .get("upload_date")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if up_date.len() == 8 && up_date.chars().all(|c| c.is_ascii_digit()) {
                    up_date = format!("{}-{}-{}", &up_date[0..4], &up_date[4..6], &up_date[6..8]);
                }
                let eng_rate = calc_engagement_rate(views, likes, comments);
                let title = truncate_chars(
                    e.get("title").and_then(Value::as_str).unwrap_or("").trim(),
                    120,
                );
                let thumbnail = e
                    .get("thumbnail")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"));
                let duration_sec = e.get("duration").and_then(parse_json_u64).unwrap_or(0);

                videos.push(json!({
                    "id": vid,
                    "title": title,
                    "url": format!("https://www.youtube.com/shorts/{vid}"),
                    "thumbnail": thumbnail,
                    "views": views,
                    "likes": likes,
                    "comments": comments,
                    "engagementRate": eng_rate,
                    "durationSec": duration_sec,
                    "publishedAt": up_date,
                }));
            }
        }

        Ok(FetchedChannelData {
            source: "public_ytdlp".into(),
            subscriber_count: subs,
            channel_title,
            channel_id: channel_id.to_string(),
            videos,
        })
    }
}

fn build_ok_channel_metrics(
    ch_key: &str,
    fallback_name: &str,
    acc: &AccountEntry,
    fetched: FetchedChannelData,
) -> YouTubeChannelMetrics {
    let total_views: u64 = fetched
        .videos
        .iter()
        .filter_map(|v| v.get("views").and_then(Value::as_u64))
        .sum();
    let total_likes: u64 = fetched
        .videos
        .iter()
        .filter_map(|v| v.get("likes").and_then(Value::as_u64))
        .sum();
    let total_comments: u64 = fetched
        .videos
        .iter()
        .filter_map(|v| v.get("comments").and_then(Value::as_u64))
        .sum();
    let video_count = fetched.videos.len() as u64;
    let avg_views = if video_count > 0 {
        (total_views as f64 / video_count as f64).round() as u64
    } else {
        0
    };
    let engagement_rate = calc_engagement_rate(total_views, total_likes, total_comments);
    let top_video = fetched
        .videos
        .iter()
        .max_by_key(|v| {
            (
                v.get("views").and_then(Value::as_u64).unwrap_or(0),
                v.get("likes").and_then(Value::as_u64).unwrap_or(0),
            )
        })
        .cloned();
    let subscribers = fetched
        .subscriber_count
        .or(acc.subscriber_count)
        .unwrap_or(0);
    let name = if fetched.channel_title.is_empty() {
        fallback_name.to_string()
    } else {
        fetched.channel_title
    };
    let channel_id = if fetched.channel_id.is_empty() {
        acc.youtube_channel_id.clone()
    } else {
        fetched.channel_id
    };

    YouTubeChannelMetrics {
        id: ch_key.to_string(),
        name,
        handle: acc.youtube_handle.clone(),
        channel_id,
        ok: true,
        source: fetched.source,
        error: Some(String::new()),
        stale: false,
        subscribers,
        total_views,
        total_likes,
        total_comments,
        avg_views,
        engagement_rate,
        video_count,
        top_video,
        videos: fetched.videos,
        extra: HashMap::new(),
    }
}

fn degraded_channel_metrics(
    ch_key: &str,
    fallback_name: &str,
    acc: &AccountEntry,
    prev_cached: Option<&YouTubeChannelMetrics>,
    err_msg: &str,
) -> YouTubeChannelMetrics {
    if let Some(prev) = prev_cached
        && (prev.video_count > 0 || prev.subscribers > 0)
    {
        let mut preserved = prev.clone();
        preserved.ok = false;
        preserved.stale = true;
        preserved.error = Some(err_msg.to_string());
        return preserved;
    }

    YouTubeChannelMetrics {
        id: ch_key.to_string(),
        name: fallback_name.to_string(),
        handle: acc.youtube_handle.clone(),
        channel_id: acc.youtube_channel_id.clone(),
        ok: false,
        source: "public_ytdlp".into(),
        error: Some(err_msg.to_string()),
        stale: false,
        subscribers: acc.subscriber_count.unwrap_or(0),
        total_views: 0,
        total_likes: 0,
        total_comments: 0,
        avg_views: 0,
        engagement_rate: 0.0,
        video_count: 0,
        top_video: None,
        videos: Vec::new(),
        extra: HashMap::new(),
    }
}

fn compute_totals(channels: &[YouTubeChannelMetrics]) -> YouTubeAnalyticsTotals {
    YouTubeAnalyticsTotals {
        subscribers: channels.iter().map(|c| c.subscribers).sum(),
        views: channels.iter().map(|c| c.total_views).sum(),
        likes: channels.iter().map(|c| c.total_likes).sum(),
        comments: channels.iter().map(|c| c.total_comments).sum(),
        videos: channels.iter().map(|c| c.video_count).sum(),
    }
}

fn calc_engagement_rate(views: u64, likes: u64, comments: u64) -> f64 {
    if views == 0 {
        return 0.0;
    }
    let raw = ((likes + comments) as f64 / views as f64) * 100.0;
    (raw * 100.0).round() / 100.0
}

fn parse_json_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_i64().filter(|&i| i >= 0).map(|i| i as u64))
        .or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn parse_iso8601_duration_sec(iso: &str) -> u64 {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^PT(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?$").expect("valid iso8601 regex")
    });
    let Some(caps) = re.captures(iso.trim()) else {
        return 0;
    };
    let h: u64 = caps.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let m: u64 = caps.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let s: u64 = caps.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    h * 3600 + m * 60 + s
}

fn classify_reqwest_error(err: reqwest::Error) -> FetchFailure {
    if err.is_timeout() {
        FetchFailure {
            kind: FetchFailureKind::Timeout,
            message: "Timeout consultando YouTube Data API v3".into(),
        }
    } else {
        FetchFailure {
            kind: FetchFailureKind::Other,
            message: format!("Error de red consultando YouTube Data API v3: {err}"),
        }
    }
}

fn classify_http_status(status: StatusCode, reason: &str) -> FetchFailure {
    let clean_reason = truncate_chars(reason.trim(), 160);
    match status.as_u16() {
        401 => FetchFailure {
            kind: FetchFailureKind::QuotaOrAuth,
            message: format!("OAuth expirado o no autorizado (HTTP 401): {clean_reason}"),
        },
        403 => FetchFailure {
            kind: FetchFailureKind::QuotaOrAuth,
            message: format!("Cuota o permisos de YouTube API rechazados (HTTP 403): {clean_reason}"),
        },
        429 => FetchFailure {
            kind: FetchFailureKind::QuotaOrAuth,
            message: format!("Límite de peticiones YouTube API excedido (HTTP 429): {clean_reason}"),
        },
        code => FetchFailure {
            kind: FetchFailureKind::Other,
            message: format!("YouTube API HTTP {code}: {clean_reason}"),
        },
    }
}

fn extract_google_error(body: &Value) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| body.get("error_description").and_then(Value::as_str))
        .or_else(|| body.get("error").and_then(Value::as_str))
        .unwrap_or("YouTube API error")
        .to_string()
}

/// Detects the franchise tag from a Short title, mirroring `youtube_analytics.py::_detect_franchise`.
pub fn detect_franchise(title: &str) -> &'static str {
    static PATTERNS: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        vec![
            (
                "brawl",
                Regex::new(r"(?i)#?brawlstars|\b(spike|crow|edgar|leon|shelly|el primo|brawl)\b")
                    .unwrap(),
            ),
            (
                "fortnite",
                Regex::new(r"(?i)#?fortnite|\b(peely|jonesy|fishstick|midas|fortnite)\b").unwrap(),
            ),
            (
                "fnaf",
                Regex::new(r"(?i)#?fnaf|\b(foxy|freddy|springtrap|chica|bonnie|fnaf)\b").unwrap(),
            ),
            (
                "poppy",
                Regex::new(r"(?i)#?poppyplaytime|\b(catnap|huggy|mommy long legs|dogday|poppy)\b")
                    .unwrap(),
            ),
            (
                "digital",
                Regex::new(r"(?i)#?digitalcircus|\b(pomni|jax|caine|ragatha|digital circus)\b")
                    .unwrap(),
            ),
            (
                "rainbow",
                Regex::new(r"(?i)#?rainbowfriends|\b(rainbow friends|equipo blue|atrapa a green|secreto de green|orange impostor|blue impostor)\b")
                    .unwrap(),
            ),
            (
                "among",
                Regex::new(r"(?i)#?amongus|\b(among us|among)\b").unwrap(),
            ),
            (
                "banban",
                Regex::new(r"(?i)#?banban|\b(banban|jumbo josh|nabnab)\b").unwrap(),
            ),
            (
                "roblox",
                Regex::new(r"(?i)#?roblox(?:doors)?|\b(screech|figure|seek|roblox noob|doors|roblox)\b")
                    .unwrap(),
            ),
            (
                "minecraft",
                Regex::new(r"(?i)#?minecraft|\b(creeper|enderman|warden|steve|skeleton|zombie|minecraft)\b")
                    .unwrap(),
            ),
        ]
    });

    for (key, re) in patterns {
        if re.is_match(title) {
            return key;
        }
    }
    "other"
}

/// Detects the viral template from a Short title, mirroring `youtube_analytics.py::_detect_template`.
pub fn detect_template(title: &str) -> &'static str {
    let t = title.to_lowercase();
    if ["sombra", "silueta"].iter().any(|k| t.contains(k)) {
        return "shadow_guess";
    }
    if ["batalla 1v1", "duelo de poder", "duelo épico", " vs "]
        .iter()
        .any(|k| t.contains(k))
    {
        return "power_battle";
    }
    if [
        "reto visual 3x3",
        "escondido en 3 segundos",
        "entre los ",
    ]
    .iter()
    .any(|k| t.contains(k))
    {
        return "odd_one_out";
    }
    if t.contains("impostor") && (t.contains("oculto") || t.contains("detecta")) {
        return "who_is_impostor";
    }
    if [
        "pausa",
        "pausar",
        "atrapas",
        "atrapan",
        "frena justo",
        "dedos rápidos",
        "reflejos",
    ]
    .iter()
    .any(|k| t.contains(k))
    {
        return "pause_challenge";
    }
    if [
        "recuerdas",
        "recuerdan",
        "no parpadees",
        "dónde se escondió",
        "qué puerta estaba",
        "qué puerta quedó",
    ]
    .iter()
    .any(|k| t.contains(k))
    {
        return "memory_challenge";
    }
    if [
        "puerta 1",
        "2 puertas",
        "cuál puerta",
        "cuál abres",
        "encuentra a",
    ]
    .iter()
    .any(|k| t.contains(k))
    {
        return "mystery_doors";
    }
    if [
        "poder oculto",
        "qué poder",
        "secreto de",
        "cómo frenar",
        "sabe esta",
    ]
    .iter()
    .any(|k| t.contains(k))
    {
        return "trivia_quiz";
    }
    if t.contains(" o ") && t.contains('?') {
        return "would_you_rather";
    }
    "unknown"
}

#[derive(Default)]
struct PerfBucket {
    count: u64,
    views: u64,
    perf: f64,
}

/// Computes auto-tune weights and optionally persists `auto_tune_state.json`,
/// mirroring `youtube_analytics.py::_compute_and_save_auto_tune`.
pub fn compute_and_save_auto_tune(
    channels: &[YouTubeChannelMetrics],
    auto_tune_path: Option<&Path>,
) -> Value {
    let mut by_channel = Map::new();

    for ch in channels {
        let cid = ch.id.trim().to_lowercase();
        if cid.is_empty() || ch.videos.is_empty() {
            continue;
        }
        let avg_views = if ch.avg_views > 0 {
            ch.avg_views as f64
        } else {
            let sum: u64 = ch
                .videos
                .iter()
                .filter_map(|v| v.get("views").and_then(Value::as_u64))
                .sum();
            sum as f64 / ch.videos.len().max(1) as f64
        };

        let mut fr_stats: BTreeMap<&'static str, PerfBucket> = BTreeMap::new();
        let mut tpl_stats: BTreeMap<&'static str, PerfBucket> = BTreeMap::new();
        let mut published_titles = Vec::new();

        for v in &ch.videos {
            let title = v
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if !title.is_empty() && published_titles.len() < 40 {
                published_titles.push(title.to_string());
            }
            let views = v.get("views").and_then(Value::as_u64).unwrap_or(0);
            let likes = v.get("likes").and_then(Value::as_u64).unwrap_or(0);
            let comments = v.get("comments").and_then(Value::as_u64).unwrap_or(0);
            let perf = views as f64 + likes as f64 * 18.0 + comments as f64 * 35.0;

            let fr = detect_franchise(title);
            if fr != "other" {
                let st = fr_stats.entry(fr).or_default();
                st.count += 1;
                st.views += views;
                st.perf += perf;
            }
            let tpl = detect_template(title);
            if tpl != "unknown" {
                let st = tpl_stats.entry(tpl).or_default();
                st.count += 1;
                st.views += views;
                st.perf += perf;
            }
        }

        let mut penalized_franchises = Vec::new();
        let mut franchise_boosts = Map::new();
        let mut actions = Vec::new();

        for (fr, st) in &fr_stats {
            let c = st.count;
            let fr_avg_v = st.views as f64 / c.max(1) as f64;
            if c >= 2 && (fr_avg_v < 400.0 || (avg_views > 0.0 && fr_avg_v < avg_views * 0.45)) {
                penalized_franchises.push((*fr).to_string());
                franchise_boosts.insert((*fr).to_string(), json!(18.0));
                actions.push(format!(
                    "Pausada franquicia '{fr}' (avg {} vistas en {c} videos vs {} del canal)",
                    fr_avg_v.round() as u64,
                    avg_views.round() as u64
                ));
            } else if c == 1 && fr_avg_v < 150.0 {
                franchise_boosts.insert((*fr).to_string(), json!(8.0));
                actions.push(format!(
                    "Penalizada suavemente '{fr}' ({} vistas en 1 video)",
                    fr_avg_v.round() as u64
                ));
            } else if avg_views > 0.0 && fr_avg_v >= avg_views * 1.15 {
                franchise_boosts.insert((*fr).to_string(), json!(-5.0));
                actions.push(format!(
                    "Impulsada franquicia ganadora '{fr}' (avg {} vistas)",
                    fr_avg_v.round() as u64
                ));
            } else {
                franchise_boosts.insert((*fr).to_string(), json!(0.0));
            }
        }

        let mut template_boosts = Map::new();
        if !tpl_stats.is_empty() {
            let avg_perf_all: f64 = tpl_stats
                .values()
                .map(|st| st.perf / st.count.max(1) as f64)
                .sum::<f64>()
                / tpl_stats.len() as f64;
            let mut ranked: Vec<(&'static str, &PerfBucket)> = tpl_stats.iter().map(|(k, v)| (*k, v)).collect();
            ranked.sort_by(|a, b| {
                let pa = a.1.perf / a.1.count.max(1) as f64;
                let pb = b.1.perf / b.1.count.max(1) as f64;
                pb.partial_cmp(&pa).unwrap_or(std::cmp::Ordering::Equal)
            });
            for (tpl, st) in &ranked {
                let t_perf = st.perf / st.count.max(1) as f64;
                let ratio = if avg_perf_all > 0.0 {
                    t_perf / avg_perf_all
                } else {
                    1.0
                };
                let clamped = ((1.0 - ratio) * 14.0).clamp(-8.0, 6.0);
                let boost = (clamped * 100.0).round() / 100.0;
                template_boosts.insert((*tpl).to_string(), json!(boost));
            }
            let top_tpls: Vec<&str> = ranked.iter().take(2).map(|(k, _)| *k).collect();
            actions.push(format!("Priorizadas plantillas top: {}", top_tpls.join(", ")));
        }

        let channel_name = if ch.name.is_empty() {
            cid.clone()
        } else {
            ch.name.clone()
        };
        by_channel.insert(
            cid,
            json!({
                "channelName": channel_name,
                "avgViews": avg_views.round() as u64,
                "engagementRate": ch.engagement_rate,
                "penalizedFranchises": penalized_franchises,
                "franchiseBoosts": franchise_boosts,
                "templateBoosts": template_boosts,
                "publishedTitles": published_titles,
                "actions": actions,
            }),
        );
    }

    let state = json!({
        "ok": true,
        "updatedAt": Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        "updatedAtEpoch": YouTubeAnalyticsStore::now_epoch(),
        "channels": by_channel,
    });

    if let Some(path) = auto_tune_path {
        let _ = atomic_write_json(path, &state, None);
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use p9x_core::is_pid_alive;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "p9x_yt_analytics_{}_{}",
            label,
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_exec_script(path: &Path, body: &str) {
        fs::write(path, body).unwrap();
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).unwrap();
    }

    async fn spawn_mock_http_server(
        routes: Vec<(String, u16, String)>,
    ) -> (String, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = hits.clone();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                hits_clone.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let (status, body) = routes
                    .iter()
                    .find(|(needle, _, _)| first_line.contains(needle.as_str()))
                    .map(|(_, st, b)| (*st, b.as_str()))
                    .unwrap_or((404, r#"{"error":{"message":"not found"}}"#));
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        (format!("http://{addr}"), hits, handle)
    }

    #[tokio::test]
    async fn cold_vs_warm_cache_and_semantic_parity_via_oauth_and_ytdlp_fallback() {
        let tmp = make_temp_dir("parity_cache");
        let cache_path = tmp.join("youtube_analytics_cache.json");
        let accounts_path = tmp.join("youtube_accounts.json");
        let auto_tune_path = tmp.join("auto_tune_state.json");
        let fake_ytdlp = tmp.join("fake-yt-dlp");
        let fake_node = tmp.join("fake-node");
        write_exec_script(&fake_node, "#!/bin/sh\nexit 0\n");

        // Fake yt-dlp handles angel (fallback after OAuth 403) and verifies --js-runtimes flag.
        write_exec_script(
            &fake_ytdlp,
            r#"#!/bin/sh
case "$*" in
  *--js-runtimes*) ;;
  *) echo "missing --js-runtimes" >&2; exit 2 ;;
esac
case "$*" in
  *UC_ANGEL*)
    printf '%s\n' '{"channel":"Angel Shorts","channel_follower_count":25,"entries":[{"id":"vidA1","title":"¿Quién es la sombra de Roblox Doors?","view_count":800,"like_count":60,"comment_count":8,"duration":32,"upload_date":"20261210"}]}'
    exit 0
    ;;
  *)
    echo "channel unavailable" >&2
    exit 1
    ;;
esac
"#,
        );

        let (base_url, hits, server) = spawn_mock_http_server(vec![
            (
                "GET /v3/channels?part=snippet%2Cstatistics%2CcontentDetails&id=UC_HADES".into(),
                200,
                json!({
                    "items": [{
                        "id": "UC_HADES",
                        "snippet": { "title": "Hades Live" },
                        "statistics": { "subscriberCount": "44" },
                        "contentDetails": { "relatedPlaylists": { "uploads": "UU_HADES" } }
                    }]
                })
                .to_string(),
            ),
            (
                "GET /v3/playlistItems".into(),
                200,
                json!({
                    "items": [
                        { "contentDetails": { "videoId": "vidH1" } },
                        { "contentDetails": { "videoId": "vidH2" } }
                    ]
                })
                .to_string(),
            ),
            (
                "GET /v3/videos".into(),
                200,
                json!({
                    "items": [
                        {
                            "id": "vidH1",
                            "snippet": { "title": "Batalla 1v1 Spike vs Crow #brawlstars", "publishedAt": "2026-12-12T10:00:00Z" },
                            "statistics": { "viewCount": "300", "likeCount": "20", "commentCount": "1" },
                            "contentDetails": { "duration": "PT45S" }
                        },
                        {
                            "id": "vidH2",
                            "snippet": { "title": "Duelo de poder Leon vs Edgar #brawlstars", "publishedAt": "2026-12-11T10:00:00Z" },
                            "statistics": { "viewCount": "100", "likeCount": "5", "commentCount": "0" },
                            "contentDetails": { "duration": "PT1M5S" }
                        }
                    ]
                })
                .to_string(),
            ),
            (
                "GET /v3/channels?part=snippet%2Cstatistics%2CcontentDetails&id=UC_ANGEL".into(),
                403,
                json!({ "error": { "message": "quotaExceeded" } }).to_string(),
            ),
        ])
        .await;

        fs::write(
            &accounts_path,
            json!({
                "hades": {
                    "youtube_channel_id": "UC_HADES",
                    "youtube_handle": "@hades",
                    "channel_name": "Hades",
                    "access_token": "tok-hades"
                },
                "angel": {
                    "youtube_channel_id": "UC_ANGEL",
                    "youtube_handle": "@angel",
                    "channel_name": "Angel",
                    "access_token": "tok-angel"
                },
                "itskacks": {
                    "channel_name": "Itskacks"
                }
            })
            .to_string(),
        )
        .unwrap();

        let store = YouTubeAnalyticsStore::with_config(
            cache_path.clone(),
            600.0,
            YouTubeAnalyticsConfig {
                project_root: tmp.clone(),
                accounts_path,
                auto_tune_path: Some(auto_tune_path.clone()),
                oauth_token_url: format!("{base_url}/token"),
                youtube_api_base: format!("{base_url}/v3"),
                ytdlp_bin_override: Some(fake_ytdlp),
                node_bin_override: Some(fake_node),
                max_concurrency: 2,
                http_timeout_sec: 5,
                ytdlp_timeout_sec: 5,
                default_channels: vec!["hades".into(), "angel".into(), "itskacks".into()],
            },
        );

        // Cold cache: fetches remotely (hades via OAuth, angel via yt-dlp fallback after 403, itskacks degrades cleanly)
        let fresh = store.get_or_refresh(false, 12).await.expect("cold refresh");
        assert!(fresh.ok);
        assert!(!fresh.from_cache);
        assert_eq!(fresh.totals.subscribers, 69);
        assert_eq!(fresh.totals.views, 1200);
        assert_eq!(fresh.totals.likes, 85);
        assert_eq!(fresh.totals.comments, 9);
        assert_eq!(fresh.totals.videos, 3);
        assert_eq!(fresh.channels.len(), 3);
        assert_eq!(fresh.channels[0].id, "hades");
        assert_eq!(fresh.channels[0].source, "youtube_data_api_v3");
        assert_eq!(fresh.channels[0].videos[1]["durationSec"], 65);
        assert_eq!(fresh.channels[1].id, "angel");
        assert!(fresh.channels[1].ok);
        assert_eq!(fresh.channels[1].source, "public_ytdlp");
        assert!(
            fresh.channels[1]
                .extra
                .get("oauthFallbackReason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .contains("403")
        );
        assert_eq!(fresh.channels[2].id, "itskacks");
        assert!(!fresh.channels[2].ok);
        assert!(auto_tune_path.is_file());

        let auto_tune = fresh.auto_tune.as_ref().expect("autoTune present");
        assert_eq!(auto_tune["channels"]["hades"]["penalizedFranchises"][0], "brawl");
        assert_eq!(auto_tune["channels"]["angel"]["templateBoosts"]["shadow_guess"], 0.0);

        // Warm cache: zero extra HTTP hits within TTL
        let hits_after_cold = hits.load(Ordering::SeqCst);
        let warm = store.get_or_refresh(false, 12).await.expect("warm cache");
        assert!(warm.from_cache);
        assert_eq!(warm.totals, fresh.totals);
        assert_eq!(hits.load(Ordering::SeqCst), hits_after_cold);

        server.abort();
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn force_refresh_returns_explicit_error_on_total_401_429_failure_and_preserves_partial_cache() {
        let tmp = make_temp_dir("errors_partial");
        let cache_path = tmp.join("youtube_analytics_cache.json");
        let accounts_path = tmp.join("youtube_accounts.json");
        let fake_node = tmp.join("fake-node");
        let fake_ytdlp = tmp.join("fake-yt-dlp");
        write_exec_script(&fake_node, "#!/bin/sh\nexit 0\n");
        write_exec_script(&fake_ytdlp, "#!/bin/sh\necho 'yt-dlp failed' >&2\nexit 1\n");

        let (base_url, _hits, server) = spawn_mock_http_server(vec![
            (
                "GET /v3/channels?part=snippet%2Cstatistics%2CcontentDetails&id=UC_401".into(),
                401,
                json!({ "error": { "message": "Invalid Credentials" } }).to_string(),
            ),
            (
                "GET /v3/channels?part=snippet%2Cstatistics%2CcontentDetails&id=UC_429".into(),
                429,
                json!({ "error": { "message": "Rate Limit Exceeded" } }).to_string(),
            ),
        ])
        .await;

        fs::write(
            &accounts_path,
            json!({
                "hades": { "youtube_channel_id": "UC_401", "access_token": "expired" },
                "angel": { "youtube_channel_id": "UC_429", "access_token": "throttled" }
            })
            .to_string(),
        )
        .unwrap();

        let store = YouTubeAnalyticsStore::with_config(
            cache_path.clone(),
            600.0,
            YouTubeAnalyticsConfig {
                project_root: tmp.clone(),
                accounts_path,
                auto_tune_path: None,
                oauth_token_url: format!("{base_url}/token"),
                youtube_api_base: format!("{base_url}/v3"),
                ytdlp_bin_override: Some(fake_ytdlp),
                node_bin_override: Some(fake_node),
                max_concurrency: 2,
                http_timeout_sec: 5,
                ytdlp_timeout_sec: 5,
                default_channels: vec!["hades".into(), "angel".into()],
            },
        );

        let err = store.get_or_refresh(true, 12).await.expect_err("all channels failed");
        let msg = err.to_string();
        assert!(msg.contains("401"), "expected 401 in error: {msg}");
        assert!(msg.contains("429"), "expected 429 in error: {msg}");

        // Verify partial degradation preserves useful cached data when one channel fails.
        let prev = YouTubeChannelMetrics {
            id: "hades".into(),
            name: "Hades".into(),
            ok: true,
            subscribers: 50,
            total_views: 900,
            video_count: 2,
            ..Default::default()
        };
        let degraded = degraded_channel_metrics(
            "hades",
            "Hades",
            &AccountEntry::default(),
            Some(&prev),
            "HTTP 429",
        );
        assert!(!degraded.ok);
        assert!(degraded.stale);
        assert_eq!(degraded.subscribers, 50);
        assert_eq!(degraded.total_views, 900);
        assert_eq!(degraded.error.as_deref(), Some("HTTP 429"));

        server.abort();
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn ytdlp_timeout_kills_process_tree_with_zero_orphans() {
        let tmp = make_temp_dir("ytdlp_timeout");
        let cache_path = tmp.join("youtube_analytics_cache.json");
        let accounts_path = tmp.join("youtube_accounts.json");
        let child_pid_file = tmp.join("orphan_child.pid");
        let fake_node = tmp.join("fake-node");
        let fake_ytdlp = tmp.join("fake-yt-dlp-hang");
        write_exec_script(&fake_node, "#!/bin/sh\nexit 0\n");
        write_exec_script(
            &fake_ytdlp,
            &format!(
                "#!/bin/sh\nsleep 30 &\necho $! > \"{}\"\nwait\n",
                child_pid_file.display()
            ),
        );

        fs::write(
            &accounts_path,
            json!({
                "hades": { "youtube_channel_id": "UC_HANG", "youtube_handle": "@hang" }
            })
            .to_string(),
        )
        .unwrap();

        let store = YouTubeAnalyticsStore::with_config(
            cache_path,
            600.0,
            YouTubeAnalyticsConfig {
                project_root: tmp.clone(),
                accounts_path,
                auto_tune_path: None,
                ytdlp_bin_override: Some(fake_ytdlp),
                node_bin_override: Some(fake_node),
                max_concurrency: 1,
                ytdlp_timeout_sec: 1,
                default_channels: vec!["hades".into()],
                ..Default::default()
            },
        );

        let err = store.get_or_refresh(true, 5).await.expect_err("should timeout");
        assert!(
            matches!(err, P9xError::ServiceUnavailable(_)),
            "expected ServiceUnavailable timeout, got {err:?}"
        );

        tokio::time::sleep(Duration::from_millis(150)).await;
        if let Ok(pid_text) = fs::read_to_string(&child_pid_file)
            && let Ok(child_pid) = pid_text.trim().parse::<u32>()
        {
            assert!(
                !is_pid_alive(child_pid),
                "Orphan child process {child_pid} survived yt-dlp timeout!"
            );
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
