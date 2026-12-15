use crate::state::{ApiError, ApiResult, AppState};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, COOKIE, RETRY_AFTER, SET_COOKIE};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use p9x_core::util::{SESSION_TTL_SECS, verify_session_token_with_expiry};
use p9x_core::{AppConfig, P9xError, P9xResult, short_id, sign_session_token};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock};

const SESSION_COOKIE_NAME: &str = "p9x_session";
const LOGIN_MAX_FAILS: u32 = 5;
const LOGIN_WINDOW_SECS: i64 = 15 * 60;
const LOGIN_BLOCK_SECS: i64 = 5 * 60;

#[derive(Default)]
struct LoginRateEntry {
    fails: u32,
    first_fail_at: i64,
    blocked_until: i64,
}

#[derive(Default)]
struct SecretAuthState {
    epoch: u64,
    revoked_tokens: HashMap<String, i64>,
    login_attempts: HashMap<String, LoginRateEntry>,
}

fn auth_guard() -> &'static Mutex<HashMap<String, SecretAuthState>> {
    static GUARD: OnceLock<Mutex<HashMap<String, SecretAuthState>>> = OnceLock::new();
    GUARD.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_admin_pin_env_locked() -> bool {
    std::env::var("ADMIN_PIN").is_ok_and(|v| !v.trim().is_empty())
}

fn extract_token_epoch(payload: &str) -> u64 {
    // Supported formats:
    // - legacy: `admin:<iat>` -> epoch 0
    // - hardened: `admin:<iat>:e<epoch>:<nonce>` -> parsed epoch
    payload
        .split(':')
        .nth(2)
        .and_then(|s| s.strip_prefix('e'))
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0)
}

fn issue_session_cookie(secret: &str) -> P9xResult<String> {
    let now = chrono::Utc::now().timestamp();
    let epoch = {
        let map = auth_guard()
            .lock()
            .map_err(|_| P9xError::Internal("auth guard poisoned".into()))?;
        map.get(secret).map(|s| s.epoch).unwrap_or(0)
    };
    let nonce = short_id("s");
    let payload = format!("admin:{now}:e{epoch}:{nonce}");
    let token = sign_session_token(secret, &payload)?;
    Ok(format!(
        "{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_TTL_SECS}"
    ))
}

fn verify_active_session(secret: &str, token: &str) -> bool {
    let now = chrono::Utc::now().timestamp();
    let Some((payload, _iat)) =
        verify_session_token_with_expiry(secret, token, now, SESSION_TTL_SECS)
    else {
        return false;
    };
    let Ok(mut map) = auth_guard().lock() else {
        return false;
    };
    if let Some(st) = map.get_mut(secret) {
        st.revoked_tokens.retain(|_, exp| *exp > now);
        if st.revoked_tokens.contains_key(token) {
            return false;
        }
        if st.epoch > 0 && extract_token_epoch(&payload) < st.epoch {
            return false;
        }
    }
    true
}

fn revoke_session_token(secret: &str, token: &str) {
    let now = chrono::Utc::now().timestamp();
    if let Ok(mut map) = auth_guard().lock() {
        let st = map.entry(secret.to_string()).or_default();
        st.revoked_tokens.retain(|_, exp| *exp > now);
        if st.revoked_tokens.len() >= 1024 {
            st.revoked_tokens.clear();
        }
        st.revoked_tokens
            .insert(token.to_string(), now + SESSION_TTL_SECS);
    }
}

fn bump_session_epoch(secret: &str) {
    if let Ok(mut map) = auth_guard().lock() {
        let st = map.entry(secret.to_string()).or_default();
        st.epoch = st.epoch.saturating_add(1);
    }
}

fn extract_client_ip(headers: &HeaderMap, extensions: &Extensions) -> String {
    if let Some(ConnectInfo(addr)) = extensions.get::<ConnectInfo<SocketAddr>>() {
        return addr.ip().to_string();
    }
    if let Some(xff) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return xff.to_string();
    }
    if let Some(xri) = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return xri.to_string();
    }
    "direct".to_string()
}

