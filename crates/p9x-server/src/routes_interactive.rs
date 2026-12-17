use crate::roblox_ingest::RobloxGoLiveRequest;
use crate::state::{ApiError, ApiResult, AppState};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, HOST};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use p9x_core::{
    DEFAULT_LAUNCHER_HOST, DEFAULT_LAUNCHER_PLACE_ID, DEFAULT_LAUNCHER_PORT, FailureReason,
    IsolationMode, LauncherQuality, P9xError, StageMetricRecord, StageOutcome, TtsConfig,
    TtsSynthesizeRequest, WindowsLauncherOptions, WorkerRuntime, WorkerStage, atomic_write_bytes,
    render_windows_launcher_bat, validate_batch_host, validate_place_id,
};
use p9x_interactive::GiftDonationInput;
use std::collections::HashMap;
use std::fs;

pub fn router() -> Router<AppState> {
    Router::new()
        // Alerts (15 routes)
        .route("/api/alerts", get(alerts_get))
        .route("/api/alerts/config", patch(alerts_patch_config))
        .route("/api/alerts/search", get(alerts_search))
        .route("/api/alerts/gifs/import-url", post(alerts_import_gif_url))
        .route("/api/alerts/gifs", post(alerts_upload_gif))
        .route("/api/alerts/gifs/{id}", patch(alerts_patch_gif).delete(alerts_delete_gif))
        .route("/api/alerts/sounds", post(alerts_upload_sound))
        .route("/api/alerts/sounds/{filename}", delete(alerts_delete_sound))
        .route("/api/alerts/rules", post(alerts_create_rule))
        .route("/api/alerts/rules/{id}", put(alerts_update_rule).delete(alerts_delete_rule))
        .route("/api/alerts/test", post(alerts_test))
        .route("/api/alerts/connect", post(alerts_connect))
        .route("/api/alerts/disconnect", post(alerts_disconnect))
        .route("/api/alerts/clear", post(alerts_clear))
        // Roblox (14 routes)
        .route("/api/roblox/poll", get(roblox_poll))
        .route("/api/roblox/avatar", get(roblox_avatar))
        .route("/api/roblox/state", get(roblox_state))
        .route("/api/roblox/ingest", get(roblox_ingest))
        .route("/api/roblox/go-live", post(roblox_go_live))
        .route("/api/roblox/stop-live", post(roblox_stop_live))
        .route("/api/roblox/launcher.bat", get(roblox_launcher_bat))
        .route("/api/roblox/config", patch(roblox_patch_config))
        .route("/api/roblox/clear-shield", post(roblox_clear_shield))
        .route("/api/roblox/camera-focus", post(roblox_camera_focus))
        .route("/api/roblox/stage", post(roblox_stage))
        .route("/api/roblox/connect", post(roblox_connect))
        .route("/api/roblox/disconnect", post(roblox_disconnect))
        .route("/api/roblox/test", post(roblox_test))
        // TTS & Voice Studio (8 routes)
        .route("/api/tts/state", get(tts_state))
        .route("/api/tts/config", patch(tts_patch_config))
        .route("/api/tts/speak", post(tts_speak))
        .route("/api/voice-studio/voices", get(voice_studio_voices))
        .route("/api/voice-studio/synthesize", post(voice_studio_synthesize))
        .route("/api/voice-studio/audio/{filename}", get(voice_studio_audio))
        .route("/api/voice-studio/clone", post(voice_studio_clone))
        .route("/api/voice-studio/voices/{slug}", delete(voice_studio_delete_voice))
        // Warmup (4 routes)
        .route("/api/warmup/status", get(warmup_status))
        .route("/api/warmup/config", post(warmup_config))
        .route("/api/warmup/run/{account_id}", post(warmup_run))
        .route("/api/warmup/reset-cooldown/{account_id}", post(warmup_reset_cooldown))
        // RapidAPI signer budget telemetry
        .route("/api/system/signer-budget", get(system_signer_budget))
}

async fn system_signer_budget(State(state): State<AppState>) -> Json<serde_json::Value> {
    let store = p9x_core::RapidApiQuotaStore::new(state.paths.rapidapi_quota_json.clone());
    let policy = p9x_core::RapidApiBudgetPolicy::default();
    Json(store.telemetry_snapshot(&policy))
}

// ── Alerts ───────────────────────────────────────────────────────────────────

async fn alerts_get(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ok": true,
        "config": state.alerts.get_config_safe(),
        "status": state.alerts.get_status_snapshot(),
        "sounds": state.alerts.list_sounds(),
    }))
}

async fn alerts_patch_config(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.alerts.update_config(&body)?;
    Ok(Json(serde_json::json!({ "ok": true, "config": updated })))
}

async fn alerts_search(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let query = q.get("q").map(String::as_str).unwrap_or("gamer");
    let source = q.get("source").map(String::as_str).unwrap_or("all");
    let items = state.alerts.search_online_gifs(query, source, 24).await?;
    Ok(Json(serde_json::json!({ "ok": true, "items": items })))
}

async fn alerts_import_gif_url(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let url = body.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let name = body.get("name").and_then(|v| v.as_str());
    let gif = state.alerts.import_gif_from_url(url, name).await?;
    Ok(Json(serde_json::json!({ "ok": true, "gif": gif })))
}

fn validate_alert_upload_filename(
    raw: &str,
    allowed_exts: &[&str],
    label: &str,
) -> p9x_core::P9xResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(P9xError::BadRequest(format!(
            "Nombre de archivo de {label} inválido."
        )));
    }
    let ext = std::path::Path::new(trimmed)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed_exts.iter().any(|e| *e == ext) {
        return Err(P9xError::BadRequest(format!(
            "Extensión de {label} no permitida: .{ext}"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_data_base64(raw: &str) -> p9x_core::P9xResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(P9xError::BadRequest("Falta el campo 'dataBase64'.".into()));
    }
    let payload = if let Some(rest) = trimmed.strip_prefix("data:") {
        let Some((meta, b64)) = rest.split_once(',') else {
            return Err(P9xError::BadRequest(
                "Prefijo data URI malformado en 'dataBase64'.".into(),
            ));
        };
        if !meta.to_ascii_lowercase().ends_with(";base64") {
            return Err(P9xError::BadRequest(
                "El data URI debe usar codificación ';base64'.".into(),
            ));
        }
        b64.trim()
    } else {
        trimmed
    };
    if payload.is_empty() || BASE64.decode(payload).is_err() {
        return Err(P9xError::BadRequest("Base64 inválido.".into()));
    }
    Ok(trimmed.to_string())
}

async fn alerts_upload_gif(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    bytes: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let ct = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let looks_json = ct.contains("application/json")
        || bytes.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{');
    let gif = if looks_json {
        let body: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| P9xError::BadRequest("Payload JSON de GIF inválido.".into()))?;
        let raw_filename = body
            .get("filename")
            .and_then(|v| v.as_str())
            .or_else(|| q.get("filename").map(String::as_str))
            .unwrap_or("uploaded.gif");
        let safe_filename =
            validate_alert_upload_filename(raw_filename, &["gif", "webp", "png", "jpg", "jpeg"], "GIF")?;
        let display_name = body
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&safe_filename);
        let data_b64 = validate_data_base64(
            body.get("dataBase64").and_then(|v| v.as_str()).unwrap_or(""),
        )?;
        state
            .alerts
            .add_gif(Some(display_name), Some(&safe_filename), &data_b64)
            .await?
    } else {
        if bytes.is_empty() {
            return Err(P9xError::BadRequest("Archivo GIF vacío.".into()).into());
        }
        let raw_name = q
            .get("filename")
            .or_else(|| q.get("name"))
            .map(String::as_str)
            .unwrap_or("uploaded.gif");
        let safe_name =
            validate_alert_upload_filename(raw_name, &["gif", "webp", "png", "jpg", "jpeg"], "GIF")?;
        let b64 = BASE64.encode(&bytes);
        state
            .alerts
            .add_gif(Some(&safe_name), Some(&safe_name), &b64)
            .await?
    };
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "gif": gif,
        "config": state.alerts.get_config_safe(),
    })))
}

