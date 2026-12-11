//! TikTok LIVE Studio TNC domain discovery, IDC host routing, and Webcast NTP sync.
//! Faithful port of `tiktok/Libs/domain_routing.py`.

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_TIKTOK_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) TikTokLIVEStudio/1.27.0 Chrome/136.0.7103.59 \
    Electron/36.4.0-alpha.17 \
    TTElectron/36.4.0-alpha.17 Safari/537.36";

pub const DEFAULT_TNC_ENDPOINTS: &[&str] = &[
    "https://tnc0-normal-alisg.tiktokv.com/get_domains/v4/",
    "https://tnc16-platform-useast1a.tiktokv.com/get_domains/v4/",
    "https://tnc16-platform-alisg.tiktokv.com/get_domains/v4/",
];

const CACHE_TTL_SECONDS: f64 = 300.0;

const EU_REGIONS: &[&str] = &[
    "at", "be", "bg", "ch", "cy", "cz", "de", "dk", "ee", "es", "fi", "fr", "gb", "gr", "hr",
    "hu", "ie", "is", "it", "li", "lt", "lu", "lv", "mt", "nl", "no", "pl", "pt", "ro", "se",
    "si", "sk",
];

#[derive(Default)]
struct DispatchCache {
    fetched_at: f64,
    strategy_maps: Vec<HashMap<String, String>>,
}

#[derive(Debug, Clone)]
struct NtpSyncState {
    time_updated: bool,
    half_rtt_ms: f64,
    server_time_ms: f64,
    perf_updated_ms: f64,
    path: String,
    log_id: String,
}

impl Default for NtpSyncState {
    fn default() -> Self {
        Self {
            time_updated: false,
            half_rtt_ms: f64::INFINITY,
            server_time_ms: 0.0,
            perf_updated_ms: 0.0,
            path: String::new(),
            log_id: String::new(),
        }
    }
}

static PERF_EPOCH: OnceLock<Instant> = OnceLock::new();
static DISPATCH_CACHE: OnceLock<Mutex<DispatchCache>> = OnceLock::new();
static NTP_SYNC_STATE: OnceLock<Mutex<NtpSyncState>> = OnceLock::new();

fn perf_now_ms() -> f64 {
    PERF_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_secs_f64()
        * 1000.0
}

fn unix_now_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn tnc_discovery_endpoints() -> Vec<String> {
    if let Ok(raw) = std::env::var("TIKTOK_TNC_ENDPOINTS") {
        let parsed: Vec<String> = raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    DEFAULT_TNC_ENDPOINTS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

pub fn get_tiktok_user_agent(custom_ua: Option<&str>) -> String {
    if let Some(ua) = custom_ua {
        let trimmed = ua.trim();
        if !trimmed.is_empty() && !trimmed.to_ascii_lowercase().starts_with("python-requests/") {
            return trimmed.to_string();
        }
    }
    std::env::var("TIKTOK_USER_AGENT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_TIKTOK_USER_AGENT.to_string())
}

pub fn live_studio_version_from_user_agent(ua: &str) -> String {
    if let Some(idx) = ua.find("TikTokLIVEStudio/") {
        let rest = &ua[idx + "TikTokLIVEStudio/".len()..];
        let ver: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if ver.contains('.') {
            return ver;
        }
    }
    "1.27.0".to_string()
}

pub fn build_common_headers(custom_ua: Option<&str>) -> HeaderMap {
    let mut map = HeaderMap::new();
    let ua = get_tiktok_user_agent(custom_ua);
    let pairs = [
        ("accept", "application/json, text/plain, */*"),
        ("accept-language", "en-US"),
        ("user-agent", ua.as_str()),
        ("sec-ch-ua", "\"Not.A/Brand\";v=\"99\", \"Chromium\";v=\"136\""),
        ("sec-ch-ua-mobile", "?0"),
        ("sec-ch-ua-platform", "\"Windows\""),
    ];
    for (k, v) in pairs {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            map.insert(name, val);
        }
    }
    map
}

pub fn attach_webcast_ntp_t0(headers: &mut HeaderMap) -> f64 {
    let t0_ms = perf_now_ms();
    if let Ok(val) = HeaderValue::from_str(&format!("{t0_ms:.3}")) {
        headers.insert(HeaderName::from_static("webcast-ntp-t0"), val);
    }
    t0_ms
}

pub fn update_ntp_from_headers(t0_ms: f64, headers: &HeaderMap, request_url: &str) -> bool {
    let t2_ms = headers
        .get("webcast-ntp-t2")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<f64>().ok());
    let t3_ms = headers
        .get("webcast-ntp-t3")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<f64>().ok());
    let (Some(t2_ms), Some(t3_ms)) = (t2_ms, t3_ms) else {
        return false;
    };

    let t4_ms = perf_now_ms();
    let half_rtt_ms = (t4_ms - t0_ms - (t3_ms - t2_ms)) / 2.0;
    let server_time_ms = t3_ms + half_rtt_ms;
    if server_time_ms <= 0.0 || !server_time_ms.is_finite() {
        return false;
    }

    let lock = NTP_SYNC_STATE.get_or_init(|| Mutex::new(NtpSyncState::default()));
    if let Ok(mut state) = lock.lock() {
        if !state.time_updated || (half_rtt_ms < state.half_rtt_ms && half_rtt_ms <= 500.0) {
            state.time_updated = true;
            state.half_rtt_ms = half_rtt_ms;
            state.server_time_ms = server_time_ms;
            state.perf_updated_ms = t4_ms;
            state.path = request_url.to_string();
            state.log_id = headers
                .get("x-tt-logid")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
        }
        return true;
    }
    false
}

