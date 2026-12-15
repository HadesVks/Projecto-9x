//! Native Rust TikTok Studio uploader & post auditor via direct stealth CDP.
//!
//! Migrated 1:1 from `tiktok/tiktok_uploader.py`:
//! - Multi-format cookie loader (JSON array/wrapper/dict, Netscape TSV, `Cookie:` header)
//! - Session verification (`check_upload_session`)
//! - Video upload with caption/hashtag sanitization, visibility, interactions, playlist,
//!   optional schedule, dry-run, and publish confirmation (`upload_video_to_tiktok`)
//! - Studio post metrics & FYP eligibility audit via CDP Network interception (`inspect_studio_posts`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use clap::Parser;
use p9x_core::{P9xError, P9xResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cdp::{CdpBrowserOptions, CdpCookieParam, CdpTab, StealthBrowser, normalize_same_site};

pub const STUDIO_UPLOAD_URLS: &[&str] = &[
    "https://www.tiktok.com/tiktokstudio/upload?from=creator_center",
    "https://www.tiktok.com/creator-center/upload",
];
pub const STUDIO_CONTENT_URL: &str = "https://www.tiktok.com/tiktokstudio/content";

pub const AUTH_COOKIE_NAMES: &[&str] = &[
    "sessionid",
    "sessionid_ss",
    "sid_tt",
    "sid_guard",
    "uid_tt",
    "uid_tt_ss",
];

fn captcha_text_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(verify to continue|drag the slider|select 2 objects|fit the puzzle|verifica para continuar|arrastra el control|selecciona 2 objetos|security verification|verificación de seguridad)",
        )
        .expect("valid captcha regex")
    })
}

fn post_success_text_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(your video (has been|is being) uploaded|video uploaded|manage your posts|upload another video|tu video (se ha|está) (subido|publicado)|administrar tus publicaciones|subir otro video|se publicó tu video|video published|successfully posted)",
        )
        .expect("valid post success regex")
    })
}

/// Returns `true` if page text indicates a TikTok CAPTCHA/verification gate.
pub fn is_captcha_text(text: &str) -> bool {
    captcha_text_re().is_match(text)
}

/// Returns `true` if page text indicates successful TikTok Studio publication.
pub fn is_post_success_text(text: &str) -> bool {
    post_success_text_re().is_match(text)
}

/// TikTok video visibility setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TikTokVisibility {
    #[default]
    Public,
    Friends,
    Private,
}

impl TikTokVisibility {
    pub fn parse(raw: &str) -> P9xResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "public" | "everyone" | "todo el mundo" => Ok(Self::Public),
            "friends" | "amigos" => Ok(Self::Friends),
            "private" | "only_you" | "only you" | "solo yo" => Ok(Self::Private),
            other => Err(P9xError::BadRequest(format!(
                "Invalid TikTok visibility '{other}' (expected public, friends, or private)"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Friends => "friends",
            Self::Private => "private",
        }
    }

    pub fn studio_labels(&self) -> &'static [&'static str] {
        match self {
            Self::Public => &["Everyone", "Todo el mundo", "Todos", "Public", "Público"],
            Self::Friends => &["Friends", "Amigos"],
            Self::Private => &["Only you", "Solo yo", "Private", "Privado"],
        }
    }
}

/// Extract normalized lowercase `store-country-code` cookie value if present.
pub fn cookie_country_code(cookies: &[CdpCookieParam]) -> Option<String> {
    cookies.iter().find_map(|ck| {
        if ck.name.eq_ignore_ascii_case("store-country-code") {
            let v = ck.value.trim().to_ascii_lowercase();
            if !v.is_empty() {
                return Some(v);
            }
        }
        None
    })
}

/// Map a 2-letter country code to a coherent `(timezone_id, locale)` pair.
pub fn tz_locale_for_country(country: &str) -> (&'static str, &'static str) {
    match country.trim().to_ascii_lowercase().as_str() {
        "us" => ("America/Los_Angeles", "en-US"),
        "gb" | "uk" => ("Europe/London", "en-GB"),
        "fr" => ("Europe/Paris", "fr-FR"),
        "de" => ("Europe/Berlin", "de-DE"),
        "nl" => ("Europe/Amsterdam", "nl-NL"),
        "es" => ("Europe/Madrid", "es-ES"),
        "do" => ("America/Santo_Domingo", "es-DO"),
        "mx" => ("America/Mexico_City", "es-MX"),
        "co" => ("America/Bogota", "es-CO"),
        "ar" => ("America/Argentina/Buenos_Aires", "es-AR"),
        _ => ("America/Los_Angeles", "en-US"),
    }
}

/// Resolve browser `(timezone_id, locale)` from `store-country-code` cookie or `P9X_DIRECT_MODE=1`.
pub fn browser_tz_locale_for_cookies(cookies: &[CdpCookieParam]) -> (&'static str, &'static str) {
    if std::env::var("P9X_DIRECT_MODE").ok().as_deref() == Some("1") {
        return ("America/Santo_Domingo", "es-DO");
    }
    if let Some(code) = cookie_country_code(cookies) {
        return tz_locale_for_country(&code);
    }
    ("America/Los_Angeles", "en-US")
}