async fn alerts_patch_gif(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let name = body.get("name").and_then(|v| v.as_str());
    let enabled = body.get("enabled").and_then(|v| v.as_bool());
    let gif = state.alerts.update_gif(&id, name, enabled)?;
    Ok(Json(serde_json::json!({ "ok": true, "gif": gif })))
}

async fn alerts_delete_gif(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    state.alerts.delete_gif(&id)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn alerts_upload_sound(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    bytes: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let ct = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let looks_json = ct.contains("application/json")
        || bytes.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{');
    let asset = if looks_json {
        let body: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| P9xError::BadRequest("Payload JSON de sonido inválido.".into()))?;
        let raw_filename = body
            .get("filename")
            .and_then(|v| v.as_str())
            .or_else(|| q.get("filename").map(String::as_str))
            .unwrap_or("alert.mp3");
        let safe_filename = validate_alert_upload_filename(
            raw_filename,
            &["mp3", "wav", "ogg", "m4a", "webm"],
            "audio de alerta",
        )?;
        let data_b64 = validate_data_base64(
            body.get("dataBase64").and_then(|v| v.as_str()).unwrap_or(""),
        )?;
        state.alerts.add_sound(&safe_filename, &data_b64)?
    } else {
        if bytes.is_empty() {
            return Err(P9xError::BadRequest("Archivo de audio vacío.".into()).into());
        }
        let raw_name = q
            .get("filename")
            .map(String::as_str)
            .unwrap_or("alert.mp3");
        let safe_name = validate_alert_upload_filename(
            raw_name,
            &["mp3", "wav", "ogg", "m4a", "webm"],
            "audio de alerta",
        )?;
        let b64 = BASE64.encode(&bytes);
        state.alerts.add_sound(&safe_name, &b64)?
    };
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "sound": asset,
        "sounds": state.alerts.list_sounds(),
        "config": state.alerts.get_config_safe(),
    })))
}

async fn alerts_delete_sound(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
        return Err(P9xError::BadRequest("Nombre de archivo de audio inválido.".into()).into());
    }
    let candidate = state.paths.alerts_sounds_dir.join(&filename);
    if fs::symlink_metadata(&candidate).is_ok() {
        let _ = p9x_core::util::ensure_existing_path_within(
            &state.paths.alerts_sounds_dir,
            &candidate,
        )?;
    }
    state.alerts.delete_sound(&filename)?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "deleted": filename,
        "sounds": state.alerts.list_sounds(),
        "config": state.alerts.get_config_safe(),
    })))
}

async fn alerts_create_rule(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let rule = state.alerts.upsert_rule(&body, None)?;
    Ok(Json(serde_json::json!({ "ok": true, "rule": rule })))
}

async fn alerts_update_rule(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let rule = state.alerts.upsert_rule(&body, Some(&id))?;
    Ok(Json(serde_json::json!({ "ok": true, "rule": rule })))
}

