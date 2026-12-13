//! XFrameSign SEI frame signature client with shared in-memory + disk batch cache.
//! Faithful port of `tiktok/Libs/XFrameSign.py`.

use crate::signers::SignerConfig;
use p9x_core::{AppPaths, atomic_write_json};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const FRAME_SIGN_CACHE_SECONDS: i64 = 300;
pub const FRAME_SIGN_CACHE_REFRESH_MARGIN_SECONDS: i64 = 60;
pub const FRAME_SIGN_BATCH_STEP_SECONDS: i64 = 1;
pub const FRAME_SIGN_NEAREST_TOLERANCE_SECONDS: i64 = 1;
pub const FRAME_SIGN_PENDING_WAIT_SECONDS: u64 = 30;
pub const FRAME_SIGN_BATCH_TIMEOUT_SECONDS: u64 = 30;
const FRAME_SIGN_BATCH_RETRIES: usize = 2;
const FRAME_SIGN_BATCH_RETRY_DELAYS_MS: [u64; 2] = [2000, 5000];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FrameSignResult {
    pub frametype: String,
    pub lid: String,
    pub signinfo: String,
    pub signvalue: String,
    pub signversion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameSignBatchItem {
    pub timestamp: i64,
    #[serde(rename = "signResult")]
    pub sign_result: FrameSignResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup: Option<bool>,
}

#[derive(Debug, Clone, Default)]
struct CacheEntryState {
    items: HashMap<i64, FrameSignResult>,
    until: i64,
    refreshing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskCacheEntry {
    items: HashMap<String, FrameSignResult>,
    until: i64,
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn append_log(path: &PathBuf, message: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(path)
        && meta.len() > 2 * 1024 * 1024
    {
        let _ = fs::rename(path, path.with_extension("log.1"));
    }
    if let Ok(mut fh) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
        let _ = writeln!(fh, "{ts} {message}");
    }
}

pub fn normalize_sign_result(
    value: &serde_json::Value,
    template_frametype: Option<&str>,
) -> Result<FrameSignResult, String> {
    let obj = value
        .get("signResult")
        .filter(|v| v.is_object())
        .unwrap_or(value);
    if !obj.is_object() {
        return Err("frameSign response item is not an object".to_string());
    }
    let get_str = |k: &str, default: &str| -> String {
        match obj.get(k) {
            Some(serde_json::Value::String(s)) if !s.is_empty() => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => default.to_string(),
        }
    };
    let result = FrameSignResult {
        frametype: get_str("frametype", template_frametype.unwrap_or("2")),
        lid: get_str("lid", "1877999593"),
        signinfo: get_str("signinfo", ""),
        signvalue: get_str("signvalue", ""),
        signversion: get_str("signversion", "1.0"),
    };
    if result.signinfo.is_empty() || result.signvalue.is_empty() {
        return Err("frameSign response has blank signinfo/signvalue".to_string());
    }
    Ok(result)
}

pub fn extract_batch_items(
    data: &serde_json::Value,
    template_frametype: Option<&str>,
) -> Vec<FrameSignBatchItem> {
    let mut raw_items: Vec<(serde_json::Value, bool)> = Vec::new();
    if let Some(startup) = data.get("startup").filter(|v| v.is_object()) {
        raw_items.push((startup.clone(), true));
    }
    if let Some(obj) = data.as_object() {
        for name in ["signatures", "results", "data"] {
            if let Some(arr) = obj.get(name).and_then(|v| v.as_array()) {
                for item in arr {
                    let is_startup = item
                        .get("startup")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    raw_items.push((item.clone(), is_startup));
                }
                break;
            }
        }
    } else if let Some(arr) = data.as_array() {
        for item in arr {
            raw_items.push((item.clone(), false));
        }
    }

    let mut out = Vec::new();
    for (raw, is_startup) in raw_items {
        let raw_ts = raw
            .get("timestamp")
            .or_else(|| raw.pointer("/signResult/timestamp"));
        let ts = match raw_ts {
            Some(serde_json::Value::Number(n)) => n.as_i64(),
            Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok(),
            _ => None,
        };
        let Some(timestamp) = ts else { continue };
        if let Ok(sign_result) = normalize_sign_result(&raw, template_frametype) {
            out.push(FrameSignBatchItem {
                timestamp,
                sign_result,
                startup: if is_startup { Some(true) } else { None },
            });
        }
    }
    out
}

pub fn cache_key_for_payload(payload: &serde_json::Value) -> String {
    let get = |keys: &[&str], default: &str| -> String {
        for &k in keys {
            if let Some(v) = payload.get(k) {
                let s = match v {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                if !s.is_empty() {
                    return s;
                }
            }
        }
        default.to_string()
    };
    format!(
        "{}|{}|{}|{}|{}",
        get(&["aid"], "8311"),
        get(&["uid"], ""),
        get(&["did", "device_id"], ""),
        get(&["roomid", "room_id"], ""),
        get(&["frametype"], "2")
    )
}

#[derive(Clone)]
pub struct XFrameSign {
    config: SignerConfig,
    log_path: PathBuf,
    cache_path: PathBuf,
    client: reqwest::Client,
    cache: Arc<Mutex<HashMap<String, CacheEntryState>>>,
}

impl XFrameSign {
    pub fn from_paths(paths: &AppPaths) -> Self {
        let config = SignerConfig::from_paths(paths);
        Self {
            config,
            log_path: paths.tiktok_logs_dir.join("frame_sign_api.log"),
            cache_path: paths.tiktok_logs_dir.join("frame_sign_cache.json"),
            client: reqwest::Client::new(),
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn new(config: SignerConfig, log_path: PathBuf, cache_path: PathBuf) -> Self {
        Self {
            config,
            log_path,
            cache_path,
            client: reqwest::Client::new(),
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    async fn post_json(
        &self,
        path: &str,
        payload: &serde_json::Value,
        timeout_secs: u64,
        retries: usize,
    ) -> Result<serde_json::Value, String> {
        let endpoint = format!(
            "{}{}",
            self.config.api_base_url,
            path.trim_start_matches('/')
        );
        let body = serde_json::to_string(payload).map_err(|e| e.to_string())?;
        let mut attempt = 0usize;

        loop {
            let wait = self.config.quota.rate_limit_wait_seconds();
            if wait > 0.0 {
                return Err(format!(
                    "RapidAPI signer rate-limited; pausing requests for {}s",
                    (wait as u64) + 1
                ));
            }

            let started = Instant::now();
            let resp_res = self
                .client
                .post(&endpoint)
                .headers(self.config.build_headers())
                .body(body.clone())
                .timeout(Duration::from_secs(timeout_secs))
                .send()
                .await;
            let elapsed_ms = started.elapsed().as_millis();

            let (status, data, detail) = match resp_res {
                Ok(resp) => {
                    let st = resp.status().as_u16();
                    self.config
                        .quota
                        .update_from_headers(resp.headers(), "framesign");
                    let text = resp.text().await.unwrap_or_default();
                    let parsed: serde_json::Value =
                        serde_json::from_str(&text).unwrap_or_else(|_| {
                            serde_json::json!({
                                "success": false,
                                "error": text.chars().take(500).collect::<String>()
                            })
                        });
                    let det = parsed
                        .get("error")
                        .or_else(|| parsed.get("message"))
                        .or_else(|| parsed.get("detail"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| text.chars().take(500).collect::<String>().trim().to_string());
                    (st, Some(parsed), det)
                }
                Err(err) => (0u16, None, format!("network error: {err}")),
            };

            if status == 429 {
                self.config.quota.note_rate_limited(None);
            } else if status > 0 && status < 400 {
                self.config.quota.clear_rate_limit();
            }

            let retryable = (status == 0 || status == 429 || status >= 500) && attempt < retries;
            append_log(
                &self.log_path,
                &format!(
                    "path={path} status={} elapsed_ms={elapsed_ms} attempt={} detail={}",
                    if status == 0 {
                        "network".to_string()
                    } else {
                        status.to_string()
                    },
                    attempt + 1,
                    detail.chars().take(200).collect::<String>()
                ),
            );

            if retryable {
                let delay_ms = FRAME_SIGN_BATCH_RETRY_DELAYS_MS
                    [attempt.min(FRAME_SIGN_BATCH_RETRY_DELAYS_MS.len() - 1)];
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                attempt += 1;
                continue;
            }

            if status == 0 {
                return Err(format!(
                    "RapidAPI signer request failed after {} attempt(s): {detail}",
                    attempt + 1
                ));
            }
            if status >= 400 {
                return Err(format!(
                    "RapidAPI signer HTTP {status}: {}",
                    if detail.is_empty() {
                        "request rejected"
                    } else {
                        detail.as_str()
                    }
                ));
            }
            let parsed = data.unwrap_or(serde_json::Value::Null);
            if parsed.get("success").and_then(|v| v.as_bool()) == Some(false) {
                let err = parsed
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| parsed.to_string());
                return Err(err);
            }
            return Ok(parsed);
        }
    }

    fn load_disk_cache(&self, key: &str) {
        let Ok(text) = fs::read_to_string(&self.cache_path) else {
            return;
        };
        let Ok(all) = serde_json::from_str::<HashMap<String, DiskCacheEntry>>(&text) else {
            return;
        };
        let Some(entry) = all.get(key) else {
            return;
        };
        let now = unix_now_secs();
        let mut fresh = HashMap::new();
        for (ts_str, res) in &entry.items {
            if let Ok(ts) = ts_str.parse::<i64>()
                && ts >= now - FRAME_SIGN_CACHE_SECONDS
            {
                fresh.insert(ts, res.clone());
            }
        }
        if fresh.is_empty() && entry.until == 0 {
            return;
        }
        if let Ok(mut guard) = self.cache.lock() {
            let state = guard.entry(key.to_string()).or_default();
            for (ts, res) in fresh {
                state.items.entry(ts).or_insert(res);
            }
            state.until = state.until.max(entry.until);
        }
    }

    fn persist_cache(&self, key: &str) {
        let (items, until) = {
            let Ok(guard) = self.cache.lock() else {
                return;
            };
            let Some(state) = guard.get(key) else {
                return;
            };
            (state.items.clone(), state.until)
        };
        let now = unix_now_secs();
        let cutoff = now - 2 * FRAME_SIGN_CACHE_SECONDS;
        let filtered: HashMap<String, FrameSignResult> = items
            .into_iter()
            .filter(|(ts, _)| *ts >= cutoff)
            .map(|(ts, res)| (ts.to_string(), res))
            .collect();
        if filtered.is_empty() {
            return;
        }

        let mut existing: HashMap<String, DiskCacheEntry> = fs::read_to_string(&self.cache_path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        existing.retain(|_, v| v.until >= cutoff);
        existing.insert(
            key.to_string(),
            DiskCacheEntry {
                items: filtered,
                until,
            },
        );
        if let Err(e) = atomic_write_json(&self.cache_path, &existing, None) {
            append_log(&self.log_path, &format!("batch-cache persist failed: {e}"));
        }
    }

    fn store_cache(&self, key: &str, items: &[FrameSignBatchItem]) -> usize {
        let mut max_ts = 0i64;
        let mut stored = 0usize;
        if let Ok(mut guard) = self.cache.lock() {
            let state = guard.entry(key.to_string()).or_default();
            for item in items {
                state.items.insert(item.timestamp, item.sign_result.clone());
                max_ts = max_ts.max(item.timestamp);
                stored += 1;
            }
            state.until = state.until.max(max_ts);
            state.refreshing = false;
        }
        self.persist_cache(key);
        stored
    }

    pub fn cached_result(&self, key: &str, target_timestamp: i64) -> Option<FrameSignResult> {
        let guard = self.cache.lock().ok()?;
        let state = guard.get(key)?;
        if state.items.is_empty() {
            return None;
        }
        if let Some(exact) = state.items.get(&target_timestamp) {
            return Some(exact.clone());
        }
        state
            .items
            .iter()
            .min_by_key(|(ts, _)| (*ts - target_timestamp).abs())
            .filter(|(ts, _)| (*ts - target_timestamp).abs() <= FRAME_SIGN_NEAREST_TOLERANCE_SECONDS)
            .map(|(_, res)| res.clone())
    }

    fn cache_until(&self, key: &str) -> i64 {
        self.cache
            .lock()
            .ok()
            .and_then(|g| g.get(key).map(|s| s.until))
            .unwrap_or(0)
    }

    fn begin_refresh(&self, key: &str) -> bool {
        if let Ok(mut guard) = self.cache.lock() {
            let state = guard.entry(key.to_string()).or_default();
            if state.refreshing {
                return false;
            }
            state.refreshing = true;
            return true;
        }
        false
    }

    fn clear_refreshing(&self, key: &str) {
        if let Ok(mut guard) = self.cache.lock() {
            let state = guard.entry(key.to_string()).or_default();
            state.refreshing = false;
        }
    }

    async fn fetch_batch_cache(
        &self,
        payload: &serde_json::Value,
        start_timestamp: i64,
    ) -> Result<usize, String> {
        let key = cache_key_for_payload(payload);
        let mut req_payload = payload.clone();
        if let Some(map) = req_payload.as_object_mut() {
            map.insert(
                "timestamp".to_string(),
                serde_json::Value::String(start_timestamp.to_string()),
            );
        }
        let body = serde_json::json!({
            "payload": req_payload,
            "start_timestamp": start_timestamp,
            "duration_seconds": FRAME_SIGN_CACHE_SECONDS,
            "step_seconds": FRAME_SIGN_BATCH_STEP_SECONDS,
        });
        let data = self
            .post_json(
                "/framesign/batch",
                &body,
                FRAME_SIGN_BATCH_TIMEOUT_SECONDS,
                FRAME_SIGN_BATCH_RETRIES,
            )
            .await?;
        let template_ft = req_payload.get("frametype").and_then(|v| v.as_str());
        let items = extract_batch_items(&data, template_ft);
        let stored = self.store_cache(&key, &items);
        append_log(
            &self.log_path,
            &format!(
                "batch-cache ok start_ts={start_timestamp} stored={stored} until={}",
                self.cache_until(&key)
            ),
        );
        if stored == 0 {
            return Err("frameSign batch returned no usable items".to_string());
        }
        Ok(stored)
    }

    fn refresh_cache_background(&self, payload: serde_json::Value, start_timestamp: i64) {
        let key = cache_key_for_payload(&payload);
        if !self.begin_refresh(&key) {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(err) = this.fetch_batch_cache(&payload, start_timestamp).await {
                this.clear_refreshing(&key);
                append_log(
                    &this.log_path,
                    &format!("batch-cache background failed: {err}"),
                );
            }
        });
    }

    pub async fn frame_sign(&self, payload: &serde_json::Value) -> Result<FrameSignResult, String> {
        if !self.config.should_use_api() {
            return Err("RapidAPI frame-signing key is required".to_string());
        }
        let target_ts = payload
            .get("timestamp")
            .and_then(|v| match v {
                serde_json::Value::Number(n) => n.as_i64(),
                serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
                _ => None,
            })
            .unwrap_or_else(unix_now_secs);
        let key = cache_key_for_payload(payload);

        let mut hit = self.cached_result(&key, target_ts);
        if hit.is_none() {
            self.load_disk_cache(&key);
            hit = self.cached_result(&key, target_ts);
            if hit.is_some() {
                append_log(
                    &self.log_path,
                    &format!(
                        "batch-cache disk-hit target_ts={target_ts} until={}",
                        self.cache_until(&key)
                    ),
                );
            }
        }
        if let Some(res) = hit {
            let until = self.cache_until(&key);
            if until - target_ts <= FRAME_SIGN_CACHE_REFRESH_MARGIN_SECONDS {
                self.refresh_cache_background(payload.clone(), until + 1);
            }
            return Ok(res);
        }

        if !self.begin_refresh(&key) {
            let deadline = Instant::now() + Duration::from_secs(FRAME_SIGN_PENDING_WAIT_SECONDS);
            while Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(50)).await;
                if let Some(res) = self.cached_result(&key, target_ts) {
                    return Ok(res);
                }
            }
            return Err(format!(
                "frameSign cache refresh is still pending for timestamp={target_ts}"
            ));
        }

        if let Err(err) = self.fetch_batch_cache(payload, target_ts).await {
            self.clear_refreshing(&key);
            return Err(err);
        }

        self.cached_result(&key, target_ts)
            .ok_or_else(|| format!("no frameSign cache item near timestamp={target_ts}"))
    }

    pub async fn frame_sign_batch(
        &self,
        template: &serde_json::Value,
        start_timestamp: Option<i64>,
        count: usize,
        step_seconds: i64,
        include_startup: bool,
    ) -> Result<Vec<FrameSignBatchItem>, String> {
        if !self.config.should_use_api() {
            return Err("RapidAPI frame-signing key is required".to_string());
        }
        let start_ts = start_timestamp.unwrap_or_else(unix_now_secs);
        let req = serde_json::json!({
            "payload": template,
            "start_timestamp": start_ts,
            "count": count.max(1),
            "step_seconds": step_seconds.max(1),
            "include_startup": include_startup,
        });
        let data = self
            .post_json(
                "/framesign/batch",
                &req,
                FRAME_SIGN_BATCH_TIMEOUT_SECONDS,
                FRAME_SIGN_BATCH_RETRIES,
            )
            .await?;
        let template_ft = template.get("frametype").and_then(|v| v.as_str());
        let items = extract_batch_items(&data, template_ft);
        if items.is_empty() {
            return Err("no usable batch items in frameSign response".to_string());
        }
        Ok(items)
    }

    pub fn prune_disk_cache(cache_path: &PathBuf) {
        let Ok(text) = fs::read_to_string(cache_path) else {
            return;
        };
        let Ok(mut all) = serde_json::from_str::<HashMap<String, DiskCacheEntry>>(&text) else {
            return;
        };
        let orig_len = all.len();
        let cutoff = unix_now_secs() - 600;
        all.retain(|_, v| v.until >= cutoff);
        if all.len() < orig_len {
            let _ = atomic_write_json(cache_path, &all, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_batch_items_and_cache_key() {
        let payload = serde_json::json!({
            "aid": "8311",
            "uid": "12345",
            "did": "987654321",
            "roomid": "55555",
            "frametype": "2"
        });
        assert_eq!(cache_key_for_payload(&payload), "8311|12345|987654321|55555|2");

        let resp = serde_json::json!({
            "startup": {
                "timestamp": 1700000000,
                "signResult": {
                    "frametype": "2",
                    "lid": "1877999593",
                    "signinfo": "info_0",
                    "signvalue": "val_0",
                    "signversion": "1.0"
                }
            },
            "signatures": [
                {
                    "timestamp": 1700000001,
                    "signinfo": "info_1",
                    "signvalue": "val_1"
                }
            ]
        });
        let items = extract_batch_items(&resp, Some("2"));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].startup, Some(true));
        assert_eq!(items[1].timestamp, 1700000001);
        assert_eq!(items[1].sign_result.signinfo, "info_1");
    }
}
