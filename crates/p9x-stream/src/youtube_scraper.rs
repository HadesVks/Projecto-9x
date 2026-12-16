use futures_util::stream::{self, StreamExt};
use p9x_core::{AccountStore, P9xResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use url::Url;

const YT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
const DEFAULT_YT_BASE_URL: &str = "https://www.youtube.com";
const DEFAULT_YT_DATA_API_BASE_URL: &str = "https://www.googleapis.com/youtube/v3";
const DEFAULT_REVALIDATE_TTL_SECS: u64 = 900;
const MAX_BACKOFF_SECS: u64 = 900;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeLiveItem {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub channel_name: String,
    #[serde(default)]
    pub channel_handle: String,
    #[serde(default)]
    pub channel_url: String,
    #[serde(default)]
    pub thumbnail_url: String,
    #[serde(default)]
    pub viewers: u64,
    #[serde(default)]
    pub is_live: bool,
    #[serde(default)]
    pub duration_sec: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryResponse {
    pub success: bool,
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub cached: bool,
    #[serde(default)]
    pub items: Vec<YouTubeLiveItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub channel_errors: HashMap<String, String>,
}

/// Normalizes a YouTube handle, channel ID, or URL to a canonical `/live` or `/watch?v=` URL.
/// Exact parity with `youtube_scraper.js::extractYouTubeTarget`.
pub fn extract_youtube_target(raw_target: &str) -> Option<String> {
    static HANDLE_RE: OnceLock<Regex> = OnceLock::new();
    static UC_RE: OnceLock<Regex> = OnceLock::new();
    static VID_RE: OnceLock<Regex> = OnceLock::new();

    let handle_re = HANDLE_RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9._-]{2,64}$").unwrap());
    let uc_re = UC_RE.get_or_init(|| Regex::new(r"^UC[a-zA-Z0-9_-]{22}$").unwrap());
    let vid_re = VID_RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9_-]{11}$").unwrap());

    let text = raw_target.trim();
    if text.is_empty() {
        return None;
    }

    if text.starts_with("http://") || text.starts_with("https://") {
        let parsed = Url::parse(text).ok()?;
        let host = parsed.host_str()?.to_ascii_lowercase();
        if !matches!(
            host.as_str(),
            "youtube.com" | "www.youtube.com" | "m.youtube.com" | "youtu.be"
        ) {
            return None;
        }
        if host == "youtu.be" {
            let vid = parsed.path().trim_start_matches('/').split('/').next()?;
            return vid_re
                .is_match(vid)
                .then(|| format!("https://www.youtube.com/watch?v={vid}"));
        }
        let parts: Vec<&str> = parsed
            .path()
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        if parts.is_empty() {
            return None;
        }
        if parts[0] == "watch" {
            let v = parsed
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.to_string())?;
            return vid_re
                .is_match(&v)
                .then(|| format!("https://www.youtube.com/watch?v={v}"));
        }
        if (parts[0] == "live" || parts[0] == "shorts") && parts.len() >= 2 {
            return vid_re
                .is_match(parts[1])
                .then(|| format!("https://www.youtube.com/watch?v={}", parts[1]));
        }
        if let Some(h) = parts[0].strip_prefix('@')
            && handle_re.is_match(h)
        {
            return Some(format!("https://www.youtube.com/@{h}/live"));
        }
        if parts[0] == "channel" && parts.len() >= 2 && uc_re.is_match(parts[1]) {
            return Some(format!("https://www.youtube.com/channel/{}/live", parts[1]));
        }
        if (parts[0] == "c" || parts[0] == "user")
            && parts.len() >= 2
            && handle_re.is_match(parts[1])
        {
            return Some(format!(
                "https://www.youtube.com/{}/{}/live",
                parts[0], parts[1]
            ));
        }
        return None;
    }

    if uc_re.is_match(text) {
        return Some(format!("https://www.youtube.com/channel/{text}/live"));
    }
    let clean = text.strip_prefix('@').unwrap_or(text);
    if handle_re.is_match(clean) {
        return Some(format!("https://www.youtube.com/@{clean}/live"));
    }
    None
}

