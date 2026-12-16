use crate::error::{P9xError, P9xResult};
use chrono::Utc;
use chrono_tz::America::Santo_Domingo;
use hmac::{Hmac, Mac};
use rand::RngCore;
use scrypt::{Params, scrypt};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::IpAddr;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use url::{Host, Url};

type HmacSha256 = Hmac<Sha256>;

/// Normalizes a TikTok or YouTube handle string by trimming, stripping leading '@',
/// and discarding path/query/whitespace suffixes. Exact parity with `utils.js::cleanHandle`.
pub fn clean_handle(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('@');
    trimmed
        .split(|c: char| c == '/' || c == '?' || c == '#' || c.is_whitespace())
        .next()
        .unwrap_or("")
        .to_string()
}

/// Word-wraps text to `max_chars` per line, optionally preserving paragraph breaks
/// or capping total output lines via `max_lines`. Exact parity with `utils.js::wrapText`.
pub fn wrap_text(raw_text: &str, max_chars: usize, preserve_paragraphs: bool, max_lines: usize) -> String {
    let clean = raw_text.trim();
    if clean.is_empty() {
        return String::new();
    }
    let blocks: Vec<&str> = if preserve_paragraphs {
        clean.split('\n').map(|s| s.trim_end_matches('\r')).collect()
    } else {
        vec![clean]
    };
    let mut lines: Vec<String> = Vec::new();
    for block in blocks {
        let mut current = String::new();
        for w in block.split_whitespace() {
            if current.is_empty() {
                current.push_str(w);
            } else if current.chars().count() + 1 + w.chars().count() <= max_chars {
                current.push(' ');
                current.push_str(w);
            } else {
                lines.push(current);
                current = w.to_string();
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if max_lines > 0 && lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    lines.join("\n")
}

/// Atomically writes bytes to `file_path` via temp file + sync + rename.
pub fn atomic_write_bytes(file_path: &Path, content: &[u8], mode: Option<u32>) -> P9xResult<()> {
    if let Some(parent) = file_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_name = format!(
        "{}.{}.{}.tmp",
        file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        std::process::id(),
        nanos
    );
    let tmp_path = file_path.with_file_name(tmp_name);

    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    if let Some(m) = mode {
        options.mode(m);
    }
    #[cfg(not(unix))]
    let _ = mode;

    let mut f = options.open(&tmp_path)?;
    let result = (|| {
        #[cfg(unix)]
        if let Some(m) = mode {
            f.set_permissions(fs::Permissions::from_mode(m))?;
        }
        f.write_all(content)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp_path, file_path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result?;
    Ok(())
}

/// Atomically serializes `value` as pretty JSON to `file_path`.
pub fn atomic_write_json<T: Serialize>(
    file_path: &Path,
    value: &T,
    mode: Option<u32>,
) -> P9xResult<()> {
    let json = serde_json::to_vec_pretty(value)?;
    atomic_write_bytes(file_path, &json, mode)
}

pub fn mask_secret(val: &str) -> String {
    let s = val.trim();
    if s.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}****{tail}")
}

/// Returns `YYYY-MM-DD` in `America/Santo_Domingo` local time.
pub fn local_date_key() -> String {
    Utc::now()
        .with_timezone(&Santo_Domingo)
        .format("%Y-%m-%d")
        .to_string()
}

pub fn short_id(prefix: &str) -> String {
    let u = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}-{}", &u[..10])
}

/// Validates a strict identifier slug (`^[a-zA-Z0-9_-]{1,64}$`).
pub fn validate_safe_slug<'a>(raw: &'a str, label: &str) -> P9xResult<&'a str> {
    if raw.is_empty()
        || raw.len() > 64
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(P9xError::BadRequest(format!(
            "Identificador de {label} inválido."
        )));
    }
    Ok(raw)
}

/// Ensures an existing filesystem entry (following symlinks) resides strictly within `base_dir`.
pub fn ensure_existing_path_within(base_dir: &Path, candidate: &Path) -> P9xResult<PathBuf> {
    let canon_base = fs::canonicalize(base_dir).map_err(|_| {
        P9xError::BadRequest("Directorio base inválido o inaccesible.".into())
    })?;
    let canon_target = fs::canonicalize(candidate).map_err(|_| {
        P9xError::BadRequest("Ruta objetivo inválida o fuera del directorio permitido.".into())
    })?;
    if !canon_target.starts_with(&canon_base) || canon_target == canon_base {
        return Err(P9xError::BadRequest(
            "Ruta fuera del directorio permitido.".into(),
        ));
    }
    Ok(canon_target)
}

