use crate::state::{ApiResult, AppState};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::Html;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use p9x_content::kids_shorts::ChannelOAuthPatch;
use p9x_core::{GrowthFunnel, GrowthTarget, P9xError, short_id};
use std::collections::HashMap;

pub fn router() -> Router<AppState> {
    Router::new()
        // Growth Studio & C-Drama (28 routes)
        .route("/api/growth/cdrama/dailymotion/search", get(cdrama_dm_search))
        .route("/api/growth/cdrama/series", get(cdrama_list_series).post(cdrama_add_series))
        .route("/api/growth/cdrama/series/{id}/parts", get(cdrama_list_parts))
        .route("/api/growth/cdrama/series/{id}/reanalyze", post(cdrama_reanalyze))
        .route("/api/growth/cdrama/series/{id}/settings", patch(cdrama_settings))
        .route("/api/growth/cdrama/series/{id}/assign", patch(cdrama_assign))
        .route("/api/growth/cdrama/series/{id}/part", patch(cdrama_set_part))
        .route("/api/growth/cdrama/series/{id}/preview", post(cdrama_preview))
        .route("/api/growth/cdrama/series/{id}/activate", post(cdrama_activate))
        .route("/api/growth/cdrama/series/{id}", delete(cdrama_delete))
        .route("/api/growth/global-pause", post(growth_global_pause))
        .route("/api/growth/storage/status", get(growth_storage_status))
        .route("/api/growth/storage/cleanup", post(growth_storage_cleanup))
        .route("/api/growth/state", get(growth_state))
        .route("/api/growth/targets", post(growth_add_target))
        .route("/api/growth/targets/{id}", patch(growth_patch_target).delete(growth_delete_target))
        .route("/api/growth/targets/{id}/verify", post(growth_verify_target))
        .route("/api/growth/targets/sync-all-followers", post(growth_sync_all))
        .route("/api/growth/targets/{id}/sync-followers", post(growth_sync_one))
        .route("/api/growth/targets/{id}/autopilot", patch(growth_patch_autopilot))
        .route("/api/growth/targets/{id}/autopilot/run-now", post(growth_run_now))
        .route("/api/growth/targets/{id}/check-upload-session", post(growth_check_session))
        .route("/api/growth/targets/{id}/audit-fyp", post(growth_audit_fyp))
        .route("/api/growth/targets/{id}/cooldown", post(growth_cooldown))
        .route("/api/growth/funnel", patch(growth_patch_funnel))
        .route("/api/growth/funnel/apply-live", post(growth_apply_funnel))
        .route("/api/growth/search-clips", get(growth_search_clips))
        .route("/api/growth/clips/ai-suggest", post(growth_ai_suggest))
        .route("/api/growth/clips/render", post(growth_render_clip))
        .route("/api/growth/clips/{id}/upload", post(growth_upload_clip))
        .route("/api/growth/clips/{id}/posted", post(growth_mark_posted))
        .route("/api/growth/clips/{id}", delete(growth_delete_clip))
        // Kids Shorts, Remotion & YouTube OAuth (26 routes)
        .route("/oauth/youtube/callback", get(youtube_oauth_callback))
        .route("/api/kids-shorts/remotion/state", get(remotion_state))
        .route("/api/kids-shorts/remotion/skill", get(remotion_skill))
        .route("/api/kids-shorts/remotion/produce", post(remotion_produce))
        .route("/api/kids-shorts/remotion/cancel", post(remotion_cancel))
        .route("/api/kids-shorts/state", get(kids_state))
        .route("/api/kids-shorts/settings", patch(kids_settings))
        .route("/api/kids-shorts/produce", post(kids_produce))
        .route("/api/kids-shorts/videos/{filename}", delete(kids_delete_video))
        .route("/api/kids-shorts/videos/{filename}/upload", post(kids_upload_video))
        .route("/api/kids-shorts/oauth", get(kids_oauth_get))
        .route("/api/kids-shorts/oauth/app", put(kids_oauth_app))
        .route("/api/kids-shorts/oauth/{channel_id}/start", post(kids_oauth_start))
        .route("/api/kids-shorts/oauth/{channel_id}/exchange", post(kids_oauth_exchange))
        .route("/api/kids-shorts/oauth/{channel_id}/verify", post(kids_oauth_verify))
        .route("/api/kids-shorts/oauth/{channel_id}/reset-quota", post(kids_oauth_reset_quota))
        .route("/api/kids-shorts/oauth/{channel_id}", put(kids_oauth_put_channel))
        .route("/api/kids-shorts/analytics", get(kids_analytics))
        .route("/api/kids-shorts/trending-characters", get(kids_trending_chars))
        .route("/api/kids-shorts/trending-characters/sync", post(kids_trending_sync))
        .route("/api/kids-shorts/characters/download", post(kids_chars_download))
        .route("/api/kids-shorts/upload-pending", post(kids_upload_pending))
        .route(
            "/api/kids-shorts/zendriver/{channel_id}/cookies",
            post(kids_zd_save_cookies).delete(kids_zd_delete_cookies),
        )
        .route("/api/kids-shorts/zendriver/{channel_id}/verify", post(kids_zd_verify))
        .route("/api/youtube/clips/{id}/upload", post(youtube_upload_clip))
        // Facebook Reels (11 routes)
        .route("/api/facebook/state", get(fb_state))
        .route("/api/facebook/oauth/app", put(fb_oauth_app))
        .route("/api/facebook/oauth/exchange-pages", post(fb_exchange_pages))
        .route("/api/facebook/oauth/connect-page", post(fb_connect_page))
        .route("/api/facebook/accounts/{id}/inspect", post(fb_inspect_account))
        .route("/api/facebook/campaigns", post(fb_create_campaign))
        .route("/api/facebook/campaigns/{id}", patch(fb_patch_campaign).delete(fb_delete_campaign))
        .route("/api/facebook/campaigns/{id}/run", post(fb_run_campaign))
        .route("/api/facebook/campaigns/{id}/sync-followers", post(fb_sync_followers))
        .route("/api/facebook/clips/{id}/upload", post(fb_upload_clip))
}

