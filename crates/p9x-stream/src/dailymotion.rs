use futures_util::stream::{self, StreamExt};
use p9x_core::{P9xError, P9xResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;

pub const DM_API_V2_BASE: &str = "https://api.dailymotion.com/v2";
const DM_PLAYER_META_BASE: &str = "https://www.dailymotion.com/player/metadata/video";
const DM_V2_VIDEO_FIELDS: &str = "id,title,duration,views_total,thumbnail_480_url,owner.screenname,aspect_ratio,language,private,is_password_protected,available_formats,subtitles";
const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailymotionVideo {
    pub id: String,
    pub platform: String,
    pub title: String,
    pub url: String,
    pub duration_sec: u64,
    pub views_total: u64,
    pub owner: String,
    pub thumbnail_url: String,
    pub aspect_ratio: f64,
    pub is_vertical: bool,
    pub max_quality: u32,
    pub available_qualities: Vec<u32>,
    pub language: String,
    pub has_subs: bool,
    pub sub_langs: Vec<String>,
}

/// Explicit status for Dailymotion API v2 search responses (prevents silent empty masking).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailymotionSearchStatus {
    Ok,
    Empty,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailymotionSearchReport {
    pub ok: bool,
    pub api_version: String,
    pub status: DailymotionSearchStatus,
    pub page: u32,
    pub has_more: bool,
    pub total: Option<u64>,
    pub items: Vec<DailymotionVideo>,
}

pub fn extract_dailymotion_id(url_or_id: &str) -> Option<String> {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    static ID_RE: OnceLock<Regex> = OnceLock::new();
    let s = url_or_id.trim();
    if s.is_empty() {
        return None;
    }
    let url_re = URL_RE.get_or_init(|| {
        Regex::new(r"(?i)^https?://(?:www\.|m\.)?(?:dailymotion\.com/(?:video|embed/video)/|dai\.ly/)([a-zA-Z0-9]+)").unwrap()
    });
    if let Some(caps) = url_re.captures(s) {
        return caps.get(1).map(|m| m.as_str().to_string());
    }
    let id_re = ID_RE.get_or_init(|| Regex::new(r"^x[a-zA-Z0-9]{4,14}$").unwrap());
    if id_re.is_match(s) {
        return Some(s.to_string());
    }
    None
}

#[derive(Debug, Clone)]
pub struct DailymotionScraper {
    http: reqwest::Client,
    api_v2_base: String,
    player_meta_base: String,
}

impl DailymotionScraper {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(UA)
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self {
            http,
            api_v2_base: DM_API_V2_BASE.to_string(),
            player_meta_base: DM_PLAYER_META_BASE.to_string(),
        }
    }

    /// Override API v2 and player metadata base URLs (for deterministic local mock tests).
    pub fn with_endpoints(
        mut self,
        api_v2_base: impl Into<String>,
        player_meta_base: impl Into<String>,
    ) -> Self {
        self.api_v2_base = api_v2_base.into().trim_end_matches('/').to_string();
        self.player_meta_base = player_meta_base.into().trim_end_matches('/').to_string();
        self
    }

    fn classify_v2_http_status(status: u16) -> P9xResult<()> {
        match status {
            200..=299 => Ok(()),
            403 | 429 => Err(P9xError::ServiceUnavailable(format!(
                "Dailymotion API v2 limitó o bloqueó temporalmente las consultas (HTTP {status})."
            ))),
            500..=599 => Err(P9xError::BadGateway(format!(
                "Dailymotion API v2 devolvió error de servidor (HTTP {status})."
            ))),
            _ => Err(P9xError::BadGateway(format!(
                "Dailymotion API v2 rechazó la consulta (HTTP {status})."
            ))),
        }
    }

    fn parse_v2_video_item(item: &serde_json::Value) -> Option<DailymotionVideo> {
        let clean_id = item.get("id").and_then(|v| v.as_str())?.trim().to_string();
        if clean_id.is_empty() {
            return None;
        }
        if item.get("private").and_then(|v| v.as_bool()).unwrap_or(false)
            || item
                .get("is_password_protected")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        {
            return None;
        }
        let dur = item.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
        if dur == 0 {
            return None;
        }
        let mut heights: Vec<u32> = item
            .get("available_formats")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| {
                        v.as_str()
                            .and_then(|s| s.trim_start_matches('l').trim_end_matches('p').parse::<u32>().ok())
                            .or_else(|| v.as_u64().map(|n| n as u32))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        heights.sort_unstable();
        heights.dedup();
        let max_quality = *heights.last().unwrap_or(&720);

        let ar = item
            .get("aspect_ratio")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.7778);
        let thumb = item
            .get("thumbnail_480_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let owner = item
            .get("owner.screenname")
            .and_then(|v| v.as_str())
            .or_else(|| item.pointer("/owner/screenname").and_then(|v| v.as_str()))
            .unwrap_or("Dailymotion")
            .to_string();
        let sub_langs: Vec<String> = item
            .get("subtitles")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let language = item
            .get("language")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let raw_title = item
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or(&clean_id);
        let title = raw_title.split_whitespace().collect::<Vec<_>>().join(" ");

        Some(DailymotionVideo {
            id: clean_id.clone(),
            platform: "dailymotion".to_string(),
            title,
            url: format!("https://www.dailymotion.com/video/{clean_id}"),
            duration_sec: dur,
            views_total: item
                .get("views_total")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            owner,
            thumbnail_url: thumb,
            aspect_ratio: (ar * 10000.0).round() / 10000.0,
            is_vertical: ar <= 0.85,
            max_quality,
            available_qualities: heights,
            language,
            has_subs: !sub_langs.is_empty(),
            sub_langs,
        })
    }

    /// Query video metadata via Dailymotion API v2 first; fall back to player metadata only when v2 lacks stream/duration fields.
    pub async fn probe_video(
        &self,
        vid_or_url: &str,
        base_item: Option<&serde_json::Value>,
    ) -> Option<DailymotionVideo> {
        if let Some(item) = base_item
            && let Some(parsed) = Self::parse_v2_video_item(item)
        {
            return Some(parsed);
        }

        let clean_id = extract_dailymotion_id(vid_or_url)
            .unwrap_or_else(|| vid_or_url.trim().to_string());
        if clean_id.is_empty() {
            return None;
        }

        // Primary: Dailymotion API v2 single-video endpoint
        let v2_url = format!("{}/video/{clean_id}", self.api_v2_base);
        if let Ok(resp) = self
            .http
            .get(&v2_url)
            .query(&[("fields", DM_V2_VIDEO_FIELDS)])
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(7))
            .send()
            .await
            && resp.status().is_success()
            && let Ok(v2_json) = resp.json::<serde_json::Value>().await
            && let Some(parsed) = Self::parse_v2_video_item(&v2_json)
        {
            return Some(parsed);
        }

        // Controlled fallback: legacy player metadata when v2 does not cover the video record
        let url = format!("{}/{clean_id}", self.player_meta_base);
        let meta: serde_json::Value = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(7))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;

        if !meta.is_object() || meta.get("error").is_some_and(|v| !v.is_null()) {
            return None;
        }
        if meta.get("private").and_then(|v| v.as_bool()).unwrap_or(false)
            || meta
                .get("is_password_protected")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        {
            return None;
        }

        let mut heights: Vec<u32> = meta
            .get("stream_formats")
            .and_then(|v| v.as_object())
            .map(|obj| {
                obj.keys()
                    .filter_map(|k| k.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        heights.sort_unstable();
        let has_qualities = meta
            .get("qualities")
            .and_then(|v| v.as_object())
            .is_some_and(|m| !m.is_empty());
        if heights.is_empty() && !has_qualities {
            return None;
        }
        let max_quality = *heights.last().unwrap_or(&480);

        let ar = meta
            .get("aspect_ratio")
            .and_then(|v| v.as_f64())
            .or_else(|| base_item.and_then(|b| b.get("aspect_ratio")).and_then(|v| v.as_f64()))
            .unwrap_or(1.7778);
        let dur = meta
            .get("duration")
            .and_then(|v| v.as_u64())
            .or_else(|| base_item.and_then(|b| b.get("duration")).and_then(|v| v.as_u64()))
            .unwrap_or(0);
        if dur == 0 {
            return None;
        }

        let thumb = base_item
            .and_then(|b| b.get("thumbnail_480_url"))
            .and_then(|v| v.as_str())
            .or_else(|| meta.pointer("/thumbnails/480").and_then(|v| v.as_str()))
            .or_else(|| meta.pointer("/thumbnails/360").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();

        let owner = base_item
            .and_then(|b| b.get("owner.screenname"))
            .and_then(|v| v.as_str())
            .or_else(|| meta.pointer("/owner/screenname").and_then(|v| v.as_str()))
            .or_else(|| meta.pointer("/owner/username").and_then(|v| v.as_str()))
            .unwrap_or("Dailymotion")
            .to_string();

        let sub_langs: Vec<String> = meta
            .pointer("/subtitles/data")
            .and_then(|v| v.as_object())
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();

        let language = meta
            .get("detected_language")
            .and_then(|v| v.as_str())
            .or_else(|| meta.get("language").and_then(|v| v.as_str()))
            .or_else(|| base_item.and_then(|b| b.get("language")).and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_ascii_lowercase();

        let raw_title = meta
            .get("title")
            .and_then(|v| v.as_str())
            .or_else(|| base_item.and_then(|b| b.get("title")).and_then(|v| v.as_str()))
            .unwrap_or(&clean_id);
        let title = raw_title.split_whitespace().collect::<Vec<_>>().join(" ");

        Some(DailymotionVideo {
            id: clean_id.clone(),
            platform: "dailymotion".to_string(),
            title,
            url: format!("https://www.dailymotion.com/video/{clean_id}"),
            duration_sec: dur,
            views_total: base_item
                .and_then(|b| b.get("views_total"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            owner,
            thumbnail_url: thumb,
            aspect_ratio: (ar * 10000.0).round() / 10000.0,
            is_vertical: ar <= 0.85,
            max_quality,
            available_qualities: heights,
            language,
            has_subs: !sub_langs.is_empty(),
            sub_langs,
        })
    }

    /// Search Dailymotion catalog using API v2 with explicit pagination, fields, and error classification.
    pub async fn search_v2_report(
        &self,
        query: &str,
        sort: &str,
        min_minutes: u64,
        limit: usize,
        page: u32,
        vertical_only: bool,
    ) -> P9xResult<DailymotionSearchReport> {
        let fetch_limit = (limit * 2).clamp(10, 40).to_string();
        let min_sec = (min_minutes * 60).to_string();
        let page_str = page.max(1).to_string();
        let sort_val = match sort {
            "recent" | "relevance" | "visited" | "trending" => sort,
            _ => "visited",
        };
        let url = format!("{}/videos", self.api_v2_base);
        let resp = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .query(&[
                ("search", query),
                ("sort", sort_val),
                ("longer_than", min_sec.as_str()),
                ("limit", fetch_limit.as_str()),
                ("page", page_str.as_str()),
                ("fields", DM_V2_VIDEO_FIELDS),
            ])
            .send()
            .await
            .map_err(|e| {
                P9xError::BadGateway(format!("Error de red consultando Dailymotion API v2: {e}"))
            })?;

        Self::classify_v2_http_status(resp.status().as_u16())?;

        let body: serde_json::Value = resp.json().await.map_err(|e| {
            P9xError::BadGateway(format!(
                "Dailymotion API v2 devolvió una respuesta malformada (JSON inválido): {e}"
            ))
        })?;

        if let Some(err_obj) = body.get("error").filter(|v| !v.is_null()) {
            let msg = err_obj
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("error en API v2");
            return Err(P9xError::BadGateway(format!(
                "Dailymotion API v2 reportó error: {msg}"
            )));
        }

        let Some(raw_list) = body.get("list").and_then(|v| v.as_array()).cloned() else {
            return Err(P9xError::BadGateway(
                "Dailymotion API v2 devolvió una respuesta malformada (falta campo 'list')."
                    .into(),
            ));
        };

        let has_more = body
            .get("has_more")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let total = body.get("total").and_then(|v| v.as_u64());

        let parsed: Vec<DailymotionVideo> = stream::iter(raw_list)
            .map(|item| {
                let scraper = self.clone();
                async move {
                    if let Some(v) = Self::parse_v2_video_item(&item) {
                        return Some(v);
                    }
                    let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    scraper.probe_video(id, Some(&item)).await
                }
            })
            .buffer_unordered(6)
            .filter_map(|v| async move { v })
            .collect()
            .await;

        let mut filtered: Vec<DailymotionVideo> = parsed
            .into_iter()
            .filter(|v| !vertical_only || v.is_vertical)
            .collect();
        filtered.truncate(limit);

        let status = if filtered.is_empty() {
            DailymotionSearchStatus::Empty
        } else {
            DailymotionSearchStatus::Ok
        };

        Ok(DailymotionSearchReport {
            ok: true,
            api_version: "v2".to_string(),
            status,
            page: page.max(1),
            has_more,
            total,
            items: filtered,
        })
    }

    pub async fn search(
        &self,
        query: &str,
        sort: &str,
        min_minutes: u64,
        limit: usize,
        vertical_only: bool,
    ) -> P9xResult<Vec<DailymotionVideo>> {
        let report = self
            .search_v2_report(query, sort, min_minutes, limit, 1, vertical_only)
            .await?;
        Ok(report.items)
    }
}

impl Default for DailymotionScraper {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

    #[tokio::test]
    async fn dailymotion_v2_distinguishes_catalog_empty_rate_limit_and_malformed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let mode = Arc::new(AtomicU8::new(0));
        let fallback_hits = Arc::new(AtomicUsize::new(0));
        let m_clone = mode.clone();
        let fb_clone = fallback_hits.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock dm");
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let m = m_clone.clone();
                let fb = fb_clone.clone();
                tokio::spawn(async move {
                    let mut buf = [0_u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    if path.starts_with("/player/") {
                        fb.fetch_add(1, Ordering::SeqCst);
                    }

                    let resp = match m.load(Ordering::SeqCst) {
                        // 0: valid v2 catalog response
                        0 => {
                            let body = r#"{
                                "page": 1,
                                "limit": 10,
                                "has_more": true,
                                "total": 2,
                                "list": [
                                    {
                                        "id": "x8abcde",
                                        "title": "Drama Chino Completo Cap 1",
                                        "duration": 2400,
                                        "views_total": 15000,
                                        "thumbnail_480_url": "https://img.example/1.jpg",
                                        "owner.screenname": "DramaES",
                                        "aspect_ratio": 0.5625,
                                        "language": "es",
                                        "private": false,
                                        "is_password_protected": false,
                                        "available_formats": ["380", "720", "1080"],
                                        "subtitles": ["es"]
                                    }
                                ]
                            }"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            )
                        }
                        // 1: legitimate empty result
                        1 => {
                            let body = r#"{"page":1,"limit":10,"has_more":false,"total":0,"list":[]}"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            )
                        }
                        // 2: HTTP 429 rate limit
                        2 => "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string(),
                        // 3: HTTP 503 upstream error
                        3 => "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string(),
                        // 4: malformed v2 JSON (missing 'list')
                        _ => {
                            let body = r#"{"unexpected":true}"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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

        let dm = DailymotionScraper::new().with_endpoints(
            format!("http://{addr}/v2"),
            format!("http://{addr}/player/metadata/video"),
        );

        // 1) Catalog hit via API v2 without legacy player fallback
        let rep = dm
            .search_v2_report("drama chino", "visited", 25, 5, 1, true)
            .await
            .expect("v2 catalog ok");
        assert_eq!(rep.api_version, "v2");
        assert_eq!(rep.status, DailymotionSearchStatus::Ok);
        assert!(rep.has_more);
        assert_eq!(rep.items.len(), 1);
        assert_eq!(rep.items[0].id, "x8abcde");
        assert!(rep.items[0].is_vertical);
        assert_eq!(rep.items[0].max_quality, 1080);
        assert_eq!(fallback_hits.load(Ordering::SeqCst), 0);

        // 2) Legitimate empty result
        mode.store(1, Ordering::SeqCst);
        let empty = dm
            .search_v2_report("sin resultados", "visited", 25, 5, 1, false)
            .await
            .expect("v2 empty ok");
        assert_eq!(empty.status, DailymotionSearchStatus::Empty);
        assert!(empty.items.is_empty());

        // 3) Explicit HTTP 429 rate-limit error (never masked as empty)
        mode.store(2, Ordering::SeqCst);
        let err_429 = dm
            .search_v2_report("drama", "visited", 25, 5, 1, false)
            .await
            .unwrap_err();
        assert!(matches!(err_429, P9xError::ServiceUnavailable(_)));

        // 4) Explicit HTTP 503 error
        mode.store(3, Ordering::SeqCst);
        let err_503 = dm
            .search_v2_report("drama", "visited", 25, 5, 1, false)
            .await
            .unwrap_err();
        assert!(matches!(err_503, P9xError::BadGateway(_)));

        // 5) Malformed payload error
        mode.store(4, Ordering::SeqCst);
        let err_mal = dm
            .search_v2_report("drama", "visited", 25, 5, 1, false)
            .await
            .unwrap_err();
        assert!(matches!(err_mal, P9xError::BadGateway(_)));

        srv.abort();
    }
}