async fn alerts_delete_rule(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    state.alerts.delete_rule(&id)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn alerts_test(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let stream_id = body.get("streamId").and_then(|v| v.as_str()).unwrap_or("default");
    let user = body.get("user").and_then(|v| v.as_str()).unwrap_or("Tester");
    let text = body.get("text").and_then(|v| v.as_str()).unwrap_or("!hola");
    let gif_id = body.get("gifId").and_then(|v| v.as_str());
    let outcome = state.alerts.trigger_test_alert(stream_id, user, text, gif_id);
    Ok(Json(serde_json::json!({ "ok": true, "outcome": outcome })))
}

fn resolve_webcast_sign_url(body: &serde_json::Value) -> Option<String> {
    body["signServerUrl"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            std::env::var("P9X_WEBCAST_SIGN_URL")
                .or_else(|_| std::env::var("TIKTOK_WEBCAST_SIGN_URL"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
}

fn resolve_webcast_sign_api_key(body: &serde_json::Value) -> Option<String> {
    body["signApiKey"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            std::env::var("P9X_ROOM_SIGN_API_KEY")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
}

fn webcast_event_to_live_event(
    stream_id: &str,
    target: &str,
    event: p9x_tiktok::WebcastEvent,
) -> Option<(p9x_interactive::TikTokLiveEvent, Option<String>)> {
    use p9x_tiktok::WebcastEvent;
    let mut live_event = p9x_interactive::TikTokLiveEvent {
        stream_id: stream_id.to_string(),
        target: target.to_string(),
        event_type: String::new(),
        user: String::new(),
        nickname: String::new(),
        avatar_url: String::new(),
        following_count: 0,
        follower_count: 0,
        count: 0,
        text: String::new(),
        gift_id: String::new(),
        gift_name: String::new(),
        coins: 0,
        repeat_count: 0,
        source: "tiktok_webcast".into(),
    };
    let (user_opt, msg_id) = match event {
        WebcastEvent::Chat {
            msg_id,
            user,
            comment,
        } => {
            live_event.event_type = "chat".into();
            live_event.text = comment;
            (Some(user), (!msg_id.is_empty()).then_some(msg_id))
        }
        WebcastEvent::Like {
            msg_id,
            user,
            like_count,
            ..
        } => {
            live_event.event_type = "like".into();
            live_event.count = like_count.max(1) as u64;
            (Some(user), (!msg_id.is_empty()).then_some(msg_id))
        }
        WebcastEvent::Follow { msg_id, user, .. } => {
            live_event.event_type = "follow".into();
            (Some(user), (!msg_id.is_empty()).then_some(msg_id))
        }
        WebcastEvent::Member { msg_id, user, .. } => {
            live_event.event_type = "member".into();
            (Some(user), (!msg_id.is_empty()).then_some(msg_id))
        }
        WebcastEvent::Gift {
            msg_id,
            user,
            gift_id,
            gift_name,
            diamond_count,
            repeat_count,
            ..
        } => {
            live_event.event_type = "gift".into();
            live_event.gift_id = if gift_id > 0 {
                gift_id.to_string()
            } else {
                String::new()
            };
            live_event.gift_name = if gift_name.is_empty() {
                "Gift".to_string()
            } else {
                gift_name
            };
            live_event.coins = diamond_count.max(1) as u64;
            live_event.repeat_count = repeat_count.max(1) as u64;
            (Some(user), (!msg_id.is_empty()).then_some(msg_id))
        }
        WebcastEvent::RoomUser { viewer_count, .. } => {
            live_event.event_type = "viewers".into();
            live_event.count = viewer_count.max(0) as u64;
            (None, None)
        }
        _ => return None,
    };
    if let Some(user) = user_opt {
        let handle = if !user.unique_id.is_empty() {
            user.unique_id
        } else {
            user.nickname.clone()
        };
        let nick = if !user.nickname.is_empty() {
            user.nickname
        } else {
            handle.clone()
        };
        live_event.user = handle;
        live_event.nickname = nick;
        live_event.avatar_url = user.profile_picture_url;
    }
    Some((live_event, msg_id))
}

async fn alerts_connect(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    use p9x_tiktok::{
        RoomEventOutcome, RoomEventProcessor, WebcastConnectOptions, WebcastEvent, connect_webcast,
    };

    let key = body["key"].as_str().unwrap_or("manual").trim().to_string();
    let target = body["target"].as_str().unwrap_or_default().trim().trim_start_matches('@').to_string();
    let room = body["roomId"].as_str().filter(|room| !room.trim().is_empty()).map(|room| room.trim().to_string());
    if key.is_empty() || key.len() > 64 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || target.len() > 64 || !target.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        || room.as_ref().is_some_and(|id| id.len() > 22 || !id.bytes().all(|b| b.is_ascii_digit()))
        || (target.is_empty() && room.is_none())
    {
        return Err(P9xError::BadRequest("Indica un usuario TikTok o un roomId válido.".into()).into());
    }
    if key == "roblox"
        && state
            .roblox_chat
            .try_lock()
            .map_or(true, |guard| guard.is_some())
    {
        return Err(P9xError::Conflict("El chat de Roblox ya está conectado.".into()).into());
    }
    let mut chats = state.manual_chats.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación de chat en curso.".into()))?;
    if chats.len() >= 8 || chats.contains_key(&key)
        || state.alerts.get_status_snapshot().listeners.iter().any(|item| item.key == key)
    {
        return Err(P9xError::Conflict("La clave está en uso o se alcanzó el límite de chats manuales.".into()).into());
    }
    let explicit_sign_url = resolve_webcast_sign_url(&body);
    let sign_api_key = resolve_webcast_sign_api_key(&body);
    let quota_store = std::sync::Arc::new(p9x_core::RapidApiQuotaStore::new(
        state.paths.rapidapi_quota_json.clone(),
    ));
    let options = WebcastConnectOptions {
        unique_id: target.clone(),
        room_id: room,
        cookie_header: None,
        sign_server_url: explicit_sign_url,
        sign_api_key,
        max_reconnects: body["maxReconnects"].as_u64().unwrap_or(0).min(5) as u32,
        reconnect_delay_ms: body["reconnectDelayMs"].as_u64().unwrap_or(1500).clamp(50, 30_000),
        quota_store: Some(quota_store),
        room_info_url_override: None,
    };
    let connection = tokio::time::timeout(std::time::Duration::from_secs(20), connect_webcast(options)).await
        .map_err(|_| {
            tracing::warn!("Chat TikTok: conexión agotó el plazo de 20 segundos");
            P9xError::ServiceUnavailable("TikTok LIVE no respondió a tiempo.".into())
        })?
        .map_err(|error| {
            let detail = error.split(" (https://").next().unwrap_or("error sin detalles");
            tracing::warn!("Chat TikTok: {detail}");
            P9xError::BadGateway(format!("TikTok LIVE no abrió el chat: {detail}"))
        })?;
    let mut events = connection.subscribe();
    let mut roblox_events = (key == "roblox").then(|| state.alerts.subscribe_live_events());
    state.alerts.register_listener(&key, &target, &connection.room_id, false, true)?;
    state.alerts.update_listener_state(&key, "connected", Some(&connection.room_id), None);
    let connection = std::sync::Arc::new(connection);
    chats.insert(key.clone(), connection.clone());
    drop(chats);
    let status = state.alerts.get_status_snapshot();
    let listener = status.listeners.iter().find(|listener| listener.key == key).cloned();
    let roblox_forwarder = if let Some(mut receiver) = roblox_events.take() {
        let bridge = state.roblox.clone();
        let chats = state.manual_chats.clone();
        let active = connection.clone();
        Some(tokio::spawn(async move {
            while let Ok(event) = receiver.recv().await {
                if event.stream_id == "roblox" {
                    let guard = chats.lock().await;
                    if !guard.get("roblox").is_some_and(|current| std::sync::Arc::ptr_eq(current, &active)) {
                        break;
                    }
                    bridge.handle_tiktok_event(&event);
                }
            }
        }))
    } else {
        None
    };
    tokio::spawn(async move {
        let mut processor = RoomEventProcessor::default();
        let mut disconnect_reason: Option<String> = None;
        while disconnect_reason.is_none() {
            match events.recv().await {
                Ok(ev) => {
                    let ev = match processor.process(ev) {
                        RoomEventOutcome::Accepted(e) => e,
                        RoomEventOutcome::DroppedDuplicate | RoomEventOutcome::DroppedStaleCombo => continue,
                    };
                    match ev {
                        WebcastEvent::Reconnecting { reason, .. } => {
                            state.alerts.update_listener_state(
                                &key,
                                "reconnecting",
                                Some(&connection.room_id),
                                Some(&reason),
                            );
                        }
                        WebcastEvent::Connected { room_id } => {
                            state.alerts.update_listener_state(
                                &key,
                                "connected",
                                Some(&room_id),
                                None,
                            );
                        }
                        WebcastEvent::Disconnected { reason } => {
                            disconnect_reason = Some(reason);
                        }
                        WebcastEvent::StreamEnd { room_id } => {
                            disconnect_reason = Some(format!("stream_end:{room_id}"));
                        }
                        WebcastEvent::Error { message } => {
                            disconnect_reason = Some(format!("webcast_error: {message}"));
                        }
                        other => {
                            let is_chat = matches!(other, WebcastEvent::Chat { .. });
                            if (is_chat || key == "roblox")
                                && let Some((live_event, msg_id)) = webcast_event_to_live_event(&key, &target, other)
                            {
                                let chats = state.manual_chats.lock().await;
                                if !chats.get(&key).is_some_and(|current| std::sync::Arc::ptr_eq(current, &connection)) {
                                    break;
                                }
                                state.alerts.ingest_tiktok_event(live_event, msg_id.as_deref());
                            }
                        }
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    disconnect_reason = Some("channel_closed".into());
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!("Chat TikTok ({key}): buffer lagged ({skipped} eventos omitidos)");
                }
            }
        }
        processor.clear();
        connection.disconnect();
        if let Some(forwarder) = roblox_forwarder {
            forwarder.abort();
        }
        let mut chats = state.manual_chats.lock().await;
        if chats.get(&key).is_some_and(|current| std::sync::Arc::ptr_eq(current, &connection)) {
            chats.remove(&key);
            state.alerts.update_listener_state(
                &key,
                "disconnected",
                None,
                disconnect_reason.as_deref(),
            );
            state.alerts.disconnect_chat(&key);
        }
    });
    Ok(Json(serde_json::json!({ "success": true, "listener": listener, "status": status })))
}

async fn alerts_disconnect(
    State(state): State<AppState>,
    body: Option<Json<serde_json::Value>>,
) -> Json<serde_json::Value> {
    let key = body.as_ref()
        .and_then(|Json(body)| body.get("key"))
        .and_then(|value| value.as_str())
        .unwrap_or("manual");
    let mut chats = state.manual_chats.lock().await;
    if let Some(connection) = chats.remove(key) {
        connection.disconnect();
    }
    drop(chats);
    if key == "roblox" {
        let mut active = state.roblox_chat.lock().await;
        if let Some(stop) = active.take() {
            state
                .roblox_chat_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = stop.send(());
        }
        state.roblox.disconnect_streamlabs();
    }
    let disconnected = state.alerts.disconnect_chat(key);
    Json(serde_json::json!({
        "ok": true, "success": true, "disconnected": disconnected,
        "status": state.alerts.get_status_snapshot(),
    }))
}

async fn alerts_clear(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let target = body.get("streamId").or_else(|| body.get("target"))
        .and_then(|v| v.as_str()).unwrap_or("preview");
    state.alerts.clear_target_alerts(target);
    Json(serde_json::json!({ "ok": true }))
}

// ── Roblox ───────────────────────────────────────────────────────────────────

async fn roblox_poll(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    if !crate::auth::is_roblox_authorized(&state, &headers, uri.query()) {
        return Err(ApiError(P9xError::Unauthorized(
            "Token Roblox Bridge o sesión PIN requerida.".into(),
        )));
    }
    let since_seq = q.get("since").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let wait_ms = q.get("waitMs").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0).min(15_000);
    if wait_ms > 0 {
        state.roblox.wait_for_poll_change(since_seq, wait_ms).await;
    }
    Ok(Json(state.roblox.get_poll_payload(since_seq)))
}

async fn roblox_avatar(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    if !crate::auth::is_roblox_authorized(&state, &headers, uri.query()) {
        return Err(ApiError(P9xError::Unauthorized(
            "Token Roblox Bridge o sesión PIN requerida.".into(),
        )));
    }
    let user = q
        .get("user")
        .or_else(|| q.get("url"))
        .map(String::as_str)
        .map(str::trim)
        .unwrap_or("");
    if user.is_empty() {
        return Err(ApiError(P9xError::BadRequest(
            "Falta el parámetro 'user' para el avatar.".into(),
        )));
    }
    let res = state
        .roblox
        .get_avatar_rgba_base64(user)
        .await
        .ok_or_else(|| ApiError(P9xError::NotFound("Avatar no disponible".into())))?;
    let mut payload = serde_json::to_value(res).unwrap_or_default();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".into(), serde_json::json!(true));
    }
    Ok(Json(payload))
}

async fn roblox_state(State(state): State<AppState>) -> Json<serde_json::Value> {
    let mut payload = serde_json::to_value(state.roblox.get_state_snapshot()).unwrap_or_default();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "chatMetrics".into(),
            serde_json::to_value(state.roblox.chat_metrics_snapshot()).unwrap_or_default(),
        );
    }
    Json(payload)
}

async fn roblox_ingest(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(state.roblox_ingest.status_json())
}

async fn roblox_go_live(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let account_id = body
        .get("accountId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if account_id.is_empty() {
        return Err(ApiError(P9xError::BadRequest(
            "Selecciona una cuenta destino primero.".into(),
        )));
    }
    let account = state
        .store
        .get_account_raw(account_id)
        .ok_or_else(|| ApiError(P9xError::NotFound(format!("Cuenta '{account_id}' no encontrada"))))?;

    state.roblox_ingest.require_video()?;

    let use_vpn = body.get("useVpn").and_then(|v| v.as_bool());
    let title = body
        .get("tiktokTitle")
        .and_then(|v| v.as_str())
        .unwrap_or("Roblox Dance Live")
        .to_string();
    let layout = body
        .get("layout")
        .and_then(|v| v.as_str())
        .unwrap_or("vertical_letterbox")
        .to_string();
    let quality = body
        .get("quality")
        .and_then(|v| v.as_str())
        .unwrap_or("720p30")
        .to_string();
    let mix_music = body
        .get("mixMusic")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let audio_mode = body
        .get("audioMode")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            if mix_music {
                "web_dj".to_string()
            } else {
                "silent".to_string()
            }
        });
    let encoder = body
        .get("encoder")
        .and_then(|v| v.as_str())
        .unwrap_or("auto")
        .to_string();
    let extra_accounts = body
        .get("extraAccountIds")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|id| !id.is_empty() && *id != account.id)
                .filter_map(|id| state.store.get_account_raw(id))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let music_track = body
        .get("musicTrack")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let music_volume_pct = body
        .get("webMusicVolume")
        .and_then(|v| v.as_u64())
        .unwrap_or(65) as u32;

    // Guardar ajustes activos en RobloxBridge (música, target TikTok)
    let mut cfg_patch = serde_json::Map::new();
    if let Some(target) = body.get("tiktokTarget").and_then(|v| v.as_str())
        && !target.trim().is_empty()
    {
        cfg_patch.insert("tiktokTarget".into(), serde_json::json!(target.trim()));
    }
    if !music_track.is_empty() {
        cfg_patch.insert("webMusicTrack".into(), serde_json::json!(music_track));
    }
    cfg_patch.insert("audioMode".into(), serde_json::json!(audio_mode));
    cfg_patch.insert("webMusicVolume".into(), serde_json::json!(music_volume_pct));
    let music_path = if !music_track.is_empty()
        && !music_track.contains('/')
        && !music_track.contains('\\')
        && !music_track.contains("..")
    {
        Some(state.paths.dance_music_dir.join(&music_track))
    } else {
        None
    };

    let ingest_status = state
        .roblox_ingest
        .start_live(
            state.store.clone(),
            state.tiktok.clone(),
            state.vpn.clone(),
            state.use_vpn,
            RobloxGoLiveRequest {
                account,
                extra_accounts,
                title,
                layout,
                quality,
                audio_mode,
                encoder,
                mix_music,
                music_path,
                music_volume_pct,
                use_vpn,
            },
        )
        .await?;

    state.roblox.update_config(&serde_json::Value::Object(cfg_patch));

    Ok(Json(serde_json::json!({
        "ok": true,
        "live": true,
        "ingest": ingest_status,
        "state": state.roblox.get_state_snapshot(),
    })))
}

