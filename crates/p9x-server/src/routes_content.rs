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
        .route("/api/kids-shorts/cancel", post(kids_cancel))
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
        // HADES resource budget & per-stage telemetry
        .route("/api/system/resource-budget", get(system_resource_budget))
}

// ── C-Drama & Growth ─────────────────────────────────────────────────────────

async fn system_resource_budget(
    Query(q): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let mut snap = p9x_core::global_resource_budget().snapshot();
    let stage_filter = q
        .get("stage")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let runtime_filter = q
        .get("runtime")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    if stage_filter.is_some() || runtime_filter.is_some() {
        snap.recent.retain(|r| {
            let stage_ok = stage_filter
                .as_deref()
                .is_none_or(|f| r.stage.as_str() == f);
            let runtime_ok = runtime_filter
                .as_deref()
                .is_none_or(|f| r.runtime.as_str() == f);
            stage_ok && runtime_ok
        });
        snap.by_stage_runtime.retain(|_, v| {
            let stage_ok = stage_filter
                .as_deref()
                .is_none_or(|f| v.stage.as_str() == f);
            let runtime_ok = runtime_filter
                .as_deref()
                .is_none_or(|f| v.runtime.as_str() == f);
            stage_ok && runtime_ok
        });
    }
    Json(serde_json::to_value(snap).unwrap_or_default())
}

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
    let ingesting = state.cdrama_ingest.lock().unwrap().clone();
    Json(serde_json::json!({ "ok": true, "series": series, "ingesting": ingesting }))
}

fn parse_cdrama_render_options(body: &serde_json::Value) -> Result<p9x_content::CdramaRenderOptions, P9xError> {
    let mut opts = p9x_content::CdramaRenderOptions {
        burn_subs: body.get("burnSubs").and_then(|v| v.as_bool()),
        ..Default::default()
    };
    for (key, allowed) in [
        ("mode", &["story_arc", "epic_moments"][..]),
        ("suspenseLevel", &["normal", "high", "extreme"][..]),
        ("renderEngine", &["hybrid_remotion", "ffmpeg_fast"][..]),
    ] {
        if let Some(value) = body[key].as_str() {
            if !allowed.contains(&value) {
                return Err(P9xError::BadRequest(format!("{key} inválido.")));
            }
            match key {
                "mode" => opts.mode = Some(value.to_string()),
                "suspenseLevel" => opts.suspense_level = Some(value.to_string()),
                "renderEngine" => opts.render_engine = Some(value.to_string()),
                _ => {}
            }
        }
    }
    Ok(opts)
}

fn cdrama_render_to_json(r: p9x_content::CdramaRenderResult) -> serde_json::Value {
    serde_json::json!({
        "ok": r.ok,
        "series_id": r.series_id,
        "part": r.part,
        "total_parts": r.total_parts,
        "mode": r.mode,
        "suspense_score": r.suspense_score,
        "moment_type": r.moment_type,
        "story_beat": r.story_beat,
        "render_engine": r.render_engine,
        "remotion_used": r.remotion_used,
        "hook_text": r.hook_text,
        "caption": r.caption,
        "hashtags": r.hashtags,
        "duration": r.duration_sec,
        "video_path": r.video_path,
    })
}

async fn cdrama_add_series(
    State(state): State<AppState>, Json(body): Json<serde_json::Value>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let url = p9x_core::assert_safe_media_source_url(body["url"].as_str().unwrap_or_default())?;
    if !matches!(url.host_str(), Some("www.youtube.com" | "youtube.com" | "youtu.be" | "www.dailymotion.com" | "dailymotion.com" | "dai.ly"))
        || url.port().is_some() || !url.username().is_empty() || url.password().is_some()
    {
        return Err(P9xError::BadRequest("Usa una URL de YouTube o Dailymotion.".into()).into());
    }
    let opts = parse_cdrama_render_options(&body)?;
    let guard = state.cdrama_operation.clone().try_lock_owned()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    let title: String = body["title"].as_str().unwrap_or_default().chars().take(62).collect();
    let req = p9x_content::CdramaIngestRequest {
        url: url.as_str().to_string(),
        title: title.clone(),
        target_handle: p9x_core::clean_handle(body["targetHandle"].as_str().unwrap_or_default()),
        clip_sec: body["clipSec"].as_u64().unwrap_or(66).clamp(35, 115) as u32,
        max_moments: body["maxMoments"].as_u64().unwrap_or(12).clamp(3, 40) as usize,
        mode: opts.mode,
        suspense_level: opts.suspense_level,
        render_engine: opts.render_engine,
    };
    let ingesting = serde_json::json!({
        "running": true, "url": url.as_str(), "title": title,
        "startedAt": chrono::Utc::now().to_rfc3339()
    });
    *state.cdrama_ingest.lock().unwrap() = ingesting.clone();
    let cdrama = state.cdrama.clone();
    let ingest_state = state.cdrama_ingest.clone();
    tokio::spawn(async move {
        let _guard = guard;
        let result = cdrama.ingest_series(req).await;
        *ingest_state.lock().unwrap() = serde_json::json!({
            "running": false,
            "lastError": result.err().map(|err| err.to_string()).unwrap_or_default(),
        });
    });
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "success": true, "started": true, "ingesting": ingesting }))))
}

async fn cdrama_list_parts(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let parts = state.cdrama.list_parts(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "id": id, "parts": parts })))
}

fn cdrama_series_reply(state: &AppState, item: Option<serde_json::Value>) -> Json<serde_json::Value> {
    let ingesting = state
        .cdrama_ingest
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| serde_json::json!({ "running": false }));
    let mut payload = serde_json::json!({
        "ok": true,
        "success": true,
        "series": state.cdrama.list_series(),
        "ingesting": ingesting,
    });
    if let Some(val) = item {
        payload["item"] = val;
    }
    Json(payload)
}

async fn cdrama_reanalyze(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.cdrama_operation.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    let mode = body.get("mode").and_then(|v| v.as_str());
    let suspense = body.get("suspenseLevel").and_then(|v| v.as_str());
    let updated = state.cdrama.reanalyze_series(&id, mode, suspense).await?;
    Ok(cdrama_series_reply(&state, serde_json::to_value(updated).ok()))
}