fn check_login_rate_limit(secret: &str, ip: &str, now: i64) -> Option<i64> {
    let Ok(mut map) = auth_guard().lock() else {
        return None;
    };
    let st = map.get_mut(secret)?;
    let entry = st.login_attempts.get(ip)?;
    if entry.blocked_until > now {
        Some(entry.blocked_until - now)
    } else {
        None
    }
}

fn record_login_failure(secret: &str, ip: &str, now: i64) -> Option<i64> {
    let Ok(mut map) = auth_guard().lock() else {
        return None;
    };
    let st = map.entry(secret.to_string()).or_default();
    if st.login_attempts.len() >= 256 {
        st.login_attempts
            .retain(|_, v| v.blocked_until > now || (now - v.first_fail_at) <= LOGIN_WINDOW_SECS);
    }
    let entry = st.login_attempts.entry(ip.to_string()).or_default();
    if entry.first_fail_at == 0 || (now - entry.first_fail_at) > LOGIN_WINDOW_SECS {
        entry.fails = 0;
        entry.first_fail_at = now;
        entry.blocked_until = 0;
    }
    entry.fails = entry.fails.saturating_add(1);
    if entry.fails >= LOGIN_MAX_FAILS {
        entry.blocked_until = now + LOGIN_BLOCK_SECS;
        return Some(LOGIN_BLOCK_SECS);
    }
    None
}

fn clear_login_failures(secret: &str, ip: &str) {
    if let Ok(mut map) = auth_guard().lock()
        && let Some(st) = map.get_mut(secret)
    {
        st.login_attempts.remove(ip);
    }
}

fn extract_session_cookie_from_headers(headers: &HeaderMap) -> Option<String> {
    let hdr = headers.get(COOKIE)?.to_str().ok()?;
    for part in hdr.split(';') {
        if let Some((k, v)) = part.trim().split_once('=')
            && k.trim() == SESSION_COOKIE_NAME
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn extract_session_cookie(req: &Request) -> Option<String> {
    extract_session_cookie_from_headers(req.headers())
}

fn extract_query_param(query: Option<&str>, key_name: &str) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key_name
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// Validates a Roblox Bridge key passed via `x-roblox-key` header or `?key=` query parameter.
pub fn has_valid_roblox_bridge_key(
    state: &AppState,
    headers: &HeaderMap,
    query: Option<&str>,
) -> bool {
    let expected = state.roblox_bridge_key();
    if expected.is_empty() {
        return false;
    }
    let provided = headers
        .get("x-roblox-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| extract_query_param(query, "key"));
    let Some(provided) = provided else {
        return false;
    };
    p9x_core::util::constant_time_eq(provided.as_bytes(), expected.as_bytes())
}

/// Authorizes Roblox Bridge endpoints (`/api/roblox/poll`, `/api/roblox/avatar`):
/// requires either a valid Bridge token (`x-roblox-key` / `?key=`) OR an active PIN panel session.
/// Never leaves these endpoints open without credentials.
pub fn is_roblox_authorized(
    state: &AppState,
    headers: &HeaderMap,
    query: Option<&str>,
) -> bool {
    if has_valid_roblox_bridge_key(state, headers, query) {
        return true;
    }
    if state.store.is_pin_enabled()
        && let Some(tok) = extract_session_cookie_from_headers(headers)
        && let Ok(secret) = state.store.session_secret()
        && verify_active_session(&secret, &tok)
    {
        return true;
    }
    false
}

fn is_roblox_bridge_endpoint(path: &str) -> bool {
    matches!(path, "/api/roblox/poll" | "/api/roblox/avatar")
}

fn is_public_api_path(path: &str) -> bool {
    matches!(
        path,
        "/api/auth/status"
            | "/api/auth/login"
            | "/api/auth/logout"
            | "/api/overlay/events"
            | "/oauth/youtube/callback"
    )
}

/// Enforces PIN sessions for API calls and private media served from disk.
pub async fn require_auth(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if is_roblox_bridge_endpoint(path) {
        if is_roblox_authorized(&state, req.headers(), req.uri().query()) {
            return next.run(req).await;
        }
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "ok": false,
                "success": false,
                "authRequired": true,
                "error": "Token Roblox Bridge o sesión PIN requerida"
            })),
        )
            .into_response();
    }
    let private_media = [
        "/clips-assets",
        "/kids-shorts-videos",
        "/remotion-qa-stills",
        "/dance-music",
    ]
    .iter()
    .any(|prefix| {
        path.strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    });
    if (!path.starts_with("/api/") && !private_media)
        || is_public_api_path(path)
        || !state.store.is_pin_enabled()
    {
        return next.run(req).await;
    }

    if let Some(tok) = extract_session_cookie(&req)
        && let Ok(secret) = state.store.session_secret()
        && verify_active_session(&secret, &tok)
    {
        return next.run(req).await;
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({
            "ok": false,
            "success": false,
            "authRequired": true,
            "error": "Autenticación PIN requerida"
        })),
    )
        .into_response()
}