// ── C-Drama & Growth ─────────────────────────────────────────────────────────

async fn cdrama_dm_search(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let query = q.get("q").map(String::as_str).unwrap_or("drama chino completo español");
    let sort = q.get("sort").map(String::as_str).unwrap_or("visited");
    let min_min = q.get("minMinutes").and_then(|s| s.parse().ok()).unwrap_or(25);
    let limit = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(12);
    let vertical = q.get("verticalOnly").is_some_and(|v| v == "1" || v == "true");
    let items = state.dailymotion.search(query, sort, min_min, limit, vertical).await?;
    Ok(Json(serde_json::json!({ "ok": true, "items": items })))
}

async fn cdrama_list_series(State(state): State<AppState>) -> Json<serde_json::Value> {
    let series = state.cdrama.list_series();
    Json(serde_json::json!({ "ok": true, "series": series }))
}

async fn cdrama_add_series() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La ingesta de series C-Drama aún no está integrada en el servidor Rust.".into()).into())
}

async fn cdrama_list_parts(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let parts = state.cdrama.list_parts(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "id": id, "parts": parts })))
}

async fn cdrama_reanalyze(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let mode = body.get("mode").and_then(|v| v.as_str());
    let suspense = body.get("suspenseLevel").and_then(|v| v.as_str());
    let series = state.cdrama.reanalyze_series(&id, mode, suspense).await?;
    Ok(Json(serde_json::json!({ "ok": true, "series": series })))
}

async fn cdrama_settings(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let clip_sec = body.get("clipSec").and_then(|v| v.as_u64()).map(|n| n as u32);
    let speed = body.get("speed").and_then(|v| v.as_f64());
    let mode = body.get("mode").and_then(|v| v.as_str());
    let suspense = body.get("suspenseLevel").and_then(|v| v.as_str());
    let engine = body.get("renderEngine").and_then(|v| v.as_str());
    let burn_subs = body.get("burnSubs").and_then(|v| v.as_bool());
    let series = state
        .cdrama
        .update_settings(&id, clip_sec, speed, mode, suspense, engine, burn_subs)?;
    Ok(Json(serde_json::json!({ "ok": true, "series": series })))
}