async fn cdrama_settings(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.cdrama_operation.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    let clip_sec = body.get("clipSec").and_then(|v| v.as_u64()).map(|n| n as u32);
    let speed = body.get("speed").and_then(|v| v.as_f64());
    let mode = body.get("mode").and_then(|v| v.as_str());
    let suspense = body.get("suspenseLevel").and_then(|v| v.as_str());
    let engine = body.get("renderEngine").and_then(|v| v.as_str());
    let burn_subs = body.get("burnSubs").and_then(|v| v.as_bool());
    let updated = state
        .cdrama
        .update_settings(&id, clip_sec, speed, mode, suspense, engine, burn_subs)?;
    Ok(cdrama_series_reply(&state, serde_json::to_value(updated).ok()))
}

async fn cdrama_assign(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.cdrama_operation.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    let handle = body.get("targetHandle").and_then(|v| v.as_str()).unwrap_or("");
    let updated = state.cdrama.assign_series(&id, handle)?;
    Ok(cdrama_series_reply(&state, serde_json::to_value(updated).ok()))
}

async fn cdrama_set_part(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.cdrama_operation.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    let raw_part = body.get("nextPart").or_else(|| body.get("part"));
    let part = match raw_part {
        Some(v) => v
            .as_u64()
            .filter(|n| *n >= 1)
            .ok_or_else(|| P9xError::BadRequest("El número de episodio 'nextPart' debe ser un entero >= 1.".into()))?,
        None => {
            return Err(P9xError::BadRequest("Falta el parámetro 'nextPart' (>= 1).".into()).into());
        }
    } as usize;
    let updated = state.cdrama.set_next_part(&id, part)?;
    Ok(cdrama_series_reply(&state, serde_json::to_value(updated).ok()))
}

async fn cdrama_preview(
    State(state): State<AppState>, Path(id): Path<String>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.cdrama_operation.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    let series = state.cdrama.list_series().into_iter().find(|series| series.id == id)
        .ok_or_else(|| P9xError::NotFound("Serie C-Drama no encontrada.".into()))?;
    let selected = match body.get("part") {
        Some(part) => part.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0)
            .ok_or_else(|| P9xError::BadRequest("La parte debe ser un entero mayor que cero.".into()))?,
        None => series.next_part,
    };
    if !series.parts.iter().any(|part| part.part == selected) {
        return Err(P9xError::NotFound("Parte C-Drama no encontrada.".into()).into());
    }
    let part_uploaded = series.parts.iter().any(|part| part.part == selected && part.uploaded);
    let opts = parse_cdrama_render_options(&body)?;
    let clip_id = short_id("preview");
    let filename = format!("{clip_id}.mp4");
    let path = state.growth.clips_dir.join(&filename);
    let result = state
        .cdrama
        .render_part(&id, Some(selected), opts, &path)
        .await
        .map(cdrama_render_to_json);
    let target = state.store.snapshot().growth_targets.into_iter().find(|target|
        !series.target_handle.is_empty() && target.handle.eq_ignore_ascii_case(&series.target_handle));
    let clip = p9x_content::growth::GrowthClip {
        id: clip_id, filename: filename.clone(),
        target_id: target.map(|target| target.id).unwrap_or_default(),
        target_handle: series.target_handle,
        series_id: id, part: Some(selected), series_title: series.title,
        source_mode: "cdrama_narrated".into(),
        ..Default::default()
    };
    let (clip, result) = register_cdrama_clip(&state, clip, result)?;
    Ok(Json(serde_json::json!({
        "success": true, "videoUrl": clip.url, "previewUrl": clip.url, "filename": filename,
        "seriesId": clip.series_id, "part": clip.part, "totalParts": result["total_parts"], "title": clip.series_title,
        "duration": result["duration"], "caption": clip.caption, "hookText": clip.hook_text,
        "hashtags": clip.hashtags, "suspenseScore": result["suspense_score"], "clip": clip,
        "queueStatus": if part_uploaded { "published" } else { "pending" },
        "momentType": result["moment_type"], "storyBeat": result["story_beat"],
        "remotionUsed": result["remotion_used"], "mode": result["mode"], "renderEngine": result["render_engine"]
    })))
}

fn register_cdrama_clip(
    state: &AppState,
    mut clip: p9x_content::growth::GrowthClip,
    result: Result<serde_json::Value, P9xError>,
) -> Result<(p9x_content::growth::GrowthClip, serde_json::Value), P9xError> {
    let path = state.growth.clips_dir.join(&clip.filename);
    let registered = result.and_then(|result| {
        if result["part"].as_u64() != clip.part.map(|part| part as u64)
            || result["series_id"].as_str().is_some_and(|id| id != clip.series_id)
        {
            return Err(P9xError::BadGateway("El motor devolvió una serie o parte distinta de la solicitada.".into()));
        }
        clip.url = format!("/clips-assets/{}", clip.filename);
        clip.source_title.clone_from(&clip.series_title);
        clip.caption = result["caption"].as_str().unwrap_or_default().into();
        clip.hook_text = result["hook_text"].as_str().unwrap_or_default().into();
        clip.hashtags = serde_json::from_value(result["hashtags"].clone()).unwrap_or_default();
        clip.duration_sec = result["duration"].as_f64().unwrap_or_default();
        clip.content_mode = result["mode"].as_str().unwrap_or(&clip.content_mode).to_owned();
        clip.size_mb = std::fs::metadata(&path).map_or(0.0, |meta| (meta.len() as f64 / 10485.76).round() / 100.0);
        clip.created_at = chrono::Utc::now().to_rfc3339();
        Ok((state.growth.register_rendered_clip(clip)?, result))
    });
    if registered.is_err() {
        let _ = std::fs::remove_file(path);
    }
    registered
}

async fn cdrama_activate(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.cdrama_operation.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    let updated = state.cdrama.activate_series(&id)?;
    Ok(cdrama_series_reply(&state, serde_json::to_value(updated).ok()))
}