pub fn get_synced_unix_seconds() -> i64 {
    let lock = NTP_SYNC_STATE.get_or_init(|| Mutex::new(NtpSyncState::default()));
    if let Ok(state) = lock.lock()
        && state.time_updated
    {
        let elapsed_ms = perf_now_ms() - state.perf_updated_ms;
        let now_ms = state.server_time_ms + elapsed_ms;
        if now_ms > 0.0 {
            return (now_ms / 1000.0) as i64;
        }
    }
    unix_now_f64() as i64
}

pub fn canonical_idc_segment(idc: &str) -> String {
    let value = idc.trim().to_ascii_lowercase();
    match value.as_str() {
        "" => String::new(),
        "alisg" => "c-alisg".to_string(),
        _ => value,
    }
}

pub fn canonicalize_tiktok_host(host: &str) -> String {
    let value = host.trim().to_ascii_lowercase();
    if value.is_empty() {
        return value;
    }
    if value.starts_with("webcast16-normal-alisg.") {
        return "webcast16-normal-c-alisg.tiktokv.com".to_string();
    }
    if value.starts_with("api16-normal-alisg.") {
        return "api16-normal-c-alisg.tiktokv.com".to_string();
    }
    if value.starts_with("webcast16-ws-alisg.") {
        return "webcast16-ws-c-alisg.tiktokv.com".to_string();
    }
    value
}

pub fn suffix_for_idc(idc_segment: &str, target_idc: &str, store_country: &str) -> &'static str {
    let segment = idc_segment.to_ascii_lowercase();
    let target = target_idc.to_ascii_lowercase();
    let country = store_country.to_ascii_lowercase();

    if segment == "c-alisg" {
        return "tiktokv.com";
    }
    if segment.starts_with("useast") {
        return "tiktokv.us";
    }
    if segment.starts_with("no") {
        return "tiktokv.eu";
    }
    if target.starts_with("eu") || EU_REGIONS.contains(&country.as_str()) {
        return "tiktokv.eu";
    }
    "tiktokv.com"
}

fn cookie_val<'a>(cookies: &'a HashMap<String, String>, name: &str) -> &'a str {
    cookies.get(name).map(String::as_str).unwrap_or("")
}

pub fn authenticated_webcast_host(cookies: &HashMap<String, String>) -> Option<String> {
    let idc = canonical_idc_segment(cookie_val(cookies, "store-idc"));
    if idc.is_empty() {
        return None;
    }
    let target_idc = cookie_val(cookies, "tt-target-idc");
    let store_country = cookie_val(cookies, "store-country-code");
    let suffix = suffix_for_idc(&idc, target_idc, store_country);
    Some(canonicalize_tiktok_host(&format!(
        "webcast16-normal-{idc}.{suffix}"
    )))
}