pub async fn auth_status(State(state): State<AppState>, req: Request) -> Json<serde_json::Value> {
    let pin_enabled = state.store.is_pin_enabled();
    let env_locked = is_admin_pin_env_locked();
    let authenticated = if !pin_enabled {
        true
    } else if let Some(tok) = extract_session_cookie(&req)
        && let Ok(secret) = state.store.session_secret()
    {
        verify_active_session(&secret, &tok)
    } else {
        false
    };
    Json(serde_json::json!({
        "ok": true,
        "success": true,
        "pinEnabled": pin_enabled,
        "envLocked": env_locked,
        "authenticated": authenticated
    }))
}

#[derive(Deserialize)]
pub struct LoginPayload {
    #[serde(default)]
    pub pin: String,
}

pub async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    extensions: Extensions,
    Json(body): Json<LoginPayload>,
) -> ApiResult<Response> {
    let secret = state.store.session_secret()?;
    let client_ip = extract_client_ip(&headers, &extensions);
    let now = chrono::Utc::now().timestamp();

    if let Some(retry_after) = check_login_rate_limit(&secret, &client_ip, now) {
        let mut resp = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({
                "ok": false,
                "success": false,
                "error": format!("Demasiados intentos de PIN. Intenta de nuevo en {retry_after}s."),
                "retryAfterSec": retry_after
            })),
        )
            .into_response();
        if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
            resp.headers_mut().insert(RETRY_AFTER, val);
        }
        return Ok(resp);
    }

    if !state.store.verify_pin(&body.pin) {
        if let Some(retry_after) = record_login_failure(&secret, &client_ip, now) {
            let mut resp = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({
                    "ok": false,
                    "success": false,
                    "error": format!("Demasiados intentos fallidos de PIN. Bloqueado {retry_after}s."),
                    "retryAfterSec": retry_after
                })),
            )
                .into_response();
            if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
                resp.headers_mut().insert(RETRY_AFTER, val);
            }
            return Ok(resp);
        }
        return Err(ApiError(P9xError::Unauthorized("PIN incorrecto".into())));
    }

    clear_login_failures(&secret, &client_ip);
    let cookie = issue_session_cookie(&secret)?;
    let mut resp =
        Json(serde_json::json!({ "ok": true, "success": true, "authenticated": true }))
            .into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn auth_logout(State(state): State<AppState>, req: Request) -> Response {
    if let Some(tok) = extract_session_cookie(&req)
        && let Ok(secret) = state.store.session_secret()
    {
        revoke_session_token(&secret, &tok);
    }
    let mut resp = Json(serde_json::json!({ "ok": true, "success": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&format!(
        "{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0"
    )) {
        resp.headers_mut().insert(SET_COOKIE, val);
    }
    resp
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetPinPayload {
    #[serde(default)]
    pub pin: Option<String>,
    #[serde(default)]
    pub current_pin: Option<String>,
    #[serde(default)]
    pub new_pin: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

pub async fn auth_set_pin(
    State(state): State<AppState>,
    Json(body): Json<SetPinPayload>,
) -> ApiResult<Response> {
    if is_admin_pin_env_locked() {
        return Err(ApiError(P9xError::BadRequest(
            "El PIN está gestionado por la variable de entorno ADMIN_PIN.".into(),
        )));
    }
    if let Some(ref current) = body.current_pin
        && state.store.is_pin_enabled()
        && !state.store.verify_pin(current)
    {
        return Err(ApiError(P9xError::Unauthorized(
            "PIN actual incorrecto".into(),
        )));
    }

    let chosen_pin = body
        .pin
        .as_deref()
        .or(body.new_pin.as_deref())
        .map(str::trim);
    let disable = body.enabled == Some(false) || chosen_pin.is_none_or(str::is_empty);

    let secret = state.store.session_secret()?;
    let cookie = if disable {
        state.store.set_pin(None)?;
        bump_session_epoch(&secret);
        format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
    } else {
        let pin_val = chosen_pin.unwrap_or_default();
        if pin_val.chars().count() < 4 {
            return Err(ApiError(P9xError::BadRequest(
                "El PIN debe tener al menos 4 caracteres.".into(),
            )));
        }
        state.store.set_pin(Some(pin_val))?;
        bump_session_epoch(&secret);
        issue_session_cookie(&secret)?
    };

    let mut resp = Json(serde_json::json!({
        "ok": true,
        "success": true,
        "pinEnabled": state.store.is_pin_enabled()
    }))
    .into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn bootstrap(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(state.build_bootstrap_payload_async().await)
}

pub async fn config_export(State(state): State<AppState>) -> Response {
    let payload = state.store.export_config_json();
    let body = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into());
    let mut resp = (StatusCode::OK, body).into_response();
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    resp.headers_mut().insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"p9x-config-export.json\""),
    );
    resp
}

pub async fn config_import(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let raw_cfg = body.get("config").cloned().unwrap_or(body);
    let parsed: AppConfig = serde_json::from_value(raw_cfg)
        .map_err(|e| ApiError(P9xError::BadRequest(format!("Config inválida: {e}"))))?;
    state.store.import_config(parsed)?;
    Ok(Json(serde_json::json!({ "ok": true, "success": true })))
}

#[cfg(test)]
mod security_tests {
    use crate::{AppPaths, AppState, build_app};
    use serde_json::json;
    use std::net::SocketAddr;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::time::timeout;

    async fn raw_http(
        addr: SocketAddr,
        method: &str,
        path: &str,
        cookie: Option<&str>,
        body: &str,
    ) -> (u16, String, String) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let cookie_hdr = cookie
            .map(|c| format!("Cookie: {c}\r\n"))
            .unwrap_or_default();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{cookie_hdr}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut resp = String::new();
        timeout(Duration::from_secs(5), stream.read_to_string(&mut resp))
            .await
            .unwrap()
            .unwrap();
        let (headers, body) = resp.split_once("\r\n\r\n").unwrap();
        let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, headers.to_string(), body.to_string())
    }

    fn extract_set_cookie_pair(headers: &str) -> Option<String> {
        for line in headers.lines() {
            if let Some((k, v)) = line.split_once(':')
                && k.eq_ignore_ascii_case("set-cookie")
            {
                return v.trim().split(';').next().map(|s| s.trim().to_string());
            }
        }
        None
    }

    #[tokio::test]
    async fn pin_contract_revocation_rate_limit_private_dance_music_and_redacted_export() {
        let root = std::env::temp_dir().join(p9x_core::short_id("p9x-auth-sec"));
        let mut paths = AppPaths::new(&root);
        paths.kids_shorts_base_dir = root.join("kids");
        std::fs::create_dir_all(&paths.dance_music_dir).unwrap();
        std::fs::write(paths.dance_music_dir.join("track.mp3"), b"ID3test").unwrap();

        let state = AppState::bootstrap(paths.clone()).unwrap();
        state
            .store
            .update_config(|cfg| {
                cfg.alerts_config.euler_sign_api_key = "top_secret_euler".into();
                Ok(())
            })
            .unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, build_app(state)).await.unwrap();
        });

        // 1. Set initial PIN via UI payload `{ "pin": "4321" }` -> succeeds & issues cookie
        let (st, hdrs, body) = raw_http(addr, "POST", "/api/auth/pin", None, r#"{"pin":"4321"}"#).await;
        assert_eq!(st, 200, "initial set pin failed: {body}");
        let j: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(j["pinEnabled"], true);
        let cookie1 = extract_set_cookie_pair(&hdrs).expect("expected Set-Cookie after setting PIN");

        // 2. Unauthenticated access to /dance-music/* and /api/auth/pin MUST be 401
        let (st, _, _) = raw_http(addr, "GET", "/dance-music/track.mp3", None, "").await;
        assert_eq!(st, 401);
        let (st, _, _) = raw_http(addr, "POST", "/api/auth/pin", None, r#"{"pin":""}"#).await;
        assert_eq!(st, 401);

        // 3. Authenticated access to /dance-music/track.mp3 succeeds
        let (st, _, _) = raw_http(addr, "GET", "/dance-music/track.mp3", Some(&cookie1), "").await;
        assert_eq!(st, 200);

        // 4. Config export has Content-Disposition attachment and redacts secrets
        let (st, hdrs, body) = raw_http(addr, "GET", "/api/config/export", Some(&cookie1), "").await;
        assert_eq!(st, 200);
        assert!(
            hdrs.to_ascii_lowercase()
                .contains("content-disposition: attachment; filename=\"p9x-config-export.json\""),
            "missing Content-Disposition: {hdrs}"
        );
        assert!(!body.contains("top_secret_euler"));

        // 5. Logout revokes cookie1 immediately
        let (st, _, _) = raw_http(addr, "POST", "/api/auth/logout", Some(&cookie1), "{}").await;
        assert_eq!(st, 200);
        let (st, _, _) = raw_http(addr, "GET", "/dance-music/track.mp3", Some(&cookie1), "").await;
        assert_eq!(st, 401, "revoked session cookie must be rejected");

        // 6. Login rate-limiting: 4 failures -> 401, 5th failure -> 429 with Retry-After
        for attempt in 1..=4 {
            let (st, _, _) = raw_http(addr, "POST", "/api/auth/login", None, r#"{"pin":"0000"}"#).await;
            assert_eq!(st, 401, "attempt {attempt} should return 401");
        }
        let (st, hdrs, _) = raw_http(addr, "POST", "/api/auth/login", None, r#"{"pin":"0000"}"#).await;
        assert_eq!(st, 429, "5th failed login should trigger 429");
        assert!(hdrs.to_ascii_lowercase().contains("retry-after:"));
        // Even correct PIN is blocked during cooldown
        let (st, _, _) = raw_http(addr, "POST", "/api/auth/login", None, r#"{"pin":"4321"}"#).await;
        assert_eq!(st, 429);

        // 7. Changing PIN with valid session (via fresh X-Forwarded-For IP) rotates session epoch
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let req = format!(
            "POST /api/auth/login HTTP/1.1\r\nHost: {addr}\r\nX-Forwarded-For: 198.51.100.77\r\nContent-Type: application/json\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{{\"pin\":\"4321\"}}"
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).await.unwrap();
        let (hdrs, _) = resp.split_once("\r\n\r\n").unwrap();
        let cookie2 = extract_set_cookie_pair(hdrs).expect("login cookie2");

        let (st, hdrs, body) = raw_http(
            addr,
            "POST",
            "/api/auth/pin",
            Some(&cookie2),
            &json!({"pin": "5678"}).to_string(),
        )
        .await;
        assert_eq!(st, 200, "change pin failed: {body}");
        let cookie3 = extract_set_cookie_pair(&hdrs).expect("cookie3");
        // cookie2 revoked by epoch rotation, cookie3 works
        let (st, _, _) = raw_http(addr, "GET", "/dance-music/track.mp3", Some(&cookie2), "").await;
        assert_eq!(st, 401);
        let (st, _, _) = raw_http(addr, "GET", "/dance-music/track.mp3", Some(&cookie3), "").await;
        assert_eq!(st, 200);

        server.abort();
        let _ = std::fs::remove_dir_all(root);
    }
}