async fn cdrama_delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.cdrama_operation.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?;
    if !state.cdrama.delete_series(&id)? {
        return Err(P9xError::NotFound("Serie C-Drama no encontrada.".into()).into());
    }
    Ok(cdrama_series_reply(&state, None))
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
    if target.id.trim().is_empty() {
        target.id = short_id("gt");
    } else {
        target.id = target.id.trim().to_string();
    }
    if let Some(promo) = target.extra.get("promoEnabled").and_then(|v| v.as_bool()) {
        target
            .extra
            .insert("promoteInLive".into(), serde_json::json!(promo));
    }
    let saved = state.store.update_config(|cfg| {
        if let Some(existing) = cfg.growth_targets.iter_mut().find(|x| x.id == target.id) {
            // Merge autopilot keys when updating an existing campaign so cooldown/status aren't lost
            if let (Some(dst), Some(src)) = (
                existing.autopilot.as_object().cloned(),
                target.autopilot.as_object(),
            ) {
                let mut merged = dst;
                for (k, v) in src {
                    merged.insert(k.clone(), v.clone());
                }
                target.autopilot = serde_json::Value::Object(merged);
            } else if target.autopilot.is_null() && !existing.autopilot.is_null() {
                target.autopilot = existing.autopilot.clone();
            }
            *existing = target.clone();
            Ok(existing.clone())
        } else {
            cfg.growth_targets.push(target.clone());
            Ok(target)
        }
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "target": saved,
        "targets": state.growth.get_state_snapshot()["targets"],
    })))
}

async fn growth_patch_target(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let obj = body
        .as_object()
        .ok_or_else(|| P9xError::BadRequest("El payload debe ser un objeto JSON.".into()))?;
    if let Some(v) = obj.get("followersAbsolute")
        && v.as_u64().is_none()
    {
        return Err(
            P9xError::BadRequest("'followersAbsolute' debe ser un entero >= 0.".into()).into(),
        );
    }
    if let Some(v) = obj.get("promoEnabled")
        && !v.is_boolean()
    {
        return Err(P9xError::BadRequest("'promoEnabled' debe ser booleano.".into()).into());
    }
    let updated = state.store.update_config(|cfg| {
        let t = cfg
            .growth_targets
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| P9xError::NotFound("Target no encontrado".into()))?;
        if let Some(n) = obj.get("name").and_then(|v| v.as_str()) {
            t.name = n.into();
        }
        if let Some(h) = obj.get("handle").and_then(|v| v.as_str()) {
            t.handle = h.into();
        }
        if let Some(a) = obj.get("accountId").and_then(|v| v.as_str()) {
            t.account_id = a.into();
        }
        if let Some(n) = obj.get("niche").and_then(|v| v.as_str()) {
            t.niche = n.into();
        }
        if let Some(g) = obj.get("goalFollowers").and_then(|v| v.as_u64()) {
            t.goal_followers = g;
        }
        if let Some(abs_f) = obj
            .get("followersAbsolute")
            .or_else(|| obj.get("currentFollowers"))
            .and_then(|v| v.as_u64())
        {
            t.current_followers = abs_f;
        }
        if let Some(promo) = obj.get("promoEnabled").and_then(|v| v.as_bool()) {
            t.extra
                .insert("promoEnabled".into(), serde_json::json!(promo));
            t.extra
                .insert("promoteInLive".into(), serde_json::json!(promo));
        }
        Ok(t.clone())
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "target": updated,
        "targets": state.growth.get_state_snapshot()["targets"],
    })))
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

fn growth_target(state: &AppState, id: &str) -> Result<GrowthTarget, P9xError> {
    state.store.snapshot().growth_targets.into_iter().find(|target| target.id == id)
        .ok_or_else(|| P9xError::NotFound("Campaña no encontrada.".into()))
}

async fn sync_growth_profile(state: &AppState, id: &str, verify: bool) -> Result<serde_json::Value, P9xError> {
    let target = growth_target(state, id)?;
    let mut args = vec!["--public-stats".into(), "--handle".into(), target.handle.clone()];
    let account = verify.then(|| state.store.get_account_raw(&target.account_id)).flatten();
    if let Some(account) = account.filter(|account| account.platform == "tiktok" && account.auth_type == "cookies") {
        let cookies = state.store.account_cookies_abs_path(&account);
        if !cookies.is_file() {
            return Err(P9xError::FailedDependency("La cuenta de la campaña no tiene sesión disponible.".into()));
        }
        args[0] = "--verify".into();
        args.extend(["--cookies".into(), cookies.to_string_lossy().into_owned()]);
    }
    let stats = tokio::time::timeout(
        std::time::Duration::from_secs(45),
        crate::state::run_tiktok_command(&state.tiktok, &state.vpn, state.use_vpn, args, 40),
    ).await.map_err(|_| P9xError::ServiceUnavailable("TikTok no respondió a tiempo.".into()))??;
    if stats["valid"].as_bool() != Some(true) {
        return Err(P9xError::BadGateway("TikTok no confirmó el perfil de la campaña.".into()));
    }
    let (saved, delta) = state.store.update_config(|cfg| {
        let saved = cfg.growth_targets.iter_mut().find(|item| item.id == id && item.handle == target.handle && item.account_id == target.account_id)
            .ok_or_else(|| P9xError::Conflict("La campaña cambió durante la consulta.".into()))?;
        let previous = saved.current_followers;
        for (source, key) in [("following_count", "followingCount"), ("likes_count", "likesCount"), ("videos_count", "videosCount")] {
            if let Some(count) = stats[source].as_u64() {
                saved.extra.insert(key.into(), serde_json::json!(count));
            }
        }
        let now = chrono::Utc::now().to_rfc3339();
        saved.extra.insert("lastCheckedAt".into(), serde_json::json!(now));
        if let Some(followers) = stats["followers_count"].as_u64() {
            saved.current_followers = followers;
            let videos = saved.extra.get("videosCount").and_then(|v| v.as_u64()).unwrap_or(0);
            let history = saved.extra.entry("followerHistory".into()).or_insert_with(|| serde_json::json!([]));
            if let Some(history) = history.as_array_mut() {
                history.push(serde_json::json!({ "ts": now, "followers": followers, "videos": videos }));
                let overflow = history.len().saturating_sub(480);
                history.drain(..overflow);
            }
        } else if !verify {
            return Err(P9xError::BadGateway("TikTok no devolvió un contador de seguidores.".into()));
        }
        let delta = i128::from(saved.current_followers) - i128::from(previous);
        Ok((saved.clone(), delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64))
    })?;
    Ok(serde_json::json!({ "ok": true, "target": saved, "delta": delta, "stats": stats }))
}

