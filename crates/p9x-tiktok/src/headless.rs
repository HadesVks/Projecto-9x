//! Headless TikTok LIVE Studio Webcast API client.
//! Faithful port of `tiktok/tiktok_headless.py`.

use crate::device_gen::{build_live_studio_browser_version, fetch_live_studio_latest_version};
use crate::domain_routing::{
    attach_webcast_ntp_t0, build_common_headers, build_endpoint, get_synced_unix_seconds,
    resolve_api_host_candidates, resolve_webcast_base_url, resolve_webcast_host_candidates,
    update_ntp_from_headers,
};
use crate::signers::{
    LADON_LOCAL_ID, PASSPORT_WEB_SDK_VERSION, TikTokSigners, apply_passport_sdk_signature,
    make_x_ss_stub,
};
use md5::{Digest, Md5};
use p9x_core::{AppPaths, atomic_write_json, parse_cookies_input};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::header::{CONTENT_TYPE, COOKIE, HeaderMap, HeaderName, HeaderValue, SET_COOKIE};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use url::Url;

pub const ANCHOR_STATUS_PREPARE: u8 = 1;
pub const ANCHOR_STATUS_LIVING: u8 = 2;
pub const ANCHOR_STATUS_PAUSE: u8 = 3;
pub const ANCHOR_STATUS_FINISH: u8 = 4;
pub const PING_ANCHOR_TIMEOUT_SECS: u64 = 8;
pub const ROOM_IS_LIVING_CODE: &str = "4003150";

#[derive(Debug, Error)]
#[error("{message}")]
pub struct WebcastError {
    pub message: String,
    pub status_code: Option<u16>,
    pub payload: Option<serde_json::Value>,
    pub action: String,
}