/// Ensures a target path (which may not exist yet) stays within `base_dir` without `..` or
/// symlink escapes through any existing ancestor.
pub fn ensure_path_within_for_write(base_dir: &Path, candidate: &Path) -> P9xResult<PathBuf> {
    if candidate
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(P9xError::BadRequest(
            "Ruta inválida: no se permiten segmentos '..'.".into(),
        ));
    }
    fs::create_dir_all(base_dir)?;
    let canon_base = fs::canonicalize(base_dir)?;

    if fs::symlink_metadata(candidate).is_ok() {
        return ensure_existing_path_within(&canon_base, candidate);
    }

    let mut tail_parts: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = candidate;
    while fs::symlink_metadata(cur).is_err() {
        let name = cur.file_name().ok_or_else(|| {
            P9xError::BadRequest("Ruta fuera del directorio permitido.".into())
        })?;
        tail_parts.push(name.to_os_string());
        cur = cur.parent().ok_or_else(|| {
            P9xError::BadRequest("Ruta fuera del directorio permitido.".into())
        })?;
    }
    let canon_ancestor = fs::canonicalize(cur).map_err(|_| {
        P9xError::BadRequest("Directorio padre inválido.".into())
    })?;
    if !canon_ancestor.starts_with(&canon_base) {
        return Err(P9xError::BadRequest(
            "Ruta fuera del directorio permitido.".into(),
        ));
    }
    let mut resolved = canon_ancestor;
    for part in tail_parts.into_iter().rev() {
        resolved.push(part);
    }
    if !resolved.starts_with(&canon_base) || resolved == canon_base {
        return Err(P9xError::BadRequest(
            "Ruta fuera del directorio permitido.".into(),
        ));
    }
    Ok(resolved)
}

/// SSRF guard rejecting private/loopback/link-local hosts for remote media imports.
pub fn assert_safe_media_source_url(raw_url: &str) -> P9xResult<Url> {
    assert_safe_url_with_schemes(raw_url, &["http", "https"])
}

/// SSRF guard for URLs restricted to an explicit scheme allowlist (e.g. `http`/`https`/`rtmp`).
pub fn assert_safe_url_with_schemes(raw_url: &str, allowed_schemes: &[&str]) -> P9xResult<Url> {
    let parsed = Url::parse(raw_url.trim())?;
    if !allowed_schemes.contains(&parsed.scheme()) {
        return Err(P9xError::BadRequest(format!(
            "Esquema de URL no permitido: {}",
            parsed.scheme()
        )));
    }
    match parsed.host() {
        Some(Host::Ipv4(v4)) => {
            if is_non_public_ip(IpAddr::V4(v4)) {
                return Err(P9xError::BadRequest("IP privada/local no permitida".into()));
            }
        }
        Some(Host::Ipv6(v6)) => {
            if is_non_public_ip(IpAddr::V6(v6)) {
                return Err(P9xError::BadRequest("IP privada/local no permitida".into()));
            }
        }
        Some(Host::Domain(raw_dom)) => {
            let host = raw_dom.trim_end_matches('.').to_ascii_lowercase();
            if host.is_empty()
                || host == "localhost"
                || host.ends_with(".localhost")
                || host.ends_with(".local")
                || host.ends_with(".internal")
            {
                return Err(P9xError::BadRequest("Host local no permitido".into()));
            }
            let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
            if let Ok(ip) = unbracketed.parse::<IpAddr>()
                && is_non_public_ip(ip)
            {
                return Err(P9xError::BadRequest("IP privada/local no permitida".into()));
            }
        }
        None => {
            return Err(P9xError::BadRequest("URL sin host válido".into()));
        }
    }
    Ok(parsed)
}

pub fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64) // CGNAT/Tailscale
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| is_non_public_ip(IpAddr::V4(v4)))
                || v6
                    .to_ipv4()
                    .is_some_and(|v4| is_non_public_ip(IpAddr::V4(v4)))
        }
    }
}

/// Standard browser cookie object compatible with `public/cookie_parser.js`,
/// Chrome DevTools, Netscape export, and `tiktok/accounts/*/cookies.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCookie {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default = "default_cookie_path")]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiration_date: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_cookie_path() -> String {
    "/".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookiesMeta {
    pub count: usize,
    pub has_session_id: bool,
    pub has_ttwid: bool,
    pub domains: Vec<String>,
    pub names: Vec<String>,
}