async fn cdrama_assign(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let handle = body.get("targetHandle").and_then(|v| v.as_str()).unwrap_or("");
    let series = state.cdrama.assign_series(&id, handle)?;
    Ok(Json(serde_json::json!({ "ok": true, "series": series })))
}

async fn cdrama_set_part(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let part = body.get("part").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
    let series = state.cdrama.set_next_part(&id, part)?;
    Ok(Json(serde_json::json!({ "ok": true, "series": series })))
}

async fn cdrama_preview() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La generación de avances C-Drama aún no está integrada en el servidor Rust.".into()).into())
}

async fn cdrama_activate(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let series = state.cdrama.activate_series(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "series": series })))
}

async fn cdrama_delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    state.cdrama.delete_series(&id)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn growth_global_pause(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let paused = body.get("paused").and_then(|v| v.as_bool()).unwrap_or(true);
    let val = state.growth.set_global_paused(paused)?;
    Ok(Json(serde_json::json!({ "ok": true, "globalPaused": val })))
}

async fn growth_storage_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.growth.get_storage_status()).unwrap_or_default())
}

async fn growth_storage_cleanup(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let res = state.growth.cleanup_storage(7)?;
    Ok(Json(serde_json::to_value(res).unwrap_or_default()))
}

async fn growth_state(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.growth.get_state_snapshot()).unwrap_or_default())
}

async fn growth_add_target(
    State(state): State<AppState>,
    Json(mut target): Json<GrowthTarget>,
) -> ApiResult<Json<serde_json::Value>> {
    if target.id.is_empty() {
        target.id = short_id("gt");
    }
    let saved = target.clone();
    state.store.update_config(|cfg| {
        cfg.growth_targets.push(target);
        Ok(())
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({ "ok": true, "target": saved })))
}

async fn growth_patch_target(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.store.update_config(|cfg| {
        let t = cfg
            .growth_targets
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| P9xError::NotFound("Target no encontrado".into()))?;
        if let Some(n) = body.get("name").and_then(|v| v.as_str()) {
            t.name = n.into();
        }
        if let Some(n) = body.get("niche").and_then(|v| v.as_str()) {
            t.niche = n.into();
        }
        if let Some(g) = body.get("goalFollowers").and_then(|v| v.as_u64()) {
            t.goal_followers = g;
        }
        Ok(t.clone())
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({ "ok": true, "target": updated })))
}

async fn growth_delete_target(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    state.store.update_config(|cfg| {
        cfg.growth_targets.retain(|x| x.id != id);
        Ok(())
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn growth_verify_target() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La verificación de perfiles de Growth aún no está integrada en el servidor Rust.".into()).into())
}

async fn growth_sync_all() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La sincronización masiva de seguidores aún no está integrada en el servidor Rust.".into()).into())
}

async fn growth_sync_one() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La sincronización de seguidores aún no está integrada en el servidor Rust.".into()).into())
}

async fn growth_patch_autopilot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.store.update_config(|cfg| {
        let t = cfg
            .growth_targets
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| P9xError::NotFound("Target no encontrado".into()))?;
        t.autopilot = body.clone();
        Ok(t.clone())
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({ "ok": true, "target": updated })))
}

async fn growth_run_now() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La ejecución manual de Growth Autopilot aún no está integrada en el servidor Rust.".into()).into())
}

async fn growth_check_session() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La comprobación de sesiones de publicación de Growth aún no está integrada en el servidor Rust.".into()).into())
}

async fn growth_audit_fyp() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La auditoría FYP aún no está integrada en el servidor Rust.".into()).into())
}

