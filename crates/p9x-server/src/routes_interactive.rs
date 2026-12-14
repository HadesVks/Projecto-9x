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
use p9x_core::{P9xError, TtsConfig, TtsSynthesizeRequest, atomic_write_bytes, build_windows_launcher_bat};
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

async fn alerts_upload_gif(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
    bytes: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let name = q.get("name").cloned().unwrap_or_else(|| "uploaded.gif".into());
    let b64 = BASE64.encode(&bytes);
    let gif = state.alerts.add_gif(Some(&name), Some(&name), &b64).await?;
    Ok(Json(serde_json::json!({ "ok": true, "gif": gif })))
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
    Query(q): Query<HashMap<String, String>>,
    bytes: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let name = q.get("filename").cloned().unwrap_or_else(|| "alert.mp3".into());
    let b64 = BASE64.encode(&bytes);
    let asset = state.alerts.add_sound(&name, &b64)?;
    Ok(Json(serde_json::json!({ "ok": true, "sound": asset })))
}

async fn alerts_delete_sound(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    state.alerts.delete_sound(&filename)?;
    Ok(Json(serde_json::json!({ "ok": true })))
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

async fn alerts_connect(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    use p9x_tiktok::{WebcastConnectOptions, WebcastEvent, connect_webcast};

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
    let mut chats = state.manual_chats.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación de chat en curso.".into()))?;
    if chats.len() >= 8 || chats.contains_key(&key)
        || state.alerts.get_status_snapshot().listeners.iter().any(|item| item.key == key)
    {
        return Err(P9xError::Conflict("La clave está en uso o se alcanzó el límite de chats manuales.".into()).into());
    }
    let options = WebcastConnectOptions { unique_id: target.clone(), room_id: room, cookie_header: None, sign_server_url: None };
    let connection = tokio::time::timeout(std::time::Duration::from_secs(20), connect_webcast(options)).await
        .map_err(|_| P9xError::ServiceUnavailable("TikTok LIVE no respondió a tiempo.".into()))?
        .map_err(|_| P9xError::BadGateway("TikTok LIVE no abrió el chat de la sala.".into()))?;
    let mut events = connection.subscribe();
    state.alerts.register_listener(&key, &target, &connection.room_id, false, true)?;
    state.alerts.update_listener_state(&key, "connected", Some(&connection.room_id), None);
    let connection = std::sync::Arc::new(connection);
    chats.insert(key.clone(), connection.clone());
    drop(chats);
    let status = state.alerts.get_status_snapshot();
    let listener = status.listeners.iter().find(|listener| listener.key == key).cloned();
    tokio::spawn(async move {
        let mut disconnected = false;
        while !disconnected {
            match events.recv().await {
                Ok(WebcastEvent::Chat { msg_id, user, comment }) => {
                    let chats = state.manual_chats.lock().await;
                    if !chats.get(&key).is_some_and(|current| std::sync::Arc::ptr_eq(current, &connection)) {
                        break;
                    }
                    state.alerts.ingest_tiktok_event(p9x_interactive::TikTokLiveEvent {
                        stream_id: key.clone(), target: target.clone(), event_type: "chat".into(),
                        user: user.unique_id, nickname: user.nickname, avatar_url: user.profile_picture_url,
                        following_count: 0, follower_count: 0, count: 0, text: comment,
                        gift_id: String::new(), gift_name: String::new(), coins: 0, repeat_count: 0,
                        source: "tiktok_webcast".into(),
                    }, Some(&msg_id));
                }
                Ok(WebcastEvent::Disconnected { .. } | WebcastEvent::StreamEnd { .. } | WebcastEvent::Error { .. })
                | Err(tokio::sync::broadcast::error::RecvError::Closed) => disconnected = true,
                _ => {}
            }
        }
        connection.disconnect();
        let mut chats = state.manual_chats.lock().await;
        if chats.get(&key).is_some_and(|current| std::sync::Arc::ptr_eq(current, &connection)) {
            chats.remove(&key);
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
    Query(q): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let since_seq = q.get("since").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let wait_ms = q.get("waitMs").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0).min(15_000);
    if wait_ms > 0 {
        state.roblox.wait_for_poll_change(since_seq, wait_ms).await;
    }
    Json(state.roblox.get_poll_payload(since_seq))
}

async fn roblox_avatar(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let url = q.get("url").map(String::as_str).unwrap_or("");
    let res = state
        .roblox
        .get_avatar_rgba_base64(url)
        .await
        .ok_or_else(|| ApiError(P9xError::NotFound("Avatar no disponible".into())))?;
    Ok(Json(serde_json::to_value(res).unwrap_or_default()))
}

async fn roblox_state(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.roblox.get_state_snapshot()).unwrap_or_default())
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
    if !cfg_patch.is_empty() {
        state.roblox.update_config(&serde_json::Value::Object(cfg_patch));
    }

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
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let req_host = headers
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| h.split(':').next().unwrap_or("").trim().to_string())
        .unwrap_or_default();
    let host = q
        .get("host")
        .cloned()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if !req_host.is_empty() && req_host != "localhost" && req_host != "127.0.0.1" {
                req_host
            } else {
                "10.0.0.8".to_string()
            }
        });
    let port: u16 = q.get("port").and_then(|s| s.parse().ok()).unwrap_or(19550);
    let layout = q
        .get("layout")
        .map(String::as_str)
        .unwrap_or("vertical_letterbox");
    let quality = q.get("quality").map(String::as_str).unwrap_or("720p30");

    // Usar el generador exclusivo C# P9xGrab de windows_launcher.js (PrintWindow + GPU + anti-AFK + TCP 19550)
    let launcher_js = state.paths.root.join("windows_launcher.js");
    let bat = if launcher_js.exists() {
        let script = "import { buildWindowsLauncherBat } from './windows_launcher.js'; \
            const [host, port, layout, quality] = process.argv.slice(1); \
            process.stdout.write(buildWindowsLauncherBat(host, Number(port) || 19550, '109216433193290', { layout, quality }));";
        match tokio::process::Command::new("node")
            .current_dir(&state.paths.root)
            .args([
                "--input-type=module",
                "-e",
                script,
                &host,
                &port.to_string(),
                layout,
                quality,
            ])
            .output()
            .await
        {
            Ok(out) if out.status.success() && !out.stdout.is_empty() => {
                String::from_utf8_lossy(&out.stdout).to_string()
            }
            _ => build_windows_launcher_bat(&host, port, "roblox", 30),
        }
    } else {
        build_windows_launcher_bat(&host, port, "roblox", 30)
    };

    let mut resp = bat.into_response();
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
    state.roblox.clear_current_shield();
    Json(serde_json::json!({ "ok": true }))
}

