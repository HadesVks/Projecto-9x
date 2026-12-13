use crate::state::{ApiError, ApiResult, AppState};
use axum::extract::{Request, State};
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use p9x_core::{AppConfig, P9xError, sign_session_token, verify_session_token};
use serde::Deserialize;

const SESSION_COOKIE_NAME: &str = "p9x_session";

fn extract_session_cookie(req: &Request) -> Option<String> {
    let hdr = req.headers().get(COOKIE)?.to_str().ok()?;
    for part in hdr.split(';') {
        if let Some((k, v)) = part.trim().split_once('=')
            && k.trim() == SESSION_COOKIE_NAME
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn is_public_api_path(path: &str) -> bool {
    matches!(
        path,
        "/api/auth/status"
            | "/api/auth/login"
            | "/api/auth/logout"
            | "/api/auth/pin"
            | "/api/overlay/events"
            | "/api/roblox/poll"
            | "/api/roblox/avatar"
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
    let private_media = ["/clips-assets", "/kids-shorts-videos", "/remotion-qa-stills"]
        .iter()
        .any(|prefix| path.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')));
    if (!path.starts_with("/api/") && !private_media) || is_public_api_path(path) || !state.store.is_pin_enabled() {
        return next.run(req).await;
    }

    if let Some(tok) = extract_session_cookie(&req)
        && let Ok(secret) = state.store.session_secret()
        && verify_session_token(&secret, &tok).is_some()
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
    let authenticated = if !pin_enabled {
        true
    } else if let Some(tok) = extract_session_cookie(&req)
        && let Ok(secret) = state.store.session_secret()
    {
        verify_session_token(&secret, &tok).is_some()
    } else {
        false
    };
    Json(serde_json::json!({
        "ok": true,
        "success": true,
        "pinEnabled": pin_enabled,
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
    Json(body): Json<LoginPayload>,
) -> ApiResult<Response> {
    if !state.store.verify_pin(&body.pin) {
        return Err(ApiError(P9xError::Unauthorized("PIN incorrecto".into())));
    }
    let secret = state.store.session_secret()?;
    let payload = format!("admin:{}", chrono::Utc::now().timestamp());
    let token = sign_session_token(&secret, &payload)?;
    let cookie = format!("{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age=604800");
    let mut resp = Json(serde_json::json!({ "ok": true, "success": true, "authenticated": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn auth_logout() -> Response {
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
    pub current_pin: String,
    #[serde(default)]
    pub new_pin: String,
    #[serde(default)]
    pub enabled: Option<bool>,
}

pub async fn auth_set_pin(
    State(state): State<AppState>,
    Json(body): Json<SetPinPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if state.store.is_pin_enabled() && !state.store.verify_pin(&body.current_pin) {
        return Err(ApiError(P9xError::Unauthorized(
            "PIN actual incorrecto".into(),
        )));
    }
    if body.enabled == Some(false) || body.new_pin.trim().is_empty() {
        state.store.set_pin(None)?;
    } else {
        state.store.set_pin(Some(&body.new_pin))?;
    }
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "pinEnabled": state.store.is_pin_enabled()
    })))
}

pub async fn bootstrap(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(state.build_bootstrap_payload())
}

pub async fn config_export(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(state.store.export_config_json())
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