/// Parses cookies from JSON array, JSON object map, Netscape TSV, or `Cookie:` header string.
pub fn parse_cookies_input(raw: &str, default_domain: &str) -> P9xResult<Vec<BrowserCookie>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(P9xError::BadRequest("Cookies vacías".into()));
    }

    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        let val: serde_json::Value = serde_json::from_str(trimmed)?;
        if let Some(arr) = val.as_array() {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                if let Ok(mut ck) = serde_json::from_value::<BrowserCookie>(item.clone())
                    && !ck.name.trim().is_empty()
                {
                    if ck.domain.trim().is_empty() {
                        ck.domain = default_domain.to_string();
                    }
                    out.push(ck);
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        } else if let Some(obj) = val.as_object() {
            if let Some(nested) = obj.get("cookies").and_then(|v| v.as_array()) {
                let mut out = Vec::with_capacity(nested.len());
                for item in nested {
                    if let Ok(mut ck) = serde_json::from_value::<BrowserCookie>(item.clone())
                        && !ck.name.trim().is_empty()
                    {
                        if ck.domain.trim().is_empty() {
                            ck.domain = default_domain.to_string();
                        }
                        out.push(ck);
                    }
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
            let mut out = Vec::new();
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    out.push(BrowserCookie {
                        name: k.clone(),
                        value: s.to_string(),
                        domain: default_domain.to_string(),
                        path: "/".into(),
                        secure: true,
                        http_only: false,
                        same_site: None,
                        expiration_date: None,
                        extra: HashMap::new(),
                    });
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }

    // Netscape cookies.txt format
    if trimmed.contains('\t') {
        let mut out = Vec::new();
        for line in trimmed.lines() {
            let l = line.trim();
            let http_only = l.starts_with("#HttpOnly_");
            let l = l.strip_prefix("#HttpOnly_").unwrap_or(l);
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = l.split('\t').collect();
            if parts.len() >= 7 {
                out.push(BrowserCookie {
                    name: parts[5].trim().to_string(),
                    value: parts[6].trim().to_string(),
                    domain: parts[0].trim().to_string(),
                    path: parts[2].trim().to_string(),
                    secure: parts[3].eq_ignore_ascii_case("TRUE"),
                    http_only,
                    same_site: None,
                    expiration_date: parts[4].parse::<f64>().ok(),
                    extra: HashMap::new(),
                });
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }

    // Raw HTTP `Cookie: a=b; c=d` header
    let header_body = trimmed
        .strip_prefix("Cookie:")
        .or_else(|| trimmed.strip_prefix("cookie:"))
        .unwrap_or(trimmed);
    let mut out = Vec::new();
    for pair in header_body.split(';') {
        if let Some((k, v)) = pair.split_once('=') {
            let name = k.trim();
            if !name.is_empty() {
                out.push(BrowserCookie {
                    name: name.to_string(),
                    value: v.trim().to_string(),
                    domain: default_domain.to_string(),
                    path: "/".into(),
                    secure: true,
                    http_only: false,
                    same_site: None,
                    expiration_date: None,
                    extra: HashMap::new(),
                });
            }
        }
    }
    if out.is_empty() {
        return Err(P9xError::BadRequest(
            "No se pudieron extraer cookies válidas".into(),
        ));
    }
    Ok(out)
}

pub fn summarize_cookies_meta(cookies: &[BrowserCookie]) -> CookiesMeta {
    let mut domains: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut has_session_id = false;
    let mut has_ttwid = false;
    for ck in cookies {
        if matches!(
            ck.name.as_str(),
            "sessionid" | "sessionid_ss" | "sid_tt" | "sid_guard"
        ) && !ck.value.is_empty()
        {
            has_session_id = true;
        }
        if ck.name == "ttwid" && !ck.value.is_empty() {
            has_ttwid = true;
        }
        if !ck.domain.is_empty() && !domains.contains(&ck.domain) {
            domains.push(ck.domain.clone());
        }
        if !names.contains(&ck.name) {
            names.push(ck.name.clone());
        }
    }
    CookiesMeta {
        count: cookies.len(),
        has_session_id,
        has_ttwid,
        domains,
        names,
    }
}

/// Derives a scrypt hash matching Node's `crypto.scryptSync(pin, salt, 32)` (N=16384, r=8, p=1).
pub fn hash_pin_scrypt(pin: &str, salt_hex: Option<&str>) -> P9xResult<(String, String)> {
    let salt = match salt_hex {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => {
            let mut bytes = [0u8; 16];
            rand::thread_rng().fill_bytes(&mut bytes);
            hex::encode(bytes)
        }
    };
    let params = Params::new(14, 8, 1, 32)
        .map_err(|e| P9xError::Internal(format!("scrypt params: {e}")))?;
    let mut dk = [0u8; 32];
    scrypt(pin.as_bytes(), salt.as_bytes(), &params, &mut dk)
        .map_err(|e| P9xError::Internal(format!("scrypt derive: {e}")))?;
    Ok((salt, hex::encode(dk)))
}

pub fn verify_pin_scrypt(pin: &str, salt: &str, expected_hash_hex: &str) -> bool {
    if salt.is_empty() || expected_hash_hex.is_empty() {
        return false;
    }
    let Ok((_, computed)) = hash_pin_scrypt(pin, Some(salt)) else {
        return false;
    };
    constant_time_eq(computed.as_bytes(), expected_hash_hex.as_bytes())
}

pub const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;
const SESSION_FUTURE_SKEW_SECS: i64 = 300;

pub fn sign_session_token(secret: &str, payload: &str) -> P9xResult<String> {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())
        .map_err(|e| P9xError::Internal(format!("hmac init: {e}")))?;
    mac.update(payload.as_bytes());
    let sig = hex::encode(mac.finalize().into_bytes());
    Ok(format!("{payload}.{sig}"))
}

pub fn verify_session_token(secret: &str, token: &str) -> Option<String> {
    let (payload, sig) = token.rsplit_once('.')?;
    let expected = sign_session_token(secret, payload).ok()?;
    if constant_time_eq(expected.as_bytes(), token.as_bytes()) && !sig.is_empty() {
        Some(payload.to_string())
    } else {
        None
    }
}

/// Parses issued-at unix timestamp from `admin:<iat>` or `admin:<iat>:<nonce>`.
pub fn parse_session_issued_at(payload: &str) -> Option<i64> {
    let mut parts = payload.split(':');
    let subject = parts.next()?;
    if subject != "admin" {
        return None;
    }
    let iat_raw = parts.next()?;
    iat_raw.parse::<i64>().ok()
}

/// Verifies HMAC signature and enforces TTL expiration (`now_ts - iat <= ttl_secs`).
pub fn verify_session_token_with_expiry(
    secret: &str,
    token: &str,
    now_ts: i64,
    ttl_secs: i64,
) -> Option<(String, i64)> {
    let payload = verify_session_token(secret, token)?;
    let iat = parse_session_issued_at(&payload)?;
    if iat > now_ts + SESSION_FUTURE_SKEW_SECS {
        return None;
    }
    if now_ts.saturating_sub(iat) > ttl_secs {
        return None;
    }
    Some((payload, iat))
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}


#[cfg(test)]
mod netscape_tests {
    use super::{
        SESSION_TTL_SECS, assert_safe_media_source_url, parse_cookies_input, sign_session_token,
        verify_session_token_with_expiry,
    };

    #[test]
    fn preserves_http_only_netscape_domains() {
        let rows = "# Netscape HTTP Cookie File\n#HttpOnly_.example.test\tTRUE\t/\tTRUE\t1900000000\tfixture\tvalue\n";
        let cookies = parse_cookies_input(rows, ".example.test").unwrap();
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].domain, ".example.test");
        assert!(cookies[0].http_only && cookies[0].secure);
    }

    #[test]
    fn ssrf_guard_blocks_ipv6_loopback_mapped_link_local_and_ula() {
        for bad in [
            "http://[::1]:9090/api/bootstrap",
            "http://[::ffff:127.0.0.1]/secret",
            "http://[::ffff:10.0.0.8]/internal",
            "http://[::ffff:169.254.169.254]/latest/meta-data",
            "http://[fe80::1]/",
            "http://[fc00::1]/",
            "http://[fd12:3456::1]/",
            "http://[::]/",
            "http://localhost./api",
            "http://foo.localhost/api",
            "file:///etc/passwd",
        ] {
            assert!(
                assert_safe_media_source_url(bad).is_err(),
                "SSRF guard should block {bad}"
            );
        }
        assert!(assert_safe_media_source_url("https://example.com/live.m3u8").is_ok());
    }

    #[test]
    fn session_token_enforces_expiry_and_future_skew() {
        let now = 1_750_000_000i64;
        let fresh = sign_session_token("sec", &format!("admin:{now}:abc")).unwrap();
        assert!(verify_session_token_with_expiry("sec", &fresh, now + 60, SESSION_TTL_SECS).is_some());

        let expired = sign_session_token(
            "sec",
            &format!("admin:{}:abc", now - SESSION_TTL_SECS - 10),
        )
        .unwrap();
        assert!(verify_session_token_with_expiry("sec", &expired, now, SESSION_TTL_SECS).is_none());

        let future = sign_session_token("sec", &format!("admin:{}:abc", now + 3600)).unwrap();
        assert!(verify_session_token_with_expiry("sec", &future, now, SESSION_TTL_SECS).is_none());
    }
}