/// Detect the active VPN exit country code (2-letter lowercase) from env or ProtonVPN active profile.
pub fn detect_vpn_country_hint() -> String {
    if let Ok(env_cc) = std::env::var("P9X_VPN_COUNTRY") {
        let trimmed = env_cc.trim().to_ascii_lowercase();
        if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
            return trimmed;
        }
    }
    if let Ok(raw) = std::fs::read_to_string("/etc/openvpn/proton-p9x/active_profile.txt") {
        let prefix = raw
            .trim()
            .split(['-', '_', '.'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if prefix.len() == 2 && prefix.bytes().all(|b| b.is_ascii_alphabetic()) {
            return prefix;
        }
    }
    "us".to_string()
}

/// Resolve `(timezone_id, locale, optional_geo_warning)` coherent with the actual egress route.
/// When `require_vpn` is true and the cookie's country differs from the VPN exit country,
/// aligns TZ/locale to the VPN exit region and returns a diagnostic warning.
pub fn browser_tz_locale_for_route(
    cookies: &[CdpCookieParam],
    require_vpn: bool,
    vpn_country_hint: Option<&str>,
) -> (&'static str, &'static str, Option<String>) {
    let cookie_cc = cookie_country_code(cookies);
    if require_vpn {
        let vpn_cc = vpn_country_hint
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(detect_vpn_country_hint);
        let (tz, locale) = tz_locale_for_country(&vpn_cc);
        let warning = cookie_cc
            .as_deref()
            .filter(|cc| *cc != vpn_cc.as_str())
            .map(|cc| format!("geo_mismatch:cookie={cc}:vpn={vpn_cc}:aligned={tz}/{locale}"));
        return (tz, locale, warning);
    }
    let (tz, locale) = browser_tz_locale_for_cookies(cookies);
    let warning = cookie_cc
        .as_deref()
        .filter(|cc| !matches!(*cc, "do" | "us"))
        .map(|cc| format!("geo_mismatch:cookie={cc}:route=direct"));
    (tz, locale, warning)
}

/// Normalize caption for TikTok Studio: strips YouTube tags (`#youtubeshorts`, `#shorts`),
/// strips self-mentions `@handle`, collapses redundant spaces, and caps at 2150 chars.
pub fn sanitize_caption_for_tiktok(caption: &str, handle: &str) -> String {
    let mut text = caption.replace("\r\n", "\n").replace('\r', "\n");
    let text_trimmed = text.trim();
    if text_trimmed.is_empty() {
        return String::new();
    }
    text = text_trimmed.to_string();

    let clean_h = handle.trim().trim_start_matches('@');
    if !clean_h.is_empty() {
        let pattern = format!(r"(?i)(^|[^\w])@{}\b", regex::escape(clean_h));
        if let Ok(re) = Regex::new(&pattern) {
            text = re.replace_all(&text, "$1").into_owned();
        }
    }

    static YT_TAG_RE: OnceLock<Regex> = OnceLock::new();
    let yt_re = YT_TAG_RE
        .get_or_init(|| Regex::new(r"(?i)(^|[^\w])#(?:youtubeshorts|shorts)\b").unwrap());
    text = yt_re.replace_all(&text, "$1").into_owned();

    static MULTI_WS_RE: OnceLock<Regex> = OnceLock::new();
    let ws_re = MULTI_WS_RE.get_or_init(|| Regex::new(r"[ \t]{2,}").unwrap());

    let cleaned = text
        .split('\n')
        .map(|ln| ws_re.replace_all(ln, " ").trim().to_string())
        .filter(|ln| !ln.is_empty())
        .collect::<Vec<_>>()
        .join("\n");

    cleaned.chars().take(2150).collect()
}

/// Result of loading TikTok cookies from disk or string.
#[derive(Debug, Clone)]
pub struct TikTokCookieLoadResult {
    pub cookies: Vec<CdpCookieParam>,
    pub has_auth: bool,
}

/// Load and normalize TikTok cookies from a file (JSON array, `{cookies:[]}`, `{data:[]}`,
/// single object, flat map, Netscape TSV, or `Cookie:` header).
pub fn load_tiktok_cookies(cookies_path: &Path) -> P9xResult<TikTokCookieLoadResult> {
    if !cookies_path.exists() {
        return Err(P9xError::NotFound(format!(
            "Archivo de cookies no encontrado: {}",
            cookies_path.display()
        )));
    }
    let raw = std::fs::read_to_string(cookies_path)?;
    parse_tiktok_cookies_str(&raw)
}

/// Parse and normalize TikTok cookies from raw text.
pub fn parse_tiktok_cookies_str(raw: &str) -> P9xResult<TikTokCookieLoadResult> {
    let raw_text = raw.trim_start_matches('\u{feff}').trim();
    if raw_text.is_empty() {
        return Err(P9xError::BadRequest(
            "El archivo de cookies está vacío.".to_string(),
        ));
    }

    let mut raw_items: Vec<serde_json::Map<String, Value>> = Vec::new();
    if raw_text.starts_with('[') || raw_text.starts_with('{') {
        let parsed: Value = serde_json::from_str(raw_text)
            .map_err(|e| P9xError::BadRequest(format!("JSON de cookies inválido: {e}")))?;
        match parsed {
            Value::Array(arr) => {
                for item in arr {
                    if let Value::Object(map) = item {
                        raw_items.push(map);
                    }
                }
            }
            Value::Object(obj) => {
                if let Some(Value::Array(arr)) = obj.get("cookies") {
                    for item in arr {
                        if let Value::Object(map) = item {
                            raw_items.push(map.clone());
                        }
                    }
                } else if let Some(Value::Array(arr)) = obj.get("data") {
                    for item in arr {
                        if let Value::Object(map) = item {
                            raw_items.push(map.clone());
                        }
                    }
                } else if obj.contains_key("name") && obj.contains_key("value") {
                    raw_items.push(obj);
                } else {
                    for (k, v) in obj {
                        let val_str = match v {
                            Value::String(s) => Some(s),
                            Value::Number(n) => Some(n.to_string()),
                            _ => None,
                        };
                        if !k.trim().is_empty()
                            && let Some(vs) = val_str
                        {
                            let mut m = serde_json::Map::new();
                            m.insert("name".into(), Value::String(k.trim().to_string()));
                            m.insert("value".into(), Value::String(vs.trim().to_string()));
                            raw_items.push(m);
                        }
                    }
                }
            }
            _ => {}
        }
    } else {
        for raw_line in raw_text.lines() {
            let mut line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if line.len() >= 10 && line[..10].eq_ignore_ascii_case("#httponly_") {
                line = &line[10..];
            } else if line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 7 {
                let mut m = serde_json::Map::new();
                m.insert("domain".into(), Value::String(cols[0].trim().to_string()));
                m.insert(
                    "path".into(),
                    Value::String(if cols[2].trim().is_empty() {
                        "/".to_string()
                    } else {
                        cols[2].trim().to_string()
                    }),
                );
                m.insert(
                    "secure".into(),
                    Value::Bool(cols[3].trim().eq_ignore_ascii_case("true")),
                );
                m.insert("expires".into(), Value::String(cols[4].trim().to_string()));
                m.insert("name".into(), Value::String(cols[5].trim().to_string()));
                m.insert(
                    "value".into(),
                    Value::String(cols[6..].join("\t").trim().to_string()),
                );
                raw_items.push(m);
                continue;
            }
            if line.contains('=') {
                let cleaned = if line.len() >= 7 && line[..7].eq_ignore_ascii_case("cookie:") {
                    line[7..].trim()
                } else {
                    line
                };
                for part in cleaned.split(';') {
                    let seg = part.trim();
                    if let Some((k, v)) = seg.split_once('=') {
                        let k = k.trim();
                        let v = v.trim();
                        let kl = k.to_ascii_lowercase();
                        if !k.is_empty()
                            && !matches!(
                                kl.as_str(),
                                "path"
                                    | "domain"
                                    | "expires"
                                    | "max-age"
                                    | "secure"
                                    | "httponly"
                                    | "samesite"
                            )
                        {
                            let mut m = serde_json::Map::new();
                            m.insert("name".into(), Value::String(k.to_string()));
                            m.insert("value".into(), Value::String(v.to_string()));
                            raw_items.push(m);
                        }
                    }
                }
            }
        }
    }

    if raw_items.is_empty() {
        return Err(P9xError::BadRequest(
            "No se encontraron cookies válidas en el archivo.".to_string(),
        ));
    }

    let mut by_key: HashMap<(String, String, String), CdpCookieParam> = HashMap::new();
    let mut has_auth = false;

    let mut put_cookie = |name: String,
                          value: String,
                          domain: String,
                          path_val: String,
                          http_only: bool,
                          mut secure: bool,
                          same_site: Option<String>,
                          expires: Option<f64>| {
        if AUTH_COOKIE_NAMES.contains(&name.as_str()) && !value.is_empty() {
            has_auth = true;
        }
        if same_site.as_deref() == Some("None") {
            secure = true;
        }
        let path_norm = if path_val.is_empty() {
            "/".to_string()
        } else {
            path_val
        };
        let key = (name.clone(), domain.clone(), path_norm.clone());
        let should_insert = !by_key.contains_key(&key) || !value.is_empty();
        if should_insert {
            by_key.insert(
                key,
                CdpCookieParam {
                    name,
                    value,
                    domain,
                    path: path_norm,
                    secure,
                    http_only,
                    same_site,
                    expires,
                },
            );
        }
    };

    for item in raw_items {
        let name = get_str_any(&item, &["name", "key", "Name"])
            .unwrap_or_default()
            .trim()
            .to_string();
        let val_opt = item
            .get("value")
            .or_else(|| item.get("val"))
            .or_else(|| item.get("Value"));
        let Some(val_v) = val_opt else { continue };
        if name.is_empty() || val_v.is_null() {
            continue;
        }
        let val_str = match val_v {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => continue,
        };
        let raw_domain = get_str_any(&item, &["domain", "Domain"])
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let path_val = get_str_any(&item, &["path", "Path"])
            .unwrap_or_else(|| "/".to_string())
            .trim()
            .to_string();
        let http_only = get_bool_any(&item, &["httpOnly", "http_only"], false);
        let secure = get_bool_any(&item, &["secure", "Secure"], false);
        let same_site = get_str_any(&item, &["sameSite", "same_site"])
            .and_then(|s| normalize_same_site(&s).map(str::to_string));
        let expires = get_f64_any(&item, &["expires", "expirationDate", "expiry"])
            .filter(|e| *e > 0.0);

        if !raw_domain.is_empty() && raw_domain.contains("tiktok.com") {
            let norm_dom = if raw_domain.starts_with('.') || raw_domain.starts_with("www.") {
                raw_domain
            } else {
                format!(".{raw_domain}")
            };
            put_cookie(
                name, val_str, norm_dom, path_val, http_only, secure, same_site, expires,
            );
        } else {
            put_cookie(
                name.clone(),
                val_str.clone(),
                ".tiktok.com".to_string(),
                path_val.clone(),
                http_only,
                secure,
                same_site.clone(),
                expires,
            );
            if !raw_domain.is_empty() && raw_domain.contains("tiktokv.") {
                let norm_dom = if raw_domain.starts_with('.') {
                    raw_domain
                } else {
                    format!(".{raw_domain}")
                };
                put_cookie(
                    name, val_str, norm_dom, path_val, http_only, secure, same_site, expires,
                );
            }
        }
    }

    Ok(TikTokCookieLoadResult {
        cookies: by_key.into_values().collect(),
        has_auth,
    })
}

fn get_str_any(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(v) = map.get(*k) {
            match v {
                Value::String(s) => return Some(s.clone()),
                Value::Number(n) => return Some(n.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn get_bool_any(map: &serde_json::Map<String, Value>, keys: &[&str], default: bool) -> bool {
    for k in keys {
        if let Some(v) = map.get(*k) {
            match v {
                Value::Bool(b) => return *b,
                Value::String(s) => return s.eq_ignore_ascii_case("true") || s == "1",
                Value::Number(n) => return n.as_i64().unwrap_or(0) != 0,
                _ => {}
            }
        }
    }
    default
}

fn get_f64_any(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(v) = map.get(*k) {
            match v {
                Value::Number(n) => return n.as_f64(),
                Value::String(s) => {
                    if let Ok(f) = s.trim().parse::<f64>() {
                        return Some(f);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Options for uploading a video to TikTok Studio.
#[derive(Debug, Clone)]
pub struct TikTokUploadOptions {
    pub video_path: PathBuf,
    pub cookies_path: PathBuf,
    pub caption: String,
    pub visibility: TikTokVisibility,
    pub allow_comments: bool,
    pub allow_duet: bool,
    pub allow_stitch: bool,
    pub playlist: String,
    /// Optional Unix timestamp (seconds) to schedule publication (must be 15m..10d in the future).
    pub schedule_time: Option<i64>,
    pub dry_run: bool,
    pub handle: String,
    pub logs_dir: Option<PathBuf>,
}

impl TikTokUploadOptions {
    /// Validate uploader options prior to launching Chromium.
    pub fn validate(&self) -> P9xResult<()> {
        if self.video_path.as_os_str().is_empty() {
            return Err(P9xError::BadRequest("video_path is required".into()));
        }
        if self.cookies_path.as_os_str().is_empty() {
            return Err(P9xError::BadRequest("cookies_path is required".into()));
        }
        if let Some(ts) = self.schedule_time {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let delta = ts - now;
            if !(900..=864_000).contains(&delta) {
                return Err(P9xError::BadRequest(
                    "schedule_time must be between 15 minutes and 10 days in the future".into(),
                ));
            }
        }
        Ok(())
    }
}

/// CLI arguments matching `tiktok/tiktok_uploader.py`.
#[derive(Debug, Clone, Parser)]
#[command(name = "tiktok-uploader", about = "TikTok Studio Uploader (Direct CDP Stealth)")]
pub struct TikTokUploaderCliArgs {
    #[arg(long)]
    pub check: bool,
    #[arg(long)]
    pub inspect: bool,
    #[arg(long)]
    pub upload: bool,
    #[arg(long)]
    pub cookies: PathBuf,
    #[arg(long, default_value = "")]
    pub handle: String,
    #[arg(long, default_value = "")]
    pub video: String,
    #[arg(long, default_value = "")]
    pub caption: String,
    #[arg(long, default_value = "public")]
    pub visibility: String,
    #[arg(long, default_value = "")]
    pub playlist: String,
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TikTokCheckResult {
    pub ok: bool,
    pub authenticated: bool,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub screenshot: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TikTokUploadResult {
    pub ok: bool,
    #[serde(default)]
    pub posted: bool,
    #[serde(default)]
    pub dry_run: bool,
    pub code: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub playlist: String,
    #[serde(default)]
    pub playlist_status: String,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub screenshot: String,
    #[serde(default)]
    pub elapsed_sec: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TikTokStudioPost {
    pub item_id: String,
    pub desc: String,
    pub play_count: i64,
    pub like_count: i64,
    pub comment_count: i64,
    pub share_count: i64,
    pub create_time: i64,
    pub duration_sec: f64,
    pub fyp_eligible: bool,
    pub fyp_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TikTokInspectResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub checked_at: String,
    #[serde(default)]
    pub total_inspected: usize,
    #[serde(default)]
    pub total_posts: usize,
    #[serde(default)]
    pub avg_views: i64,
    #[serde(default)]
    pub zero_view_streak: usize,
    #[serde(default)]
    pub fyp_checked: usize,
    #[serde(default)]
    pub fyp_blocked_count: usize,
    #[serde(default)]
    pub posts: Vec<TikTokStudioPost>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

async fn safe_screenshot(tab: &CdpTab, logs_dir: &Path, tag: &str) -> String {
    let clean: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let out = logs_dir.join(format!("upload_{clean}.png"));
    match tab.save_screenshot(&out, false).await {
        Ok(p) => p.display().to_string(),
        Err(_) => String::new(),
    }
}

async fn detect_captcha(tab: &CdpTab) -> bool {
    let found = tab
        .evaluate_bool(
            r#"(() => {
                const sels = [
                    'iframe[src*="captcha"]',
                    '[id*="captcha-verify"]',
                    '.captcha_verify_container',
                    '.secsdk-captcha-wrapper',
                    '[data-e2e="captcha-verify-container"]'
                ];
                for (const s of sels) {
                    const el = document.querySelector(s);
                    if (el && el.offsetParent !== null) return true;
                }
                return false;
            })()"#,
        )
        .await;
    if found {
        return true;
    }
    let body = tab
        .evaluate_string("document.body ? document.body.innerText.slice(0, 3000) : ''")
        .await;
    !body.is_empty() && is_captcha_text(&body)
}

async fn is_login_page(tab: &CdpTab) -> bool {
    let url = tab.current_url().await.to_ascii_lowercase();
    if url.contains("/login") || url.contains("passport.tiktok") {
        return true;
    }
    tab.evaluate_bool(
        r#"(() => {
            for (const h of document.querySelectorAll('h1, h2')) {
                const t = (h.textContent || '').toLowerCase();
                if (t.includes('log in to tiktok') || t.includes('inicia sesión en tiktok')) return true;
            }
            return false;
        })()"#,
    )
    .await
}

async fn dismiss_benign_modals(tab: &CdpTab) {
    let _ = tab
        .evaluate(
            r#"(() => {
                const isVis = (el) => {
                    if (!el) return false;
                    const r = el.getBoundingClientRect();
                    if (r.width < 2 || r.height < 2) return false;
                    const st = getComputedStyle(el);
                    return st.display !== 'none' && st.visibility !== 'hidden' && Number(st.opacity) > 0.05;
                };
                const joy = document.querySelector('#react-joyride-portal');
                if (joy) {
                    const jBtn = joy.querySelector('button[data-action="skip"], button[data-action="close"], button');
                    if (isVis(jBtn)) jBtn.click();
                }
                for (const dlg of document.querySelectorAll('div[role="dialog"], [class*="modal"], [class*="Modal"]')) {
                    if (!isVis(dlg)) continue;
                    const txt = (dlg.innerText || '').toLowerCase();
                    if (txt.includes('revisiones automáticas') || txt.includes('automatic content checks')) {
                        const btns = Array.from(dlg.querySelectorAll('button'));
                        const act = btns.find((b) => /^(activar|turn on|enable)$/i.test((b.innerText || '').trim()));
                        if (act && isVis(act)) { act.click(); break; }
                        const closeX = btns.find((b) => /close|cerrar/i.test(b.getAttribute('aria-label') || ''));
                        if (closeX && isVis(closeX)) { closeX.click(); break; }
                    }
                }
                const okTexts = new Set([
                    'got it', 'entendido', 'not now', 'ahora no',
                    'accept all', 'aceptar todas', 'allow all',
                    'skip', 'omitir', 'turn off'
                ]);
                const containers = document.querySelectorAll(
                    'div[role="dialog"], [role="tooltip"], [class*="cookie"], [class*="popover"], [class*="Popover"], [class*="modal"], [class*="Modal"]'
                );
                for (const c of containers) {
                    if (!isVis(c)) continue;
                    for (const b of c.querySelectorAll('button')) {
                        const t = (b.innerText || '').trim().toLowerCase();
                        if (okTexts.has(t) && isVis(b)) {
                            b.click();
                            break;
                        }
                    }
                }
                return true;
            })()"#,
        )
        .await;
}

enum OpenStudioOutcome {
    Ready { url: String, file_node_id: i64 },
    Failed { code: &'static str, url: String, error: String },
}

async fn open_studio_upload(tab: &CdpTab) -> OpenStudioOutcome {
    let mut last_err = String::new();
    for url in STUDIO_UPLOAD_URLS {
        if let Err(e) = tab.navigate(url).await {
            last_err = e.to_string();
            continue;
        }
        let deadline = Instant::now() + Duration::from_secs(26);
        while Instant::now() < deadline {
            if is_login_page(tab).await {
                return OpenStudioOutcome::Failed {
                    code: "auth_expired",
                    url: tab.current_url().await,
                    error: "Sesión expirada en TikTok Studio.".to_string(),
                };
            }
            if detect_captcha(tab).await {
                return OpenStudioOutcome::Failed {
                    code: "captcha_required",
                    url: tab.current_url().await,
                    error: "TikTok solicitó verificación/CAPTCHA al abrir Studio.".to_string(),
                };
            }
            dismiss_benign_modals(tab).await;
            if let Ok(Some(nid)) = tab.find_file_input_node_id().await {
                return OpenStudioOutcome::Ready {
                    url: tab.current_url().await,
                    file_node_id: nid,
                };
            }
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
    }
    OpenStudioOutcome::Failed {
        code: "studio_load_failed",
        url: tab.current_url().await,
        error: if last_err.is_empty() {
            "No apareció el cargador de video en TikTok Studio.".to_string()
        } else {
            last_err
        },
    }
}

async fn set_caption_text(tab: &CdpTab, caption: &str, handle: &str) -> bool {
    let text = sanitize_caption_for_tiktok(caption, handle);
    if text.is_empty() {
        return true;
    }
    let focused = tab
        .evaluate_bool(
            r#"(() => {
                const sels = [
                    'div.public-DraftEditor-content[contenteditable="true"]',
                    '[data-e2e="caption_editor"] [contenteditable="true"]',
                    'div[contenteditable="true"][role="textbox"]',
                    'div[contenteditable="true"]'
                ];
                for (const s of sels) {
                    const el = document.querySelector(s);
                    if (el && el.offsetParent !== null) {
                        el.scrollIntoView({ block: 'center' });
                        el.click();
                        el.focus();
                        return true;
                    }
                }
                return false;
            })()"#,
        )
        .await;
    if !focused {
        return false;
    }

    tokio::time::sleep(Duration::from_millis(250)).await;
    let _ = tab
        .evaluate("document.execCommand('selectAll', false, null); document.execCommand('delete', false, null);")
        .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    if tab.insert_text(&text).await.is_err() {
        return false;
    }
    tokio::time::sleep(Duration::from_millis(350)).await;
    let _ = tab.press_key("Escape", "Escape", Some(27)).await;
    true
}

async fn apply_visibility(tab: &CdpTab, visibility: TikTokVisibility) {
    let labels_json = serde_json::to_string(visibility.studio_labels()).unwrap_or_else(|_| "[]".into());
    let script = format!(
        r#"(() => {{
            const labels = {labels_json};
            const low = labels.map((l) => l.toLowerCase());
            const sel = document.querySelector('[data-e2e="video_visibility"] button, [data-e2e="video_visibility"] [role="combobox"], select[aria-label*="who can watch" i]');
            if (sel && sel.tagName === 'SELECT') {{
                for (const o of sel.options) {{
                    if (low.some((l) => (o.textContent || '').toLowerCase().includes(l))) {{
                        sel.value = o.value;
                        sel.dispatchEvent(new Event('change', {{ bubbles: true }}));
                        return true;
                    }}
                }}
            }}
            return false;
        }})()"#
    );
    let _ = tab.evaluate(&script).await;
}

async fn apply_interactions(tab: &CdpTab, allow_comments: bool, allow_duet: bool, allow_stitch: bool) {
    let script = format!(
        r#"(() => {{
            const want = [
                [['comment', 'comentarios'], {allow_comments}],
                [['duet', 'dúo', 'duo'], {allow_duet}],
                [['stitch', 'pegar'], {allow_stitch}]
            ];
            for (const inp of document.querySelectorAll('input[type="checkbox"]')) {{
                const lbl = ((inp.closest('label')?.innerText || '') + ' ' + (inp.getAttribute('aria-label') || '')).toLowerCase();
                for (const [keys, targetVal] of want) {{
                    if (keys.some((k) => lbl.includes(k))) {{
                        if (Boolean(inp.checked) !== targetVal) inp.click();
                    }}
                }}
            }}
            return true;
        }})()"#
    );
    let _ = tab.evaluate(&script).await;
}

async fn apply_playlist(tab: &CdpTab, playlist_name: &str) -> &'static str {
    let target = playlist_name.trim();
    if target.is_empty() {
        return "skipped";
    }
    let target_low = target
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();

    let opened = tab
        .evaluate_bool(
            r#"(() => {
                const isVis = (el) => el && el.offsetParent !== null;
                const cands = document.querySelectorAll('[data-e2e*="playlist"], button, div[role="combobox"]');
                for (const el of cands) {
                    if (!isVis(el)) continue;
                    const t = (el.innerText || '').trim().toLowerCase();
                    if (t.length < 60 && (t.includes('add to playlist') || t.includes('select a playlist') || t.includes('agregar a lista de reproducción') || t.includes('añadir a lista de reproducción') || t.includes('seleccionar lista de reproducción'))) {
                        el.scrollIntoView({ block: 'center' });
                        el.click();
                        return true;
                    }
                }
                return false;
            })()"#,
        )
        .await;
    if !opened {
        return "not_available";
    }

    tokio::time::sleep(Duration::from_millis(500)).await;
    let target_json = serde_json::to_string(&target_low).unwrap_or_else(|_| "\"\"".into());
    let picked = tab
        .evaluate_bool(&format!(
            r#"(() => {{
                const target = {target_json};
                const opts = document.querySelectorAll('[role="option"], [role="menuitem"], [class*="playlist"] li, [class*="SelectOption"]');
                for (const o of opts) {{
                    if (!o || o.offsetParent === null) continue;
                    const t = (o.innerText || '').replace(/\s+/g, ' ').trim().toLowerCase();
                    if (t && (t === target || t.includes(target) || target.includes(t))) {{
                        o.click();
                        return true;
                    }}
                }}
                return false;
            }})()"#
        ))
        .await;
    if picked {
        tokio::time::sleep(Duration::from_millis(300)).await;
        return "selected";
    }
    let _ = tab.press_key("Escape", "Escape", Some(27)).await;
    "not_found"
}