fn growth_profile_response(state: &AppState, key: &str, value: serde_json::Value) -> Json<serde_json::Value> {
    state.growth.emit_state();
    let mut result = state.growth.get_state_snapshot();
    result["success"] = serde_json::json!(true);
    result["accounts"] = serde_json::json!(state.store.list_accounts_safe());
    result[key] = value;
    Json(result)
}

async fn growth_verify_target(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let sync = sync_growth_profile(&state, &id, true).await?;
    Ok(growth_profile_response(&state, "verify", sync["stats"].clone()))
}

async fn growth_sync_all(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let mut results = Vec::new();
    for target in state.store.snapshot().growth_targets {
        results.push(match sync_growth_profile(&state, &target.id, false).await {
            Ok(sync) => sync,
            Err(err) => serde_json::json!({ "ok": false, "id": target.id, "error": err.to_string() }),
        });
    }
    if !results.is_empty() && !results.iter().any(|result| result["ok"] == true) {
        return Err(P9xError::BadGateway("No se pudo sincronizar ninguna campaña.".into()).into());
    }
    Ok(growth_profile_response(&state, "results", serde_json::json!(results)))
}

async fn growth_sync_one(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let sync = sync_growth_profile(&state, &id, false).await?;
    Ok(growth_profile_response(&state, "sync", sync))
}

async fn growth_patch_autopilot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let patch = body
        .as_object()
        .ok_or_else(|| P9xError::BadRequest("El payload de autopilot debe ser un objeto JSON.".into()))?;
    for (key, min_val) in [("intervalMinutes", 1u64), ("maxPerDay", 1u64), ("intervalHours", 1u64)] {
        if let Some(val) = patch.get(key)
            && !val.is_null()
            && val.as_u64().is_none_or(|n| n < min_val)
        {
            return Err(P9xError::BadRequest(format!(
                "El campo '{key}' de autopilot debe ser un entero >= {min_val}."
            ))
            .into());
        }
    }
    for bool_key in ["enabled", "autoUpload", "reviewOnly"] {
        if let Some(val) = patch.get(bool_key)
            && !val.is_boolean()
        {
            return Err(P9xError::BadRequest(format!(
                "El campo '{bool_key}' de autopilot debe ser booleano."
            ))
            .into());
        }
    }
    let updated = state.store.update_config(|cfg| {
        let t = cfg
            .growth_targets
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| P9xError::NotFound("Target no encontrado".into()))?;
        if !t.autopilot.is_object() {
            t.autopilot = serde_json::json!({});
        }
        if let Some(dst) = t.autopilot.as_object_mut() {
            for (k, v) in patch {
                dst.insert(k.clone(), v.clone());
            }
        }
        Ok(t.clone())
    })?;
    state.growth.emit_state();
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "target": updated,
        "targets": state.growth.get_state_snapshot()["targets"],
    })))
}

async fn growth_run_now(
    State(state): State<AppState>, Path(id): Path<String>, body: Option<Json<serde_json::Value>>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let target = growth_target(&state, &id)?;
    if state.growth.is_global_paused() {
        return Err(P9xError::Conflict("Growth está en pausa global.".into()).into());
    }
    let dry_run = body.is_some_and(|Json(body)| body["dryRun"] == true);
    let upload = !dry_run && target.autopilot["reviewOnly"] != true && target.autopilot["autoUpload"] == true;
    if upload {
        let account = state.store.get_account_raw(&target.account_id)
            .filter(|account| account.platform == "tiktok" && account.auth_type == "cookies")
            .ok_or_else(|| P9xError::FailedDependency("La campaña necesita una cuenta TikTok con sesión.".into()))?;
        if !state.store.account_cookies_abs_path(&account).is_file() {
            return Err(P9xError::FailedDependency("Archivo de sesión TikTok no disponible.".into()).into());
        }
    }
    let guard = state.growth_upload_lock.clone().try_lock_owned()
        .map_err(|_| P9xError::Conflict("Ya hay una operación de Growth en curso.".into()))?;
    set_growth_run_state(&state, &id, "running", None, "")?;
    let mut response = state.growth.get_state_snapshot();
    response["success"] = serde_json::json!(true);
    response["started"] = serde_json::json!(true);
    response["dryRun"] = serde_json::json!(dry_run);
    tokio::spawn(async move {
        let _guard = guard;
        let result = execute_growth_run(&state, &target, upload).await;
        match result {
            Ok(clip) => { let _ = set_growth_run_state(&state, &id, "waiting", Some(&clip.id), ""); }
            Err(err) => { let _ = set_growth_run_state(&state, &id, "error", None, &err.to_string()); }
        }
    });
    Ok((StatusCode::ACCEPTED, Json(response)))
}

fn set_growth_run_state(state: &AppState, id: &str, status: &str, clip: Option<&str>, error: &str) -> Result<(), P9xError> {
    state.store.update_config(|cfg| {
        let target = cfg.growth_targets.iter_mut().find(|target| target.id == id)
            .ok_or_else(|| P9xError::NotFound("Campaña no encontrada.".into()))?;
        if target.autopilot.is_null() {
            target.autopilot = serde_json::json!({});
        }
        let autopilot = target.autopilot.as_object_mut()
            .ok_or_else(|| P9xError::BadRequest("Configuración de autopilot inválida.".into()))?;
        autopilot.insert("status".into(), serde_json::json!(status));
        autopilot.insert("lastError".into(), serde_json::json!(error));
        autopilot.insert("lastRunAt".into(), serde_json::json!(chrono::Utc::now().to_rfc3339()));
        if let Some(clip) = clip {
            autopilot.insert("lastClipId".into(), serde_json::json!(clip));
        }
        Ok(())
    })?;
    state.growth.emit_state();
    Ok(())
}