impl WebcastError {
    pub fn new(
        message: impl Into<String>,
        status_code: Option<u16>,
        payload: Option<serde_json::Value>,
        action: impl Into<String>,
    ) -> Self {
        Self {
            message: message.into(),
            status_code,
            payload,
            action: action.into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoomInfoState {
    pub room_id: String,
    pub stream_id: String,
    pub stream_url: String,
    pub base_stream_url: String,
    pub stream_key: String,
    pub multi_stream_url: String,
    pub multi_base_stream_url: String,
    pub multi_stream_key: String,
    pub multi_stream_id: String,
    pub stream_share_url: String,
    pub owner_user_id: String,
    pub owner_sec_uid: String,
    pub room_status: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct CreateStreamParams {
    pub title: String,
    pub hashtag_id: String,
    pub game_tag_id: String,
    pub gen_replay: bool,
    pub close_room_when_close_stream: bool,
    pub age_restricted: bool,
    pub priority_region: String,
    pub thumbnail_path: Option<PathBuf>,
    pub device_id: String,
    pub install_id: String,
    pub multi_stream_scene: bool,
    pub multi_stream_source: u32,
}

impl Default for CreateStreamParams {
    fn default() -> Self {
        Self {
            title: "Live Stream".into(),
            hashtag_id: "5".into(),
            game_tag_id: "0".into(),
            gen_replay: false,
            close_room_when_close_stream: false,
            age_restricted: false,
            priority_region: String::new(),
            thumbnail_path: None,
            device_id: String::new(),
            install_id: String::new(),
            multi_stream_scene: false,
            multi_stream_source: 1,
        }
    }
}

/// Load cookies from JSON array/object, Netscape `cookies.txt`, or HTTP `Cookie:` string.
pub fn load_cookies_dict(cookies_path: impl AsRef<Path>) -> Result<HashMap<String, String>, String> {
    let raw = fs::read_to_string(cookies_path.as_ref())
        .map_err(|e| format!("Error leyendo archivo de cookies: {e}"))?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err("El archivo de cookies está vacío.".to_string());
    }

    // Try p9x-core's universal cookie parser first
    if let Ok(parsed) = parse_cookies_input(trimmed, ".tiktok.com") {
        let mut map = HashMap::new();
        for ck in parsed {
            if !ck.name.is_empty() && (!ck.value.is_empty() || !map.contains_key(&ck.name)) {
                map.insert(ck.name, ck.value);
            }
        }
        if !map.is_empty() {
            return Ok(map);
        }
    }

    // Fallback: flat JSON object {"name": "value"}
    if let Ok(serde_json::Value::Object(obj)) = serde_json::from_str(trimmed) {
        let mut map = HashMap::new();
        for (k, v) in obj {
            match v {
                serde_json::Value::String(s) => {
                    map.insert(k, s);
                }
                serde_json::Value::Number(n) => {
                    map.insert(k, n.to_string());
                }
                _ => {}
            }
        }
        if !map.is_empty() {
            return Ok(map);
        }
    }

    Err("No se encontraron cookies válidas en el archivo.".to_string())
}

pub fn encode_form_body(fields: &[(String, String)]) -> Vec<u8> {
    let mut parts = Vec::with_capacity(fields.len());
    for (k, v) in fields {
        let ek = utf8_percent_encode(k, NON_ALPHANUMERIC).to_string();
        let ev = utf8_percent_encode(v, NON_ALPHANUMERIC).to_string();
        parts.push(format!("{ek}={ev}"));
    }
    parts.join("&").into_bytes()
}

pub fn webcast_error_message(payload: &serde_json::Value, action: &str) -> Option<String> {
    let Some(obj) = payload.as_object() else {
        return Some(format!("{action} failed: invalid response"));
    };
    let status_code = obj.get("status_code");
    let is_ok = match status_code {
        None | Some(serde_json::Value::Null) => true,
        Some(serde_json::Value::Number(n)) => {
            n.as_i64() == Some(0) || n.to_string() == ROOM_IS_LIVING_CODE
        }
        Some(serde_json::Value::String(s)) => s == "0" || s == ROOM_IS_LIVING_CODE,
        _ => false,
    };
    if is_ok {
        return None;
    }

    let data = obj.get("data").and_then(|v| v.as_object());
    let msg = data
        .and_then(|d| d.get("prompts").or_else(|| d.get("message")))
        .or_else(|| obj.get("prompts").or_else(|| obj.get("message")))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());

    let sc_str = status_code.map(|v| v.to_string()).unwrap_or_default();
    if let Some(m) = msg {
        Some(format!("{action} failed: {m} (status_code={sc_str})"))
    } else {
        let preview: String = payload.to_string().chars().take(1000).collect();
        Some(format!(
            "{action} failed: TikTok returned status_code={sc_str}. Response={preview}"
        ))
    }
}

pub fn raise_for_webcast_error(
    payload: &serde_json::Value,
    action: &str,
) -> Result<(), WebcastError> {
    if let Some(msg) = webcast_error_message(payload, action) {
        let sc = payload
            .get("status_code")
            .and_then(|v| v.as_u64())
            .and_then(|n| u16::try_from(n).ok());
        return Err(WebcastError::new(msg, sc, Some(payload.clone()), action));
    }
    Ok(())
}

fn is_update_in_lock(payload: &serde_json::Value) -> bool {
    let msg = payload
        .pointer("/data/message")
        .or_else(|| payload.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    msg.contains("StatusMessage:update_in_lock")
}

pub struct TikTokStreamClient {
    pub cookies_path: PathBuf,
    pub cookies: HashMap<String, String>,
    pub room: RoomInfoState,
    pub last_create_response: Option<serde_json::Value>,
    paths: AppPaths,
    signers: TikTokSigners,
    client: reqwest::Client,
    cached_version: Option<String>,
    preferred_webcast_host: Option<String>,
}

impl TikTokStreamClient {
    pub fn new(cookies_path: impl AsRef<Path>, paths: AppPaths) -> Result<Self, String> {
        let cpath = cookies_path.as_ref().to_path_buf();
        let cookies = load_cookies_dict(&cpath)?;
        let signers = TikTokSigners::from_paths(&paths);
        let client = reqwest::Client::builder()
            .build()
            .map_err(|e| format!("reqwest client init: {e}"))?;
        Ok(Self {
            cookies_path: cpath,
            cookies,
            room: RoomInfoState::default(),
            last_create_response: None,
            paths,
            signers,
            client,
            cached_version: None,
            preferred_webcast_host: None,
        })
    }

    pub fn cookie_header(&self) -> String {
        self.cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn merge_set_cookies(&mut self, headers: &HeaderMap) {
        let mut changed = false;
        for val in headers.get_all(SET_COOKIE) {
            if let Ok(s) = val.to_str()
                && let Some(first) = s.split(';').next()
                && let Some((k, v)) = first.split_once('=')
            {
                let key = k.trim().to_string();
                let value = v.trim().to_string();
                if !key.is_empty() && self.cookies.get(&key).map(String::as_str) != Some(&value) {
                    self.cookies.insert(key, value);
                    changed = true;
                }
            }
        }
        if changed {
            let _ = self.save_cookies();
        }
    }

    pub fn save_cookies(&self) -> Result<(), String> {
        if self.cookies.is_empty() {
            return Ok(());
        }
        let mut existing: Vec<serde_json::Value> = fs::read_to_string(&self.cookies_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| match v {
                serde_json::Value::Array(arr) => Some(arr),
                serde_json::Value::Object(mut obj) => obj
                    .remove("cookies")
                    .and_then(|c| c.as_array().cloned()),
                _ => None,
            })
            .unwrap_or_default();

        let mut changed = existing.is_empty();
        for (name, val) in &self.cookies {
            if let Some(entry) = existing.iter_mut().find(|item| {
                item.get("name").and_then(|n| n.as_str()) == Some(name.as_str())
            }) {
                if entry.get("value").and_then(|v| v.as_str()) != Some(val.as_str()) {
                    entry["value"] = serde_json::Value::String(val.clone());
                    changed = true;
                }
            } else {
                existing.push(serde_json::json!({
                    "name": name,
                    "value": val,
                    "domain": ".tiktok.com",
                    "path": "/",
                    "expires": -1,
                    "httpOnly": false,
                    "secure": true,
                }));
                changed = true;
            }
        }

        if changed {
            atomic_write_json(&self.cookies_path, &existing, Some(0o600))
                .map_err(|e| format!("save_cookies failed: {e}"))?;
        }
        Ok(())
    }

    pub async fn get_live_studio_latest_version(&mut self) -> String {
        if let Some(ref v) = self.cached_version {
            return v.clone();
        }
        let v = fetch_live_studio_latest_version(&self.client).await;
        self.cached_version = Some(v.clone());
        v
    }

    fn effective_priority_region(&self, priority_region: &str) -> String {
        let reg = priority_region.trim().to_ascii_lowercase();
        if !reg.is_empty() {
            return reg;
        }
        let ck = self
            .cookies
            .get("store-country-code")
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if ck.len() == 2 {
            return ck;
        }
        String::new()
    }

    fn priority_region_candidates(&self, priority_region: &str) -> Vec<String> {
        let mut out = Vec::new();
        let raw = [
            priority_region.trim().to_ascii_lowercase(),
            self.effective_priority_region(priority_region),
            self.cookies
                .get("store-country-code")
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default(),
            String::new(),
        ];
        for cand in raw {
            if !out.contains(&cand) {
                out.push(cand);
            }
        }
        out
    }

    fn effective_timezone_name(&self, priority_region: &str) -> &'static str {
        if std::env::var("P9X_DIRECT_MODE").as_deref() == Ok("1") {
            return "America/Santo_Domingo";
        }
        match self.effective_priority_region(priority_region).as_str() {
            "us" => "America/Los_Angeles",
            "ca" => "America/Toronto",
            "mx" => "America/Mexico_City",
            "do" => "America/Santo_Domingo",
            "co" => "America/Bogota",
            "ar" => "America/Argentina/Buenos_Aires",
            "cl" => "America/Santiago",
            "pe" => "America/Lima",
            "br" => "America/Sao_Paulo",
            "es" => "Europe/Madrid",
            "fr" => "Europe/Paris",
            "de" => "Europe/Berlin",
            "gb" => "Europe/London",
            "it" => "Europe/Rome",
            "nl" => "Europe/Amsterdam",
            "pt" => "Europe/Lisbon",
            _ => "America/Los_Angeles",
        }
    }

    async fn studio_params(
        &mut self,
        device_id: &str,
        install_id: &str,
        priority_region: &str,
    ) -> BTreeMap<String, String> {
        let version = self.get_live_studio_latest_version().await;
        let browser_version = build_live_studio_browser_version(&version);
        let region = self.effective_priority_region(priority_region);
        let tz = self.effective_timezone_name(priority_region);
        let mut p = BTreeMap::new();
        p.insert("aid".into(), "8311".into());
        p.insert("app_name".into(), "tiktok_live_studio".into());
        p.insert(
            "device_id".into(),
            if device_id.is_empty() {
                "0".into()
            } else {
                device_id.to_string()
            },
        );
        p.insert(
            "install_id".into(),
            if install_id.is_empty() {
                "0".into()
            } else {
                install_id.to_string()
            },
        );
        p.insert("channel".into(), "studio".into());
        p.insert("version_code".into(), version.clone());
        p.insert("device_platform".into(), "windows".into());
        p.insert("timezone_name".into(), tz.into());
        p.insert("screen_width".into(), "1920".into());
        p.insert("screen_height".into(), "1080".into());
        p.insert("browser_language".into(), "en-US".into());
        p.insert("browser_platform".into(), "Win32".into());
        p.insert("browser_name".into(), "Mozilla".into());
        p.insert("browser_version".into(), browser_version);
        p.insert("language".into(), "en".into());
        p.insert("app_language".into(), "en".into());
        p.insert("webcast_language".into(), "en".into());
        p.insert("priority_region".into(), region);
        p.insert("webcast_sdk_version".into(), version.replace('.', ""));
        p.insert("live_mode".into(), "6".into());
        p
    }

    async fn live_studio_base_headers(&mut self) -> HeaderMap {
        let version = self.get_live_studio_latest_version().await;
        let browser_version = build_live_studio_browser_version(&version);
        let ua = format!("Mozilla/{browser_version}");
        let mut map = build_common_headers(Some(&ua));
        for (k, v) in [
            ("sec-fetch-dest", "empty"),
            ("sec-fetch-mode", "cors"),
            ("sec-fetch-site", "cross-site"),
            ("sec-fetch-storage-access", "active"),
            ("x-ss-dp", ""),
            ("sdk_aid", "8311"),
        ] {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                map.insert(name, val);
            }
        }
        let ck = self.cookie_header();
        if !ck.is_empty()
            && let Ok(val) = HeaderValue::from_str(&ck)
        {
            map.insert(COOKIE, val);
        }
        map
    }

    pub async fn get_server_url(&self) -> String {
        resolve_webcast_base_url(&self.client, &self.cookies, None).await
    }

    async fn webcast_candidate_urls(&self, url_str: &str) -> Vec<String> {
        let Ok(parsed) = Url::parse(url_str) else {
            return vec![url_str.to_string()];
        };
        let current_host = parsed.host_str().unwrap_or("").to_string();
        if current_host.is_empty() || !current_host.contains("webcast") {
            return vec![url_str.to_string()];
        }

        let mut hosts = Vec::new();
        if let Some(ref pref) = self.preferred_webcast_host {
            hosts.push(pref.clone());
        }
        hosts.extend(resolve_webcast_host_candidates(&self.client, &self.cookies, None).await);
        hosts.push(current_host);

        let mut seen = HashSet::new();
        let mut urls = Vec::new();
        for host in hosts {
            let h = host.trim().to_ascii_lowercase();
            if h.is_empty() || !seen.insert(h.clone()) {
                continue;
            }
            let mut u = parsed.clone();
            if u.set_host(Some(&h)).is_ok() {
                urls.push(u.to_string());
            }
        }
        if urls.is_empty() {
            vec![url_str.to_string()]
        } else {
            urls
        }
    }

    fn audit_request(&self, method: &str, url: &str, headers: &HeaderMap, status: u16) {
        let log_path = self.paths.tiktok_logs_dir.join("webcast_requests.log");
        if let Ok(mut fh) = OpenOptions::new().create(true).append(true).open(log_path) {
            let path = Url::parse(url)
                .map(|u| u.path().to_string())
                .unwrap_or_else(|_| url.to_string());
            let ts = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
            let kh = headers
                .get("x-khronos")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let _ = writeln!(fh, "{ts} method={method} path={path} status={status} khronos={kh}");
        }
    }

    async fn request_json(
        &mut self,
        method: reqwest::Method,
        url: &str,
        params: &BTreeMap<String, String>,
        body: Option<Vec<u8>>,
        extra_headers: HeaderMap,
        timeout_secs: u64,
    ) -> Result<serde_json::Value, WebcastError> {
        let mut headers = self.live_studio_base_headers().await;
        for (k, v) in extra_headers {
            if let Some(name) = k {
                headers.insert(name, v);
            }
        }
        let t0_ms = attach_webcast_ntp_t0(&mut headers);
        let query: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();

        let mut req = self
            .client
            .request(method.clone(), url)
            .query(&query)
            .headers(headers.clone())
            .timeout(Duration::from_secs(timeout_secs));
        if let Some(b) = body {
            req = req.body(b);
        }

        let resp = req.send().await.map_err(|e| {
            WebcastError::new(
                format!("HTTP request failed ({method} {url}): {e}"),
                None,
                None,
                format!("{method} {url}"),
            )
        })?;

        let status = resp.status().as_u16();
        let resp_headers = resp.headers().clone();
        update_ntp_from_headers(t0_ms, &resp_headers, url);
        self.audit_request(method.as_str(), url, &headers, status);
        self.merge_set_cookies(&resp_headers);

        let text = resp.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {
            let preview: String = text.trim().chars().take(500).collect();
            return Err(WebcastError::new(
                format!("HTTP {status} from {url}: {preview}"),
                Some(status),
                None,
                format!("{method} {url}"),
            ));
        }

        serde_json::from_str::<serde_json::Value>(&text).map_err(|e| {
            let preview: String = text.trim().chars().take(500).collect();
            WebcastError::new(
                format!("Invalid JSON from {url}: {e} ({preview})"),
                Some(status),
                None,
                format!("{method} {url}"),
            )
        })
    }

    async fn request_json_with_fallback(
        &mut self,
        method: reqwest::Method,
        url: &str,
        params: &BTreeMap<String, String>,
        body: Option<Vec<u8>>,
        extra_headers: HeaderMap,
        timeout_secs: u64,
    ) -> Result<serde_json::Value, WebcastError> {
        let candidates = self.webcast_candidate_urls(url).await;
        let mut last_err = None;
        for (idx, cand) in candidates.iter().enumerate() {
            match self
                .request_json(
                    method.clone(),
                    cand,
                    params,
                    body.clone(),
                    extra_headers.clone(),
                    timeout_secs,
                )
                .await
            {
                Ok(val) => {
                    if let Ok(u) = Url::parse(cand)
                        && let Some(host) = u.host_str()
                        && host.contains("webcast")
                    {
                        self.preferred_webcast_host = Some(host.to_string());
                    }
                    return Ok(val);
                }
                Err(err) => {
                    let retryable = match err.status_code {
                        None => true,
                        Some(sc) => matches!(sc, 403 | 404 | 421 | 429 | 500 | 502 | 503 | 504),
                    };
                    last_err = Some(err);
                    if idx + 1 >= candidates.len() || !retryable {
                        break;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| {
            WebcastError::new(format!("No candidate URL for {url}"), None, None, url)
        }))
    }

    async fn build_signed_headers(
        &self,
        params: &BTreeMap<String, String>,
        x_ss_stub: Option<&str>,
        priority_region: &str,
        content_type: Option<&str>,
    ) -> Result<HeaderMap, WebcastError> {
        let ts = get_synced_unix_seconds();
        let aid = params.get("aid").map(String::as_str).unwrap_or("8311");
        let dev_id = params.get("device_id").map(String::as_str);
        let params_val = serde_json::to_value(params).unwrap_or(serde_json::Value::Null);

        let has_active_room = params
            .get("room_id")
            .is_some_and(|r| !r.trim().is_empty() && r.trim() != "0");
        let (op, priority) = if has_active_room {
            (
                p9x_core::SignerOperation::Heartbeat,
                p9x_core::SignerPriority::ActiveRoom,
            )
        } else if x_ss_stub.is_some() {
            (
                p9x_core::SignerOperation::Start,
                p9x_core::SignerPriority::NewRoom,
            )
        } else {
            (
                p9x_core::SignerOperation::SignSingle,
                p9x_core::SignerPriority::ActiveRoom,
            )
        };

        let sigs = self
            .signers
            .signature_headers_with_context(
                Some(ts),
                aid,
                params_val,
                x_ss_stub,
                dev_id,
                LADON_LOCAL_ID,
                op,
                priority,
            )
            .await
            .map_err(|e| WebcastError::new(e, None, None, "sign"))?;

        let mut hdrs = HeaderMap::new();
        hdrs.insert("pragma", HeaderValue::from_static("no-cache"));
        hdrs.insert("cache-control", HeaderValue::from_static("no-cache"));
        if let Some(ct) = content_type
            && let Ok(v) = HeaderValue::from_str(ct)
        {
            hdrs.insert(CONTENT_TYPE, v);
        }
        if let Some(stub) = x_ss_stub
            && let Ok(v) = HeaderValue::from_str(stub)
        {
            hdrs.insert("x-ss-stub", v);
        }
        sigs.apply_to_headers(&mut hdrs);
        let region = params
            .get("priority_region")
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| self.effective_priority_region(priority_region));
        if !region.is_empty()
            && let Ok(v) = HeaderValue::from_str(&region)
        {
            hdrs.insert("x-tt-store-region", v);
        }
        Ok(hdrs)
    }

    async fn signed_get_json(
        &mut self,
        url: &str,
        params: &BTreeMap<String, String>,
        priority_region: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let hdrs = self
            .build_signed_headers(params, None, priority_region, None)
            .await?;
        self.request_json_with_fallback(reqwest::Method::GET, url, params, None, hdrs, 20)
            .await
    }

    async fn signed_post_json(
        &mut self,
        url: &str,
        params: &BTreeMap<String, String>,
        payload: &serde_json::Value,
        priority_region: &str,
        timeout_secs: u64,
    ) -> Result<serde_json::Value, WebcastError> {
        let body = serde_json::to_vec(payload).unwrap_or_default();
        let stub = make_x_ss_stub(&body);
        let hdrs = self
            .build_signed_headers(
                params,
                stub.as_deref(),
                priority_region,
                Some("application/json"),
            )
            .await?;
        self.request_json_with_fallback(
            reqwest::Method::POST,
            url,
            params,
            Some(body),
            hdrs,
            timeout_secs,
        )
        .await
    }

    fn apply_room_info(&mut self, room: &serde_json::Value, require_stream_url: bool) -> bool {
        let str_field = |val: &serde_json::Value, key: &str| -> String {
            match val.get(key) {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Number(n)) => n.to_string(),
                _ => String::new(),
            }
        };
        let living = room.get("living_room_attrs").unwrap_or(&serde_json::Value::Null);
        self.room.room_id = [
            str_field(living, "room_id_str"),
            str_field(living, "room_id"),
            str_field(room, "id_str"),
            str_field(room, "id"),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();

        self.room.stream_id = [
            str_field(room, "stream_id_str"),
            str_field(room, "stream_id"),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();

        self.room.stream_url = room
            .pointer("/stream_url/rtmp_push_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(idx) = self.room.stream_url.rfind('/') {
            self.room.base_stream_url = self.room.stream_url[..idx].to_string();
            self.room.stream_key = self.room.stream_url[idx + 1..].to_string();
        } else {
            self.room.base_stream_url.clear();
            self.room.stream_key.clear();
        }

        self.room.multi_stream_url = room
            .pointer("/multi_stream_url/rtmp_push_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(idx) = self.room.multi_stream_url.rfind('/') {
            self.room.multi_base_stream_url = self.room.multi_stream_url[..idx].to_string();
            self.room.multi_stream_key = self.room.multi_stream_url[idx + 1..].to_string();
        } else {
            self.room.multi_base_stream_url.clear();
            self.room.multi_stream_key.clear();
        }

        self.room.stream_share_url = str_field(room, "share_url");
        self.room.room_status = room.get("status").and_then(|v| v.as_i64());
        let owner = room.get("owner").unwrap_or(&serde_json::Value::Null);
        self.room.owner_user_id = [
            str_field(room, "owner_user_id_str"),
            str_field(room, "owner_user_id"),
            str_field(owner, "id_str"),
            str_field(owner, "id"),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();
        self.room.owner_sec_uid = str_field(owner, "sec_uid");

        let has_ids = !self.room.room_id.is_empty() && !self.room.stream_id.is_empty();
        let has_push = !self.room.stream_url.is_empty();
        has_ids && (has_push || !require_stream_url)
    }

    pub async fn create_stream(&mut self, cfg: CreateStreamParams) -> Result<RoomInfoState, WebcastError> {
        let base_url = self.get_server_url().await;
        let params = self
            .studio_params(&cfg.device_id, &cfg.install_id, &cfg.priority_region)
            .await;

        let mut cover_uri = String::new();
        if let Some(ref thumb) = cfg.thumbnail_path {
            cover_uri = self.upload_thumbnail(thumb, &base_url, &params).await?;
        }

        let form_fields = vec![
            ("title".into(), cfg.title),
            ("live_studio".into(), "1".into()),
            ("gen_replay".into(), cfg.gen_replay.to_string()),
            ("chat_auth".into(), "1".into()),
            (
                "age_restricted".into(),
                if cfg.age_restricted { "4" } else { "0" }.into(),
            ),
            ("cover_uri".into(), cover_uri),
            (
                "close_room_when_close_stream".into(),
                cfg.close_room_when_close_stream.to_string(),
            ),
            ("hashtag_id".into(), cfg.hashtag_id),
            ("game_tag_id".into(), cfg.game_tag_id),
            ("game_bitrate_type".into(), "high".into()),
            ("screenshot_cover_status".into(), "1".into()),
            (
                "multi_stream_scene".into(),
                if cfg.multi_stream_scene { "1" } else { "0" }.into(),
            ),
            ("gift_auth".into(), "1".into()),
            ("chat_l2".into(), "1".into()),
            ("star_comment_switch".into(), "true".into()),
            (
                "multi_stream_source".into(),
                cfg.multi_stream_source.to_string(),
            ),
            ("is_group_live_session".into(), "false".into()),
            ("open_commercial_content_toggle".into(), "false".into()),
            ("commercial_content_promote_myself".into(), "false".into()),
            (
                "commercial_content_promote_third_party".into(),
                "false".into(),
            ),
            ("rtc_net_enabled".into(), "false".into()),
        ];

        let body = encode_form_body(&form_fields);
        let stub = make_x_ss_stub(&body);
        let hdrs = self
            .build_signed_headers(
                &params,
                stub.as_deref(),
                &cfg.priority_region,
                Some("application/x-www-form-urlencoded; charset=UTF-8"),
            )
            .await?;

        let stream_info = self
            .request_json_with_fallback(
                reqwest::Method::POST,
                &format!("{base_url}webcast/room/create/"),
                &params,
                Some(body),
                hdrs,
                25,
            )
            .await?;
        self.last_create_response = Some(stream_info.clone());

        if let Some(data) = stream_info.get("data")
            && self.apply_room_info(data, true)
        {
            return Ok(self.room.clone());
        }

        let prompt = stream_info
            .pointer("/data/prompts")
            .or_else(|| stream_info.get("prompts"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                let preview: String = stream_info.to_string().chars().take(1000).collect();
                format!("Failed to create stream: {preview}")
            });
        Err(WebcastError::new(
            prompt,
            None,
            Some(stream_info),
            "create_stream",
        ))
    }

    pub async fn get_create_room_info(
        &mut self,
        device_id: &str,
        install_id: &str,
        priority_region: &str,
        last_time_hashtag_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let mut params = self
            .studio_params(device_id, install_id, priority_region)
            .await;
        params.insert(
            "last_time_hashtag_id".into(),
            if last_time_hashtag_id.is_empty() {
                "5".into()
            } else {
                last_time_hashtag_id.to_string()
            },
        );
        params.insert("live_studio".into(), "1".into());
        self.signed_get_json(
            &format!("{base_url}webcast/room/create_info/"),
            &params,
            priority_region,
        )
        .await
    }

    pub async fn get_live_goal(
        &mut self,
        room_id: &str,
        owner_id: &str,
        sec_owner_id: &str,
        device_id: &str,
        install_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let mut params = self.studio_params(device_id, install_id, "").await;
        params.insert("type".into(), "1".into());
        params.insert("goal_scene".into(), "1".into());
        let rid = if !room_id.is_empty() {
            room_id
        } else if !self.room.room_id.is_empty() {
            &self.room.room_id
        } else {
            "0"
        };
        params.insert("room_id".into(), rid.to_string());
        let uid = if !owner_id.is_empty() {
            owner_id
        } else {
            &self.room.owner_user_id
        };
        if !uid.is_empty() && uid.chars().all(|c| c.is_ascii_digit()) {
            params.insert("owner_id".into(), uid.to_string());
        }
        let sec = if !sec_owner_id.is_empty() {
            sec_owner_id
        } else {
            &self.room.owner_sec_uid
        };
        if !sec.is_empty() {
            params.insert("sec_owner_id".into(), sec.to_string());
        }
        self.signed_get_json(&format!("{base_url}webcast/goal/get/"), &params, "")
            .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn set_live_goal(
        &mut self,
        description: &str,
        subgoals: Option<Vec<serde_json::Value>>,
        room_id: u64,
        status: u8,
        goal_id: Option<u64>,
        device_id: &str,
        install_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let params = self.studio_params(device_id, install_id, "").await;
        let desc: String = description.chars().take(80).collect();
        let mut payload = serde_json::json!({
            "room_id": room_id,
            "room_id_str": room_id.to_string(),
            "type": 1,
            "status": status,
            "description": desc,
        });
        if let Some(gid) = goal_id {
            payload["goal_id"] = serde_json::json!(gid);
            payload["goal_id_str"] = serde_json::json!(gid.to_string());
        }
        if let Some(sgs) = subgoals {
            payload["subgoals"] = serde_json::Value::Array(sgs);
        }
        self.signed_post_json(
            &format!("{base_url}webcast/goal/commit/"),
            &params,
            &payload,
            "",
            20,
        )
        .await
    }

    pub async fn pin_live_goal(
        &mut self,
        room_id: u64,
        goal_id: u64,
        sub_goal_id: Option<u64>,
        device_id: &str,
        install_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let params = self.studio_params(device_id, install_id, "").await;
        let mut payload = serde_json::json!({
            "room_id": room_id,
            "room_id_str": room_id.to_string(),
            "goal_id": goal_id,
            "goal_id_str": goal_id.to_string(),
            "type": 1,
        });
        if let Some(sgid) = sub_goal_id {
            payload["sub_goal_id"] = serde_json::json!(sgid);
            payload["sub_goal_id_str"] = serde_json::json!(sgid.to_string());
        }
        self.signed_post_json(
            &format!("{base_url}webcast/goal/pin/"),
            &params,
            &payload,
            "",
            20,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn ping_anchor_status(
        &mut self,
        status: u8,
        device_id: &str,
        install_id: &str,
        priority_region: &str,
        room_id: &str,
        stream_id: &str,
        repeat: usize,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let rid = if !room_id.trim().is_empty() {
            room_id.trim().to_string()
        } else {
            self.room.room_id.clone()
        };
        let sid = if !stream_id.trim().is_empty() {
            stream_id.trim().to_string()
        } else {
            self.room.stream_id.clone()
        };
        if rid.is_empty() || sid.is_empty() {
            return Err(WebcastError::new(
                "Missing room_id or stream_id.",
                None,
                None,
                "ping_anchor",
            ));
        }

        let params = self
            .studio_params(device_id, install_id, priority_region)
            .await;
        let body = encode_form_body(&[
            ("status".into(), status.to_string()),
            ("room_id".into(), rid),
            ("stream_id".into(), sid),
        ]);
        let stub = make_x_ss_stub(&body);
        let url = format!("{base_url}webcast/room/ping/anchor/");

        let mut last = serde_json::Value::Null;
        for _ in 0..repeat.max(1) {
            let hdrs = self
                .build_signed_headers(
                    &params,
                    stub.as_deref(),
                    priority_region,
                    Some("application/x-www-form-urlencoded; charset=UTF-8"),
                )
                .await?;
            let resp = match self
                .request_json_with_fallback(
                    reqwest::Method::POST,
                    &url,
                    &params,
                    Some(body.clone()),
                    hdrs.clone(),
                    PING_ANCHOR_TIMEOUT_SECS,
                )
                .await
            {
                Ok(v) => v,
                Err(_) => {
                    self.request_json_with_fallback(
                        reqwest::Method::POST,
                        &url,
                        &params,
                        Some(body.clone()),
                        hdrs.clone(),
                        PING_ANCHOR_TIMEOUT_SECS,
                    )
                    .await?
                }
            };
            last = if is_update_in_lock(&resp) {
                self.request_json_with_fallback(
                    reqwest::Method::POST,
                    &url,
                    &params,
                    Some(body.clone()),
                    hdrs,
                    PING_ANCHOR_TIMEOUT_SECS,
                )
                .await?
            } else {
                resp
            };
        }
        Ok(last)
    }

    pub async fn prepare_stream(
        &mut self,
        device_id: &str,
        install_id: &str,
        room_id: &str,
        stream_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let info = self
            .ping_anchor_status(
                ANCHOR_STATUS_PREPARE,
                device_id,
                install_id,
                "",
                room_id,
                stream_id,
                1,
            )
            .await?;
        raise_for_webcast_error(&info, "Prepare stream")?;
        Ok(info)
    }

    pub async fn live_heartbeat(
        &mut self,
        device_id: &str,
        install_id: &str,
        room_id: &str,
        stream_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let info = self
            .ping_anchor_status(
                ANCHOR_STATUS_LIVING,
                device_id,
                install_id,
                "",
                room_id,
                stream_id,
                1,
            )
            .await?;
        raise_for_webcast_error(&info, "Live heartbeat")?;
        Ok(info)
    }

    pub async fn pause_stream(
        &mut self,
        device_id: &str,
        install_id: &str,
        room_id: &str,
        stream_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let info = self
            .ping_anchor_status(
                ANCHOR_STATUS_PAUSE,
                device_id,
                install_id,
                "",
                room_id,
                stream_id,
                1,
            )
            .await?;
        raise_for_webcast_error(&info, "Pause stream")?;
        Ok(info)
    }

    pub async fn end_stream(
        &mut self,
        device_id: &str,
        install_id: &str,
        room_id: &str,
        stream_id: &str,
    ) -> Result<bool, WebcastError> {
        let base_url = self.get_server_url().await;
        let rid = if !room_id.trim().is_empty() {
            room_id.trim().to_string()
        } else {
            self.room.room_id.clone()
        };
        let sid = if !stream_id.trim().is_empty() {
            stream_id.trim().to_string()
        } else {
            self.room.stream_id.clone()
        };
        if rid.is_empty() || sid.is_empty() {
            return Err(WebcastError::new(
                "Missing room_id or stream_id.",
                None,
                None,
                "end_stream",
            ));
        }

        let mut pre_params = self.studio_params(device_id, install_id, "").await;
        pre_params.insert("room_id".into(), rid.clone());
        let _ = self
            .signed_get_json(
                &format!("{base_url}webcast/room/anchor_pre_finish/"),
                &pre_params,
                "",
            )
            .await;

        let info = self
            .ping_anchor_status(
                ANCHOR_STATUS_FINISH,
                device_id,
                install_id,
                "",
                &rid,
                &sid,
                2,
            )
            .await?;
        raise_for_webcast_error(&info, "End stream")?;
        Ok(true)
    }

    pub async fn get_continuable_stream_info(
        &mut self,
        device_id: &str,
        install_id: &str,
        priority_region: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let regions = self.priority_region_candidates(priority_region);
        for reg in regions {
            let params = self.studio_params(device_id, install_id, &reg).await;
            let payload = self
                .signed_get_json(&format!("{base_url}webcast/room/continue/"), &params, &reg)
                .await?;
            if let Some(room) = payload.pointer("/data/room").filter(|v| v.is_object()) {
                let can_resume = self.apply_room_info(room, true);
                return Ok(serde_json::json!({
                    "has_room": true,
                    "can_resume": can_resume,
                    "room_id": self.room.room_id,
                    "stream_id": self.room.stream_id,
                    "stream_url": self.room.stream_url,
                    "room": room,
                    "payload": payload,
                }));
            }
        }
        Ok(serde_json::json!({
            "has_room": false,
            "can_resume": false,
            "room_id": "",
            "stream_id": "",
            "stream_url": "",
        }))
    }

    pub async fn get_room_info(
        &mut self,
        device_id: &str,
        install_id: &str,
        room_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let rid = if !room_id.trim().is_empty() {
            room_id.trim().to_string()
        } else {
            self.room.room_id.clone()
        };
        if rid.is_empty() {
            return Err(WebcastError::new("Missing room_id", None, None, "room_info"));
        }
        let mut params = self.studio_params(device_id, install_id, "").await;
        params.insert("room_id".into(), rid.clone());
        let payload = self
            .signed_get_json(&format!("{base_url}webcast/room/info/"), &params, "")
            .await?;
        raise_for_webcast_error(&payload, "Room info")?;
        let room = payload
            .pointer("/data/room")
            .filter(|v| v.is_object())
            .or_else(|| payload.get("data").filter(|v| v.is_object()))
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        Ok(serde_json::json!({
            "room_id": rid,
            "perception_info": room.get("perception_info").cloned().unwrap_or_else(|| serde_json::json!({})),
            "room_auth": room.get("room_auth").cloned().unwrap_or_else(|| serde_json::json!({})),
            "room": room,
            "raw": payload,
        }))
    }

    pub async fn get_realtime_stats(
        &mut self,
        device_id: &str,
        install_id: &str,
        room_id: &str,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let rid = if !room_id.trim().is_empty() {
            room_id.trim().to_string()
        } else {
            self.room.room_id.clone()
        };
        let mut params = self.studio_params(device_id, install_id, "").await;
        params.insert("room_id".into(), rid.clone());
        let payload = self
            .signed_get_json(
                &format!("{base_url}webcast/game/studio/realtime_stats/"),
                &params,
                "",
            )
            .await?;
        raise_for_webcast_error(&payload, "Realtime stats")?;
        let stats = payload
            .pointer("/data/room_stats")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        Ok(serde_json::json!({
            "is_live": payload.pointer("/data/is_live"),
            "room_id": stats.get("room_id").cloned().unwrap_or_else(|| serde_json::json!(rid)),
            "watch_count": stats.get("live_watch_cnt"),
            "comment_count": stats.get("live_comment_cnt"),
            "like_count": stats.get("live_like_cnt"),
            "share_count": stats.get("room_share_cnt"),
            "total_coin": stats.get("total_score"),
            "new_fans_count": stats.get("live_new_fans_ucnt"),
            "raw": payload,
        }))
    }

    pub async fn get_eco_violation_list(
        &mut self,
        device_id: &str,
        install_id: &str,
        violation_list_type: u8,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let mut params = BTreeMap::new();
        params.insert("aid".into(), "8311".into());
        params.insert("violation_list_type".into(), violation_list_type.to_string());
        if !device_id.is_empty() {
            params.insert("device_id".into(), device_id.to_string());
        }
        if !install_id.is_empty() {
            params.insert("iid".into(), install_id.to_string());
        }
        let payload = self
            .signed_get_json(
                &format!("{base_url}webcast/eco/violation_list/"),
                &params,
                "",
            )
            .await?;
        raise_for_webcast_error(&payload, "Eco violation list")?;

        let data = payload
            .get("data")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        let records = data
            .get("records")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let now_secs = payload
            .pointer("/extra/now")
            .and_then(|v| v.as_i64())
            .map(|ms| ms / 1000)
            .unwrap_or_else(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0)
            });

        let active_records: Vec<serde_json::Value> = if violation_list_type == 0 {
            records
                .iter()
                .filter(|r| {
                    let Some(punish) = r.get("punish_info").and_then(|v| v.as_object()) else {
                        return false;
                    };
                    if punish
                        .get("is_permanent_punish")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                    {
                        return true;
                    }
                    let start = punish
                        .get("punish_start_time")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    let ends = [
                        punish.get("punish_end_time").and_then(|v| v.as_i64()).unwrap_or(0),
                        punish
                            .get("punish_expected_end_time")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0),
                        punish
                            .get("punish_real_end_time")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0),
                    ];
                    let latest_end = ends.into_iter().max().unwrap_or(0);
                    if latest_end == 0 {
                        start > 0 && start <= now_secs
                    } else {
                        (start == 0 || start <= now_secs) && latest_end > now_secs
                    }
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        Ok(serde_json::json!({
            "violation_list_type": violation_list_type,
            "server_active_count": data.get("active_count"),
            "active_count": active_records.len(),
            "server_history_count": data.get("history_count"),
            "history_count": data.get("history_count"),
            "record_count": records.len(),
            "records": records,
            "active_records": active_records,
            "raw": payload,
        }))
    }

    pub async fn get_standing_score(
        &mut self,
        device_id: &str,
        install_id: &str,
        include_permissions: bool,
        include_transactions: bool,
        page_size: u32,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let params = self.studio_params(device_id, install_id, "").await;
        let mut errors: Vec<String> = Vec::new();
        let empty = serde_json::json!({});

        let mut user_data = serde_json::json!({});
        match self
            .signed_post_json(
                &format!("{base_url}webcast/standingscore/user_score/"),
                &params,
                &empty,
                "",
                20,
            )
            .await
        {
            Ok(resp) if resp.get("status_code").and_then(|v| v.as_i64()) == Some(0) => {
                user_data = resp.get("data").cloned().unwrap_or_else(|| serde_json::json!({}));
            }
            Ok(resp) => errors.push(format!("user_score status={}", resp["status_code"])),
            Err(e) => errors.push(format!("user_score: {e}")),
        }

        let mut perm_data = serde_json::json!({});
        if include_permissions {
            match self
                .signed_post_json(
                    &format!("{base_url}webcast/standingscore/get_score_and_permission/"),
                    &params,
                    &empty,
                    "",
                    20,
                )
                .await
            {
                Ok(resp) if resp.get("status_code").and_then(|v| v.as_i64()) == Some(0) => {
                    perm_data = resp.get("data").cloned().unwrap_or_else(|| serde_json::json!({}));
                }
                Ok(resp) => errors.push(format!("score_and_permission status={}", resp["status_code"])),
                Err(e) => errors.push(format!("score_and_permission: {e}")),
            }
        }

        let mut tx_data = serde_json::json!({});
        if include_transactions {
            let tx_req = serde_json::json!({ "page_num": 0, "page_size": page_size });
            match self
                .signed_post_json(
                    &format!("{base_url}webcast/standingscore/fetch_transaction_record/"),
                    &params,
                    &tx_req,
                    "",
                    20,
                )
                .await
            {
                Ok(resp) if resp.get("status_code").and_then(|v| v.as_i64()) == Some(0) => {
                    tx_data = resp.get("data").cloned().unwrap_or_else(|| serde_json::json!({}));
                }
                Ok(resp) => errors.push(format!("transaction_record status={}", resp["status_code"])),
                Err(e) => errors.push(format!("transaction_record: {e}")),
            }
        }

        let score = user_data
            .get("user_score")
            .or_else(|| perm_data.get("user_score"))
            .and_then(|v| v.as_i64());
        let revoked = perm_data
            .get("revoked_permissions_list")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let tx_list = tx_data
            .get("transaction_record_list")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(serde_json::json!({
            "user_score": score,
            "alarm_type": user_data.get("alarm_type").and_then(|v| v.as_i64()).unwrap_or(0),
            "alarm_end_time": user_data.get("alarm_end_time").and_then(|v| v.as_i64()).unwrap_or(0),
            "latest_updated_time": user_data.get("latest_updated_time").and_then(|v| v.as_i64()).unwrap_or(0),
            "perception_list": user_data.get("perception_list").cloned().unwrap_or_else(|| serde_json::json!([])),
            "revoked_permissions": revoked,
            "transactions_total": tx_data.get("total_num").and_then(|v| v.as_i64()).unwrap_or(tx_list.len() as i64),
            "transactions": tx_list,
            "errors": errors,
        }))
    }

    pub async fn get_account_info(
        &mut self,
        device_id: &str,
        install_id: &str,
        priority_region: &str,
        include_dual: bool,
    ) -> Result<serde_json::Value, WebcastError> {
        let base_url = self.get_server_url().await;
        let verify_fp = if device_id.is_empty() {
            "verify_0".to_string()
        } else {
            format!("verify_{device_id}")
        };
        let mut raw_acct_params = BTreeMap::new();
        raw_acct_params.insert(
            "device_id".into(),
            if device_id.is_empty() {
                "0".into()
            } else {
                device_id.to_string()
            },
        );
        raw_acct_params.insert("aid".into(), "8311".into());
        raw_acct_params.insert("account_sdk_source".into(), "web".into());
        raw_acct_params.insert("sdk_version".into(), PASSPORT_WEB_SDK_VERSION.into());
        raw_acct_params.insert("verifyFp".into(), verify_fp);
        let account_params = apply_passport_sdk_signature(&raw_acct_params, None);

        let primary_url = build_endpoint(
            "api.tiktokv.com",
            "passport/account/info/v2/",
            &self.client,
            &self.cookies,
            None,
            12,
        )
        .await;

        let has_identity = |d: &serde_json::Value| -> bool {
            let uid = d
                .get("user_id_str")
                .or_else(|| d.get("user_id"))
                .map(|v| match v {
                    serde_json::Value::String(s) => s.trim().to_string(),
                    serde_json::Value::Number(n) => n.to_string(),
                    _ => String::new(),
                })
                .unwrap_or_default();
            d.get("username")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty())
                || d.get("screen_name")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.is_empty())
                || (!uid.is_empty() && uid != "0")
        };

        let mut account_data = serde_json::json!({});
        let mut primary_err = None;
        match self
            .signed_get_json(&primary_url, &account_params, priority_region)
            .await
        {
            Ok(p) => {
                account_data = p.get("data").cloned().unwrap_or_else(|| serde_json::json!({}));
            }
            Err(e) => primary_err = Some(e),
        }

        let need_fallback = primary_err.is_some()
            || (account_data.get("error_code").is_some() && !has_identity(&account_data));
        if need_fallback {
            let mut tried = HashSet::new();
            tried.insert(primary_url);
            for api_host in resolve_api_host_candidates(&self.client, &self.cookies, None).await {
                let cand = format!("https://{api_host}/passport/account/info/v2/");
                if !tried.insert(cand.clone()) {
                    continue;
                }
                if let Ok(p) = self
                    .signed_get_json(&cand, &account_params, priority_region)
                    .await
                {
                    let d = p.get("data").cloned().unwrap_or_else(|| serde_json::json!({}));
                    if has_identity(&d) {
                        account_data = d;
                        primary_err = None;
                        break;
                    }
                }
            }
            if let Some(err) = primary_err
                && !has_identity(&account_data)
            {
                return Err(err);
            }
        }

        let common = self
            .studio_params(device_id, install_id, priority_region)
            .await;
        let mut create_params = common.clone();
        create_params.insert("last_time_hashtag_id".into(), "5".into());
        create_params.insert("live_studio".into(), "1".into());
        let create_info = self
            .signed_get_json(
                &format!("{base_url}webcast/room/create_info/"),
                &create_params,
                priority_region,
            )
            .await?;

        let mut game_params = common.clone();
        game_params.insert("scene".into(), "2".into());
        let game_info = self
            .signed_get_json(
                &format!("{base_url}webcast/game/basic/create_info/"),
                &game_params,
                priority_region,
            )
            .await?;

        let mut dual_data = serde_json::json!({});
        let mut threshold = serde_json::json!({});
        if include_dual {
            let mut dual_params = common.clone();
            dual_params.insert("scene".into(), "1".into());
            if let Ok(d) = self
                .signed_get_json(
                    &format!("{base_url}webcast/game/basic/create_info/"),
                    &dual_params,
                    priority_region,
                )
                .await
            {
                dual_data = d.get("data").cloned().unwrap_or_else(|| serde_json::json!({}));
            }
            if let Ok(t) = self
                .signed_get_json(
                    &format!("{base_url}webcast/anchor_tool/threshold/check/"),
                    &common,
                    priority_region,
                )
                .await
            {
                threshold = t.get("data").cloned().unwrap_or_else(|| serde_json::json!({}));
            }
        }

        let create_data = create_info
            .get("data")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let game_data = game_info
            .get("data")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));

        let is_ban = create_data
            .pointer("/ban_status/is_ban")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let is_adv_ban = create_data
            .pointer("/advanced_live_ban_status/is_ban")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let block_status = create_data
            .get("block_status")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let locale_restricted = create_data
            .get("golive_locale_restricted")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let has_login = game_data
            .get("has_live_studio_login")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let has_perm = create_data
            .pointer("/live_scenario/enable_live_studio")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || create_data
                .pointer("/live_scenario/enable_live_video")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            || game_data
                .get("is_game_anchor")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

        let can_go_live = !locale_restricted
            && !is_ban
            && !is_adv_ban
            && block_status == 0
            && has_login
            && has_perm;

        let mut status_parts = vec![if can_go_live {
            "Ready".to_string()
        } else {
            "Restricted".to_string()
        }];
        if is_ban || is_adv_ban {
            status_parts.push("Banned".to_string());
        }
        if block_status != 0 {
            status_parts.push(format!("Blocked {block_status}"));
        }
        if locale_restricted {
            status_parts.push("Locale restricted".to_string());
        }
        if !can_go_live && (!has_login || !has_perm) {
            status_parts.push("Sin permiso LIVE Studio".to_string());
        }

        let allow_dual = dual_data
            .get("allow_multi_stream")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let dual_unlocked = allow_dual
            && (threshold
                .get("allowed")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || threshold
                    .get("dual_canvas_used")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false));

        Ok(serde_json::json!({
            "account": account_data,
            "create_info": create_data,
            "game_create_info": game_data,
            "can_go_live": can_go_live,
            "status": status_parts.join(" / "),
            "allow_multi_stream": game_data.get("allow_multi_stream").and_then(|v| v.as_bool()).unwrap_or(false),
            "allow_multi_stream_scene1": dual_data.get("allow_multi_stream"),
            "dual_threshold": threshold,
            "dual_layout_unlocked": dual_unlocked,
            "dual_days_to_reach": threshold.get("days_to_reach"),
        }))
    }

    pub async fn upload_thumbnail(
        &mut self,
        file_path: &Path,
        base_url: &str,
        params: &BTreeMap<String, String>,
    ) -> Result<String, WebcastError> {
        let filename = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("cover.jpg");
        let content = fs::read(file_path).map_err(|e| {
            WebcastError::new(
                format!("Failed to read thumbnail: {e}"),
                None,
                None,
                "upload_thumbnail",
            )
        })?;
        let content_type = if filename.ends_with(".png") {
            "image/png"
        } else if filename.ends_with(".webp") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        let boundary = format!(
            "----WebKitFormBoundary{}",
            &uuid::Uuid::new_v4().simple().to_string()[..16]
        );
        let mut body = Vec::new();
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"image\"; filename=\"{filename}\"\r\n\
                 Content-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&content);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let mut h = Md5::new();
        h.update(&body);
        let stub = hex::encode(h.finalize());
        let ct = format!("multipart/form-data; boundary={boundary}");
        let hdrs = self
            .build_signed_headers(params, Some(&stub), "", Some(&ct))
            .await?;

        let resp = self
            .request_json(
                reqwest::Method::POST,
                &format!("{base_url}webcast/room/upload/image/"),
                params,
                Some(body),
                hdrs,
                20,
            )
            .await?;
        Ok(resp
            .pointer("/data/uri")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string())
    }
}