async fn post_button_state(tab: &CdpTab) -> (bool, bool) {
    let val = tab
        .evaluate(
            r#"(() => {
                const findBtn = () => {
                    const direct = document.querySelector('button[data-e2e="post_video_button"]');
                    if (direct && direct.offsetParent !== null) return direct;
                    for (const b of document.querySelectorAll('button')) {
                        if (b.offsetParent === null) continue;
                        const t = (b.innerText || '').trim();
                        if (/^(post|publicar)$/i.test(t)) return b;
                    }
                    return null;
                };
                const btn = findBtn();
                if (!btn) return { found: false, ready: false };
                const disabled = btn.disabled
                    || btn.getAttribute('aria-disabled') === 'true'
                    || btn.getAttribute('data-disabled') === 'true'
                    || btn.getAttribute('data-loading') === 'true';
                return { found: true, ready: !disabled };
            })()"#,
        )
        .await
        .unwrap_or_else(|_| json!({ "found": false, "ready": false }));
    let found = val.get("found").and_then(Value::as_bool).unwrap_or(false);
    let ready = val.get("ready").and_then(Value::as_bool).unwrap_or(false);
    (found, ready)
}

async fn click_post_button(tab: &CdpTab) -> bool {
    tab.evaluate_bool(
        r#"(() => {
            const direct = document.querySelector('button[data-e2e="post_video_button"]');
            const btn = (direct && direct.offsetParent !== null)
                ? direct
                : Array.from(document.querySelectorAll('button')).find((b) => b.offsetParent !== null && /^(post|publicar)$/i.test((b.innerText || '').trim()));
            if (!btn) return false;
            btn.scrollIntoView({ block: 'center' });
            btn.click();
            return true;
        })()"#,
    )
    .await
}