async fn roblox_stop_live(State(state): State<AppState>) -> Json<serde_json::Value> {
    state
        .roblox_ingest
        .stop_live(state.tiktok.clone(), state.vpn.clone(), state.use_vpn)
        .await;
    Json(serde_json::json!({
        "ok": true,
        "live": false,
        "ingest": state.roblox_ingest.status_json(),
    }))
}

async fn roblox_launcher_bat(
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let started = std::time::Instant::now();
    let req_host = headers
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| h.split(':').next().unwrap_or("").trim().to_string())
        .unwrap_or_default();

    let host = match q.get("host").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(explicit_host) => match validate_batch_host(explicit_host) {
            Ok(valid) => valid.to_string(),
            Err(err) => return ApiError(err).into_response(),
        },
        None => {
            if !req_host.is_empty()
                && req_host != "localhost"
                && req_host != "127.0.0.1"
                && validate_batch_host(&req_host).is_ok()
            {
                req_host
            } else {
                DEFAULT_LAUNCHER_HOST.to_string()
            }
        }
    };

    let port: u16 = match q.get("port").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(raw_port) => match raw_port.parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => {
                return ApiError(P9xError::BadRequest(
                    "El parámetro 'port' debe ser un entero entre 1 y 65535.".into(),
                ))
                .into_response();
            }
        },
        None => DEFAULT_LAUNCHER_PORT,
    };

    let place_id = match q
        .get("placeId")
        .or_else(|| q.get("place_id"))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        Some(raw_place) => match validate_place_id(raw_place) {
            Ok(valid) => valid.to_string(),
            Err(err) => return ApiError(err).into_response(),
        },
        None => DEFAULT_LAUNCHER_PLACE_ID.to_string(),
    };

    let quality = match LauncherQuality::parse_strict(q.get("quality").map(String::as_str)) {
        Ok(parsed) => parsed,
        Err(err) => return ApiError(err).into_response(),
    };

    let options = WindowsLauncherOptions {
        host,
        port,
        place_id,
        quality,
    };
    let bat = match render_windows_launcher_bat(&options) {
        Ok(script) => script,
        Err(err) => return ApiError(err).into_response(),
    };

    let duration_ms = started.elapsed().as_millis() as u64;
    p9x_core::global_resource_budget().record_metric(StageMetricRecord {
        timestamp: chrono::Utc::now().to_rfc3339(),
        stage: WorkerStage::Spawn,
        runtime: WorkerRuntime::Rust,
        job_name: "roblox.launcher_bat".into(),
        duration_ms,
        queue_wait_ms: 0,
        time_to_first_output_ms: Some(duration_ms),
        external_wait_ms: 0,
        cpu_user_ms: None,
        cpu_sys_ms: None,
        peak_rss_kb: None,
        peak_pss_kb: None,
        temp_bytes: Some(0),
        media_duration_ms: None,
        rtf: None,
        exit_code: Some(0),
        outcome: StageOutcome::Ok,
        failure_reason: FailureReason::Completed,
        isolation_mode: IsolationMode::InProcess,
        reason: None,
    });

    let mut resp = bat.into_bytes().into_response();
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    resp.headers_mut().insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"Iniciar_Roblox_Live.bat\""),
    );
    resp
}

