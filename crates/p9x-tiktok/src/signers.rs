//! TikTok LIVE Studio request signers (`x-khronos`, `x-ladon`, `x-argus`),
//! Passport SDK MD5+XOR5 signer, and `x-ss-stub` MD5 helper.
//! Faithful port of `tiktok/Libs/signers.py`, `XArgus.py`, `XLadon.py`, and Passport helpers in `tiktok_headless.py`.

use md5::{Digest, Md5};
use p9x_core::{
    AppPaths, RapidApiBudgetPolicy, RapidApiQuotaStore, SignerOperation, SignerPriority,
};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;

pub const DEFAULT_RAPIDAPI_URL: &str = "https://tiktok-live-studio-api-signer1.p.rapidapi.com/";
pub const DEFAULT_RAPIDAPI_HOST: &str = "tiktok-live-studio-api-signer1.p.rapidapi.com";
pub const LADON_LOCAL_ID: u64 = 1877999593;
pub const PASSPORT_WEB_SDK_VERSION: &str = "2.1.9";
pub const PASSPORT_APP_KEY: &str = "884c28a44b61b78f9d837fc8b0967178";

const SIGNATURES_RETRIES: usize = 2;
const SIGNATURES_RETRY_DELAYS_MS: [u64; 2] = [1500, 3500];
const DEFAULT_SIGN_CACHE_TTL_SECS: u64 = 15;
const MAX_SIGN_CACHE_ENTRIES: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignatureHeaders {
    #[serde(rename = "x-khronos")]
    pub x_khronos: String,
    #[serde(rename = "x-ladon")]
    pub x_ladon: String,
    #[serde(rename = "x-argus")]
    pub x_argus: String,
}

impl SignatureHeaders {
    pub fn apply_to_headers(&self, map: &mut HeaderMap) {
        for (k, v) in [
            ("x-khronos", self.x_khronos.as_str()),
            ("x-ladon", self.x_ladon.as_str()),
            ("x-argus", self.x_argus.as_str()),
        ] {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                map.insert(name, val);
            }
        }
    }
}

#[derive(Clone)]
pub struct SignerConfig {
    pub api_base_url: String,
    pub rapidapi_key: String,
    pub log_path: PathBuf,
    pub quota: Arc<RapidApiQuotaStore>,
}

impl SignerConfig {
    pub fn from_paths(paths: &AppPaths) -> Self {
        let cfg = read_config_files(paths);
        let api_base_url = config_value(&cfg, &["signer_api_url", "TIKTOK_SIGNER_API_URL"]);
        let mut base = if api_base_url.is_empty() {
            DEFAULT_RAPIDAPI_URL.to_string()
        } else {
            api_base_url
        };
        if !base.ends_with('/') {
            base.push('/');
        }
        let rapidapi_key = config_value(&cfg, &["rapidapi_key", "RAPIDAPI_KEY"]);
        let quota = Arc::new(RapidApiQuotaStore::new(paths.rapidapi_quota_json.clone()));
        let log_path = paths.tiktok_logs_dir.join("signature_api.log");
        Self {
            api_base_url: base,
            rapidapi_key,
            log_path,
            quota,
        }
    }

    pub fn should_use_api(&self) -> bool {
        if let Ok(parsed) = Url::parse(&self.api_base_url)
            && let Some(host) = parsed.host_str()
            && host.contains("rapidapi.com")
        {
            return !self.rapidapi_key.is_empty();
        }
        !self.api_base_url.is_empty()
    }

    pub fn build_headers(&self) -> HeaderMap {
        let mut map = HeaderMap::new();
        map.insert(ACCEPT, HeaderValue::from_static("application/json"));
        map.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let host = Url::parse(&self.api_base_url)
            .ok()
            .and_then(|u| u.host_str().map(ToString::to_string))
            .unwrap_or_else(|| DEFAULT_RAPIDAPI_HOST.to_string());
        if host.contains("rapidapi.com") {
            if !self.rapidapi_key.is_empty()
                && let Ok(val) = HeaderValue::from_str(&self.rapidapi_key)
            {
                map.insert(HeaderName::from_static("x-rapidapi-key"), val);
            }
            if let Ok(val) = HeaderValue::from_str(&host) {
                map.insert(HeaderName::from_static("x-rapidapi-host"), val);
            }
        }
        map
    }
}