/// Verify via stealth CDP that cookies open TikTok Studio Upload without login or CAPTCHA.
pub async fn check_upload_session(
    cookies_path: &Path,
    handle: &str,
    logs_dir: Option<&Path>,
) -> TikTokCheckResult {
    let loaded = match load_tiktok_cookies(cookies_path) {
        Ok(c) => c,
        Err(e) => {
            return TikTokCheckResult {
                ok: false,
                authenticated: false,
                code: "cookies_error".into(),
                engine: None,
                url: String::new(),
                screenshot: String::new(),
                message: String::new(),
                error: e.to_string(),
            };
        }
    };
    if !loaded.has_auth {
        return TikTokCheckResult {
            ok: false,
            authenticated: false,
            code: "auth_missing".into(),
            engine: None,
            url: String::new(),
            screenshot: String::new(),
            message: String::new(),
            error: "Las cookies no contienen sessionid/sid_tt válidos para iniciar sesión en TikTok Studio.".into(),
        };
    }

    let (tz, locale) = browser_tz_locale_for_cookies(&loaded.cookies);
    let browser = match StealthBrowser::launch(CdpBrowserOptions {
        cookies: loaded.cookies,
        timezone_id: Some(tz.to_string()),
        locale: Some(locale.to_string()),
        ..Default::default()
    })
    .await
    {
        Ok(b) => b,
        Err(e) => {
            return TikTokCheckResult {
                ok: false,
                authenticated: false,
                code: "browser_error".into(),
                engine: None,
                url: String::new(),
                screenshot: String::new(),
                message: String::new(),
                error: e.to_string(),
            };
        }
    };

    let logs = logs_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("p9x_tiktok_logs"));
    let acc_tag = if handle.is_empty() { "acc" } else { handle };

    let res = match open_studio_upload(browser.tab()).await {
        OpenStudioOutcome::Ready { url, .. } => TikTokCheckResult {
            ok: true,
            authenticated: true,
            code: "session_ok".into(),
            engine: Some("cdp-rust".into()),
            url,
            screenshot: String::new(),
            message: "Sesión activa en TikTok Studio Upload (Rust CDP Stealth).".into(),
            error: String::new(),
        },
        OpenStudioOutcome::Failed { code, url, error } => {
            let shot = safe_screenshot(browser.tab(), &logs, &format!("check_{acc_tag}_{code}")).await;
            let msg = match code {
                "auth_expired" => "Sesión expirada en TikTok Studio. Vuelve a exportar cookies.json de esta cuenta.".to_string(),
                "captcha_required" => "TikTok solicitó verificación/CAPTCHA al abrir Studio. Requiere revisión manual.".to_string(),
                _ => error,
            };
            TikTokCheckResult {
                ok: false,
                authenticated: false,
                code: code.to_string(),
                engine: None,
                url,
                screenshot: shot,
                message: String::new(),
                error: msg,
            }
        }
    };

    let _ = browser.close().await;
    res
}