async fn roblox_patch_config(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let updated = state.roblox.update_config(&body);
    Json(serde_json::json!({ "ok": true, "config": updated }))
}

async fn roblox_clear_shield(State(state): State<AppState>) -> Json<serde_json::Value> {
    let snap = state.roblox.clear_current_shield();
    Json(serde_json::json!({ "ok": true, "success": true, "state": snap }))
}

async fn roblox_camera_focus(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let slot = body
        .get("slot")
        .or_else(|| body.get("user"))
        .and_then(|v| v.as_str())
        .unwrap_or("MainDonor");
    let duration_sec = body
        .get("durationSec")
        .or_else(|| body.get("sec"))
        .and_then(|v| v.as_u64())
        .map(|n| n as u32);
    let event = state.roblox.trigger_camera_focus(slot, duration_sec);
    Json(serde_json::json!({
        "ok": true,
        "success": true,
        "event": event,
        "state": state.roblox.get_state_snapshot(),
    }))
}

async fn roblox_stage(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let stage_id = body
        .get("stageId")
        .or_else(|| body.get("mode"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("next");
    let stage_id = stage_id.to_ascii_lowercase();
    let stage_id = match stage_id.as_str() {
        "sunset_beach" => "sunny_beach",
        "auto" | "next" | "cyber_street" | "subway" | "sunny_beach" | "concert_runway" | "park_lake" => &stage_id,
        _ => return Err(P9xError::BadRequest("Ese escenario no está disponible en el Bridge.".into()).into()),
    };
    let event = state.roblox.trigger_stage_change(stage_id);
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "stageId": stage_id,
        "mode": stage_id,
        "event": event,
        "state": state.roblox.get_state_snapshot(),
    })))
}