pub fn target_idc_webcast_host(cookies: &HashMap<String, String>) -> Option<String> {
    let target_idc = canonical_idc_segment(cookie_val(cookies, "tt-target-idc"));
    if target_idc.is_empty() || target_idc == "us-eastred" {
        return None;
    }
    let store_country = cookie_val(cookies, "store-country-code");
    let suffix = suffix_for_idc(&target_idc, &target_idc, store_country);
    Some(canonicalize_tiktok_host(&format!(
        "webcast16-normal-{target_idc}.{suffix}"
    )))
}

pub fn region_webcast_host(cookies: &HashMap<String, String>) -> Option<String> {
    let store_country = cookie_val(cookies, "store-country-code")
        .trim()
        .to_ascii_lowercase();
    let target_idc = cookie_val(cookies, "tt-target-idc")
        .trim()
        .to_ascii_lowercase();

    if target_idc.starts_with("eu") || EU_REGIONS.contains(&store_country.as_str()) {
        return Some("webcast16-normal-no1a.tiktokv.eu".to_string());
    }
    if store_country == "us" || target_idc.starts_with("useast") {
        return Some("webcast16-normal-useast5.tiktokv.us".to_string());
    }
    None
}

pub fn authenticated_api_host(cookies: &HashMap<String, String>) -> Option<String> {
    let idc = canonical_idc_segment(cookie_val(cookies, "store-idc"));
    if idc.is_empty() {
        return None;
    }
    let target_idc = cookie_val(cookies, "tt-target-idc");
    let store_country = cookie_val(cookies, "store-country-code");
    let suffix = suffix_for_idc(&idc, target_idc, store_country);
    Some(canonicalize_tiktok_host(&format!(
        "api16-normal-{idc}.{suffix}"
    )))
}

pub fn target_idc_api_hosts(cookies: &HashMap<String, String>) -> Vec<String> {
    let target_idc = canonical_idc_segment(cookie_val(cookies, "tt-target-idc"));
    let store_country = cookie_val(cookies, "store-country-code")
        .trim()
        .to_ascii_lowercase();
    let mut hosts = Vec::new();
    if !target_idc.is_empty() && target_idc != "us-eastred" {
        let suffix = suffix_for_idc(&target_idc, &target_idc, &store_country);
        hosts.push(canonicalize_tiktok_host(&format!(
            "api16-normal-{target_idc}.{suffix}"
        )));
    }
    if store_country == "us" || target_idc.starts_with("useast") {
        hosts.push("api16-normal-useast8.tiktokv.us".to_string());
        hosts.push("api16-normal-useast5.tiktokv.us".to_string());
    }
    dedupe_hosts(hosts)
}

pub fn dedupe_hosts(hosts: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in hosts {
        let host = canonicalize_tiktok_host(&raw);
        if !host.is_empty() && seen.insert(host.clone()) {
            out.push(host);
        }
    }
    out
}

pub fn extract_strategy_maps(response_json: &serde_json::Value) -> Vec<HashMap<String, String>> {
    let Some(actions) = response_json
        .get("data")
        .and_then(|d| d.get("ttnet_dispatch_actions"))
        .and_then(|a| a.as_array())
    else {
        return Vec::new();
    };

    let mut sorted: Vec<&serde_json::Value> = actions.iter().collect();
    sorted.sort_by_key(|item| {
        item.get("act_priority")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
    });

    let mut maps = Vec::new();
    for action in sorted {
        let Some(strategy_info) = action
            .get("param")
            .and_then(|p| p.get("strategy_info"))
            .and_then(|s| s.as_object())
        else {
            continue;
        };
        let mut direct_map = HashMap::new();
        for (k, v) in strategy_info {
            if let Some(vs) = v.as_str() {
                direct_map.insert(canonicalize_tiktok_host(k), canonicalize_tiktok_host(vs));
            }
        }
        if !direct_map.is_empty() {
            maps.push(direct_map);
        }
    }
    maps
}