async fn roblox_camera_focus(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let slot = body.get("slot").or_else(|| body.get("user")).and_then(|v| v.as_str()).unwrap_or("main");
    let sec = body.get("sec").and_then(|v| v.as_u64()).map(|n| n as u32);
    state.roblox.trigger_camera_focus(slot, sec);
    Json(serde_json::json!({ "ok": true }))
}

async fn roblox_stage(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let mode = body.get("mode").and_then(|v| v.as_str()).unwrap_or("club");
    state.roblox.trigger_stage_change(mode);
    Json(serde_json::json!({ "ok": true, "mode": mode }))
}

async fn roblox_connect(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    if state.roblox.get_public_config()["hasStreamlabsToken"].as_bool() != Some(true) {
        return Err(P9xError::ServiceUnavailable("Configura el token de Streamlabs en Roblox.".into()).into());
    }
    state.roblox.connect_streamlabs();
    Ok(Json(serde_json::json!({
        "ok": true, "success": true, "state": state.roblox.get_state_snapshot(),
    })))
}

async fn roblox_disconnect(State(state): State<AppState>) -> Json<serde_json::Value> {
    state.roblox.disconnect_streamlabs();
    Json(serde_json::json!({ "ok": true }))
}

async fn roblox_test(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let input = GiftDonationInput {
        tiktok_user: body.get("user").and_then(|v| v.as_str()).unwrap_or("Tester").into(),
        gift_name: body.get("gift").and_then(|v| v.as_str()).unwrap_or("Rose").into(),
        coins: body.get("coins").and_then(|v| v.as_u64()).unwrap_or(10),
        avatar_url: String::new(),
        ..Default::default()
    };
    let donor = state.roblox.record_gift_donation(input);
    Json(serde_json::json!({ "ok": true, "donor": donor }))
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
    let voice = body.get("voice").and_then(|v| v.as_str()).map(String::from);
    let wav = state
        .tts
        .synthesize(&TtsSynthesizeRequest {
            text: text.to_string(),
            voice,
            speed: None,
            instruct: None,
            lang: Some("es".into()),
        })
        .await?;
    let fname = format!("tts_{}.wav", chrono::Utc::now().timestamp_millis());
    let path = state.paths.alerts_tts_dir.join(&fname);
    atomic_write_bytes(&path, &wav, None)?;
    let url = format!("/alerts-assets/tts/{fname}");
    state.bus.emit_both("tts_speak", serde_json::json!({ "text": text, "audioUrl": url }));
    Ok(Json(serde_json::json!({ "ok": true, "audioUrl": url, "bytes": wav.len() })))
}

async fn voice_studio_voices(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(state.tts.list_voices().await?))
}

async fn voice_studio_synthesize(
    State(state): State<AppState>,
    Json(req): Json<TtsSynthesizeRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let wav = state.tts.synthesize(&req).await?;
    let fname = format!("vs_{}.wav", chrono::Utc::now().timestamp_millis());
    let out = state.paths.voice_studio_out_dir.join(&fname);
    atomic_write_bytes(&out, &wav, None)?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "filename": fname,
        "audioUrl": format!("/api/voice-studio/audio/{fname}"),
        "bytes": wav.len()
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
    Ok(Json(state.tts.delete_voice(&slug).await?))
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
) -> ApiResult<Json<serde_json::Value>> {
    let snap = state.warmup.reset_cooldown(&account_id)?;
    Ok(Json(snap))
}