async fn roblox_connect(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    use p9x_interactive::RobloxChatDispatcher;
    use p9x_tiktok::{
        RoomEventOutcome, RoomEventProcessor, WebcastConnectOptions, WebcastEvent, connect_webcast,
    };
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, BufReader};

    let target = body
        .get("target")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .trim_start_matches('@')
        .to_string();
    let room_override = body
        .get("roomId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    if target.len() > 64
        || !target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        || room_override
            .as_ref()
            .is_some_and(|id| id.len() > 22 || !id.bytes().all(|b| b.is_ascii_digit()))
        || (target.is_empty() && room_override.is_none())
    {
        return Err(P9xError::BadRequest("Indica un usuario TikTok válido.".into()).into());
    }

    let replace_existing = body
        .get("replace")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if replace_existing {
        {
            let mut active = state.roblox_chat.lock().await;
            if let Some(stop) = active.take() {
                state
                    .roblox_chat_generation
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = stop.send(());
            }
        }
        {
            let mut chats = state.manual_chats.lock().await;
            if let Some(connection) = chats.remove("roblox") {
                connection.disconnect();
            }
        }
        state.alerts.disconnect_chat("roblox");
    } else {
        {
            let chats = state
                .manual_chats
                .try_lock()
                .map_err(|_| P9xError::Conflict("Ya hay una operación de chat en curso.".into()))?;
            if chats.contains_key("roblox") {
                return Err(P9xError::Conflict("El chat de Roblox ya está conectado.".into()).into());
            }
        }
    }

    let mut active = state
        .roblox_chat
        .try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación de chat en curso.".into()))?;
    if active.is_some() {
        return Err(P9xError::Conflict("El chat de Roblox ya está conectado.".into()).into());
    }

    let use_node_fallback = body
        .get("backend")
        .and_then(|v| v.as_str())
        .is_some_and(|b| b.eq_ignore_ascii_case("node"))
        || std::env::var("P9X_ROBLOX_CHAT_BACKEND")
            .ok()
            .is_some_and(|v| v.eq_ignore_ascii_case("node"));

    let queue_capacity = body
        .get("queueCapacity")
        .and_then(|v| v.as_u64())
        .unwrap_or(256)
        .clamp(8, 2048) as usize;

    if use_node_fallback {
        let mut child = tokio::process::Command::new("node")
            .arg(state.paths.root.join("roblox_chat_listener.js"))
            .arg(&target)
            .current_dir(&state.paths.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                P9xError::ServiceUnavailable(format!("No se pudo iniciar el conector TikTok: {error}"))
            })?;
        let _child_stdin = child.stdin.take();
        let mut lines = BufReader::new(child.stdout.take().expect("stdout piped")).lines();
        let stderr = child.stderr.take().expect("stderr piped");
        tokio::spawn(async move {
            let mut errors = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = errors.next_line().await {
                tracing::warn!(
                    "Conector TikTok: {}",
                    line.chars().take(240).collect::<String>()
                );
            }
        });
        let room = loop {
            let line = tokio::time::timeout(std::time::Duration::from_secs(20), lines.next_line())
                .await
                .map_err(|_| P9xError::ServiceUnavailable("TikTok LIVE no respondió a tiempo.".into()))?
                .map_err(|error| P9xError::BadGateway(format!("Conector TikTok: {error}")))?
                .ok_or_else(|| {
                    P9xError::BadGateway("El conector TikTok terminó antes de conectar.".into())
                })?;
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            match value["type"].as_str() {
                Some("connected") => break value["roomId"].as_str().unwrap_or("").to_string(),
                Some("error") => {
                    let detail = value["error"].as_str().unwrap_or("Error del conector TikTok");
                    tracing::warn!("Chat TikTok: {detail}");
                    return Err(
                        P9xError::BadGateway(format!("TikTok LIVE no abrió el chat: {detail}")).into(),
                    );
                }
                _ => continue,
            }
        };
        if room.is_empty() {
            return Err(
                P9xError::BadGateway("TikTok no devolvió el identificador de sala.".into()).into(),
            );
        }
        state.alerts.register_listener("roblox", &target, &room, false, true)?;
        state
            .alerts
            .update_listener_state("roblox", "connected", Some(&room), None);
        let telemetry = state.roblox.chat_telemetry();
        telemetry.begin_session("node", &target, &room, queue_capacity);
        let generation = state
            .roblox_chat_generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        *active = Some(stop);
        drop(active);
        let status = state.alerts.get_status_snapshot();
        let roblox_state = state.roblox.get_state_snapshot();
        let chat_metrics = telemetry.snapshot();
        let dispatcher = RobloxChatDispatcher::spawn(
            state.roblox.clone(),
            Some(state.alerts.clone()),
            telemetry.clone(),
            queue_capacity,
        );
        tokio::spawn(async move {
            let _keep_stdin_alive = _child_stdin;
            let mut dedup = p9x_tiktok::RoomEventDeduplicator::default();
            let mut last_error: Option<String> = None;
            loop {
                tokio::select! {
                    _ = &mut stopped => break,
                    next = lines.next_line() => {
                        let Ok(Some(line)) = next else { break };
                        let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                        if json["type"] == "reconnecting" {
                            telemetry.record_reconnect();
                            let reason = json["reason"].as_str().unwrap_or("reconnecting");
                            state.alerts.update_listener_state("roblox", "reconnecting", Some(&room), Some(reason));
                            continue;
                        }
                        if json["type"] == "error" {
                            last_error = json["error"].as_str().map(ToString::to_string);
                            continue;
                        }
                        if json["type"] == "disconnected" { break; }
                        let message_id = json["msgId"].as_str().filter(|id| !id.is_empty()).map(str::to_string);
                        if let Some(ref mid) = message_id {
                            let etype = json["type"].as_str().unwrap_or("event");
                            if !dedup.accept_key(format!("{etype}:{mid}")) {
                                telemetry.record_duplicate_drop();
                                continue;
                            }
                        }
                        json["streamId"] = "roblox".into();
                        json["target"] = target.clone().into();
                        json["source"] = "tiktok_webcast".into();
                        if let Ok(event) = serde_json::from_value::<p9x_interactive::TikTokLiveEvent>(json) {
                            let _ = dispatcher.try_dispatch(event, message_id);
                        }
                    }
                }
            }
            dedup.clear();
            dispatcher.shutdown().await;
            drop(_keep_stdin_alive);
            let _ = child.kill().await;
            let _ = child.wait().await;
            telemetry.end_session(last_error);
            let mut active = state.roblox_chat.lock().await;
            if state
                .roblox_chat_generation
                .load(std::sync::atomic::Ordering::SeqCst)
                == generation
            {
                active.take();
                state.alerts.disconnect_chat("roblox");
            }
        });
        return Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "backend": "node",
            "status": status,
            "state": roblox_state,
            "chatMetrics": chat_metrics,
        })));
    }

    // Native Rust Webcast path (default)
    let started = std::time::Instant::now();
    let explicit_sign_url = resolve_webcast_sign_url(&body);
    let sign_api_key = resolve_webcast_sign_api_key(&body);
    let max_reconnects = body
        .get("maxReconnects")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            std::env::var("P9X_CHAT_MAX_RECONNECTS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(2)
        .min(5) as u32;
    let reconnect_delay_ms = body
        .get("reconnectDelayMs")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            std::env::var("P9X_CHAT_RECONNECT_DELAY_MS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(1500)
        .clamp(20, 30_000);
    let quota_store = std::sync::Arc::new(p9x_core::RapidApiQuotaStore::new(
        state.paths.rapidapi_quota_json.clone(),
    ));
    let options = WebcastConnectOptions {
        unique_id: target.clone(),
        room_id: room_override,
        cookie_header: None,
        sign_server_url: explicit_sign_url,
        sign_api_key,
        max_reconnects,
        reconnect_delay_ms,
        quota_store: Some(quota_store),
        room_info_url_override: None,
    };

    let record_connect_metric = |elapsed: u64,
                                 outcome: StageOutcome,
                                 failure_reason: FailureReason,
                                 exit_code: Option<i32>,
                                 reason: Option<String>| {
        p9x_core::global_resource_budget().record_metric(StageMetricRecord {
            timestamp: chrono::Utc::now().to_rfc3339(),
            stage: WorkerStage::Discovery,
            runtime: WorkerRuntime::Rust,
            job_name: "roblox.webcast_connect".into(),
            duration_ms: elapsed,
            queue_wait_ms: 0,
            time_to_first_output_ms: (outcome == StageOutcome::Ok).then_some(elapsed),
            external_wait_ms: elapsed,
            cpu_user_ms: None,
            cpu_sys_ms: None,
            peak_rss_kb: None,
            peak_pss_kb: None,
            temp_bytes: Some(0),
            media_duration_ms: None,
            rtf: None,
            exit_code,
            outcome,
            failure_reason,
            isolation_mode: IsolationMode::InProcess,
            reason,
        });
    };

    let connection = match tokio::time::timeout(
        std::time::Duration::from_secs(20),
        connect_webcast(options),
    )
    .await
    {
        Ok(Ok(conn)) => {
            record_connect_metric(
                started.elapsed().as_millis() as u64,
                StageOutcome::Ok,
                FailureReason::Completed,
                Some(0),
                None,
            );
            conn
        }
        Ok(Err(error)) => {
            let detail = error
                .split(" (https://")
                .next()
                .unwrap_or("error sin detalles");
            record_connect_metric(
                started.elapsed().as_millis() as u64,
                StageOutcome::Failed,
                FailureReason::ExternalError,
                None,
                Some(detail.to_string()),
            );
            tracing::warn!("Chat TikTok Roblox (Rust): {detail}");
            return Err(
                P9xError::BadGateway(format!("TikTok LIVE no abrió el chat: {detail}")).into(),
            );
        }
        Err(_) => {
            record_connect_metric(
                started.elapsed().as_millis() as u64,
                StageOutcome::Timeout,
                FailureReason::Timeout,
                None,
                Some("webcast connect timeout (20s)".to_string()),
            );
            tracing::warn!("Chat TikTok Roblox (Rust): conexión agotó el plazo de 20 segundos");
            return Err(
                P9xError::ServiceUnavailable("TikTok LIVE no respondió a tiempo.".into()).into(),
            );
        }
    };

    let room = connection.room_id.clone();
    if room.is_empty() {
        connection.disconnect();
        return Err(
            P9xError::BadGateway("TikTok no devolvió el identificador de sala.".into()).into(),
        );
    }

    let mut events = connection.subscribe();
    state
        .alerts
        .register_listener("roblox", &target, &room, false, true)?;
    state
        .alerts
        .update_listener_state("roblox", "connected", Some(&room), None);

    let telemetry = state.roblox.chat_telemetry();
    telemetry.begin_session("rust", &target, &room, queue_capacity);
    let generation = state
        .roblox_chat_generation
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        + 1;
    let (stop, mut stopped) = tokio::sync::oneshot::channel();
    *active = Some(stop);
    drop(active);

    let status = state.alerts.get_status_snapshot();
    let roblox_state = state.roblox.get_state_snapshot();
    let chat_metrics = telemetry.snapshot();
    let dispatcher = RobloxChatDispatcher::spawn(
        state.roblox.clone(),
        Some(state.alerts.clone()),
        telemetry.clone(),
        queue_capacity,
    );

    tokio::spawn(async move {
        let mut processor = RoomEventProcessor::default();
        let disconnect_reason: Option<String> = loop {
            tokio::select! {
                _ = &mut stopped => {
                    break Some("manual".to_string());
                }
                recv = events.recv() => {
                    match recv {
                        Ok(ev) => {
                            let ev = match processor.process(ev) {
                                RoomEventOutcome::Accepted(e) => e,
                                RoomEventOutcome::DroppedDuplicate => {
                                    telemetry.record_duplicate_drop();
                                    continue;
                                }
                                RoomEventOutcome::DroppedStaleCombo => {
                                    telemetry.record_stale_combo_drop();
                                    continue;
                                }
                            };
                            match ev {
                                WebcastEvent::Reconnecting { reason, .. } => {
                                    telemetry.record_reconnect();
                                    state.alerts.update_listener_state(
                                        "roblox",
                                        "reconnecting",
                                        Some(&room),
                                        Some(&reason),
                                    );
                                }
                                WebcastEvent::Connected { room_id } => {
                                    state.alerts.update_listener_state(
                                        "roblox",
                                        "connected",
                                        Some(&room_id),
                                        None,
                                    );
                                }
                                WebcastEvent::Disconnected { reason } => {
                                    break Some(reason);
                                }
                                WebcastEvent::StreamEnd { room_id } => {
                                    break Some(format!("stream_end:{room_id}"));
                                }
                                WebcastEvent::Error { message } => {
                                    telemetry.record_error(message.clone());
                                }
                                other => {
                                    if let Some((live_event, msg_id)) =
                                        webcast_event_to_live_event("roblox", &target, other)
                                    {
                                        let _ = dispatcher.try_dispatch(live_event, msg_id);
                                    }
                                }
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            break Some("channel_closed".to_string());
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                            for _ in 0..skipped {
                                telemetry.record_backpressure_drop();
                            }
                            tracing::warn!(
                                "Chat TikTok Roblox (Rust): buffer lagged ({skipped} eventos omitidos)"
                            );
                        }
                    }
                }
            }
        };
        connection.disconnect();
        connection.wait_closed().await;
        processor.clear();
        dispatcher.shutdown().await;
        let err_opt = disconnect_reason
            .as_deref()
            .filter(|r| !matches!(*r, "manual" | "closed" | "disconnected" | "stream_end"))
            .map(ToString::to_string);
        telemetry.end_session(err_opt);

        let mut active = state.roblox_chat.lock().await;
        if state
            .roblox_chat_generation
            .load(std::sync::atomic::Ordering::SeqCst)
            == generation
        {
            active.take();
            state.alerts.update_listener_state(
                "roblox",
                "disconnected",
                None,
                disconnect_reason.as_deref(),
            );
            state.alerts.disconnect_chat("roblox");
        }
    });

    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "backend": "rust",
        "status": status,
        "state": roblox_state,
        "chatMetrics": chat_metrics,
    })))
}