async fn growth_cooldown(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> ApiResult<Json<serde_json::Value>> {
    let hours = body.as_ref().and_then(|Json(value)| value.get("hours"))
        .and_then(|value| value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()))
        .filter(|hours| hours.is_finite()).unwrap_or_default().clamp(0.0, 720.0);
    let until = (hours > 0.0).then(|| {
        (chrono::Utc::now() + chrono::Duration::milliseconds((hours * 3_600_000.0) as i64))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    });
    let target = state.store.update_config(|cfg| {
        let target = cfg.growth_targets.iter_mut().find(|target| target.id == id)
            .ok_or_else(|| P9xError::NotFound("Campaña no encontrada.".into()))?;
        if target.autopilot.is_null() {
            target.autopilot = serde_json::json!({});
        }
        let autopilot = target.autopilot.as_object_mut()
            .ok_or_else(|| P9xError::BadRequest("Configuración de autopilot inválida.".into()))?;
        let enabled = autopilot.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
        let status = if until.is_some() { "cooldown" } else if enabled { "waiting" } else { "idle" };
        autopilot.insert("status".into(), serde_json::json!(status));
        autopilot.insert("cooldownUntil".into(), serde_json::json!(until));
        autopilot.insert("nextRunAt".into(), serde_json::json!(until));
        Ok(target.clone())
    })?;
    state.growth.emit_state();
    let mut result = state.growth.get_state_snapshot();
    result["ok"] = serde_json::json!(true);
    result["success"] = serde_json::json!(true);
    result["target"] = serde_json::json!(target);
    Ok(Json(result))
}

async fn growth_patch_funnel(
    State(state): State<AppState>,
    Json(funnel): Json<GrowthFunnel>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.store.update_config(|cfg| {
        cfg.growth_funnel = funnel.clone();
        Ok(cfg.growth_funnel.clone())
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({ "ok": true, "funnel": updated })))
}

async fn growth_apply_funnel() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La aplicación del funnel a las transmisiones activas aún no está integrado en el servidor Rust.".into()).into())
}

async fn growth_search_clips(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let query = q.get("q").map(String::as_str).unwrap_or("gaming");
    let limit = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(12);
    let res = state.discovery.search_live(query, limit, 0, false).await?;
    Ok(Json(serde_json::json!({ "ok": true, "items": res.items })))
}

async fn growth_ai_suggest(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let field = |key, default| body.get(key).and_then(|v| v.as_str()).unwrap_or(default);
    let pack = p9x_content::growth::generate_tiktok_clip_pack_ai(
        &state.llm,
        field("sourceTitle", ""),
        field("niche", "gaming"),
        field("targetHandle", ""),
        field("aiLanguage", "es"),
    )
    .await;
    Json(serde_json::json!({
        "ok": true,
        "success": true,
        "hookText": pack.hook_text,
        "caption": pack.caption,
        "hashtags": pack.hashtags,
        "aiUsed": pack.ai_used,
    }))
}

async fn growth_render_clip() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La cola de renderizado de clips aún no está integrada en el servidor Rust.".into()).into())
}

async fn growth_upload_clip(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(options): Json<p9x_content::growth::GrowthUploadOptions>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.growth_upload_lock.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una subida manual en curso.".into()))?;
    let result = state.growth.upload_clip_to_tiktok(&id, &options).await?;
    if result["ok"].as_bool() != Some(true) || (!options.dry_run
        && !p9x_content::growth::publication_confirmed(&result)) {
        return Err(upload_failure(&result).into());
    }
    let mut body = state.growth.get_state_snapshot();
    body["ok"] = serde_json::json!(true);
    body["success"] = serde_json::json!(true);
    body["upload"] = result;
    Ok(Json(body))
}

fn upload_failure(result: &serde_json::Value) -> P9xError {
    let code = result["code"].as_str().unwrap_or_default();
    let detail = result["error"].as_str().filter(|error| !error.is_empty())
        .unwrap_or("El proveedor no confirmó la publicación.");
    let detail: String = detail.chars().take(300).collect();
    if ["cookie", "login", "auth", "session", "captcha"].iter().any(|key| code.contains(key)) {
        P9xError::FailedDependency(detail)
    } else {
        P9xError::BadGateway(detail)
    }
}

async fn growth_mark_posted(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let clip = state.growth.mark_clip_posted(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "clip": clip })))
}

async fn growth_delete_clip(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.growth.delete_clip(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "deleted": deleted })))
}