fn extract_json_assignment(html: &str, marker: &str) -> Option<serde_json::Value> {
    let idx = html.find(marker)?;
    let rest = &html[idx + marker.len()..];
    let start = rest.find('{')?;
    let slice = &rest[start..];
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    let mut end_idx = None;
    for (i, b) in slice.bytes().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end_idx = Some(i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let json_str = &slice[..end_idx?];
    serde_json::from_str(json_str).ok()
}

fn parse_viewers_text(text: &str) -> u64 {
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().unwrap_or(0)
}

fn collect_video_renderers(val: &serde_json::Value, out: &mut Vec<YouTubeLiveItem>, live_only: bool) {
    match val {
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_video_renderers(item, out, live_only);
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(vr) = map.get("videoRenderer").and_then(|v| v.as_object()) {
                let id = vr
                    .get("videoId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if !id.is_empty() {
                    let title = vr
                        .get("title")
                        .and_then(|t| {
                            t.get("runs")
                                .and_then(|r| r.as_array())
                                .and_then(|a| a.first())
                                .and_then(|o| o.get("text"))
                                .and_then(|s| s.as_str())
                                .or_else(|| t.get("simpleText").and_then(|s| s.as_str()))
                        })
                        .unwrap_or("")
                        .to_string();

                    let channel_name = vr
                        .get("ownerText")
                        .and_then(|t| t.pointer("/runs/0/text"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();

                    let view_text = vr
                        .get("viewCountText")
                        .and_then(|t| {
                            t.pointer("/runs/0/text")
                                .and_then(|s| s.as_str())
                                .or_else(|| t.get("simpleText").and_then(|s| s.as_str()))
                        })
                        .unwrap_or("");

                    let is_live = vr
                        .get("badges")
                        .and_then(|b| b.as_array())
                        .is_some_and(|arr| {
                            arr.iter().any(|badge| {
                                badge
                                    .pointer("/metadataBadgeRenderer/style")
                                    .and_then(|s| s.as_str())
                                    .is_some_and(|st| st.contains("LIVE"))
                            })
                        })
                        || view_text.to_ascii_lowercase().contains("watching")
                        || view_text.to_ascii_lowercase().contains("viendo");

                    if !live_only || is_live {
                        let thumb = vr
                            .get("thumbnail")
                            .and_then(|t| t.pointer("/thumbnails/0/url"))
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string();
                        out.push(YouTubeLiveItem {
                            url: format!("https://www.youtube.com/watch?v={id}"),
                            id,
                            title,
                            channel_name,
                            channel_handle: String::new(),
                            channel_url: String::new(),
                            thumbnail_url: thumb,
                            viewers: parse_viewers_text(view_text),
                            is_live,
                            duration_sec: vr.get("lengthText").and_then(|text| text["simpleText"].as_str())
                                .and_then(|text| text.split(':').try_fold(0_u64, |sum, part| {
                                    sum.checked_mul(60)?.checked_add(part.parse().ok()?)
                                })).unwrap_or(0),
                        });
                    }
                }
            }
            for v in map.values() {
                collect_video_renderers(v, out, live_only);
            }
        }
        _ => {}
    }
}

struct CacheEntry {
    ts: Instant,
    ttl: Duration,
    value: DiscoveryResponse,
}

#[derive(Debug, Default)]
struct YouTubeDiscoveryMetrics {
    push_hits: AtomicU64,
    feed_hits: AtomicU64,
    feed_not_modified: AtomicU64,
    api_status_checks: AtomicU64,
    html_fallbacks: AtomicU64,
    rate_limited: AtomicU64,
    quota_units_estimated: AtomicU64,
}

/// Observable counters for YouTube discovery strategy and Data API quota usage.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeDiscoveryMetricsSnapshot {
    pub push_hits: u64,
    pub feed_hits: u64,
    pub feed_not_modified: u64,
    pub api_status_checks: u64,
    pub html_fallbacks: u64,
    pub rate_limited: u64,
    pub quota_units_estimated: u64,
}

#[derive(Debug, Clone, Default)]
struct ChannelFeedState {
    channel_id: Option<String>,
    etag: Option<String>,
    last_modified: Option<String>,
    last_seen_video_id: Option<String>,
    pending_push_video_id: Option<String>,
    last_revalidated_at: Option<Instant>,
    offline_streak: u32,
    backoff_until: Option<Instant>,
}

/// Result of a lightweight monitor probe (WebSub -> Atom feed/ETag -> punctual status check -> HTML fallback).
#[derive(Debug, Clone)]
pub struct ChannelProbeOutcome {
    pub item: Option<YouTubeLiveItem>,
    pub source: String,
    pub channel_id: Option<String>,
    pub skipped_backoff: bool,
}

/// Extract a canonical YouTube `UC...` channel ID directly from a target string/URL if present.
pub fn extract_channel_id_from_target(raw_target: &str) -> Option<String> {
    static UC_RE: OnceLock<Regex> = OnceLock::new();
    let uc_re = UC_RE.get_or_init(|| Regex::new(r"\b(UC[a-zA-Z0-9_-]{22})\b").unwrap());
    uc_re
        .captures(raw_target.trim())
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// Extract a `UC...` channel ID from YouTube channel/watch HTML once so future cycles avoid HTML scraping.
pub fn extract_channel_id_from_html(html: &str) -> Option<String> {
    static JSON_RE: OnceLock<Regex> = OnceLock::new();
    let re = JSON_RE.get_or_init(|| {
        Regex::new(r#""(?:channelId|externalId|browseId)"\s*:\s*"(UC[a-zA-Z0-9_-]{22})""#).unwrap()
    });
    re.captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// Parse YouTube Atom XML entries (`/feeds/videos.xml` or WebSub push notification) into `(channel_id, video_id, title)`.
pub fn parse_youtube_atom_entries(xml: &str) -> Vec<(String, String, Option<String>)> {
    static ENTRY_RE: OnceLock<Regex> = OnceLock::new();
    static VID_RE: OnceLock<Regex> = OnceLock::new();
    static CH_RE: OnceLock<Regex> = OnceLock::new();
    static TITLE_RE: OnceLock<Regex> = OnceLock::new();

    let entry_re = ENTRY_RE.get_or_init(|| Regex::new(r"(?s)<entry\b[^>]*>(.*?)</entry>").unwrap());
    let vid_re = VID_RE
        .get_or_init(|| Regex::new(r"<yt:videoId>\s*([a-zA-Z0-9_-]{11})\s*</yt:videoId>").unwrap());
    let ch_re = CH_RE.get_or_init(|| {
        Regex::new(r"<yt:channelId>\s*(UC[a-zA-Z0-9_-]{22})\s*</yt:channelId>").unwrap()
    });
    let title_re = TITLE_RE.get_or_init(|| Regex::new(r"(?s)<title>(.*?)</title>").unwrap());

    let mut out = Vec::new();
    for cap in entry_re.captures_iter(xml) {
        let block = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let Some(vid) = vid_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
        else {
            continue;
        };
        let Some(ch) = ch_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
        else {
            continue;
        };
        let title = title_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| !s.is_empty());
        out.push((ch, vid, title));
    }
    out
}

pub struct YouTubeDiscoveryService {
    store: Arc<AccountStore>,
    http: reqwest::Client,
    cache: Mutex<HashMap<String, CacheEntry>>,
    cache_ttl: Duration,
    radar_ttl: Duration,
    youtube_base_url: String,
    data_api_base_url: String,
    data_api_key: Option<String>,
    revalidate_ttl: Duration,
    channel_states: Mutex<HashMap<String, ChannelFeedState>>,
    push_dedup: Mutex<HashSet<String>>,
    metrics: YouTubeDiscoveryMetrics,
}

impl YouTubeDiscoveryService {
    pub fn new(store: Arc<AccountStore>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(YT_UA)
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        let data_api_key = std::env::var("P9X_YOUTUBE_API_KEY")
            .or_else(|_| std::env::var("YOUTUBE_API_KEY"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            store,
            http,
            cache: Mutex::new(HashMap::new()),
            cache_ttl: Duration::from_secs(60),
            radar_ttl: Duration::from_secs(45),
            youtube_base_url: DEFAULT_YT_BASE_URL.to_string(),
            data_api_base_url: DEFAULT_YT_DATA_API_BASE_URL.to_string(),
            data_api_key,
            revalidate_ttl: Duration::from_secs(DEFAULT_REVALIDATE_TTL_SECS),
            channel_states: Mutex::new(HashMap::new()),
            push_dedup: Mutex::new(HashSet::new()),
            metrics: YouTubeDiscoveryMetrics::default(),
        }
    }

    /// Override base URLs and optional Data API key (primarily for deterministic loopback tests).
    pub fn with_endpoints(
        mut self,
        youtube_base_url: impl Into<String>,
        data_api_base_url: impl Into<String>,
        data_api_key: Option<String>,
    ) -> Self {
        self.youtube_base_url = youtube_base_url.into().trim_end_matches('/').to_string();
        self.data_api_base_url = data_api_base_url.into().trim_end_matches('/').to_string();
        self.data_api_key = data_api_key;
        self
    }

    pub fn metrics_snapshot(&self) -> YouTubeDiscoveryMetricsSnapshot {
        YouTubeDiscoveryMetricsSnapshot {
            push_hits: self.metrics.push_hits.load(Ordering::Relaxed),
            feed_hits: self.metrics.feed_hits.load(Ordering::Relaxed),
            feed_not_modified: self.metrics.feed_not_modified.load(Ordering::Relaxed),
            api_status_checks: self.metrics.api_status_checks.load(Ordering::Relaxed),
            html_fallbacks: self.metrics.html_fallbacks.load(Ordering::Relaxed),
            rate_limited: self.metrics.rate_limited.load(Ordering::Relaxed),
            quota_units_estimated: self.metrics.quota_units_estimated.load(Ordering::Relaxed),
        }
    }

    /// Ingest a YouTube WebSub (PubSubHubbub) Atom XML push notification with `videoId` deduplication.
    /// Returns accepted `(channel_id, video_id)` pairs queued for punctual live status verification.
    pub fn ingest_websub_atom(&self, xml: &str) -> Vec<(String, String)> {
        let entries = parse_youtube_atom_entries(xml);
        let mut accepted = Vec::new();
        for (channel_id, video_id, _title) in entries {
            let dedup_key = format!("{channel_id}:{video_id}");
            let is_new = if let Ok(mut seen) = self.push_dedup.lock() {
                if seen.len() > 2000 {
                    seen.clear();
                }
                seen.insert(dedup_key)
            } else {
                true
            };
            if !is_new {
                continue;
            }
            self.metrics.push_hits.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut map) = self.channel_states.lock() {
                let st = map.entry(channel_id.clone()).or_default();
                st.channel_id = Some(channel_id.clone());
                st.pending_push_video_id = Some(video_id.clone());
                st.backoff_until = None;
                st.offline_streak = 0;
            }
            accepted.push((channel_id, video_id));
        }
        accepted
    }

    fn canonical_state_key(raw_target: &str) -> String {
        if let Some(uc) = extract_channel_id_from_target(raw_target) {
            return uc;
        }
        raw_target.trim().to_ascii_lowercase()
    }

    fn rewrite_youtube_url(&self, canonical_url: &str) -> String {
        if self.youtube_base_url == DEFAULT_YT_BASE_URL {
            canonical_url.to_string()
        } else if let Some(rest) = canonical_url.strip_prefix(DEFAULT_YT_BASE_URL) {
            format!("{}{}", self.youtube_base_url, rest)
        } else {
            canonical_url.to_string()
        }
    }

    /// Confirm live status for a single candidate `video_id`:
    /// uses YouTube Data API `videos.list` (1 unit) when an API key is configured,
    /// otherwise performs a single punctual `/watch?v=<id>` check.
    pub async fn check_video_status_lightweight(
        &self,
        video_id: &str,
        raw_target: &str,
    ) -> P9xResult<(Option<YouTubeLiveItem>, &'static str)> {
        if let Some(ref api_key) = self.data_api_key {
            let url = format!(
                "{}/videos?part=snippet,liveStreamingDetails&id={video_id}&key={api_key}",
                self.data_api_base_url
            );
            self.metrics.api_status_checks.fetch_add(1, Ordering::Relaxed);
            self.metrics
                .quota_units_estimated
                .fetch_add(1, Ordering::Relaxed);
            let resp = self
                .http
                .get(&url)
                .send()
                .await
                .map_err(|e| p9x_core::P9xError::BadGateway(format!("YouTube Data API error: {e}")))?;
            let code = resp.status().as_u16();
            if code == 403 || code == 429 {
                self.metrics.rate_limited.fetch_add(1, Ordering::Relaxed);
                return Err(p9x_core::P9xError::ServiceUnavailable(format!(
                    "YouTube Data API limitada temporalmente (HTTP {code})."
                )));
            }
            if !resp.status().is_success() {
                return Err(p9x_core::P9xError::BadGateway(format!(
                    "YouTube Data API respondió HTTP {code}."
                )));
            }
            let body: serde_json::Value = resp.json().await.map_err(|e| {
                p9x_core::P9xError::BadGateway(format!("YouTube Data API JSON inválido: {e}"))
            })?;
            let Some(item) = body.pointer("/items/0") else {
                return Ok((None, "data_api"));
            };
            let broadcast = item
                .pointer("/snippet/liveBroadcastContent")
                .and_then(|v| v.as_str())
                .unwrap_or("none");
            let has_actual_start = item
                .pointer("/liveStreamingDetails/actualStartTime")
                .and_then(|v| v.as_str())
                .is_some();
            let has_actual_end = item
                .pointer("/liveStreamingDetails/actualEndTime")
                .and_then(|v| v.as_str())
                .is_some();
            let is_live = broadcast == "live" || (has_actual_start && !has_actual_end);
            let viewers = item
                .pointer("/liveStreamingDetails/concurrentViewers")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let title = item
                .pointer("/snippet/title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let channel_name = item
                .pointer("/snippet/channelTitle")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let thumb = item
                .pointer("/snippet/thumbnails/high/url")
                .or_else(|| item.pointer("/snippet/thumbnails/default/url"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            return Ok((
                Some(YouTubeLiveItem {
                    id: video_id.to_string(),
                    title,
                    url: format!("https://www.youtube.com/watch?v={video_id}"),
                    channel_name,
                    channel_handle: raw_target.to_string(),
                    channel_url: raw_target.to_string(),
                    thumbnail_url: thumb,
                    viewers,
                    is_live,
                    duration_sec: 0,
                }),
                "data_api",
            ));
        }

        // Single-video punctual HTML check (never full channel listing scrape).
        let watch_url = format!("{}/watch?v={video_id}", self.youtube_base_url);
        let item = self.lookup_url_html(&watch_url, raw_target).await?;
        Ok((item, "watch_check"))
    }

    /// Lightweight monitor check for a known channel:
    /// 1) WebSub push pending videoId -> punctual single-video confirmation;
    /// 2) Official Atom feed (`/feeds/videos.xml?channel_id=UC...`) with `ETag`/`Last-Modified` -> 0 HTML scrapes on `304` or unchanged `videoId`;
    /// 3) One-time `@handle` -> `UC...` resolution + HTML fallback only when channelId is unknown.
    pub async fn check_channel_lightweight(
        &self,
        raw_target: &str,
        force: bool,
    ) -> P9xResult<ChannelProbeOutcome> {
        let key = Self::canonical_state_key(raw_target);
        let now = Instant::now();

        let (known_cid, pending_vid, prev_etag, prev_lm, prev_vid, last_rev, backoff_until) = {
            let mut map = self.channel_states.lock().unwrap();
            let st = map.entry(key.clone()).or_default();
            if st.channel_id.is_none() {
                st.channel_id = extract_channel_id_from_target(raw_target);
            }
            (
                st.channel_id.clone(),
                st.pending_push_video_id.take(),
                st.etag.clone(),
                st.last_modified.clone(),
                st.last_seen_video_id.clone(),
                st.last_revalidated_at,
                st.backoff_until,
            )
        };

        // Also check if a WebSub push arrived under the UC channel_id key when target was a @handle.
        let pending_vid = pending_vid.or_else(|| {
            let cid = known_cid.as_ref()?;
            if cid == &key {
                return None;
            }
            let mut map = self.channel_states.lock().unwrap();
            map.get_mut(cid).and_then(|s| s.pending_push_video_id.take())
        });

        if !force
            && pending_vid.is_none()
            && let Some(until) = backoff_until
            && until > now
        {
            return Ok(ChannelProbeOutcome {
                item: None,
                source: "backoff_skip".into(),
                channel_id: known_cid,
                skipped_backoff: true,
            });
        }

        // 1) WebSub Push notification candidate
        if let Some(vid) = pending_vid {
            let (item, check_src) = self.check_video_status_lightweight(&vid, raw_target).await?;
            if let Ok(mut map) = self.channel_states.lock() {
                let st = map.entry(key.clone()).or_default();
                st.last_seen_video_id = Some(vid);
                st.last_revalidated_at = Some(Instant::now());
                st.offline_streak = 0;
                st.backoff_until = None;
            }
            return Ok(ChannelProbeOutcome {
                item,
                source: format!("websub+{check_src}"),
                channel_id: known_cid,
                skipped_backoff: false,
            });
        }

        // 2) Official Atom feed with ETag / Last-Modified conditional GET
        if let Some(cid) = known_cid.clone() {
            let feed_url = format!("{}/feeds/videos.xml?channel_id={cid}", self.youtube_base_url);
            self.metrics.feed_hits.fetch_add(1, Ordering::Relaxed);
            let mut req = self.http.get(&feed_url);
            if let Some(ref etag) = prev_etag {
                req = req.header("If-None-Match", etag);
            }
            if let Some(ref lm) = prev_lm {
                req = req.header("If-Modified-Since", lm);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| p9x_core::P9xError::BadGateway(format!("YouTube feed error: {e}")))?;
            let status = resp.status().as_u16();
            if status == 304 {
                self.metrics
                    .feed_not_modified
                    .fetch_add(1, Ordering::Relaxed);
                self.apply_offline_backoff(&key);
                return Ok(ChannelProbeOutcome {
                    item: None,
                    source: "atom_feed_304".into(),
                    channel_id: Some(cid),
                    skipped_backoff: false,
                });
            }
            if status == 403 || status == 429 {
                self.metrics.rate_limited.fetch_add(1, Ordering::Relaxed);
                self.apply_rate_limit_backoff(&key);
                return Err(p9x_core::P9xError::ServiceUnavailable(format!(
                    "YouTube limitó temporalmente el feed del canal (HTTP {status})."
                )));
            }
            if resp.status().is_success() {
                let new_etag = resp
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(ToString::to_string);
                let new_lm = resp
                    .headers()
                    .get("last-modified")
                    .and_then(|v| v.to_str().ok())
                    .map(ToString::to_string);
                let xml = resp.text().await.unwrap_or_default();
                let entries = parse_youtube_atom_entries(&xml);
                let latest_vid = entries.first().map(|(_, v, _)| v.clone());

                if let Ok(mut map) = self.channel_states.lock() {
                    let st = map.entry(key.clone()).or_default();
                    if new_etag.is_some() {
                        st.etag = new_etag;
                    }
                    if new_lm.is_some() {
                        st.last_modified = new_lm;
                    }
                }

                let Some(vid) = latest_vid else {
                    self.apply_offline_backoff(&key);
                    return Ok(ChannelProbeOutcome {
                        item: None,
                        source: "atom_feed_empty".into(),
                        channel_id: Some(cid),
                        skipped_backoff: false,
                    });
                };

                let unchanged = prev_vid.as_deref() == Some(vid.as_str())
                    && last_rev.is_some_and(|t| now.duration_since(t) < self.revalidate_ttl);
                if unchanged && !force {
                    self.apply_offline_backoff(&key);
                    return Ok(ChannelProbeOutcome {
                        item: None,
                        source: "atom_feed_unchanged".into(),
                        channel_id: Some(cid),
                        skipped_backoff: false,
                    });
                }

                let (item, check_src) =
                    self.check_video_status_lightweight(&vid, raw_target).await?;
                if let Ok(mut map) = self.channel_states.lock() {
                    let st = map.entry(key.clone()).or_default();
                    st.last_seen_video_id = Some(vid);
                    st.last_revalidated_at = Some(Instant::now());
                    if item.as_ref().is_some_and(|i| i.is_live) {
                        st.offline_streak = 0;
                        st.backoff_until = None;
                    }
                }
                if !item.as_ref().is_some_and(|i| i.is_live) {
                    self.apply_offline_backoff(&key);
                }
                return Ok(ChannelProbeOutcome {
                    item,
                    source: format!("atom_feed+{check_src}"),
                    channel_id: Some(cid),
                    skipped_backoff: false,
                });
            }
        }

        // 3) One-time @handle -> UC... resolution / HTML fallback
        self.metrics.html_fallbacks.fetch_add(1, Ordering::Relaxed);
        let Some(canonical_url) = extract_youtube_target(raw_target) else {
            return Ok(ChannelProbeOutcome {
                item: None,
                source: "invalid_target".into(),
                channel_id: None,
                skipped_backoff: false,
            });
        };
        let fetch_url = self.rewrite_youtube_url(&canonical_url);
        let html = match self.fetch_youtube_html(Url::parse(&fetch_url)?).await {
            Ok(h) => h,
            Err((code, msg)) => {
                if code == "blocked" {
                    self.metrics.rate_limited.fetch_add(1, Ordering::Relaxed);
                    self.apply_rate_limit_backoff(&key);
                }
                return Err(p9x_core::P9xError::BadGateway(msg));
            }
        };

        let discovered_cid = extract_channel_id_from_html(&html);
        if let Some(ref cid) = discovered_cid
            && let Ok(mut map) = self.channel_states.lock()
        {
            let st = map.entry(key.clone()).or_default();
            st.channel_id = Some(cid.clone());
        }

        let item = parse_live_item_from_html(&html, raw_target, &canonical_url)?;
        if item.as_ref().is_some_and(|i| i.is_live) {
            if let Ok(mut map) = self.channel_states.lock() {
                let st = map.entry(key).or_default();
                st.offline_streak = 0;
                st.backoff_until = None;
                st.last_revalidated_at = Some(Instant::now());
            }
        } else {
            self.apply_offline_backoff(&key);
        }

        Ok(ChannelProbeOutcome {
            item,
            source: "html_fallback".into(),
            channel_id: discovered_cid.or(known_cid),
            skipped_backoff: false,
        })
    }

    fn apply_offline_backoff(&self, key: &str) {
        if let Ok(mut map) = self.channel_states.lock() {
            let st = map.entry(key.to_string()).or_default();
            st.offline_streak = st.offline_streak.saturating_add(1);
            // Adaptive backoff only kicks in after 3 consecutive offline checks (120s -> 240s -> 480s -> 900s).
            if st.offline_streak >= 3 {
                let shift = (st.offline_streak - 3).min(4);
                let secs = (120_u64.saturating_mul(1_u64 << shift)).min(MAX_BACKOFF_SECS);
                st.backoff_until = Some(Instant::now() + Duration::from_secs(secs));
            }
        }
    }

    fn apply_rate_limit_backoff(&self, key: &str) {
        if let Ok(mut map) = self.channel_states.lock() {
            let st = map.entry(key.to_string()).or_default();
            st.offline_streak = st.offline_streak.saturating_add(1);
            let secs = (180_u64.saturating_mul(st.offline_streak as u64)).min(MAX_BACKOFF_SECS);
            st.backoff_until = Some(Instant::now() + Duration::from_secs(secs));
        }
    }

    async fn lookup_url_html(
        &self,
        fetch_url: &str,
        raw_target: &str,
    ) -> P9xResult<Option<YouTubeLiveItem>> {
        let html = self
            .fetch_youtube_html(Url::parse(fetch_url)?)
            .await
            .map_err(|(code, message)| {
                if code == "blocked" {
                    self.metrics.rate_limited.fetch_add(1, Ordering::Relaxed);
                }
                p9x_core::P9xError::BadGateway(message)
            })?;
        parse_live_item_from_html(&html, raw_target, fetch_url)
    }

    fn get_cached(&self, key: &str) -> Option<DiscoveryResponse> {
        let mut g = self.cache.lock().ok()?;
        let now = Instant::now();
        g.retain(|_, v| now.duration_since(v.ts) < v.ttl);
        g.get(key).map(|e| {
            let mut val = e.value.clone();
            val.cached = true;
            val
        })
    }

    fn put_cached(&self, key: String, ttl: Duration, value: DiscoveryResponse) {
        if let Ok(mut g) = self.cache.lock() {
            if g.len() >= 50
                && let Some(oldest) = g
                    .iter()
                    .min_by_key(|(_, v)| v.ts)
                    .map(|(k, _)| k.clone())
            {
                g.remove(&oldest);
            }
            g.insert(
                key,
                CacheEntry {
                    ts: Instant::now(),
                    ttl,
                    value,
                },
            );
        }
    }

    async fn fetch_youtube_html(&self, url: Url) -> Result<String, (&'static str, String)> {
        let network_error = |_| ("network_error", "No se pudo completar la consulta a YouTube.".into());
        let response = self.http.get(url)
            .header("Accept-Language", "es-419,es;q=0.9,en;q=0.8")
            .send().await.map_err(network_error)?;
        let status = response.status();
        classify_youtube_status(status.as_u16())?;
        if response.url().path().starts_with("/sorry/") {
            return Err(("blocked", "YouTube solicitó una verificación temporal.".into()));
        }
        let html = response.text().await.map_err(network_error)?;
        if html.contains("id=\"captcha-form\"") || html.contains("action=\"/sorry/") {
            return Err(("blocked", "YouTube solicitó una verificación temporal.".into()));
        }
        Ok(html)
    }

    pub async fn search_live(
        &self,
        query: &str,
        limit: usize,
        min_viewers: u64,
        force_refresh: bool,
    ) -> P9xResult<DiscoveryResponse> {
        let key = format!("live:{}:{}:{}", query.trim().to_ascii_lowercase(), limit, min_viewers);
        if !force_refresh && let Some(hit) = self.get_cached(&key) {
            return Ok(hit);
        }
        let mut url = Url::parse(&format!("{}/results", self.youtube_base_url))?;
        url.query_pairs_mut()
            .append_pair("search_query", query.trim())
            .append_pair("sp", "EgJAAQ=="); // YouTube Live filter

        let page = self.fetch_youtube_html(url).await;
        let data = match page.and_then(|html| parse_search_data(&html)) {
            Ok(data) => data,
            Err((code, error)) => {
                if code == "blocked" {
                    self.metrics.rate_limited.fetch_add(1, Ordering::Relaxed);
                }
                return Ok(DiscoveryResponse {
                    blocked: code == "blocked",
                    code: Some(code.into()),
                    error: Some(error),
                    ..Default::default()
                });
            }
        };
        let mut items = Vec::new();
        collect_video_renderers(&data, &mut items, true);
        items.retain(|i| i.viewers >= min_viewers);
        items.sort_by_key(|a| std::cmp::Reverse(a.viewers));
        items.truncate(limit.clamp(1, 50));

        let resp = DiscoveryResponse {
            success: true,
            blocked: false,
            cached: false,
            items,
            ..Default::default()
        };
        self.put_cached(key, self.cache_ttl, resp.clone());
        Ok(resp)
    }

    pub async fn search_recordings(&self, query: &str, limit: usize, short_only: bool) -> P9xResult<Vec<YouTubeLiveItem>> {
        let query = query.trim();
        if query.is_empty() {
            return Err(p9x_core::P9xError::BadRequest("Indica un tema para buscar clips.".into()));
        }
        let limit = limit.clamp(1, 40);
        let key = format!("recordings:{}:{limit}:{short_only}", query.to_lowercase());
        if let Some(hit) = self.get_cached(&key) {
            return Ok(hit.items);
        }
        let mut url = Url::parse("https://www.youtube.com/results")?;
        url.query_pairs_mut().append_pair("search_query", query);
        let html = self.http.get(url).send().await?.error_for_status()?.text().await?;
        let data = extract_json_assignment(&html, "var ytInitialData =")
            .or_else(|| extract_json_assignment(&html, "ytInitialData ="))
            .ok_or_else(|| p9x_core::P9xError::BadGateway("YouTube no devolvió resultados de búsqueda válidos.".into()))?;
        let mut items = Vec::new();
        collect_video_renderers(&data, &mut items, false);
        let mut ids = std::collections::HashSet::new();
        items.retain(|item| !item.is_live && item.duration_sec > 0
            && (!short_only || item.duration_sec <= 240) && ids.insert(item.id.clone()));
        items.truncate(limit);
        self.put_cached(key, self.cache_ttl, DiscoveryResponse { success: true, items: items.clone(), ..Default::default() });
        Ok(items)
    }

    pub async fn lookup_target(&self, raw_target: &str) -> P9xResult<Option<YouTubeLiveItem>> {
        let Some(url) = extract_youtube_target(raw_target) else {
            return Ok(None);
        };
        let fetch_url = self.rewrite_youtube_url(&url);
        let html = self.fetch_youtube_html(Url::parse(&fetch_url)?).await
            .map_err(|(code, message)| {
                if code == "blocked" {
                    self.metrics.rate_limited.fetch_add(1, Ordering::Relaxed);
                }
                p9x_core::P9xError::BadGateway(message)
            })?;
        parse_live_item_from_html(&html, raw_target, &url)
    }

    pub async fn check_radar(&self, force_refresh: bool) -> P9xResult<DiscoveryResponse> {
        let key = "radar:all".to_string();
        if !force_refresh && let Some(hit) = self.get_cached(&key) {
            return Ok(hit);
        }
        let creators = self.store.list_radar();
        let results: Vec<_> = stream::iter(creators)
            .map(|creator| async move {
                let result = self.lookup_target(&creator.handle).await;
                (creator.handle, result)
            })
            .buffer_unordered(4)
            .collect()
            .await;

        let mut resp = DiscoveryResponse { success: true, ..Default::default() };
        for (handle, result) in results {
            match result {
                Ok(Some(item)) if item.is_live => resp.items.push(item),
                Err(err) => { resp.channel_errors.insert(handle, err.to_string()); }
                _ => {}
            }
        }
        if resp.channel_errors.is_empty() {
            self.put_cached(key, self.radar_ttl, resp.clone());
        }
        Ok(resp)
    }
}

fn parse_live_item_from_html(
    html: &str,
    raw_target: &str,
    canonical_url: &str,
) -> P9xResult<Option<YouTubeLiveItem>> {
    let Some(pr) = extract_json_assignment(html, "var ytInitialPlayerResponse =")
        .or_else(|| extract_json_assignment(html, "ytInitialPlayerResponse ="))
    else {
        if extract_json_assignment(html, "var ytInitialData =").is_some()
            || extract_json_assignment(html, "ytInitialData =").is_some()
        {
            return Ok(None);
        }
        return Err(p9x_core::P9xError::BadGateway(
            "YouTube devolvió un formato de canal que el panel no reconoce.".into(),
        ));
    };
    let vd = match pr.get("videoDetails") {
        Some(v) => v,
        None => return Ok(None),
    };
    let is_live = vd.get("isLive").and_then(|v| v.as_bool()).unwrap_or(false)
        || vd
            .get("isLiveContent")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            && pr
                .pointer("/playabilityStatus/status")
                .and_then(|v| v.as_str())
                == Some("OK");

    let id = vd
        .get("videoId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if id.is_empty() {
        return Ok(None);
    }
    Ok(Some(YouTubeLiveItem {
        url: format!("https://www.youtube.com/watch?v={id}"),
        id,
        title: vd
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        channel_name: vd
            .get("author")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        channel_handle: raw_target.to_string(),
        channel_url: canonical_url.to_string(),
        thumbnail_url: vd
            .pointer("/thumbnail/thumbnails/0/url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        viewers: vd
            .get("viewCount")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0),
        is_live,
        duration_sec: vd
            .get("lengthSeconds")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0),
    }))
}

fn classify_youtube_status(status: u16) -> Result<(), (&'static str, String)> {
    match status {
        200..=299 => Ok(()),
        401 | 403 | 429 => Err(("blocked", format!("YouTube bloqueó temporalmente la consulta (HTTP {status})."))),
        _ => Err(("http_error", format!("YouTube respondió con HTTP {status}."))),
    }
}

fn parse_search_data(html: &str) -> Result<serde_json::Value, (&'static str, String)> {
    extract_json_assignment(html, "var ytInitialData =")
        .or_else(|| extract_json_assignment(html, "ytInitialData ="))
        .ok_or(("format_changed", "YouTube devolvió un formato de búsqueda que el panel no reconoce.".into()))
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    #[test]
    fn distinguishes_empty_search_from_http_and_format_errors() {
        assert_eq!(classify_youtube_status(403).unwrap_err().0, "blocked");
        assert_eq!(classify_youtube_status(429).unwrap_err().0, "blocked");
        assert_eq!(classify_youtube_status(503).unwrap_err().0, "http_error");
        assert_eq!(parse_search_data("<html></html>").unwrap_err().0, "format_changed");
        let data = parse_search_data("<script>var ytInitialData = {\"contents\":[]};</script>").unwrap();
        let mut items = Vec::new();
        collect_video_renderers(&data, &mut items, true);
        assert!(items.is_empty());
    }

    #[tokio::test]
    async fn websub_atom_push_and_feed_304_eliminate_html_scrapes_and_track_quota() {
        use std::sync::atomic::AtomicUsize;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let feed_hits = Arc::new(AtomicUsize::new(0));
        let api_hits = Arc::new(AtomicUsize::new(0));
        let html_hits = Arc::new(AtomicUsize::new(0));
        let fh = feed_hits.clone();
        let ah = api_hits.clone();
        let hh = html_hits.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock yt");
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let fh = fh.clone();
                let ah = ah.clone();
                let hh = hh.clone();
                tokio::spawn(async move {
                    let mut buf = [0_u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let has_inm = req.to_ascii_lowercase().contains("if-none-match: \"etag-1\"");

                    let resp = if path.starts_with("/feeds/videos.xml") {
                        fh.fetch_add(1, Ordering::SeqCst);
                        if has_inm {
                            "HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                                .to_string()
                        } else {
                            let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry>
    <yt:videoId>vidOffline1</yt:videoId>
    <yt:channelId>UC_x5XG1OV2P6uZZ5FSM9Ttw</yt:channelId>
    <title>Recorded Clip</title>
  </entry>
</feed>"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/atom+xml\r\nETag: \"etag-1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                xml.len(),
                                xml
                            )
                        }
                    } else if path.starts_with("/youtube/v3/videos") {
                        ah.fetch_add(1, Ordering::SeqCst);
                        let body = if path.contains("vidLiveNow2") {
                            r#"{"items":[{"id":"vidLiveNow2","snippet":{"title":"EN VIVO AHORA","channelTitle":"Canal Test","liveBroadcastContent":"live"},"liveStreamingDetails":{"concurrentViewers":"321","actualStartTime":"2026-12-16T00:00:00Z"}}]}"#
                        } else {
                            r#"{"items":[{"id":"vidOffline1","snippet":{"title":"Recorded Clip","channelTitle":"Canal Test","liveBroadcastContent":"none"}}]}"#
                        };
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    } else {
                        hh.fetch_add(1, Ordering::SeqCst);
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string()
                    };
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        let tmp = std::env::temp_dir().join(format!("p9x_yt_phase5_{}", p9x_core::short_id("yt")));
        std::fs::create_dir_all(&tmp).unwrap();
        let store = Arc::new(AccountStore::load(p9x_core::AppPaths::new(&tmp)).unwrap());
        let svc = YouTubeDiscoveryService::new(store).with_endpoints(
            format!("http://{addr}"),
            format!("http://{addr}/youtube/v3"),
            Some("test-api-key".into()),
        );

        let target = "https://www.youtube.com/channel/UC_x5XG1OV2P6uZZ5FSM9Ttw/live";

        // 1) First check: fetches Atom feed (200) -> sees vidOffline1 -> 1 Data API check (offline), 0 HTML scrapes.
        let r1 = svc.check_channel_lightweight(target, false).await.unwrap();
        assert_eq!(r1.source, "atom_feed+data_api");
        assert!(r1.item.as_ref().is_some_and(|i| !i.is_live));
        assert_eq!(html_hits.load(Ordering::SeqCst), 0);

        // 2) Second check: sends If-None-Match -> 304 Not Modified -> 0 extra Data API calls, 0 HTML scrapes.
        let r2 = svc.check_channel_lightweight(target, false).await.unwrap();
        assert_eq!(r2.source, "atom_feed_304");
        assert!(r2.item.is_none());
        assert_eq!(api_hits.load(Ordering::SeqCst), 1);
        assert_eq!(html_hits.load(Ordering::SeqCst), 0);

        // 3) WebSub push arrives with new live videoId (duplicate delivery is deduplicated).
        let push_xml = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015"><entry><yt:videoId>vidLiveNow2</yt:videoId><yt:channelId>UC_x5XG1OV2P6uZZ5FSM9Ttw</yt:channelId><title>EN VIVO</title></entry></feed>"#;
        assert_eq!(svc.ingest_websub_atom(push_xml).len(), 1);
        assert_eq!(svc.ingest_websub_atom(push_xml).len(), 0, "duplicate push must be ignored");

        // 4) Next check processes WebSub push directly -> 1 punctual Data API check -> detects live, 0 HTML scrapes.
        let r3 = svc.check_channel_lightweight(target, false).await.unwrap();
        assert_eq!(r3.source, "websub+data_api");
        let live_item = r3.item.expect("expected live item");
        assert!(live_item.is_live);
        assert_eq!(live_item.id, "vidLiveNow2");
        assert_eq!(live_item.viewers, 321);

        let metrics = svc.metrics_snapshot();
        assert_eq!(metrics.push_hits, 1);
        assert_eq!(metrics.feed_hits, 2);
        assert_eq!(metrics.feed_not_modified, 1);
        assert_eq!(metrics.api_status_checks, 2);
        assert_eq!(metrics.quota_units_estimated, 2);
        assert_eq!(metrics.html_fallbacks, 0);

        srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn search_live_loopback_distinguishes_empty_blocked_and_format_changed() {
        use std::sync::atomic::AtomicU8;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let mode = Arc::new(AtomicU8::new(0));
        let m_clone = mode.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock search");
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let m = m_clone.clone();
                tokio::spawn(async move {
                    let mut buf = [0_u8; 2048];
                    let _ = stream.read(&mut buf).await;
                    let resp = match m.load(Ordering::SeqCst) {
                        0 => {
                            let body = "<script>var ytInitialData = {\"contents\":[]};</script>";
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            )
                        }
                        1 => "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string(),
                        _ => {
                            let body = "<html><body>layout changed</body></html>";
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            )
                        }
                    };
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        let tmp = std::env::temp_dir().join(format!("p9x_yt_search_{}", p9x_core::short_id("yt")));
        std::fs::create_dir_all(&tmp).unwrap();
        let store = Arc::new(AccountStore::load(p9x_core::AppPaths::new(&tmp)).unwrap());
        let svc = YouTubeDiscoveryService::new(store).with_endpoints(
            format!("http://{addr}"),
            format!("http://{addr}/youtube/v3"),
            None,
        );

        let empty = svc.search_live("roblox", 5, 0, true).await.unwrap();
        assert!(empty.success);
        assert!(!empty.blocked);
        assert!(empty.items.is_empty());

        mode.store(1, Ordering::SeqCst);
        let blocked = svc.search_live("roblox", 5, 0, true).await.unwrap();
        assert!(!blocked.success);
        assert!(blocked.blocked);
        assert_eq!(blocked.code.as_deref(), Some("blocked"));

        mode.store(2, Ordering::SeqCst);
        let changed = svc.search_live("roblox", 5, 0, true).await.unwrap();
        assert!(!changed.success);
        assert!(!changed.blocked);
        assert_eq!(changed.code.as_deref(), Some("format_changed"));

        srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