async fn roblox_disconnect(State(state): State<AppState>) -> Json<serde_json::Value> {
    {
        let mut active = state.roblox_chat.lock().await;
        if let Some(stop) = active.take() {
            state
                .roblox_chat_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = stop.send(());
        }
    }
    {
        let mut chats = state.manual_chats.lock().await;
        if let Some(connection) = chats.remove("roblox") {
            connection.disconnect();
        }
    }
    state.alerts.disconnect_chat("roblox");
    state.roblox.disconnect_streamlabs();
    Json(serde_json::json!({
        "ok": true,
        "success": true,
        "status": state.alerts.get_status_snapshot(),
        "state": state.roblox.get_state_snapshot(),
    }))
}

async fn roblox_test(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let test_type = body
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("gift")
        .trim()
        .to_ascii_lowercase();
    let tiktok_user = body
        .get("tiktokUser")
        .or_else(|| body.get("user"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("viewer_demo")
        .to_string();
    let nickname = body
        .get("nickname")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tiktok_user)
        .to_string();
    let roblox_username = body
        .get("robloxUsername")
        .or_else(|| body.get("robloxUser"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    if test_type == "reset" {
        state.roblox.reset_leaderboard();
        return Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "state": state.roblox.get_state_snapshot(),
        })));
    }
    if test_type == "link" {
        let rbx = if roblox_username.is_empty() {
            "Roblox".to_string()
        } else {
            roblox_username
        };
        let ev = state
            .roblox
            .link_viewer_account(&tiktok_user, &rbx, &nickname, "")
            .ok_or_else(|| {
                ApiError(P9xError::BadRequest(
                    "Usuario de Roblox inválido (3-20 caracteres alfanuméricos o _).".into(),
                ))
            })?;
        return Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "event": ev,
            "state": state.roblox.get_state_snapshot(),
        })));
    }
    if test_type == "chat" {
        let rbx = if roblox_username.is_empty() {
            tiktok_user.clone()
        } else {
            roblox_username
        };
        let ev = state
            .roblox
            .switch_main_from_chat(&tiktok_user, &nickname, "", &rbx);
        return Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "event": ev,
            "state": state.roblox.get_state_snapshot(),
        })));
    }
    if test_type == "like" {
        let count = body
            .get("count")
            .and_then(|v| v.as_u64())
            .unwrap_or(25)
            .max(1);
        let ev = state
            .roblox
            .record_likes(&tiktok_user, &nickname, "", count);
        return Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "event": ev,
            "state": state.roblox.get_state_snapshot(),
        })));
    }

    let coins = body
        .get("coins")
        .and_then(|v| v.as_u64())
        .unwrap_or(100)
        .max(1);
    let repeat_count = body
        .get("repeatCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(1)
        .max(1);
    let gift_name = body
        .get("giftName")
        .or_else(|| body.get("gift"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Galaxy")
        .to_string();
    let amount_text = body
        .get("amountText")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| format!("{coins} coins"));
    let input = GiftDonationInput {
        source: body
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("test")
            .to_string(),
        tiktok_user,
        nickname,
        avatar_url: String::new(),
        gift_name,
        coins,
        repeat_count,
        amount_text,
        explicit_roblox_user: roblox_username,
        effect_type: body
            .get("effectType")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    };
    let ev = state.roblox.record_gift_donation(input);
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "event": ev,
        "donor": ev,
        "state": state.roblox.get_state_snapshot(),
    })))
}

// ── TTS & Voice Studio ───────────────────────────────────────────────────────

async fn tts_state(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.tts_cohost.get_state_snapshot()).unwrap_or_default())
}

async fn tts_patch_config(
    State(state): State<AppState>,
    Json(body): Json<TtsConfig>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.store.update_config(|cfg| {
        cfg.tts_config = body.clone();
        Ok(cfg.tts_config.clone())
    })?;
    state.tts_cohost.emit_state();
    let snap = state.tts_cohost.get_state_snapshot();
    Ok(Json(serde_json::json!({
        "ok": true,
        "config": updated,
        "health": snap.health,
        "voices": snap.voices,
        "recentSpeaks": snap.recent_speaks,
    })))
}

async fn tts_speak(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let text = body.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
    if text.is_empty() {
        return Err(ApiError(P9xError::BadRequest("Texto vacío".into())));
    }
    let voice = body
        .get("voice")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let stream_id = body
        .get("streamId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let use_ai = body
        .get("useAi")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let rec = state
        .tts_cohost
        .speak_manual(text, stream_id, voice, use_ai)
        .await?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "audioUrl": rec.audio_url,
        "text": rec.text,
        "streamId": rec.stream_id,
        "useAi": use_ai,
        "voice": rec.voice,
        "engine": rec.engine,
        "duration": rec.duration,
        "mixedCount": rec.mixed_count,
        "record": rec,
    })))
}

async fn voice_studio_voices(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let health = state.tts.health_json().await;
    match state.tts.list_voices().await {
        Ok(mut payload) => {
            let voices = payload
                .get("voices")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let cloning_ready = payload
                .get("cloningReady")
                .or_else(|| payload.get("cloning_ready"))
                .and_then(|v| v.as_bool())
                .or_else(|| {
                    health.as_ref().and_then(|h| {
                        h.get("cloningReady")
                            .or_else(|| h.get("cloning_ready"))
                            .or_else(|| h.get("qwen3_tts"))
                            .and_then(|v| v.as_bool())
                    })
                })
                .unwrap_or(false);
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("ok".into(), serde_json::json!(true));
                obj.insert("success".into(), serde_json::json!(true));
                obj.insert("online".into(), serde_json::json!(true));
                obj.insert("cloningReady".into(), serde_json::json!(cloning_ready));
                obj.insert("voices".into(), serde_json::Value::Array(voices));
            }
            Ok(Json(payload))
        }
        Err(_) => Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "online": false,
            "cloningReady": false,
            "voices": [],
        }))),
    }
}