async fn execute_growth_run(state: &AppState, target: &GrowthTarget, upload: bool) -> Result<p9x_content::growth::GrowthClip, P9xError> {
    use p9x_content::growth::{ClipRenderRequest, GrowthClip, GrowthUploadOptions};
    let options = &target.autopilot;
    let mode = options["sourceMode"].as_str().unwrap_or("cdrama_narrated");
    let mode = if mode == "hybrid" {
        if target.extra.get("clipsPosted").and_then(|value| value.as_u64()).unwrap_or(0).is_multiple_of(2) {
            "original_v5"
        } else {
            "youtube_clips"
        }
    } else {
        mode
    };
    let _cdrama_guard = if matches!(mode, "cdrama_narrated" | "epic_moments") {
        Some(state.cdrama_operation.try_lock()
            .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?)
    } else { None };
    let clip = match mode {
        "tiktok_stories" => state.growth.produce_story_clip(&target.niche, &target.handle).await?,
        "cdrama_narrated" | "epic_moments" => {
            let series = state.cdrama.list_series().into_iter()
                .filter(|series| series.status == "active" && series.next_part <= series.total_parts)
                .filter(|series| series.target_handle.is_empty() || series.target_handle.eq_ignore_ascii_case(&target.handle))
                .max_by_key(|series| !series.target_handle.is_empty())
                .ok_or_else(|| P9xError::FailedDependency("La campaña no tiene una serie C-Drama activa con partes pendientes.".into()))?;
            let id = short_id("clip");
            let filename = format!("{id}.mp4");
            let path = state.growth.clips_dir.join(&filename);
            let content_mode = if mode == "epic_moments" { "epic_moments" } else { "story_arc" };
            let opts = p9x_content::CdramaRenderOptions {
                mode: Some(content_mode.to_string()),
                ..Default::default()
            };
            let result = state
                .cdrama
                .render_part(&series.id, Some(series.next_part), opts, &path)
                .await
                .map(cdrama_render_to_json);
            register_cdrama_clip(state, GrowthClip {
                id, filename,
                target_id: target.id.clone(), target_handle: target.handle.clone(),
                source_mode: mode.into(), content_mode: content_mode.into(), series_title: series.title,
                series_id: series.id, part: Some(series.next_part), auto_generated: true,
                ..GrowthClip::default()
            }, result)?.0
        }
        "original_v5" => {
            let job = state.remotion.start_production(&target.niche, None, options["dubVoice"].as_str(), None, None)?;
            let result = loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let snapshot = state.remotion.get_state();
                let current = snapshot.job.filter(|current| current.started_at == job.started_at)
                    .ok_or_else(|| P9xError::Conflict("Cambió el trabajo de Remotion.".into()))?;
                if !snapshot.running {
                    if current.status != "done" {
                        return Err(P9xError::BadGateway("Remotion no completó el clip original.".into()));
                    }
                    break snapshot.last_result.ok_or_else(|| P9xError::BadGateway("Remotion no produjo un clip.".into()))?;
                }
            };
            let filename = format!("{}.mp4", short_id("clip"));
            let source = state.kids_shorts.output_dir.join(&result.filename);
            let destination = state.growth.clips_dir.join(&filename);
            std::fs::copy(source, &destination)
                .map_err(|_| P9xError::BadGateway("No se pudo importar el clip renderizado por Remotion.".into()))?;
            state.growth.register_rendered_clip(GrowthClip {
                id: filename.trim_end_matches(".mp4").into(), url: format!("/clips-assets/{filename}"), filename,
                target_id: target.id.clone(), target_handle: target.handle.clone(),
                source_mode: "original_v5".into(), source_title: result.title.clone(),
                caption: result.title, duration_sec: result.duration,
                auto_generated: true, created_at: chrono::Utc::now().to_rfc3339(),
                ..GrowthClip::default()
            })?
        }
        "youtube_clips" => {
            let found = state.growth.search_clips(&target.niche, true, 12).await?;
            let previous = state.growth.list_clips();
            let item = found.iter().find(|item| item["isLive"] != true && item["url"].as_str().is_some()
                && !previous.iter().any(|clip| clip.target_id == target.id && item["id"].as_str() == Some(clip.source_video_id.as_str())))
                .ok_or_else(|| P9xError::BadGateway("La búsqueda no devolvió un video grabado para renderizar.".into()))?;
            let title = item["title"].as_str().unwrap_or_default();
            let request: ClipRenderRequest = serde_json::from_value(serde_json::json!({
                "sourceUrl": item["url"], "sourceTitle": title, "targetId": target.id,
                "targetHandle": target.handle, "niche": target.niche, "caption": title,
                "durationSec": options["clipDurationSec"].as_u64().unwrap_or(22).clamp(8, 60)
            }))?;
            state.growth.render_clip_sync(request).await?
        }
        _ => return Err(P9xError::BadRequest("Modo de Growth Autopilot inválido.".into())),
    };
    if upload {
        let options = GrowthUploadOptions {
            target_id: target.id.clone(),
            visibility: options["visibility"].as_str().unwrap_or("public").into(),
            ..GrowthUploadOptions::default()
        };
        let result = state.growth.upload_clip_to_tiktok(&clip.id, &options).await?;
        if !p9x_content::growth::publication_confirmed(&result) {
            return Err(upload_failure(&result));
        }
        state.growth.record_published_item(&clip, &options.visibility, Some(target.current_followers));
        state.store.update_config(|cfg| {
            let target = cfg.growth_targets.iter_mut().find(|item| item.id == target.id)
                .ok_or_else(|| P9xError::NotFound("Campaña no encontrada después de la publicación.".into()))?;
            let count = target.extra.get("clipsPosted").and_then(|value| value.as_u64()).unwrap_or(0);
            target.extra.insert("clipsPosted".into(), serde_json::json!(count.saturating_add(1)));
            Ok(())
        })?;
    }
    Ok(clip)
}

