use futures_util::stream::{self, StreamExt};
use p9x_core::P9xResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;

const DM_API_URL: &str = "https://api.dailymotion.com/videos";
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
}

impl DailymotionScraper {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(UA)
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self { http }
    }

    pub async fn probe_video(
        &self,
        vid_or_url: &str,
        base_item: Option<&serde_json::Value>,
    ) -> Option<DailymotionVideo> {
        let clean_id = extract_dailymotion_id(vid_or_url)
            .unwrap_or_else(|| vid_or_url.trim().to_string());
        if clean_id.is_empty() {
            return None;
        }
        let url = format!("https://www.dailymotion.com/player/metadata/video/{clean_id}");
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

    pub async fn search(
        &self,
        query: &str,
        sort: &str,
        min_minutes: u64,
        limit: usize,
        vertical_only: bool,
    ) -> P9xResult<Vec<DailymotionVideo>> {
        let fetch_limit = (limit * 3).clamp(12, 40).to_string();
        let min_sec = (min_minutes * 60).to_string();
        let sort_val = match sort {
            "recent" | "relevance" | "visited" | "trending" => sort,
            _ => "visited",
        };
        let resp: serde_json::Value = self
            .http
            .get(DM_API_URL)
            .query(&[
                ("search", query),
                ("sort", sort_val),
                ("longer_than", min_sec.as_str()),
                ("limit", fetch_limit.as_str()),
                (
                    "fields",
                    "id,title,duration,views_total,thumbnail_480_url,owner.screenname,aspect_ratio,language",
                ),
            ])
            .send()
            .await?
            .json()
            .await?;

        let raw_list = resp
            .get("list")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let probed: Vec<DailymotionVideo> = stream::iter(raw_list)
            .map(|item| {
                let scraper = self.clone();
                async move {
                    let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    scraper.probe_video(id, Some(&item)).await
                }
            })
            .buffer_unordered(6)
            .filter_map(|v| async move { v })
            .collect()
            .await;

        let mut filtered: Vec<DailymotionVideo> = probed
            .into_iter()
            .filter(|v| !vertical_only || v.is_vertical)
            .collect();
        filtered.truncate(limit);
        Ok(filtered)
    }
}

impl Default for DailymotionScraper {
    fn default() -> Self {
        Self::new()
    }
}