// ── Kids Shorts, Remotion & YouTube OAuth ────────────────────────────────────

async fn youtube_oauth_callback(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> (StatusCode, [(header::HeaderName, &'static str); 2], Html<&'static str>) {
    let connected = if let (None, Some(code), Some(flow)) = (q.get("error"), q.get("code"), q.get("state"))
        && !flow.is_empty() && !code.is_empty()
    {
        state.kids_shorts.complete_youtube_oauth(code, Some(flow), None).await.is_ok()
    } else {
        false
    };
    let (status, page) = if connected {
        (StatusCode::OK, "<!doctype html><meta charset=utf-8><title>YouTube conectado</title><p>Canal conectado. Vuelve al panel y actualiza el estado.</p>")
    } else {
        (StatusCode::BAD_REQUEST, "<!doctype html><meta charset=utf-8><title>Conexión YouTube</title><p>No se pudo completar la conexión. Inicia una nueva autorización desde el panel.</p>")
    };
    (status, [(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], Html(page))
}

fn kids_oauth_result(state: &AppState, result: serde_json::Value) -> Json<serde_json::Value> {
    let mut snapshot = state.kids_shorts.get_state_snapshot();
    snapshot["ok"] = serde_json::json!(true);
    snapshot["success"] = serde_json::json!(true);
    snapshot["result"] = result;
    Json(snapshot)
}

async fn remotion_state(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.remotion.get_state()).unwrap_or_default())
}

async fn remotion_skill(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.remotion.get_skill_info()).unwrap_or_default())
}

async fn remotion_produce(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let topic = body.get("topic").and_then(|v| v.as_str()).unwrap_or("");
    let account = body.get("account").and_then(|v| v.as_str());
    let voice = body.get("voice").and_then(|v| v.as_str());
    let dur = body.get("durationSec").and_then(|v| v.as_u64()).map(|n| n as u32);
    let style = body.get("stylePreset").and_then(|v| v.as_str());
    let job = state
        .remotion
        .start_production(topic, account, voice, dur, style)?;
    Ok(Json(serde_json::json!({ "ok": true, "job": job })))
}

async fn remotion_cancel(State(state): State<AppState>) -> Json<serde_json::Value> {
    let res = state.remotion.cancel_production("Cancelado por el usuario");
    Json(serde_json::to_value(res).unwrap_or_default())
}

async fn kids_state(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.kids_shorts.get_state_snapshot()).unwrap_or_default())
}

async fn kids_settings(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let settings = state.kids_shorts.update_settings(body)?;
    Ok(kids_oauth_result(&state, serde_json::to_value(settings).unwrap_or_default()))
}

async fn kids_produce(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let job = state.kids_shorts.start_production(body)?;
    let mut snapshot = state.kids_shorts.get_state_snapshot();
    snapshot["ok"] = serde_json::json!(true);
    snapshot["job"] = job;
    Ok((StatusCode::ACCEPTED, Json(snapshot)))
}

async fn kids_delete_video(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.kids_shorts.delete_video(&filename)?;
    Ok(Json(serde_json::json!({ "ok": true, "deleted": deleted })))
}

async fn kids_upload_video(
    State(state): State<AppState>, Path(filename): Path<String>, Json(mut body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let options = body.as_object_mut()
        .ok_or_else(|| P9xError::BadRequest("Opciones de publicación inválidas.".into()))?;
    options.insert("filename".into(), serde_json::json!(filename));
    let result = state.kids_shorts.publish_existing("upload", body).await?;
    Ok(kids_oauth_result(&state, result))
}

async fn kids_oauth_get(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.kids_shorts.get_oauth_summary()).unwrap_or_default())
}

async fn kids_oauth_app(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let raw_json = body.get("rawJson").and_then(|v| v.as_str());
    let cid = body.get("clientId").and_then(|v| v.as_str());
    let csec = body.get("clientSecret").and_then(|v| v.as_str());
    let clear = body.get("clear").and_then(|v| v.as_bool()).unwrap_or(false);
    let summary = state
        .kids_shorts
        .save_google_app_credentials(raw_json, cid, csec, clear)?;
    Ok(kids_oauth_result(&state, summary))
}