async fn fetch_strategy_maps(
    client: &reqwest::Client,
    cookies: &HashMap<String, String>,
    custom_ua: Option<&str>,
    timeout_secs: u64,
) -> Vec<HashMap<String, String>> {
    let headers = build_common_headers(custom_ua);
    let ua = get_tiktok_user_agent(custom_ua);
    let version = live_studio_version_from_user_agent(&ua);

    let mut params = vec![
        ("aid", "8311".to_string()),
        ("ttwebview_version", "1130022001".to_string()),
        ("device_platform", "win".to_string()),
        ("tnc_src", "6".to_string()),
        ("version_code", version),
    ];
    let device_id = cookies
        .get("device_id")
        .or_else(|| cookies.get("ttwid"))
        .cloned()
        .unwrap_or_default();
    if !device_id.is_empty() {
        params.push(("device_id", device_id));
    }
    let region = cookie_val(cookies, "store-country-code").to_ascii_lowercase();
    if !region.is_empty() {
        params.push(("region", region));
    }

    for endpoint in tnc_discovery_endpoints() {
        let resp = client
            .get(&endpoint)
            .query(&params)
            .headers(headers.clone())
            .timeout(std::time::Duration::from_secs(timeout_secs))
            .send()
            .await;
        if let Ok(r) = resp
            && r.status().is_success()
            && let Ok(val) = r.json::<serde_json::Value>().await
        {
            let maps = extract_strategy_maps(&val);
            if !maps.is_empty() {
                return maps;
            }
        }
    }
    Vec::new()
}

async fn get_strategy_maps(
    client: &reqwest::Client,
    cookies: &HashMap<String, String>,
    custom_ua: Option<&str>,
    timeout_secs: u64,
) -> Vec<HashMap<String, String>> {
    let now = unix_now_f64();
    let cache = DISPATCH_CACHE.get_or_init(|| Mutex::new(DispatchCache::default()));
    if let Ok(guard) = cache.lock()
        && !guard.strategy_maps.is_empty()
        && (now - guard.fetched_at) < CACHE_TTL_SECONDS
    {
        return guard.strategy_maps.clone();
    }

    let fresh = fetch_strategy_maps(client, cookies, custom_ua, timeout_secs).await;
    if !fresh.is_empty() {
        if let Ok(mut guard) = cache.lock() {
            guard.strategy_maps = fresh.clone();
            guard.fetched_at = now;
        }
        return fresh;
    }

    cache
        .lock()
        .map(|g| g.strategy_maps.clone())
        .unwrap_or_default()
}

pub async fn resolve_host(
    seed_host: &str,
    client: &reqwest::Client,
    cookies: &HashMap<String, String>,
    custom_ua: Option<&str>,
    timeout_secs: u64,
) -> String {
    let seed = canonicalize_tiktok_host(seed_host);
    if matches!(
        seed.as_str(),
        "webcast-normal.tiktokv.com" | "webcast.tiktokv.com"
    ) && let Some(auth) = authenticated_webcast_host(cookies)
    {
        return auth;
    }
    if matches!(
        seed.as_str(),
        "api.tiktokv.com" | "api16-normal.tiktokv.com"
    ) && let Some(auth) = authenticated_api_host(cookies)
    {
        return auth;
    }

    let strategy_maps = get_strategy_maps(client, cookies, custom_ua, timeout_secs).await;
    let mut current = seed;
    for _ in 0..8 {
        let mut next_host: Option<String> = None;
        for sm in &strategy_maps {
            if let Some(cand) = sm.get(&current) {
                next_host = Some(canonicalize_tiktok_host(cand));
                break;
            }
        }
        match next_host {
            Some(nh) if nh != current => current = nh,
            _ => break,
        }
    }
    canonicalize_tiktok_host(&current)
}

pub async fn build_endpoint(
    seed_host: &str,
    path: &str,
    client: &reqwest::Client,
    cookies: &HashMap<String, String>,
    custom_ua: Option<&str>,
    timeout_secs: u64,
) -> String {
    let host = resolve_host(seed_host, client, cookies, custom_ua, timeout_secs).await;
    let normalized = format!("/{}", path.trim_start_matches('/'));
    format!("https://{host}{normalized}")
}