async fn growth_studio_check(
    state: &AppState, target: &GrowthTarget, account_id: &str, audit: bool,
) -> Result<serde_json::Value, P9xError> {
    let account = state.store.get_account_raw(account_id)
        .filter(|account| account.platform == "tiktok" && account.auth_type == "cookies")
        .ok_or_else(|| P9xError::FailedDependency("Selecciona una cuenta TikTok con sesión.".into()))?;
    if !account.username.is_empty() && !p9x_core::clean_handle(&account.username).eq_ignore_ascii_case(&p9x_core::clean_handle(&target.handle)) {
        return Err(P9xError::BadRequest("La sesión seleccionada pertenece a otra campaña.".into()));
    }
    let cookies = state.store.account_cookies_abs_path(&account);
    if !cookies.is_file() {
        return Err(P9xError::FailedDependency("Archivo de sesión TikTok no disponible.".into()));
    }
    let _guard = state.growth_upload_lock.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una operación de TikTok Studio en curso.".into()))?;
    let use_vpn = target.autopilot.get("useVpn").and_then(|v| v.as_bool()).unwrap_or(state.use_vpn);
    let mut report = if use_vpn {
        let mode = if audit { "--inspect-studio-posts" } else { "--check-upload-session" };
        let response = state.vpn.run_tiktok(vec![
            mode.into(), "--cookies".into(), cookies.to_string_lossy().into_owned(),
            "--handle".into(), target.handle.clone(),
        ], 110).await?;
        if response["exitCode"].as_i64() != Some(0) {
            return Err(P9xError::BadGateway("TikTok Studio terminó con error en la VPN.".into()));
        }
        response["stdout"].as_str().unwrap_or_default().lines().rev()
            .find_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .ok_or_else(|| P9xError::BadGateway("TikTok Studio devolvió una respuesta inválida.".into()))?
    } else if audit {
        serde_json::to_value(p9x_stealth::inspect_studio_posts(&cookies, &target.handle).await)?
    } else {
        serde_json::to_value(p9x_stealth::check_upload_session(&cookies, &target.handle, None).await)?
    };
    if report["ok"].as_bool() != Some(true) || (!audit && report["authenticated"].as_bool() != Some(true)) {
        return Err(P9xError::FailedDependency("TikTok Studio no confirmó la sesión. Comprueba las cookies y el acceso desde el navegador.".into()));
    }
    if audit {
        for (raw, ui) in [("fyp_checked", "fypChecked"), ("fyp_blocked_count", "fypBlockedCount"), ("avg_views", "avgViews")] {
            report[ui] = report.get(raw).or_else(|| report.get(ui)).cloned().unwrap_or_default();
        }
        if report["fypChecked"].as_u64().unwrap_or_default() == 0 {
            return Err(P9xError::FailedDependency("TikTok Studio no devolvió publicaciones auditables.".into()));
        }
    }
    let mut public = serde_json::json!({
        "ok": true, "authenticated": !audit, "status_text": "Sesión TikTok Studio confirmada."
    });
    if audit {
        public = serde_json::json!({
            "ok": true, "checkedAt": chrono::Utc::now().to_rfc3339(),
            "fypChecked": report["fypChecked"], "fypBlockedCount": report["fypBlockedCount"],
            "avgViews": report["avgViews"]
        });
    }
    state.store.update_config(|cfg| {
        let saved = cfg.growth_targets.iter_mut().find(|item| item.id == target.id && item.account_id == target.account_id && item.handle == target.handle)
            .ok_or_else(|| P9xError::Conflict("La campaña cambió durante la consulta.".into()))?;
        let key = if audit { "lastFypAudit" } else { "lastUploadSessionCheck" };
        saved.extra.insert(key.into(), public.clone());
        Ok(())
    })?;
    Ok(public)
}

async fn growth_check_session(
    State(state): State<AppState>, Path(id): Path<String>, body: Option<Json<serde_json::Value>>,
) -> ApiResult<Json<serde_json::Value>> {
    let target = growth_target(&state, &id)?;
    let override_id = body.as_ref().and_then(|Json(body)| body["accountId"].as_str()).filter(|id| !id.is_empty());
    let report = growth_studio_check(&state, &target, override_id.unwrap_or(&target.account_id), false).await?;
    Ok(growth_profile_response(&state, "session", report))
}

async fn growth_audit_fyp(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let target = growth_target(&state, &id)?;
    let report = growth_studio_check(&state, &target, &target.account_id, true).await?;
    Ok(growth_profile_response(&state, "audit", report))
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
    Json(mut funnel): Json<GrowthFunnel>,
) -> ApiResult<Json<serde_json::Value>> {
    let apply_now = funnel.extra.remove("applyNow").is_some_and(|value| value == true);
    if apply_now {
        let mut result = apply_growth_funnel(&state, funnel)?;
        result["sync"] = serde_json::json!({
            "appliedStreamIds": result["appliedStreamIds"],
            "skippedStreams": result["skippedStreams"]
        });
        return Ok(Json(result));
    }
    state.store.update_config(|cfg| {
        cfg.growth_funnel = funnel;
        Ok(())
    })?;
    state.growth.emit_state();
    let mut result = state.growth.get_state_snapshot();
    result["success"] = serde_json::json!(true);
    Ok(Json(result))
}

async fn growth_apply_funnel(
    State(state): State<AppState>, body: Option<Json<serde_json::Value>>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut funnel = state.store.snapshot().growth_funnel;
    funnel.enabled = body.as_ref().and_then(|Json(body)| body["enabled"].as_bool()).unwrap_or(true);
    Ok(Json(apply_growth_funnel(&state, funnel)?))
}

fn apply_growth_funnel(state: &AppState, mut funnel: GrowthFunnel) -> Result<serde_json::Value, P9xError> {
    let cfg = state.store.snapshot();
    let mut messages = state.growth.build_funnel_promo_messages(Some(&funnel));
    let promoted = messages.len();
    if funnel.enabled && promoted == 0 {
        return Err(P9xError::BadRequest("No hay campañas activas en promoción.".into()));
    }
    let base = cfg.donation_defaults;
    if (!funnel.enabled || funnel.include_existing_donation) && !base.text.trim().is_empty() {
        messages.push(base.text);
    }
    let text = messages.join(" | ");
    let mut applied = Vec::new();
    let mut skipped = Vec::new();
    for slot in state.streams.list_streams().into_iter().filter(|slot| matches!(slot.status.as_str(), "starting" | "running")) {
        match state.streams.update_donation(&slot.id, Some(!(funnel.enabled || base.enabled)), Some(text.clone())) {
            Ok(_) => applied.push(slot.id),
            Err(err) => skipped.push(serde_json::json!({ "id": slot.id, "reason": err.to_string() })),
        }
    }
    funnel.last_synced_at = Some(chrono::Utc::now().to_rfc3339());
    state.store.update_config(|cfg| {
        cfg.growth_funnel = funnel.clone();
        Ok(())
    })?;
    state.growth.emit_state();
    let mut result = state.growth.get_state_snapshot();
    result["success"] = serde_json::json!(true);
    result["activeTargetsCount"] = serde_json::json!(promoted);
    result["appliedStreamIds"] = serde_json::json!(applied);
    result["skippedStreams"] = serde_json::json!(skipped);
    result["combinedText"] = serde_json::json!(text);
    Ok(result)
}