fn merge_dotenv_file(path: &std::path::Path, out: &mut serde_json::Map<String, serde_json::Value>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        let mut val = v.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        if !val.is_empty() {
            out.insert(key.to_string(), serde_json::Value::String(val.to_string()));
        }
    }
}

pub(crate) fn read_config_files(paths: &AppPaths) -> serde_json::Map<String, serde_json::Value> {
    let mut merged = serde_json::Map::new();
    for env_path in [paths.root.join(".env"), paths.tiktok_dir.join(".env")] {
        merge_dotenv_file(&env_path, &mut merged);
    }
    for json_path in [paths.config_json.clone(), paths.tiktok_dir.join("config.json")] {
        if let Ok(text) = fs::read_to_string(&json_path)
            && let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&text)
        {
            for (k, v) in map {
                merged.insert(k, v);
            }
        }
    }
    merged
}

pub(crate) fn config_value(
    cfg: &serde_json::Map<String, serde_json::Value>,
    names: &[&str],
) -> String {
    for &name in names {
        if let Ok(val) = std::env::var(name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if let Some(val) = cfg.get(name) {
            let s = match val {
                serde_json::Value::String(s) => s.trim().to_string(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            if !s.is_empty() {
                return s;
            }
        }
    }
    String::new()
}

fn append_log(path: &PathBuf, message: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(path)
        && meta.len() > 2 * 1024 * 1024
    {
        let rotated = path.with_extension("log.1");
        let _ = fs::rename(path, rotated);
    }
    if let Ok(mut fh) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
        let _ = writeln!(fh, "{ts} {message}");
    }
}

pub fn normalize_signature_headers(value: &serde_json::Value) -> Result<SignatureHeaders, String> {
    let obj = value
        .get("headers")
        .filter(|v| v.is_object())
        .unwrap_or(value);
    if !obj.is_object() {
        return Err("signature API response is not an object".to_string());
    }
    let get_str = |k: &str| -> String {
        match obj.get(k) {
            Some(serde_json::Value::String(s)) => s.trim().to_string(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => String::new(),
        }
    };
    let headers = SignatureHeaders {
        x_khronos: get_str("x-khronos"),
        x_ladon: get_str("x-ladon"),
        x_argus: get_str("x-argus"),
    };
    if headers.x_khronos.is_empty() || headers.x_ladon.is_empty() || headers.x_argus.is_empty() {
        return Err("signature API response has blank x-khronos/x-ladon/x-argus".to_string());
    }
    Ok(headers)
}

#[derive(Debug, Clone)]
pub struct SignBatchItem {
    pub timestamp: Option<i64>,
    pub aid: String,
    pub params: serde_json::Value,
    pub x_ss_stub: Option<String>,
    pub device_id: Option<String>,
    pub local_id: u64,
}

#[derive(Clone)]
pub struct TikTokSigners {
    pub config: SignerConfig,
    pub policy: RapidApiBudgetPolicy,
    cache_ttl: Duration,
    cache: Arc<Mutex<HashMap<String, (SignatureHeaders, Instant)>>>,
    client: reqwest::Client,
}

impl TikTokSigners {
    pub fn new(config: SignerConfig) -> Self {
        Self {
            config,
            policy: RapidApiBudgetPolicy::default(),
            cache_ttl: Duration::from_secs(DEFAULT_SIGN_CACHE_TTL_SECS),
            cache: Arc::new(Mutex::new(HashMap::new())),
            client: reqwest::Client::new(),
        }
    }

    pub fn with_policy(mut self, policy: RapidApiBudgetPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn with_cache_ttl(mut self, ttl: Duration) -> Self {
        self.cache_ttl = ttl;
        self
    }

    pub fn from_paths(paths: &AppPaths) -> Self {
        Self::new(SignerConfig::from_paths(paths))
    }

    fn cache_key(payload: &serde_json::Value) -> String {
        let mut hasher = Md5::new();
        hasher.update(payload.to_string().as_bytes());
        hex::encode(hasher.finalize())
    }

    fn get_cached(&self, key: &str) -> Option<SignatureHeaders> {
        if self.cache_ttl.is_zero() {
            return None;
        }
        let mut guard = self.cache.lock().ok()?;
        let now = Instant::now();
        if let Some((hdrs, expires)) = guard.get(key) {
            if *expires > now {
                return Some(hdrs.clone());
            }
            guard.remove(key);
        }
        None
    }

    fn put_cached(&self, key: String, headers: SignatureHeaders) {
        if self.cache_ttl.is_zero() {
            return;
        }
        if let Ok(mut guard) = self.cache.lock() {
            let now = Instant::now();
            if guard.len() >= MAX_SIGN_CACHE_ENTRIES {
                guard.retain(|_, (_, exp)| *exp > now);
                if guard.len() >= MAX_SIGN_CACHE_ENTRIES
                    && let Some(first_key) = guard.keys().next().cloned()
                {
                    guard.remove(&first_key);
                }
            }
            guard.insert(key, (headers, now + self.cache_ttl));
        }
    }

    async fn post_signatures(
        &self,
        payload: &serde_json::Value,
        timeout_secs: u64,
        retries: usize,
        op: SignerOperation,
        priority: SignerPriority,
    ) -> Result<SignatureHeaders, String> {
        let endpoint = format!("{}signatures", self.config.api_base_url);
        let body = serde_json::to_string(payload).map_err(|e| e.to_string())?;
        let mut attempt = 0usize;

        loop {
            if let Err(denied) = self.config.quota.check_admission(priority, &self.policy) {
                self.config.quota.record_operation(op, 0, false);
                return Err(denied.to_string());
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
            let elapsed_ms = started.elapsed().as_millis() as u64;

            let resp = match resp_res {
                Ok(r) => r,
                Err(err) => {
                    append_log(
                        &self.config.log_path,
                        &format!(
                            "path=/signatures op={} status=network elapsed_ms={elapsed_ms} attempt={} error={}",
                            op.as_str(),
                            attempt + 1,
                            err
                        ),
                    );
                    if attempt < retries {
                        let delay_ms = SIGNATURES_RETRY_DELAYS_MS
                            [attempt.min(SIGNATURES_RETRY_DELAYS_MS.len() - 1)];
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        attempt += 1;
                        continue;
                    }
                    self.config.quota.record_operation(op, elapsed_ms, false);
                    return Err(format!(
                        "RapidAPI signer network error after {} attempt(s): {err}",
                        attempt + 1
                    ));
                }
            };

            let status = resp.status().as_u16();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<f64>().ok());
            self.config
                .quota
                .update_from_headers(resp.headers(), op.as_str());
            if status == 429 {
                let backoff = self
                    .config
                    .quota
                    .note_rate_limited_backoff(retry_after, &self.policy);
                append_log(
                    &self.config.log_path,
                    &format!(
                        "path=/signatures op={} status=429 elapsed_ms={elapsed_ms} backoff_s={backoff:.1}",
                        op.as_str()
                    ),
                );
                self.config.quota.record_operation(op, elapsed_ms, false);
                return Err(format!(
                    "RapidAPI signer HTTP 429: rate limited; coordinated backoff {:.0}s",
                    backoff
                ));
            } else if status < 400 {
                self.config.quota.clear_rate_limit();
            }

            let resp_text = resp.text().await.unwrap_or_default();
            let data: serde_json::Value = serde_json::from_str(&resp_text).unwrap_or_else(|_| {
                serde_json::json!({
                    "success": false,
                    "error": resp_text.chars().take(500).collect::<String>()
                })
            });

            if status >= 500 && attempt < retries {
                let detail = data
                    .get("error")
                    .or_else(|| data.get("message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                append_log(
                    &self.config.log_path,
                    &format!(
                        "path=/signatures op={} status={status} elapsed_ms={elapsed_ms} attempt={} retry error={detail}",
                        op.as_str(),
                        attempt + 1
                    ),
                );
                let delay_ms =
                    SIGNATURES_RETRY_DELAYS_MS[attempt.min(SIGNATURES_RETRY_DELAYS_MS.len() - 1)];
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                attempt += 1;
                continue;
            }

            if status >= 400 {
                let detail = data
                    .get("error")
                    .or_else(|| data.get("message"))
                    .or_else(|| data.get("detail"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| resp_text.trim());
                append_log(
                    &self.config.log_path,
                    &format!(
                        "path=/signatures op={} status={status} elapsed_ms={elapsed_ms} error={detail}",
                        op.as_str()
                    ),
                );
                self.config.quota.record_operation(op, elapsed_ms, false);
                return Err(format!(
                    "RapidAPI signer HTTP {status}: {}",
                    if detail.is_empty() {
                        "request rejected"
                    } else {
                        detail
                    }
                ));
            }

            if data.get("success").and_then(|v| v.as_bool()) == Some(false) {
                let msg = data
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| data.to_string());
                self.config.quota.record_operation(op, elapsed_ms, false);
                return Err(msg);
            }

            let headers = normalize_signature_headers(&data)?;
            self.config.quota.record_operation(op, elapsed_ms, true);
            append_log(
                &self.config.log_path,
                &format!(
                    "path=/signatures op={} status={status} elapsed_ms={elapsed_ms} khronos={} ladon_len={} argus_len={}",
                    op.as_str(),
                    headers.x_khronos,
                    headers.x_ladon.len(),
                    headers.x_argus.len()
                ),
            );
            return Ok(headers);
        }
    }

    pub async fn signature_headers(
        &self,
        timestamp: Option<i64>,
        aid: &str,
        params: serde_json::Value,
        x_ss_stub: Option<&str>,
        device_id: Option<&str>,
        local_id: u64,
    ) -> Result<SignatureHeaders, String> {
        self.signature_headers_with_context(
            timestamp,
            aid,
            params,
            x_ss_stub,
            device_id,
            local_id,
            SignerOperation::SignSingle,
            SignerPriority::ActiveRoom,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn signature_headers_with_context(
        &self,
        timestamp: Option<i64>,
        aid: &str,
        params: serde_json::Value,
        x_ss_stub: Option<&str>,
        device_id: Option<&str>,
        local_id: u64,
        op: SignerOperation,
        priority: SignerPriority,
    ) -> Result<SignatureHeaders, String> {
        let ts = timestamp.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        });
        if !self.config.should_use_api() {
            append_log(
                &self.config.log_path,
                "missing RapidAPI key; refusing to send blank signature headers",
            );
            self.config.quota.record_operation(op, 0, false);
            return Err("RapidAPI signer key is required for request signing".to_string());
        }

        let payload = serde_json::json!({
            "timestamp": ts,
            "aid": aid,
            "device_id": device_id.unwrap_or(""),
            "license_id": local_id,
            "params": params,
            "stub": x_ss_stub.unwrap_or(""),
        });

        let cache_key = Self::cache_key(&payload);
        if let Some(cached) = self.get_cached(&cache_key) {
            self.config
                .quota
                .record_operation(SignerOperation::CacheHit, 0, true);
            return Ok(cached);
        }

        let mut headers = self
            .post_signatures(&payload, 20, SIGNATURES_RETRIES, op, priority)
            .await
            .map_err(|e| {
                append_log(
                    &self.config.log_path,
                    &format!("signature API failed; refusing to send blank signatures: {e}"),
                );
                format!("signature API failed: {e}")
            })?;
        if headers.x_khronos.is_empty() {
            headers.x_khronos = ts.to_string();
        }
        self.put_cached(cache_key, headers.clone());
        Ok(headers)
    }

    /// Sign multiple requests under `SignerOperation::SignBatch`, reusing cache hits first.
    pub async fn sign_batch_with_context(
        &self,
        items: Vec<SignBatchItem>,
        priority: SignerPriority,
    ) -> Result<Vec<SignatureHeaders>, String> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let hdrs = self
                .signature_headers_with_context(
                    item.timestamp,
                    &item.aid,
                    item.params,
                    item.x_ss_stub.as_deref(),
                    item.device_id.as_deref(),
                    item.local_id,
                    SignerOperation::SignBatch,
                    priority,
                )
                .await?;
            out.push(hdrs);
        }
        Ok(out)
    }

    pub async fn make_ladon(
        &self,
        x_khronos: i64,
        local_id: u64,
        aid: &str,
    ) -> Result<String, String> {
        let hdrs = self
            .signature_headers(
                Some(x_khronos),
                aid,
                serde_json::Value::String(String::new()),
                None,
                None,
                local_id,
            )
            .await?;
        Ok(hdrs.x_ladon)
    }

    pub async fn make_x_argus(
        &self,
        params: serde_json::Value,
        stub: Option<&str>,
        timestamp: Option<i64>,
        aid: &str,
        device_id: Option<&str>,
        local_id: u64,
    ) -> Result<String, String> {
        let hdrs = self
            .signature_headers(timestamp, aid, params, stub, device_id, local_id)
            .await?;
        Ok(hdrs.x_argus)
    }
}

/// Compute `x-ss-stub` (lowercase MD5 hex of request body bytes).
pub fn make_x_ss_stub(body: &[u8]) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    let mut hasher = Md5::new();
    hasher.update(body);
    Some(hex::encode(hasher.finalize()))
}

/// Passport SDK XOR-5 encoding of comma-joined signed parameter keys.
pub fn passport_xor5_qs(keys: &[String]) -> String {
    let raw = keys.join(",");
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.as_bytes() {
        out.push_str(&format!("{:02x}", b ^ 5));
    }
    out
}

/// Passport SDK deterministic sorted `key=value` string (ignoring navigation/sig fields).
pub fn passport_sorted_string(
    values: &BTreeMap<String, String>,
    limit: Option<usize>,
) -> (String, Vec<String>) {
    const IGNORED: &[&str] = &["sign", "qs", "isResend", "next", "baseURL", "extra_params"];
    let mut keys: Vec<String> = values
        .keys()
        .filter(|k| !IGNORED.contains(&k.as_str()))
        .cloned()
        .collect();
    if let Some(max_keys) = limit {
        keys.truncate(max_keys);
    }
    let parts: Vec<String> = keys
        .iter()
        .map(|k| format!("{k}={}", values.get(k).map(String::as_str).unwrap_or("")))
        .collect();
    (parts.join("&"), keys)
}

/// Compute Passport SDK `sign` (MD5) and `qs` (XOR-5 hex).
pub fn passport_sdk_signature(
    params: &BTreeMap<String, String>,
    data: Option<&BTreeMap<String, String>>,
    app_key: &str,
) -> (String, String) {
    let (param_str, signed_keys) = passport_sorted_string(params, Some(10));
    let (body_str, _) = match data {
        Some(d) => passport_sorted_string(d, None),
        None => (String::new(), Vec::new()),
    };
    let base = format!("{param_str}&{body_str}&app_key={app_key}");
    let mut hasher = Md5::new();
    hasher.update(base.as_bytes());
    let sign = hex::encode(hasher.finalize());
    let qs = passport_xor5_qs(&signed_keys);
    (sign, qs)
}

/// Return a copy of `params` with Passport `sign` and `qs` applied.
pub fn apply_passport_sdk_signature(
    params: &BTreeMap<String, String>,
    data: Option<&BTreeMap<String, String>>,
) -> BTreeMap<String, String> {
    let mut signed = params.clone();
    signed.remove("sign");
    signed.remove("qs");
    let (sign, qs) = passport_sdk_signature(&signed, data, PASSPORT_APP_KEY);
    signed.insert("sign".to_string(), sign);
    signed.insert("qs".to_string(), qs);
    signed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_passport_sdk_signature_matches_python() {
        let mut params = BTreeMap::new();
        params.insert("device_id".into(), "7123456789012345678".into());
        params.insert("aid".into(), "8311".into());
        params.insert("account_sdk_source".into(), "web".into());
        params.insert("sdk_version".into(), PASSPORT_WEB_SDK_VERSION.into());
        params.insert("verifyFp".into(), "verify_7123456789012345678".into());

        let signed = apply_passport_sdk_signature(&params, None);
        // Sorted keys: account_sdk_source,aid,device_id,sdk_version,verifyFp
        let expected_keys = [
            "account_sdk_source".to_string(),
            "aid".to_string(),
            "device_id".to_string(),
            "sdk_version".to_string(),
            "verifyFp".to_string(),
        ];
        assert_eq!(signed["qs"], passport_xor5_qs(&expected_keys));

        let expected_base = format!(
            "account_sdk_source=web&aid=8311&device_id=7123456789012345678&sdk_version=2.1.9&verifyFp=verify_7123456789012345678&&app_key={PASSPORT_APP_KEY}"
        );
        let mut h = Md5::new();
        h.update(expected_base.as_bytes());
        assert_eq!(signed["sign"], hex::encode(h.finalize()));
    }

    #[test]
    fn test_x_ss_stub_and_normalize_headers() {
        assert_eq!(make_x_ss_stub(b""), None);
        assert_eq!(
            make_x_ss_stub(b"status=2&room_id=1&stream_id=2").as_deref(),
            Some("19956e2db4708d2d940c4628d5c82530")
        );

        let raw = serde_json::json!({
            "headers": {
                "x-khronos": 1700000000,
                "x-ladon": "abc_ladon",
                "x-argus": "xyz_argus"
            }
        });
        let parsed = normalize_signature_headers(&raw).unwrap();
        assert_eq!(parsed.x_khronos, "1700000000");
        assert_eq!(parsed.x_ladon, "abc_ladon");
        assert_eq!(parsed.x_argus, "xyz_argus");
    }

    #[test]
    fn test_read_config_files_loads_tiktok_dotenv() {
        let dir = std::env::temp_dir().join(format!("p9x-signer-env-{}", std::process::id()));
        let tiktok_dir = dir.join("tiktok");
        fs::create_dir_all(&tiktok_dir).unwrap();
        fs::write(
            tiktok_dir.join(".env"),
            "# comment\nRAPIDAPI_KEY=\"test-key-12345\"\nEMPTY=\n",
        )
        .unwrap();
        let paths = AppPaths::new(&dir);
        let cfg = read_config_files(&paths);
        assert_eq!(
            config_value(&cfg, &["rapidapi_key", "RAPIDAPI_KEY"]),
            "test-key-12345"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    async fn spawn_mock_signer_server(
        mode: Arc<std::sync::atomic::AtomicU8>,
        hits: Arc<std::sync::atomic::AtomicUsize>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock signer");
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mode = mode.clone();
                let hits = hits.clone();
                tokio::spawn(async move {
                    let mut buf = [0_u8; 4096];
                    let _ = stream.read(&mut buf).await;
                    hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let cur_mode = mode.load(std::sync::atomic::Ordering::SeqCst);
                    let resp = match cur_mode {
                        // Mode 0: OK with healthy remaining quota (100)
                        0 => {
                            let body = r#"{"headers":{"x-khronos":"1700000001","x-ladon":"ladon_ok","x-argus":"argus_ok"}}"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nx-ratelimit-requests-limit: 1000\r\nx-ratelimit-requests-remaining: 100\r\nx-ratelimit-requests-reset: 3600\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            )
                        }
                        // Mode 1: OK with low remaining quota (10 <= reserve 25)
                        1 => {
                            let body = r#"{"headers":{"x-khronos":"1700000002","x-ladon":"ladon_low","x-argus":"argus_low"}}"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nx-ratelimit-requests-limit: 1000\r\nx-ratelimit-requests-remaining: 10\r\nx-ratelimit-requests-reset: 3600\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            )
                        }
                        // Mode 2: HTTP 429 rate limited
                        _ => {
                            let body = r#"{"error":"rate limit exceeded"}"#;
                            format!(
                                "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nRetry-After: 45\r\nx-ratelimit-requests-limit: 1000\r\nx-ratelimit-requests-remaining: 5\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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
        (format!("http://{addr}/"), handle)
    }

    #[tokio::test]
    async fn signer_records_operations_cache_hits_and_protects_active_room_reserve() {
        let tmp = std::env::temp_dir().join(format!("p9x-signer-budget-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let mode = Arc::new(std::sync::atomic::AtomicU8::new(0));
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (base_url, srv) = spawn_mock_signer_server(mode.clone(), hits.clone()).await;

        let quota = Arc::new(RapidApiQuotaStore::new(tmp.join("rapidapi_quota.json")));
        let signer = TikTokSigners::new(SignerConfig {
            api_base_url: base_url,
            rapidapi_key: "mock-key".into(),
            log_path: tmp.join("sig.log"),
            quota: quota.clone(),
        })
        .with_policy(RapidApiBudgetPolicy {
            active_room_reserve: 25,
            base_429_backoff_secs: 30.0,
            max_429_backoff_secs: 120.0,
        });

        // 1) First call hits mock HTTP server (Start, NewRoom).
        let h1 = signer
            .signature_headers_with_context(
                Some(1700000001),
                "8311",
                serde_json::json!({"a": 1}),
                None,
                Some("dev1"),
                LADON_LOCAL_ID,
                SignerOperation::Start,
                SignerPriority::NewRoom,
            )
            .await
            .expect("first sign ok");
        assert_eq!(h1.x_ladon, "ladon_ok");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

        // 2) Identical request hits in-memory cache -> 0 additional HTTP calls.
        let h2 = signer
            .signature_headers_with_context(
                Some(1700000001),
                "8311",
                serde_json::json!({"a": 1}),
                None,
                Some("dev1"),
                LADON_LOCAL_ID,
                SignerOperation::Start,
                SignerPriority::NewRoom,
            )
            .await
            .expect("cache hit ok");
        assert_eq!(h2, h1);
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

        // 3) Server reports low remaining quota (10 <= reserve 25) on ActiveRoom heartbeat.
        mode.store(1, std::sync::atomic::Ordering::SeqCst);
        let hb = signer
            .signature_headers_with_context(
                Some(1700000002),
                "8311",
                serde_json::json!({"room_id": "999"}),
                None,
                Some("dev1"),
                LADON_LOCAL_ID,
                SignerOperation::Heartbeat,
                SignerPriority::ActiveRoom,
            )
            .await
            .expect("active room heartbeat ok");
        assert_eq!(hb.x_ladon, "ladon_low");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);

        // 4) New room launch is now deferred to protect active LIVE rooms (0 HTTP calls).
        let deferred = signer
            .signature_headers_with_context(
                Some(1700000003),
                "8311",
                serde_json::json!({"new_room": true}),
                None,
                Some("dev1"),
                LADON_LOCAL_ID,
                SignerOperation::Start,
                SignerPriority::NewRoom,
            )
            .await;
        assert!(deferred.is_err());
        assert!(deferred.unwrap_err().contains("reserve active"));
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);

        // 5) ActiveRoom reconnect still succeeds using the protected reserve.
        let rec = signer
            .signature_headers_with_context(
                Some(1700000004),
                "8311",
                serde_json::json!({"room_id": "999", "reconnect": 1}),
                None,
                Some("dev1"),
                LADON_LOCAL_ID,
                SignerOperation::Reconnect,
                SignerPriority::ActiveRoom,
            )
            .await
            .expect("active room reconnect allowed under reserve");
        assert_eq!(rec.x_ladon, "ladon_low");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 3);

        let snap = quota.snapshot();
        assert_eq!(snap.deferred_new_rooms, 1);
        assert_eq!(snap.operations["cache_hit"].count, 1);
        assert_eq!(snap.operations["heartbeat"].count, 1);
        assert_eq!(snap.operations["reconnect"].count, 1);
        assert_eq!(snap.operations["start"].count, 2);

        srv.abort();
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn signer_429_triggers_coordinated_backoff_blocking_retry_burst() {
        let tmp = std::env::temp_dir().join(format!("p9x-signer-429-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let mode = Arc::new(std::sync::atomic::AtomicU8::new(2));
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (base_url, srv) = spawn_mock_signer_server(mode, hits.clone()).await;

        let quota = Arc::new(RapidApiQuotaStore::new(tmp.join("rapidapi_quota.json")));
        let signer = TikTokSigners::new(SignerConfig {
            api_base_url: base_url,
            rapidapi_key: "mock-key".into(),
            log_path: tmp.join("sig.log"),
            quota: quota.clone(),
        });

        let err1 = signer
            .signature_headers_with_context(
                Some(1700000010),
                "8311",
                serde_json::json!({"b": 1}),
                None,
                Some("dev1"),
                LADON_LOCAL_ID,
                SignerOperation::SignSingle,
                SignerPriority::ActiveRoom,
            )
            .await
            .unwrap_err();
        assert!(err1.contains("429"));
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

        // Immediate follow-up call from another worker/request is blocked locally (0 extra HTTP hits).
        let err2 = signer
            .signature_headers_with_context(
                Some(1700000011),
                "8311",
                serde_json::json!({"b": 2}),
                None,
                Some("dev1"),
                LADON_LOCAL_ID,
                SignerOperation::SignSingle,
                SignerPriority::ActiveRoom,
            )
            .await
            .unwrap_err();
        assert!(err2.contains("429 backoff"));
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(quota.rate_limit_wait_seconds() > 30.0);
        assert_eq!(quota.snapshot().operations["rate_limited_429"].count, 1);

        srv.abort();
        let _ = fs::remove_dir_all(&tmp);
    }
}
