use futures_util::stream::{self, StreamExt};
use p9x_core::{AccountStore, P9xResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use url::Url;

const YT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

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

pub struct YouTubeDiscoveryService {
    store: Arc<AccountStore>,
    http: reqwest::Client,
    cache: Mutex<HashMap<String, CacheEntry>>,
    cache_ttl: Duration,
    radar_ttl: Duration,
}

impl YouTubeDiscoveryService {
    pub fn new(store: Arc<AccountStore>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(YT_UA)
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self {
            store,
            http,
            cache: Mutex::new(HashMap::new()),
            cache_ttl: Duration::from_secs(60),
            radar_ttl: Duration::from_secs(45),
        }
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
        let mut url = Url::parse("https://www.youtube.com/results")?;
        url.query_pairs_mut()
            .append_pair("search_query", query.trim())
            .append_pair("sp", "EgJAAQ=="); // YouTube Live filter

        let page = self.fetch_youtube_html(url).await;
        let data = match page.and_then(|html| parse_search_data(&html)) {
            Ok(data) => data,
            Err((code, error)) => return Ok(DiscoveryResponse {
                blocked: code == "blocked",
                code: Some(code.into()),
                error: Some(error),
                ..Default::default()
            }),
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
        let html = self.fetch_youtube_html(Url::parse(&url)?).await
            .map_err(|(_, message)| p9x_core::P9xError::BadGateway(message))?;

        let Some(pr) = extract_json_assignment(&html, "var ytInitialPlayerResponse =")
            .or_else(|| extract_json_assignment(&html, "ytInitialPlayerResponse ="))
        else {
            if extract_json_assignment(&html, "var ytInitialData =").is_some()
                || extract_json_assignment(&html, "ytInitialData =").is_some()
            {
                return Ok(None);
            }
            return Err(p9x_core::P9xError::BadGateway("YouTube devolvió un formato de canal que el panel no reconoce.".into()));
        };
        let vd = match pr.get("videoDetails") {
            Some(v) => v,
            None => return Ok(None),
        };
        let is_live = vd
            .get("isLive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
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
            channel_url: url,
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
}