async fn kids_oauth_start(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> ApiResult<Json<serde_json::Value>> {
    let flow = state.kids_shorts.start_youtube_oauth(
        &channel_id, body.as_ref().and_then(|body| body.get("redirectUri")).and_then(|v| v.as_str()),
    )?;
    Ok(Json(serde_json::to_value(flow).unwrap_or_default()))
}

async fn kids_oauth_exchange(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let code = body.get("codeOrUrl").or_else(|| body.get("code")).and_then(|v| v.as_str()).unwrap_or("");
    let st = body.get("state").and_then(|v| v.as_str());
    let res = state
        .kids_shorts
        .complete_youtube_oauth(code, st, Some(&channel_id))
        .await?;
    Ok(kids_oauth_result(&state, res))
}

async fn kids_oauth_verify(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let result = state.kids_shorts.verify_channel_oauth(&channel_id).await?;
    Ok(kids_oauth_result(&state, result))
}

async fn kids_oauth_reset_quota(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let result = state.kids_shorts.reset_quota_breaker(&channel_id)?;
    Ok(kids_oauth_result(&state, result))
}

async fn kids_oauth_put_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Json(body): Json<ChannelOAuthPatch>,
) -> ApiResult<Json<serde_json::Value>> {
    let channels = state.kids_shorts.update_channel_oauth(&channel_id, body)?;
    Ok(kids_oauth_result(&state, serde_json::json!({ "channels": channels })))
}

async fn kids_analytics(State(state): State<AppState>) -> Json<serde_json::Value> {
    let snap = state.yt_analytics.load_cached();
    Json(serde_json::json!({ "ok": true, "analytics": snap }))
}

async fn kids_trending_chars() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("El catálogo de personajes en tendencia aún no está integrado en el servidor Rust.".into()).into())
}

async fn kids_trending_sync() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La sincronización de personajes en tendencia aún no está integrada en el servidor Rust.".into()).into())
}

async fn kids_chars_download() -> ApiResult<Json<serde_json::Value>> {
    Err(P9xError::NotImplemented("La descarga de personajes aún no está integrada en el servidor Rust.".into()).into())
}

async fn kids_upload_pending(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let result = state.kids_shorts.publish_existing("pending", body).await?;
    Ok(kids_oauth_result(&state, result))
}

async fn kids_zd_save_cookies(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let raw = body.get("cookies").and_then(|v| v.as_str()).unwrap_or("");
    let res = state.kids_shorts.save_zendriver_cookies(&channel_id, raw)?;
    Ok(Json(serde_json::to_value(res).unwrap_or_default()))
}

async fn kids_zd_verify(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = state.kids_shorts.verify_zendriver_cookies(&channel_id).await?;
    Ok(Json(res))
}

async fn kids_zd_delete_cookies(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.kids_shorts.delete_zendriver_cookies(&channel_id)?;
    Ok(Json(serde_json::json!({ "ok": true, "deleted": deleted })))
}

#[derive(serde::Deserialize)]
struct GrowthYouTubeUpload {
    account: String,
    #[serde(default)]
    privacy: String,
}

async fn youtube_upload_clip(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<GrowthYouTubeUpload>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.growth_upload_lock.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una subida manual en curso.".into()))?;
    let (clip, video_path) = state.growth.clip_for_upload(&id)?;
    let cookies_path = state.kids_shorts.zendriver_cookies_path(&body.account)?;
    if !cookies_path.is_file() {
        return Err(P9xError::FailedDependency("Falta la sesión YouTube del canal seleccionado.".into()).into());
    }
    let title = [&clip.hook_text, &clip.source_title].into_iter()
        .find(|text| !text.trim().is_empty())
        .map(|text| text.chars().take(86).collect::<String>())
        .unwrap_or_else(|| "Clip".into());
    let options = p9x_stealth::YouTubeUploadOptions {
        cookies_path,
        video_path,
        title: format!("{title} #Shorts"),
        description: clip.caption,
        tags: clip.hashtags.into_iter().map(|tag| tag.trim_start_matches('#').to_string()).collect(),
        privacy: p9x_stealth::YouTubePrivacy::parse(&body.privacy)?,
        made_for_kids: false,
    };
    let result = p9x_stealth::upload_video_to_youtube(&options).await;
    let mut result = serde_json::to_value(&result).map_err(P9xError::from)?;
    if result["ok"].as_bool() != Some(true) || result["video_id"].as_str().is_none_or(str::is_empty) {
        return Err(upload_failure(&result).into());
    }
    result["status"] = serde_json::json!("success");
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "result": result })))
}