/// Upload and publish an MP4 video to TikTok Studio using stealth CDP.
pub async fn upload_video_to_tiktok(opts: &TikTokUploadOptions) -> TikTokUploadResult {
    let base_err = |code: &str, err: String, url: String, shot: String| TikTokUploadResult {
        ok: false,
        posted: false,
        dry_run: opts.dry_run,
        code: code.to_string(),
        engine: "cdp-rust".to_string(),
        playlist: opts.playlist.clone(),
        playlist_status: String::new(),
        url,
        screenshot: shot,
        elapsed_sec: 0.0,
        message: String::new(),
        error: err,
    };

    if let Err(e) = opts.validate() {
        return base_err("invalid_options", e.to_string(), String::new(), String::new());
    }

    let vpath = match std::fs::canonicalize(&opts.video_path) {
        Ok(p) if p.is_file() => p,
        _ => {
            return base_err(
                "video_missing",
                format!("Video MP4 no encontrado: {}", opts.video_path.display()),
                String::new(),
                String::new(),
            );
        }
    };

    let loaded = match load_tiktok_cookies(&opts.cookies_path) {
        Ok(c) => c,
        Err(e) => return base_err("cookies_error", e.to_string(), String::new(), String::new()),
    };
    if !loaded.has_auth {
        return base_err(
            "auth_missing",
            "Cookies sin sessionid/sid_tt válidos.".into(),
            String::new(),
            String::new(),
        );
    }

    let started = Instant::now();
    let (tz, locale) = browser_tz_locale_for_cookies(&loaded.cookies);
    let browser = match StealthBrowser::launch(CdpBrowserOptions {
        cookies: loaded.cookies,
        timezone_id: Some(tz.to_string()),
        locale: Some(locale.to_string()),
        ..Default::default()
    })
    .await
    {
        Ok(b) => b,
        Err(e) => return base_err("browser_error", e.to_string(), String::new(), String::new()),
    };

    let logs = opts
        .logs_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("p9x_tiktok_logs"));
    let acc_tag = if opts.handle.is_empty() {
        "acc"
    } else {
        opts.handle.as_str()
    };
    let tab = browser.tab();

    let file_node_id = match open_studio_upload(tab).await {
        OpenStudioOutcome::Ready { file_node_id, .. } => file_node_id,
        OpenStudioOutcome::Failed { code, url, error } => {
            let shot = safe_screenshot(tab, &logs, &format!("open_{acc_tag}_{code}")).await;
            let _ = browser.close().await;
            return base_err(code, error, url, shot);
        }
    };

    if let Err(e) = tab
        .set_file_input_files(file_node_id, &[vpath.display().to_string()])
        .await
    {
        let shot = safe_screenshot(tab, &logs, &format!("attach_{acc_tag}")).await;
        let url = tab.current_url().await;
        let _ = browser.close().await;
        return base_err("upload_exception", e.to_string(), url, shot);
    }

    // Wait for upload processing & post button readiness (up to 80s)
    let ready_deadline = Instant::now() + Duration::from_secs(80);
    while Instant::now() < ready_deadline {
        if detect_captcha(tab).await {
            let shot = safe_screenshot(tab, &logs, &format!("ready_{acc_tag}_captcha")).await;
            let url = tab.current_url().await;
            let _ = browser.close().await;
            return base_err(
                "captcha_required",
                "TikTok solicitó CAPTCHA antes de publicar. Autopilot pausado.".into(),
                url,
                shot,
            );
        }
        dismiss_benign_modals(tab).await;
        let (found, ready) = post_button_state(tab).await;
        if found && ready {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    if !opts.caption.trim().is_empty() {
        dismiss_benign_modals(tab).await;
        let _ = set_caption_text(tab, &opts.caption, &opts.handle).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    dismiss_benign_modals(tab).await;
    apply_visibility(tab, opts.visibility).await;
    apply_interactions(tab, opts.allow_comments, opts.allow_duet, opts.allow_stitch).await;
    let playlist_status = if !opts.playlist.trim().is_empty() {
        apply_playlist(tab, &opts.playlist).await
    } else {
        "skipped"
    };
    tokio::time::sleep(Duration::from_millis(400)).await;

    let btn_deadline = Instant::now() + Duration::from_secs(30);
    let mut btn_state = post_button_state(tab).await;
    while Instant::now() < btn_deadline && !(btn_state.0 && btn_state.1) {
        dismiss_benign_modals(tab).await;
        tokio::time::sleep(Duration::from_millis(800)).await;
        btn_state = post_button_state(tab).await;
    }

    if !btn_state.0 {
        let shot = safe_screenshot(tab, &logs, &format!("missing_post_{acc_tag}")).await;
        let url = tab.current_url().await;
        let _ = browser.close().await;
        return base_err(
            "post_button_missing",
            "No se encontró el botón Publicar en TikTok Studio.".into(),
            url,
            shot,
        );
    }
    if !btn_state.1 {
        let shot = safe_screenshot(tab, &logs, &format!("disabled_post_{acc_tag}")).await;
        let url = tab.current_url().await;
        let _ = browser.close().await;
        return base_err(
            "post_button_disabled",
            "El botón Publicar permaneció deshabilitado (posible carga incompleta o restricción de cuenta).".into(),
            url,
            shot,
        );
    }

    if opts.dry_run {
        let shot = safe_screenshot(tab, &logs, &format!("dryrun_{acc_tag}")).await;
        let url = tab.current_url().await;
        let elapsed = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
        let _ = browser.close().await;
        return TikTokUploadResult {
            ok: true,
            posted: false,
            dry_run: true,
            code: "dry_run_ready".into(),
            engine: "cdp-rust".into(),
            playlist: opts.playlist.clone(),
            playlist_status: playlist_status.to_string(),
            url,
            screenshot: shot,
            elapsed_sec: elapsed,
            message: "Simulación exitosa (Rust CDP): video cargado, caption listo y botón Publicar habilitado.".into(),
            error: String::new(),
        };
    }

    dismiss_benign_modals(tab).await;
    if !click_post_button(tab).await {
        let shot = safe_screenshot(tab, &logs, &format!("click_fail_{acc_tag}")).await;
        let url = tab.current_url().await;
        let _ = browser.close().await;
        return base_err("post_click_failed", "No se pudo pulsar Publicar.".into(), url, shot);
    }

    // Confirm publication (up to 50s)
    let confirm_deadline = Instant::now() + Duration::from_secs(50);
    let mut confirmed = false;
    while Instant::now() < confirm_deadline {
        if detect_captcha(tab).await {
            let shot = safe_screenshot(tab, &logs, &format!("post_{acc_tag}_captcha")).await;
            let url = tab.current_url().await;
            let _ = browser.close().await;
            return base_err(
                "captcha_required",
                "TikTok solicitó CAPTCHA al pulsar Publicar. Autopilot pausado.".into(),
                url,
                shot,
            );
        }

        let cur_url = tab.current_url().await.to_ascii_lowercase();
        if cur_url.contains("/content") && !cur_url.contains("/upload") {
            confirmed = true;
            break;
        }

        let _ = tab
            .evaluate(
                r#"(() => {
                    for (const b of document.querySelectorAll('div[role="dialog"] button')) {
                        if (b.offsetParent === null) continue;
                        const t = (b.innerText || '').trim().toLowerCase();
                        if (['post now', 'continue to post', 'publicar ahora', 'continuar'].includes(t)) {
                            b.click();
                            return true;
                        }
                    }
                    return false;
                })()"#,
            )
            .await;

        let body_txt = tab
            .evaluate_string("document.body ? document.body.innerText.slice(0, 3500) : ''")
            .await;
        if !body_txt.is_empty() && is_post_success_text(&body_txt) {
            confirmed = true;
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let final_url = tab.current_url().await;
    let elapsed = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;

    if !confirmed {
        let shot = safe_screenshot(tab, &logs, &format!("unconfirmed_{acc_tag}")).await;
        let _ = browser.close().await;
        return base_err(
            "publish_unconfirmed",
            "Se pulsó Publicar pero TikTok no mostró confirmación en 50s (revisa el perfil o screenshot).".into(),
            final_url,
            shot,
        );
    }

    let _ = browser.close().await;
    TikTokUploadResult {
        ok: true,
        posted: true,
        dry_run: false,
        code: "published".into(),
        engine: "cdp-rust".into(),
        playlist: opts.playlist.clone(),
        playlist_status: playlist_status.to_string(),
        url: final_url,
        screenshot: String::new(),
        elapsed_sec: elapsed,
        message: "Video publicado en TikTok Studio (Rust CDP Stealth).".into(),
        error: String::new(),
    }
}

/// Inspect recent posts in TikTok Studio via CDP `Network.responseReceived` interception.
pub async fn inspect_studio_posts(cookies_path: &Path, handle: &str) -> TikTokInspectResult {
    let err_res = |code: &str, error: String| TikTokInspectResult {
        ok: false,
        code: code.to_string(),
        engine: "cdp-rust".to_string(),
        handle: handle.to_string(),
        checked_at: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        total_inspected: 0,
        total_posts: 0,
        avg_views: 0,
        zero_view_streak: 0,
        fyp_checked: 0,
        fyp_blocked_count: 0,
        posts: Vec::new(),
        error,
    };

    let loaded = match load_tiktok_cookies(cookies_path) {
        Ok(c) => c,
        Err(e) => return err_res("cookies_error", e.to_string()),
    };
    if !loaded.has_auth {
        return err_res("auth_missing", "Cookies sin sessionid/sid_tt válidos.".into());
    }

    let (tz, locale) = browser_tz_locale_for_cookies(&loaded.cookies);
    let browser = match StealthBrowser::launch(CdpBrowserOptions {
        cookies: loaded.cookies,
        timezone_id: Some(tz.to_string()),
        locale: Some(locale.to_string()),
        ..Default::default()
    })
    .await
    {
        Ok(b) => b,
        Err(e) => return err_res("browser_error", e.to_string()),
    };

    let tab = browser.tab();
    let _ = tab.enable_network().await;
    let mut events_rx = tab.subscribe_events();

    if let Err(e) = tab.navigate(STUDIO_CONTENT_URL).await {
        let _ = browser.close().await;
        return err_res("inspect_exception", e.to_string());
    }

    let mut captured_by_id: HashMap<String, Value> = HashMap::new();
    let mut captured_src_len: HashMap<String, usize> = HashMap::new();
    let mut pending_reqs: Vec<String> = Vec::new();
    let mut req_attempts: HashMap<String, u32> = HashMap::new();

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut last_update: Option<Instant> = None;

    while Instant::now() < deadline {
        // Drain CDP network events
        while let Ok(ev) = events_rx.try_recv() {
            if ev.method == "Network.responseReceived" {
                let url = ev
                    .params
                    .pointer("/response/url")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let status = ev
                    .params
                    .pointer("/response/status")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                if url.contains("creator/manage/item_list")
                    && status == 200
                    && let Some(req_id) = ev.params.get("requestId").and_then(Value::as_str)
                {
                    pending_reqs.push(req_id.to_string());
                }
            }
        }

        if is_login_page(tab).await {
            let _ = browser.close().await;
            return err_res("auth_expired", "Sesión expirada en TikTok Studio.".into());
        }
        if detect_captcha(tab).await {
            let _ = browser.close().await;
            return err_res(
                "captcha_required",
                "TikTok mostró verificación/CAPTCHA al auditar Studio.".into(),
            );
        }
        dismiss_benign_modals(tab).await;

        let mut next_pending = Vec::new();
        for req_id in pending_reqs.drain(..) {
            match tab.get_response_body(&req_id).await {
                Ok((body, is_b64)) => {
                    req_attempts.remove(&req_id);
                    let raw_str = if is_b64 {
                        base64::engine::general_purpose::STANDARD
                            .decode(body.as_bytes())
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                            .unwrap_or_default()
                    } else {
                        body
                    };
                    if let Ok(data) = serde_json::from_str::<Value>(&raw_str)
                        && let Some(items) = data
                            .get("item_list")
                            .or_else(|| data.get("items"))
                            .and_then(Value::as_array)
                    {
                        let batch_len = items.len();
                        let mut added = false;
                        for raw in items {
                            let item_id = raw
                                .get("item_id")
                                .or_else(|| raw.get("id"))
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .trim()
                                .to_string();
                            if item_id.is_empty() {
                                continue;
                            }
                            let prev_len = *captured_src_len.get(&item_id).unwrap_or(&0);
                            if !captured_by_id.contains_key(&item_id) || batch_len >= prev_len {
                                if !captured_by_id.contains_key(&item_id) {
                                    added = true;
                                }
                                captured_by_id.insert(item_id.clone(), raw.clone());
                                captured_src_len.insert(item_id, prev_len.max(batch_len));
                            }
                        }
                        if added || last_update.is_none() {
                            last_update = Some(Instant::now());
                        }
                    }
                }
                Err(_) => {
                    let tries = *req_attempts.get(&req_id).unwrap_or(&0) + 1;
                    if tries < 4 {
                        req_attempts.insert(req_id.clone(), tries);
                        next_pending.push(req_id);
                    } else {
                        req_attempts.remove(&req_id);
                    }
                }
            }
        }
        pending_reqs = next_pending;

        if !captured_by_id.is_empty() && pending_reqs.is_empty() {
            if captured_by_id.len() >= 10 {
                break;
            }
            if let Some(lu) = last_update
                && lu.elapsed() >= Duration::from_millis(3500)
            {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let _ = browser.close().await;

    let mut posts: Vec<TikTokStudioPost> = captured_by_id
        .into_values()
        .filter_map(|raw| parse_studio_post_item(&raw))
        .collect();

    posts.sort_by_key(|a| std::cmp::Reverse(a.create_time));
    posts.truncate(10);

    let total_posts = posts.len();
    let avg_views = if total_posts > 0 {
        let sum: i64 = posts.iter().map(|p| p.play_count).sum();
        (sum as f64 / total_posts as f64).round() as i64
    } else {
        0
    };

    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut zero_view_streak = 0usize;
    for p in &posts {
        if p.create_time > 0 && (now_ts - p.create_time) < 900 && p.play_count == 0 {
            continue;
        }
        if p.play_count == 0 {
            zero_view_streak += 1;
        } else {
            break;
        }
    }
    let fyp_blocked_count = posts.iter().filter(|p| !p.fyp_eligible).count();

    TikTokInspectResult {
        ok: true,
        code: "ok".into(),
        engine: "cdp-rust".into(),
        handle: handle.to_string(),
        checked_at: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        total_inspected: total_posts,
        total_posts,
        avg_views,
        zero_view_streak,
        fyp_checked: total_posts,
        fyp_blocked_count,
        posts,
        error: String::new(),
    }
}

fn parse_studio_post_item(raw: &Value) -> Option<TikTokStudioPost> {
    let item_id = raw
        .get("item_id")
        .or_else(|| raw.get("id"))
        .and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_i64().map(|n| n.to_string())))?
        .trim()
        .to_string();
    if item_id.is_empty() {
        return None;
    }

    let metrics = raw
        .get("metrics")
        .or_else(|| raw.get("stats"))
        .unwrap_or(&Value::Null);
    let play_count = json_i64(metrics, &["play_count", "view_count"])
        .or_else(|| json_i64(raw, &["play_count"]))
        .unwrap_or(0);
    let like_count = json_i64(metrics, &["digg_count", "like_count"])
        .or_else(|| json_i64(raw, &["like_count"]))
        .unwrap_or(0);
    let comment_count = json_i64(metrics, &["comment_count"])
        .or_else(|| json_i64(raw, &["comment_count"]))
        .unwrap_or(0);
    let share_count = json_i64(metrics, &["share_count"])
        .or_else(|| json_i64(raw, &["share_count"]))
        .unwrap_or(0);
    let create_time = json_i64(raw, &["create_time"]).unwrap_or(0);

    let dur_val = raw
        .get("duration")
        .or_else(|| raw.pointer("/video/duration"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let duration_sec = if dur_val > 600.0 {
        ((dur_val / 1000.0) * 10.0).round() / 10.0
    } else {
        (dur_val * 10.0).round() / 10.0
    };

    let mut fyp_eligible = true;
    let mut fyp_reason = String::new();
    if raw.get("fyp_eligible").and_then(Value::as_bool) == Some(false)
        || raw.get("is_fyp_eligible").and_then(Value::as_bool) == Some(false)
    {
        fyp_eligible = false;
        fyp_reason = raw
            .get("fyp_reason")
            .or_else(|| raw.get("not_recommended_reason"))
            .and_then(Value::as_str)
            .unwrap_or("not_fyp_eligible")
            .chars()
            .take(120)
            .collect();
    } else if let Some(nrr) = raw
        .get("not_recommended_reason")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        fyp_eligible = false;
        fyp_reason = nrr.chars().take(120).collect();
    } else if let Some(sm) = raw
        .get("status_msg")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        let low = sm.to_ascii_lowercase();
        if [
            "not eligible",
            "no elegible",
            "for you",
            "para ti",
            "removed",
            "eliminado",
            "muted",
            "silenciado",
        ]
        .iter()
        .any(|k| low.contains(k))
        {
            fyp_eligible = false;
            fyp_reason = sm.trim().chars().take(120).collect();
        }
    }

    let desc: String = raw
        .get("desc")
        .or_else(|| raw.get("title"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(180)
        .collect();

    Some(TikTokStudioPost {
        item_id,
        desc,
        play_count,
        like_count,
        comment_count,
        share_count,
        create_time,
        duration_sec,
        fyp_eligible,
        fyp_reason,
    })
}

fn json_i64(val: &Value, keys: &[&str]) -> Option<i64> {
    for k in keys {
        if let Some(v) = val.get(*k) {
            if let Some(n) = v.as_i64() {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Ok(n) = s.trim().parse::<i64>()
            {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_caption_for_tiktok() {
        let raw = "Gran final! @MyChannel #YouTubeShorts #shorts  #cdrama \r\n\r\n  Parte 2  ";
        let out = sanitize_caption_for_tiktok(raw, "@mychannel");
        assert!(!out.to_ascii_lowercase().contains("@mychannel"));
        assert!(!out.to_ascii_lowercase().contains("#youtubeshorts"));
        assert!(!out.to_ascii_lowercase().contains("#shorts"));
        assert!(out.contains("#cdrama"));
        assert!(out.contains("Parte 2"));
    }

    #[test]
    fn test_parse_tiktok_cookies_multi_format() {
        // 1. JSON array
        let json_arr = r#"[{"name":"sessionid","value":"s123","domain":"tiktok.com","sameSite":"no_restriction","secure":false}]"#;
        let res = parse_tiktok_cookies_str(json_arr).unwrap();
        assert!(res.has_auth);
        assert_eq!(res.cookies.len(), 1);
        assert_eq!(res.cookies[0].domain, ".tiktok.com");
        assert!(res.cookies[0].secure);
        assert_eq!(res.cookies[0].same_site.as_deref(), Some("None"));

        // 2. Netscape TSV with #HttpOnly_
        let netscape = "# Netscape HTTP Cookie File\n#HttpOnly_.tiktok.com\tTRUE\t/\tTRUE\t1900000000\tsid_tt\tabc999\n";
        let res2 = parse_tiktok_cookies_str(netscape).unwrap();
        assert!(res2.has_auth);
        assert_eq!(res2.cookies[0].name, "sid_tt");
        assert_eq!(res2.cookies[0].value, "abc999");

        // 3. Cookie header
        let hdr = "Cookie: ttwid=111; sessionid_ss=222; Path=/";
        let res3 = parse_tiktok_cookies_str(hdr).unwrap();
        assert!(res3.has_auth);
        assert_eq!(res3.cookies.len(), 2);
    }

    #[test]
    fn test_upload_options_validation() {
        let mut opts = TikTokUploadOptions {
            video_path: PathBuf::from("/tmp/v.mp4"),
            cookies_path: PathBuf::from("/tmp/c.json"),
            caption: "Test".into(),
            visibility: TikTokVisibility::Public,
            allow_comments: true,
            allow_duet: true,
            allow_stitch: true,
            playlist: String::new(),
            schedule_time: None,
            dry_run: true,
            handle: "test".into(),
            logs_dir: None,
        };
        assert!(opts.validate().is_ok());

        // Schedule in the past -> error
        opts.schedule_time = Some(100);
        assert!(opts.validate().is_err());

        // Visibility parsing
        assert_eq!(TikTokVisibility::parse("friends").unwrap(), TikTokVisibility::Friends);
        assert!(TikTokVisibility::parse("invalid_vis").is_err());
    }

    #[test]
    fn test_cli_arg_parsing() {
        let args = TikTokUploaderCliArgs::try_parse_from([
            "tiktok-uploader",
            "--upload",
            "--cookies",
            "/tmp/cookies.json",
            "--video",
            "/tmp/clip.mp4",
            "--caption",
            "Hola",
            "--visibility",
            "private",
            "--dry-run",
        ])
        .expect("parse args");
        assert!(args.upload);
        assert!(args.dry_run);
        assert_eq!(args.visibility, "private");
        assert_eq!(args.cookies, PathBuf::from("/tmp/cookies.json"));
    }
}