pub async fn resolve_webcast_base_url(
    client: &reqwest::Client,
    cookies: &HashMap<String, String>,
    custom_ua: Option<&str>,
) -> String {
    let host = resolve_host(
        "webcast-normal.tiktokv.com",
        client,
        cookies,
        custom_ua,
        12,
    )
    .await;
    format!("https://{host}/")
}

pub async fn resolve_api_host_candidates(
    client: &reqwest::Client,
    cookies: &HashMap<String, String>,
    custom_ua: Option<&str>,
) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(h) = authenticated_api_host(cookies) {
        candidates.push(h);
    }
    candidates.extend(target_idc_api_hosts(cookies));

    let seeds = [
        "api.tiktokv.com",
        "api16-normal-c-alisg.tiktokv.com",
        "api16-normal-no1a.tiktokv.eu",
        "api16-normal-useast8.tiktokv.us",
        "api16-normal-useast5.tiktokv.us",
    ];
    for seed in seeds {
        candidates.push(resolve_host(seed, client, cookies, custom_ua, 12).await);
    }
    dedupe_hosts(candidates)
}

pub async fn resolve_webcast_host_candidates(
    client: &reqwest::Client,
    cookies: &HashMap<String, String>,
    custom_ua: Option<&str>,
) -> Vec<String> {
    let target = target_idc_webcast_host(cookies);
    let auth = authenticated_webcast_host(cookies);
    if target.is_some() || auth.is_some() {
        let mut list = Vec::new();
        if let Some(t) = target {
            list.push(t);
        }
        if let Some(a) = auth {
            list.push(a);
        }
        if let Some(r) = region_webcast_host(cookies) {
            list.push(r);
        }
        return dedupe_hosts(list);
    }

    let mut candidates = Vec::new();
    for seed in [
        "webcast-normal.tiktokv.com",
        "webcast.tiktokv.com",
        "webcast16-normal.tiktokv.com",
    ] {
        candidates.push(resolve_host(seed, client, cookies, custom_ua, 12).await);
    }
    if let Some(r) = region_webcast_host(cookies) {
        candidates.push(r);
    }
    dedupe_hosts(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canonicalization_and_idc_routing() {
        assert_eq!(canonical_idc_segment("alisg"), "c-alisg");
        assert_eq!(
            canonicalize_tiktok_host("webcast16-normal-alisg.tiktokv.com"),
            "webcast16-normal-c-alisg.tiktokv.com"
        );
        assert_eq!(suffix_for_idc("useast5", "", "us"), "tiktokv.us");
        assert_eq!(suffix_for_idc("no1a", "", "fr"), "tiktokv.eu");
        assert_eq!(suffix_for_idc("c-alisg", "", "sg"), "tiktokv.com");

        let mut ck = HashMap::new();
        ck.insert("tt-target-idc".to_string(), "useast5".to_string());
        ck.insert("store-idc".to_string(), "alisg".to_string());
        ck.insert("store-country-code".to_string(), "us".to_string());
        assert_eq!(
            target_idc_webcast_host(&ck).as_deref(),
            Some("webcast16-normal-useast5.tiktokv.us")
        );
        assert_eq!(
            authenticated_webcast_host(&ck).as_deref(),
            Some("webcast16-normal-c-alisg.tiktokv.com")
        );
    }

    #[test]
    fn test_extract_strategy_maps_sorted_by_priority() {
        let json = serde_json::json!({
            "data": {
                "ttnet_dispatch_actions": [
                    {
                        "act_priority": 20,
                        "param": { "strategy_info": { "webcast.tiktokv.com": "webcast16-normal-alisg.tiktokv.com" } }
                    },
                    {
                        "act_priority": 10,
                        "param": { "strategy_info": { "api.tiktokv.com": "api16-normal-alisg.tiktokv.com" } }
                    }
                ]
            }
        });
        let maps = extract_strategy_maps(&json);
        assert_eq!(maps.len(), 2);
        assert_eq!(
            maps[0].get("api.tiktokv.com").map(String::as_str),
            Some("api16-normal-c-alisg.tiktokv.com")
        );
        assert_eq!(
            maps[1].get("webcast.tiktokv.com").map(String::as_str),
            Some("webcast16-normal-c-alisg.tiktokv.com")
        );
    }
}