async fn growth_search_clips(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let query = q.get("q").map(String::as_str).unwrap_or("gaming");
    let limit = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(12);
    let short_only = q.get("shortOnly").is_some_and(|flag| matches!(flag.as_str(), "1" | "true"));
    let items = state.growth.search_clips(query, short_only, limit).await?;
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "items": items })))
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

async fn growth_render_clip(
    State(state): State<AppState>,
    Json(request): Json<p9x_content::growth::ClipRenderRequest>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let job = state.growth.queue_clip_render(request)?;
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "success": true, "job": job }))))
}

async fn growth_upload_clip(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(options): Json<p9x_content::growth::GrowthUploadOptions>,
) -> ApiResult<Json<serde_json::Value>> {
    let _guard = state.growth_upload_lock.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una subida manual en curso.".into()))?;
    let _cdrama_guard = if state.growth.list_clips().iter().any(|clip|
        clip.id == id && !clip.series_id.is_empty())
    {
        Some(state.cdrama_operation.try_lock()
            .map_err(|_| P9xError::Conflict("Ya hay una operación C-Drama en curso.".into()))?)
    } else { None };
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
        (
            StatusCode::OK,
            "<!doctype html><meta charset=utf-8><title>YouTube conectado</title><p>Canal conectado. Vuelve al panel y actualiza el estado.</p><script>if(window.opener){try{window.opener.postMessage({type:'p9x_youtube_oauth_done',ok:true},'*');}catch(_){}}setTimeout(function(){try{window.close();}catch(_){}},1200);</script>",
        )
    } else {
        (
            StatusCode::BAD_REQUEST,
            "<!doctype html><meta charset=utf-8><title>Conexión YouTube</title><p>No se pudo completar la conexión. Inicia una nueva autorización desde el panel.</p><script>if(window.opener){try{window.opener.postMessage({type:'p9x_youtube_oauth_done',ok:false},'*');}catch(_){}}</script>",
        )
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
    let _job = state
        .remotion
        .start_production(topic, account, voice, dur, style)?;
    let mut snapshot = serde_json::to_value(state.remotion.get_state()).unwrap_or_default();
    if let Some(obj) = snapshot.as_object_mut() {
        obj.insert("ok".into(), serde_json::json!(true));
    }
    Ok(Json(snapshot))
}