// ── Facebook Reels ───────────────────────────────────────────────────────────

async fn fb_state(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.facebook.get_state_snapshot()).unwrap_or_default())
}

fn fb_reply(state: &AppState, key: &str, result: serde_json::Value) -> Json<serde_json::Value> {
    let mut snapshot = state.facebook.get_state_snapshot();
    snapshot["ok"] = serde_json::json!(true);
    snapshot[key] = result;
    Json(snapshot)
}

async fn fb_oauth_app(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let summary = state.facebook.save_meta_app_config(
        body["appId"].as_str().unwrap_or_default(),
        body["appSecret"].as_str().unwrap_or_default(),
        body["clear"].as_bool().unwrap_or(false),
    )?;
    Ok(fb_reply(&state, "metaApp", serde_json::json!(summary)))
}

async fn fb_exchange_pages(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut result = state.facebook.exchange_and_discover_pages(
        body["appId"].as_str().unwrap_or_default(),
        body["appSecret"].as_str().unwrap_or_default(),
        body["token"].as_str().unwrap_or_default(),
        body["skipExchange"].as_bool().unwrap_or(false),
    ).await?;
    result["metaApp"] = serde_json::json!(state.facebook.get_app_summary());
    Ok(Json(result))
}

async fn fb_connect_page(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let result = state.facebook.connect_discovered_page(
        body["discoveryToken"].as_str().unwrap_or_default(),
        body["pageId"].as_str().unwrap_or_default(),
        body["name"].as_str(),
        body["streamKey"].as_str(),
    )?;
    Ok(fb_reply(&state, "result", result))
}

async fn fb_inspect_account(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = state.facebook.inspect_stored_account(&id).await?;
    Ok(Json(serde_json::to_value(res).unwrap_or_default()))
}

async fn fb_create_campaign(
    State(state): State<AppState>, Json(body): Json<p9x_content::facebook::FacebookCampaign>,
) -> ApiResult<Json<serde_json::Value>> {
    let campaign = state.facebook.upsert_campaign(body, None)?;
    Ok(fb_reply(&state, "campaign", serde_json::json!(campaign)))
}

async fn fb_patch_campaign(
    State(state): State<AppState>, Path(id): Path<String>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let campaign = state.facebook.patch_campaign(&id, body)?;
    Ok(fb_reply(&state, "campaign", serde_json::json!(campaign)))
}

async fn fb_delete_campaign(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.facebook.delete_campaign(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "deleted": deleted })))
}

async fn fb_run_campaign(
    State(state): State<AppState>, Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    state.facebook.start_campaign(&id, state.growth.clone(), state.paths.root.clone())?;
    Ok((StatusCode::ACCEPTED, fb_reply(&state, "result", serde_json::json!({ "queued": true }))))
}

async fn fb_sync_followers(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = state.facebook.sync_page_followers(&id).await?;
    Ok(Json(serde_json::to_value(res).unwrap_or_default()))
}

async fn fb_upload_clip(
    State(state): State<AppState>, Path(id): Path<String>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let clip = state.growth.list_clips().into_iter().find(|clip| clip.id == id)
        .ok_or_else(|| P9xError::NotFound("Clip no encontrado.".into()))?;
    let result = state.facebook.upload_clip_file(
        &id, &clip.filename, body["accountId"].as_str().unwrap_or_default(),
        body["description"].as_str().unwrap_or(&clip.caption),
    ).await?;
    Ok(fb_reply(&state, "result", serde_json::json!(result)))
}