async fn voice_studio_synthesize(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let text = body
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if text.is_empty() {
        return Err(ApiError(P9xError::BadRequest("Texto vacío.".into())));
    }
    let voice = body
        .get("voice")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let rate = body
        .get("rate")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let language = body
        .get("language")
        .or_else(|| body.get("lang"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let instruct = body
        .get("instruct")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let engine = body
        .get("engine")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let speed = body.get("speed").and_then(|v| v.as_f64()).map(|n| n as f32);

    let req = TtsSynthesizeRequest {
        text: text.to_string(),
        voice,
        speed,
        rate: rate.clone(),
        instruct,
        lang: language.clone(),
        language: language.clone(),
        engine,
        output_path: None,
    };

    let fname = format!("vs_{}.wav", chrono::Utc::now().timestamp_millis());
    let out = state.paths.voice_studio_out_dir.join(&fname);
    let res = state.tts.synthesize_to_file(&req, &out).await?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "filename": fname,
        "audioUrl": format!("/api/voice-studio/audio/{fname}"),
        "bytes": res.bytes,
        "duration": res.duration,
        "engine": res.engine,
        "voice": res.voice,
        "rate": rate.unwrap_or_else(|| "+0%".into()),
        "language": language.unwrap_or_else(|| "Spanish".into()),
    })))
}

async fn voice_studio_audio(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> ApiResult<Response> {
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
        return Err(ApiError(P9xError::BadRequest("Nombre inválido".into())));
    }
    let data = fs::read(state.paths.voice_studio_out_dir.join(&filename))
        .map_err(|_| ApiError(P9xError::NotFound("Audio no encontrado".into())))?;
    let mut resp = data.into_response();
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("audio/wav"));
    Ok(resp)
}

async fn voice_studio_clone(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let name = body["name"].as_str().unwrap_or_default().trim();
    if name.chars().count() < 2 {
        return Err(P9xError::BadRequest("Escribe un nombre de al menos dos caracteres.".into()).into());
    }
    let raw = body["audioBase64"].as_str().unwrap_or_default().trim();
    let encoded = raw.rsplit(',').next().unwrap_or_default();
    const MAX_BYTES: usize = 26 * 1024 * 1024;
    let bytes = BASE64.decode(encoded)
        .ok().filter(|bytes| (2048..=MAX_BYTES).contains(&bytes.len()))
        .ok_or_else(|| P9xError::BadRequest("Audio de referencia inválido o mayor a 26 MB.".into()))?;
    let extension = body["filename"].as_str()
        .and_then(|file| std::path::Path::new(file).extension()?.to_str())
        .unwrap_or_default().to_ascii_lowercase();
    let extension = match extension.as_str() {
        "wav" | "mp3" | "ogg" | "m4a" | "webm" | "flac" | "aac" => extension.as_str(),
        _ => "wav",
    };
    let ref_text: String = body["refText"].as_str().unwrap_or_default().trim().chars().take(400).collect();

    struct ReferenceAudio(std::path::PathBuf);
    impl Drop for ReferenceAudio {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    let path = state.paths.voice_studio_out_dir.join(format!("{}.{extension}", p9x_core::short_id("ref")));
    atomic_write_bytes(&path, &bytes, Some(0o600))?;
    let reference = ReferenceAudio(path);
    let result = state.tts.clone_voice(name, &reference.0, &ref_text).await?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "voice": result["voice"],
        "voices": result["voices"].as_array().cloned().unwrap_or_default(),
    })))
}

async fn voice_studio_delete_voice(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let safe_slug = p9x_core::util::validate_safe_slug(&slug, "voz")?;
    Ok(Json(state.tts.delete_voice(safe_slug).await?))
}

// ── Warmup ───────────────────────────────────────────────────────────────────

async fn warmup_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.warmup.get_status()).unwrap_or_default())
}

async fn warmup_config(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.warmup.update_config(&body)?;
    Ok(Json(serde_json::to_value(updated).unwrap_or_default()))
}

async fn warmup_run(
    State(state): State<AppState>,
    Path(account_id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> ApiResult<(axum::http::StatusCode, Json<serde_json::Value>)> {
    let dry_run = body
        .and_then(|Json(v)| v.get("dryRun").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    let res = state.warmup.run_account_now(&account_id, dry_run).await?;
    let status = if res["ok"].as_bool() == Some(true) {
        axum::http::StatusCode::OK
    } else if res["result"]["captcha_hit"].as_bool() == Some(true)
        || res["result"]["auth_expired"].as_bool() == Some(true) {
        axum::http::StatusCode::FAILED_DEPENDENCY
    } else {
        axum::http::StatusCode::BAD_GATEWAY
    };
    Ok((status, Json(res)))
}

async fn warmup_reset_cooldown(
    State(state): State<AppState>,
    Path(account_id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> ApiResult<Json<serde_json::Value>> {
    let force = body
        .and_then(|Json(v)| v.get("force").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    let snap = state.warmup.reset_cooldown_with_options(&account_id, force)?;
    Ok(Json(snap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    async fn body_string(resp: Response) -> String {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("collect body");
        String::from_utf8(bytes.to_vec()).expect("utf8 body")
    }

    #[tokio::test]
    async fn roblox_launcher_bat_serves_exact_bat_without_node() {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, HeaderValue::from_static("10.0.0.3:9090"));
        let mut query = HashMap::new();
        query.insert("quality".into(), "1080p30".into());

        let resp = roblox_launcher_bat(headers, Query(query)).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("application/octet-stream")
        );
        assert_eq!(
            resp.headers()
                .get(CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok()),
            Some("attachment; filename=\"Iniciar_Roblox_Live.bat\"")
        );

        let body = body_string(resp).await;
        let expected = p9x_core::build_windows_launcher_bat(
            "10.0.0.3",
            19550,
            "109216433193290",
            Some("1080p30"),
        );
        assert_eq!(body, expected);
        assert!(body.contains("set \"PANEL_HOST=10.0.0.3\"\r\n"));
        assert!(body.contains("set \"CAP_EDGE=1920\"\r\n"));
        assert!(body.contains("set \"CAP_RATE=6000k\"\r\n"));

        let snap = p9x_core::global_resource_budget().snapshot();
        assert!(snap.by_stage_runtime.contains_key("spawn:rust"));
    }

    #[tokio::test]
    async fn roblox_launcher_bat_falls_back_from_localhost_and_rejects_bad_params() {
        let mut local_headers = HeaderMap::new();
        local_headers.insert(HOST, HeaderValue::from_static("localhost:9090"));
        let resp = roblox_launcher_bat(local_headers, Query(HashMap::new())).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = body_string(resp).await;
        assert!(body.contains("set \"PANEL_HOST=10.0.0.8\"\r\n"));
        assert!(body.contains("set \"CAP_EDGE=1280\"\r\n"));

        let mut bad_host = HashMap::new();
        bad_host.insert("host".into(), "10.0.0.8&calc.exe".into());
        assert_eq!(
            roblox_launcher_bat(HeaderMap::new(), Query(bad_host))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );

        let mut bad_port = HashMap::new();
        bad_port.insert("port".into(), "0".into());
        assert_eq!(
            roblox_launcher_bat(HeaderMap::new(), Query(bad_port))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );

        let mut bad_quality = HashMap::new();
        bad_quality.insert("quality".into(), "4k60".into());
        assert_eq!(
            roblox_launcher_bat(HeaderMap::new(), Query(bad_quality))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );

        let mut bad_place = HashMap::new();
        bad_place.insert("placeId".into(), "109216%PATH%".into());
        assert_eq!(
            roblox_launcher_bat(HeaderMap::new(), Query(bad_place))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
}