async fn remotion_cancel(State(state): State<AppState>) -> Json<serde_json::Value> {
    let (cancelled, message) = state.remotion.cancel_production("Cancelado por el usuario");
    let mut snapshot = serde_json::to_value(state.remotion.get_state()).unwrap_or_default();
    if let Some(obj) = snapshot.as_object_mut() {
        obj.insert("ok".into(), serde_json::json!(true));
        obj.insert("cancelled".into(), serde_json::json!(cancelled));
        obj.insert("message".into(), serde_json::json!(message));
    }
    Json(snapshot)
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

async fn kids_cancel(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let result = state.kids_shorts.cancel_production().await?;
    Ok(kids_oauth_result(&state, result))
}

async fn kids_delete_video(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.kids_shorts.delete_video(&filename)?;
    let mut resp = kids_oauth_result(&state, deleted.clone()).0;
    resp["deleted"] = deleted;
    Ok(Json(resp))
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

async fn kids_analytics(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let force_refresh = q
        .get("refresh")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let max_videos = q
        .get("maxVideos")
        .or_else(|| q.get("max_videos"))
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(12)
        .clamp(1, 50);

    let snap_val: serde_json::Value = if force_refresh {
        let _guard = state.yt_analytics_lock.lock().await;
        let fresh = state.yt_analytics.get_or_refresh(true, max_videos).await?;
        serde_json::to_value(fresh).unwrap_or_default()
    } else {
        match state.yt_analytics.load_cached() {
            Some(snap) => serde_json::to_value(snap).unwrap_or_default(),
            None => serde_json::Value::Null,
        }
    };

    let mut body = serde_json::Map::new();
    if let Some(obj) = snap_val.as_object() {
        for (k, v) in obj {
            body.insert(k.clone(), v.clone());
        }
    } else {
        body.insert("channels".into(), serde_json::json!([]));
        body.insert(
            "totals".into(),
            serde_json::json!({ "subscribers": 0, "views": 0, "likes": 0, "comments": 0, "videos": 0 }),
        );
        body.insert("fromCache".into(), serde_json::json!(true));
    }
    body.insert("ok".into(), serde_json::json!(true));
    body.insert("analytics".into(), snap_val);
    Ok(Json(serde_json::Value::Object(body)))
}

async fn kids_trending_chars(State(state): State<AppState>) -> Json<serde_json::Value> {
    let mut result = state.kids_shorts.trending_characters();
    result["success"] = serde_json::json!(true);
    Json(result)
}

async fn kids_trending_sync(State(state): State<AppState>, body: Option<Json<serde_json::Value>>) -> ApiResult<Json<serde_json::Value>> {
    let limit = body.as_ref().and_then(|Json(body)| body["downloadTop"].as_u64()).unwrap_or(3);
    let output = state.kids_shorts.sync_trending(limit).await?;
    let mut result = state.kids_shorts.get_state_snapshot();
    result["success"] = serde_json::json!(true);
    result["result"] = output;
    Ok(Json(result))
}

async fn kids_chars_download(State(state): State<AppState>, Json(body): Json<serde_json::Value>) -> ApiResult<Json<serde_json::Value>> {
    let output = state.kids_shorts.download_character(&body).await?;
    let mut result = state.kids_shorts.get_state_snapshot();
    result["success"] = serde_json::json!(true);
    result["result"] = output;
    Ok(Json(result))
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
    Ok(kids_oauth_result(&state, res))
}

async fn kids_zd_verify(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = state.kids_shorts.verify_zendriver_cookies(&channel_id).await?;
    Ok(kids_oauth_result(&state, res))
}

async fn kids_zd_delete_cookies(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.kids_shorts.delete_zendriver_cookies(&channel_id)?;
    let mut resp = kids_oauth_result(&state, deleted.clone()).0;
    resp["deleted"] = deleted;
    Ok(Json(resp))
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
    let privacy = p9x_stealth::YouTubePrivacy::parse(&body.privacy)?;
    let privacy_str = match privacy {
        p9x_stealth::YouTubePrivacy::Unlisted => "unlisted",
        p9x_stealth::YouTubePrivacy::Private => "private",
        p9x_stealth::YouTubePrivacy::Public => "public",
    };
    let title = [&clip.hook_text, &clip.source_title].into_iter()
        .find(|text| !text.trim().is_empty())
        .map(|text| text.chars().take(86).collect::<String>())
        .unwrap_or_else(|| "Clip".into());
    let full_title = format!("{title} #Shorts");
    let tags: Vec<String> = clip
        .hashtags
        .into_iter()
        .map(|tag| tag.trim_start_matches('#').to_string())
        .collect();

    // 1. Prefer official OAuth2 upload when channel has active non-expired, non-quota-blocked OAuth2.
    let account_lc = body.account.trim().to_ascii_lowercase();
    let ch_summary = state
        .kids_shorts
        .get_oauth_summary()
        .into_iter()
        .find(|c| c["id"].as_str() == Some(account_lc.as_str()));
    let oauth_ready = ch_summary.as_ref().is_some_and(|c| {
        c["connected"] == true && c["oauthExpired"] != true && c["quotaBlocked"] != true
    });
    let mut oauth_err: Option<P9xError> = None;
    if oauth_ready {
        match state
            .kids_shorts
            .upload_external_mp4_via_oauth(
                &video_path,
                &account_lc,
                &full_title,
                &clip.caption,
                &tags,
                privacy_str,
            )
            .await
        {
            Ok(mut res)
                if res["status"].as_str() == Some("success")
                    && res["video_id"].as_str().is_some_and(|s| !s.is_empty()) =>
            {
                res["ok"] = serde_json::json!(true);
                if res.get("engine").is_none() {
                    res["engine"] = serde_json::json!("oauth2");
                }
                return Ok(Json(serde_json::json!({
                    "ok": true,
                    "success": true,
                    "result": res
                })));
            }
            Ok(res) => {
                let err_msg = res["error"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Subida OAuth2 no completada");
                state.kids_shorts.push_log(
                    "warn",
                    &format!("Subida OAuth2 falló para '{account_lc}' ({err_msg}); intentando respaldo Zendriver."),
                );
                oauth_err = Some(P9xError::BadGateway(err_msg.to_string()));
            }
            Err(err) => {
                state.kids_shorts.push_log(
                    "warn",
                    &format!("Subida OAuth2 falló para '{account_lc}' ({err}); intentando respaldo Zendriver."),
                );
                oauth_err = Some(err);
            }
        }
    }

    // 2. Fallback to Zendriver YouTube Studio cookies.
    let cookies_path = state.kids_shorts.zendriver_cookies_path(&account_lc)?;
    if !cookies_path.is_file() {
        if let Some(err) = oauth_err {
            return Err(err.into());
        }
        return Err(P9xError::FailedDependency(
            "Falta la sesión YouTube (OAuth2 vigente o cookies Zendriver) del canal seleccionado.".into(),
        )
        .into());
    }
    let options = p9x_stealth::YouTubeUploadOptions {
        cookies_path,
        video_path,
        title: full_title,
        description: clip.caption,
        tags,
        privacy,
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
    Ok(fb_reply(&state, "deleted", serde_json::json!(deleted)))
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
    Ok(fb_reply(&state, "sync", serde_json::to_value(res).unwrap_or_default()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use p9x_core::{
        FailureReason, IsolationMode, StageMetricRecord, StageOutcome, WorkerRuntime, WorkerStage,
    };

    #[tokio::test]
    async fn system_resource_budget_serializes_stage_runtime_metrics_and_filters() {
        let budget = p9x_core::global_resource_budget();
        budget.record_metric(StageMetricRecord {
            timestamp: chrono::Utc::now().to_rfc3339(),
            stage: WorkerStage::Discovery,
            runtime: WorkerRuntime::Python,
            job_name: "test.routes_content_budget".into(),
            duration_ms: 150,
            queue_wait_ms: 10,
            time_to_first_output_ms: Some(25),
            external_wait_ms: 40,
            cpu_user_ms: Some(30),
            cpu_sys_ms: Some(10),
            peak_rss_kb: Some(12_345),
            peak_pss_kb: Some(9_876),
            temp_bytes: Some(2048),
            media_duration_ms: Some(1500),
            rtf: None,
            exit_code: Some(0),
            outcome: StageOutcome::Ok,
            failure_reason: FailureReason::Completed,
            isolation_mode: IsolationMode::ProcessGroup,
            reason: None,
        });

        let Json(full) = system_resource_budget(Query(HashMap::new())).await;
        assert!(full.get("config").is_some());
        assert!(full.get("queue").is_some());
        assert!(full.get("by_stage").is_some());
        let sr = full
            .pointer("/by_stage_runtime/discovery:python")
            .expect("discovery:python aggregate serialized");
        assert!(sr["p50_duration_ms"].as_u64().unwrap_or(0) >= 150);
        assert!(sr["p95_duration_ms"].as_u64().unwrap_or(0) >= 150);
        assert!(sr["total_external_wait_ms"].as_u64().unwrap_or(0) >= 40);
        assert!(sr["total_local_compute_ms"].as_u64().unwrap_or(0) >= 110);

        let mut params = HashMap::new();
        params.insert("stage".into(), "discovery".into());
        params.insert("runtime".into(), "python".into());
        let Json(filtered) = system_resource_budget(Query(params)).await;
        let recent = filtered["recent"].as_array().expect("recent array");
        assert!(!recent.is_empty());
        assert!(
            recent
                .iter()
                .all(|r| r["stage"] == "discovery" && r["runtime"] == "python")
        );
    }
}
