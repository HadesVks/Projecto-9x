use crate::state::{
    ApiError, ApiResult, AppState, assert_vpn_ready, resolve_live_use_vpn, run_tiktok_command,
};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use p9x_core::{
    Account, AccountStore, AutoMonitor, DonationDefaults, LiveSchedule, P9xError, RadarCreator,
    VpnWatchdogConfig, VtuberProfile, atomic_write_bytes,
};
use p9x_dance::{DancePreviewOptions, render_dance_preview_png};
use p9x_stream::{StreamConfig, engine::dance_music_extension, validate_tiktok_policy_compliance};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;

pub fn router() -> Router<AppState> {
    Router::new()
        // Vendor assets
        .route("/vendor/{asset}", get(serve_vendor_asset))
        // Safety
        .route("/api/safety", get(get_safety))
        .route("/api/safety/check", post(check_safety_all))
        .route("/api/safety/{account_id}/check", post(check_safety_one))
        // Accounts
        .route("/api/accounts", get(list_accounts).post(create_account))
        .route("/api/accounts/inspect-cookies", post(inspect_cookies))
        .route("/api/accounts/streamlabs/auth-start", post(streamlabs_auth_start))
        .route("/api/accounts/streamlabs/auth-exchange", post(streamlabs_auth_exchange))
        .route("/api/accounts/{id}/streamlabs/categories", get(streamlabs_categories))
        .route("/api/accounts/{id}", put(update_account).delete(delete_account))
        .route("/api/accounts/{id}/verify", post(verify_account))
        .route("/api/accounts/verify-all", post(verify_all_accounts))
        // Donations & Streams
        .route("/api/donations/defaults", patch(patch_donation_defaults))
        .route("/api/streams/{id}/donation", patch(patch_stream_donation))
        .route("/api/streams", get(list_streams).post(start_stream))
        .route("/api/streams/{id}/logs", get(stream_logs))
        .route("/api/streams/{id}/stop", post(stop_stream))
        .route("/api/streams/{id}", delete(remove_stream))
        .route("/api/streams/{id}/dance-config", patch(patch_dance_config))
        .route("/api/streams/{id}/live-goal", post(set_live_goal))
        .route("/api/streams/{id}/dance-test", post(dance_test))
        .route("/api/policy/check", post(policy_check))
        // Dance music & preview
        .route("/api/dance-party/music", get(list_dance_music).post(upload_dance_music))
        .route("/api/dance-party/music/{filename}", delete(delete_dance_music))
        .route("/api/dance-party/preview", get(dance_preview))
        // VTuber profiles
        .route("/api/vtuber/profiles", get(list_vtuber_profiles).post(save_vtuber_profile))
        .route("/api/vtuber/profiles/{id}", delete(delete_vtuber_profile))
        .route(
            "/api/vtuber/profiles/{id}/clip/{state}",
            post(upload_vtuber_clip).delete(delete_vtuber_clip),
        )
        .route("/api/vtuber/flow-prompts", post(vtuber_flow_prompts))
        // Monitors
        .route("/api/monitors", get(list_monitors).post(create_monitor))
        .route("/api/monitors/{id}", put(update_monitor).delete(delete_monitor))
        .route("/api/monitors/{id}/toggle", patch(toggle_monitor))
        .route("/api/monitors/{id}/check", post(check_monitor))
        // Discovery & Radar
        .route("/api/discovery/search", get(discovery_search))
        .route("/api/discovery/lookup", get(discovery_lookup))
        .route("/api/discovery/radar", get(discovery_radar).post(add_radar))
        .route("/api/discovery/radar/{handle}", patch(patch_radar).delete(delete_radar))
        .route("/api/system/discovery-metrics", get(discovery_metrics))
        .route(
            "/api/youtube/websub/callback",
            get(youtube_websub_verify).post(youtube_websub_notify),
        )
        // VPN
        .route("/api/vpn/status", get(vpn_status))
        .route("/api/vpn/toggle", post(vpn_toggle))
        .route("/api/vpn/profiles", post(vpn_upload_profile))
        .route("/api/vpn/profiles/{id}/activate", post(vpn_activate_profile))
        .route("/api/vpn/profiles/{id}", delete(vpn_delete_profile))
        .route("/api/vpn/credentials", post(vpn_credentials))
        .route("/api/vpn/reset-traffic", post(vpn_reset_traffic))
        .route("/api/vpn/logs", get(vpn_logs))
        .route("/api/vpn/watchdog", get(vpn_watchdog_get).patch(vpn_watchdog_patch))
        .route("/api/vpn/failover", post(vpn_failover))
        // Live Analytics
        .route("/api/analytics/live", get(analytics_live).delete(analytics_clear))
        .route("/api/analytics/live.csv", get(analytics_csv))
        // Live Schedules
        .route("/api/schedules", get(list_schedules).post(create_schedule))
        .route("/api/schedules/{id}", patch(patch_schedule).delete(delete_schedule))
        .route("/api/schedules/tick", post(tick_schedules))
}

async fn serve_vendor_asset(
    State(state): State<AppState>,
    Path(asset): Path<String>,
) -> ApiResult<Response> {
    let rel = match asset.as_str() {
        "chart.umd.min.js" | "chart.js" => "node_modules/chart.js/dist/chart.umd.min.js",
        "gsap.min.js" | "gsap.js" => "node_modules/gsap/dist/gsap.min.js",
        "lucide.min.js" | "lucide.js" => "node_modules/lucide/dist/umd/lucide.min.js",
        _ => return Err(ApiError(P9xError::NotFound(format!("Vendor asset '{asset}' no encontrado")))),
    };
    let full = state.paths.root.join(rel);
    let data = fs::read(&full).map_err(|_| ApiError(P9xError::NotFound(rel.into())))?;
    let mut resp = data.into_response();
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/javascript; charset=utf-8"),
    );
    Ok(resp)
}

// ── Safety ───────────────────────────────────────────────────────────────────

fn parse_safety_entry(
    raw: &serde_json::Value,
    prev: Option<&p9x_core::AccountSafetyEntry>,
) -> p9x_core::AccountSafetyEntry {
    let now = chrono::Utc::now().to_rfc3339();
    let ok = raw
        .get("ok")
        .and_then(|v| v.as_bool())
        .or_else(|| raw.get("success").and_then(|v| v.as_bool()))
        .unwrap_or(false);
    let active_violations = raw
        .get("active_violations")
        .or_else(|| raw.get("activeViolations"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let history_violations = raw
        .get("history_violations")
        .or_else(|| raw.get("historyViolations"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let revoked_permissions = raw
        .get("revoked_permissions")
        .or_else(|| raw.get("revokedPermissions"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let score_transactions = raw
        .get("score_transactions")
        .or_else(|| raw.get("scoreTransactions"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let score = raw
        .get("score")
        .and_then(|v| v.as_f64())
        .or_else(|| raw.pointer("/standing/score").and_then(|v| v.as_f64()))
        .or_else(|| prev.and_then(|p| p.score));
    let score_max = raw
        .get("score_max")
        .or_else(|| raw.get("scoreMax"))
        .and_then(|v| v.as_f64())
        .or_else(|| prev.and_then(|p| p.score_max))
        .or(Some(100.0));
    let score_available = raw
        .get("score_available")
        .or_else(|| raw.get("scoreAvailable"))
        .and_then(|v| v.as_bool())
        .unwrap_or(score.is_some());
    let score_tier = raw
        .get("score_tier")
        .or_else(|| raw.get("scoreTier"))
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| {
            match score {
                Some(s) if s >= 90.0 => "Excelente".into(),
                Some(s) if s >= 75.0 => "Precaución".into(),
                Some(_) => "Riesgo".into(),
                None => "Sin revisar".into(),
            }
        });
    let active_count = raw
        .get("active_count")
        .or_else(|| raw.get("activeCount"))
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(active_violations.len());
    let history_count = raw
        .get("history_count")
        .or_else(|| raw.get("historyCount"))
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(history_violations.len());
    let transactions_total = raw
        .get("transactions_total")
        .or_else(|| raw.get("transactionsTotal"))
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(score_transactions.len());
    let err_msg = raw
        .get("error")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let status = if !ok {
        "error".to_string()
    } else if active_count > 0 || !revoked_permissions.is_empty() {
        "active_violation".to_string()
    } else {
        "clean".to_string()
    };

    p9x_core::AccountSafetyEntry {
        ok,
        checked_at: now.clone(),
        status,
        score,
        score_max,
        score_available,
        score_tier,
        alarm_type: raw
            .get("alarm_type")
            .or_else(|| raw.get("alarmType"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        alarm_end_time: raw
            .get("alarm_end_time")
            .or_else(|| raw.get("alarmEndTime"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        latest_updated_time: raw
            .get("latest_updated_time")
            .or_else(|| raw.get("latestUpdatedTime"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        revoked_permissions,
        active_count,
        history_count,
        active_violations,
        history_violations,
        transactions_total,
        score_transactions,
        room_flags: raw
            .get("room_flags")
            .or_else(|| raw.get("roomFlags"))
            .and_then(|v| v.as_object())
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default(),
        errors: err_msg.clone().into_iter().collect(),
        error: err_msg.clone(),
        last_error_at: if err_msg.is_some() { Some(now) } else { None },
        extra: Default::default(),
    }
}

fn record_safety_result_and_alert(
    state: &AppState,
    acc: &p9x_core::Account,
    raw: &serde_json::Value,
) -> p9x_core::P9xResult<p9x_core::AccountSafetyEntry> {
    let prev = state.safety.snapshot().by_account.get(&acc.id).cloned();
    let entry = parse_safety_entry(raw, prev.as_ref());
    state.safety.record_account_result(&acc.id, entry.clone())?;

    let account_label = if !acc.username.trim().is_empty() {
        format!("@{}", acc.username.trim().trim_start_matches('@'))
    } else if !acc.name.trim().is_empty() {
        acc.name.clone()
    } else {
        acc.id.clone()
    };

    let prev_active = prev.as_ref().map(|p| p.active_count).unwrap_or(0);
    let prev_score = prev.as_ref().and_then(|p| p.score);
    if entry.ok && entry.active_count > 0 && (entry.active_count > prev_active || prev.is_none()) {
        let first = entry.active_violations.first();
        let title = first
            .and_then(|v| v.get("title").and_then(|s| s.as_str()))
            .unwrap_or("Restricción LIVE detectada");
        let reason = first
            .and_then(|v| v.get("reason").and_then(|s| s.as_str()))
            .unwrap_or("Revisa el panel de infracciones");
        let alert = serde_json::json!({
            "type": "active_violation",
            "accountId": acc.id,
            "accountLabel": account_label,
            "title": title,
            "reason": reason,
            "activeCount": entry.active_count,
            "score": entry.score,
            "timestamp": chrono::Utc::now().to_rfc3339(),
        });
        let _ = state.safety.push_alert(alert.clone());
        state.bus.emit("safety_alert", alert);
    } else if entry.ok
        && let (Some(old_s), Some(new_s)) = (prev_score, entry.score)
        && (new_s - old_s).abs() >= 0.5
    {
        let alert = serde_json::json!({
            "type": "score_change",
            "accountId": acc.id,
            "accountLabel": account_label,
            "previousScore": old_s,
            "score": new_s,
            "timestamp": chrono::Utc::now().to_rfc3339(),
        });
        let _ = state.safety.push_alert(alert.clone());
        state.bus.emit("safety_alert", alert);
    }

    Ok(entry)
}

async fn get_safety(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ok": true,
        "success": true,
        "safety": state.build_safety_snapshot_json(),
    }))
}

async fn check_safety_all(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let all = state.store.list_accounts_safe();
    let mut checked = 0usize;
    let mut failed = 0usize;
    let mut errors: Vec<serde_json::Value> = Vec::new();
    for acc in &all {
        if acc.platform == "tiktok"
            && acc.auth_type == "cookies"
            && let Some(raw) = state.store.get_account_raw(&acc.id)
        {
            checked += 1;
            let cookies = state.store.account_cookies_abs_path(&raw);
            let args = vec![
                "--check-violations".into(),
                "--cookies".into(),
                cookies.to_string_lossy().into(),
                "--light-mode".into(),
                "1".into(),
            ];
            let res_val = match run_tiktok_command(&state.tiktok, &state.vpn, state.use_vpn, args, 25).await {
                Ok(v) => v,
                Err(err) => serde_json::json!({ "ok": false, "error": err.to_string() }),
            };
            let entry = record_safety_result_and_alert(&state, &raw, &res_val)?;
            if !entry.ok {
                failed += 1;
                errors.push(serde_json::json!({
                    "accountId": raw.id,
                    "error": entry.error.unwrap_or_else(|| "Error consultando infracciones.".into()),
                }));
            }
        }
    }
    let snap = state.build_safety_snapshot_json();
    state.bus.emit("safety_updated", snap.clone());
    if checked > 0 && failed == checked {
        let detail = errors
            .first()
            .and_then(|e| e.get("error").and_then(|v| v.as_str()))
            .unwrap_or("Error consultando infracciones de TikTok.");
        return Err(ApiError(P9xError::BadGateway(detail.to_string())));
    }
    Ok(Json(serde_json::json!({
        "ok": failed == 0,
        "success": failed == 0,
        "checked": checked,
        "failed": failed,
        "errors": errors,
        "safety": snap,
    })))
}

async fn check_safety_one(
    State(state): State<AppState>,
    Path(account_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let acc = state
        .store
        .get_account_raw(&account_id)
        .ok_or_else(|| ApiError(P9xError::NotFound(format!("Cuenta '{account_id}' no encontrada"))))?;
    let cookies = state.store.account_cookies_abs_path(&acc);
    let args = vec![
        "--check-violations".into(),
        "--cookies".into(),
        cookies.to_string_lossy().into(),
    ];
    let res_val = match run_tiktok_command(&state.tiktok, &state.vpn, state.use_vpn, args, 35).await {
        Ok(v) => v,
        Err(err) => serde_json::json!({ "ok": false, "error": err.to_string() }),
    };
    let entry = record_safety_result_and_alert(&state, &acc, &res_val)?;
    let snap = state.build_safety_snapshot_json();
    state.bus.emit("safety_updated", snap.clone());
    if !entry.ok {
        return Err(ApiError(P9xError::BadGateway(
            entry
                .error
                .unwrap_or_else(|| "Error consultando infracciones del canal.".into()),
        )));
    }
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "accountId": account_id,
        "result": res_val,
        "safety": snap,
    })))
}

// ── Accounts ─────────────────────────────────────────────────────────────────

async fn list_accounts(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "accounts": state.list_unified_accounts_safe() }))
}

async fn inspect_cookies(Json(body): Json<serde_json::Value>) -> ApiResult<Json<serde_json::Value>> {
    let raw = body
        .get("cookiesJson")
        .or_else(|| body.get("cookiesRaw"))
        .or_else(|| body.get("cookies"))
        .or_else(|| body.get("raw"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let (_, meta) = AccountStore::inspect_cookies_raw(raw)?;
    Ok(Json(serde_json::json!({ "ok": true, "meta": meta })))
}

async fn streamlabs_auth_start(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let res = run_tiktok_command(
        &state.tiktok,
        &state.vpn,
        state.use_vpn,
        vec!["--streamlabs-auth-start".into()],
        20,
    )
    .await?;
    Ok(Json(res))
}

fn percent_decode_query_val(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
            continue;
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn extract_streamlabs_code(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let query_part = trimmed
        .split_once('?')
        .map(|(_, q)| q)
        .or_else(|| trimmed.contains("code=").then_some(trimmed));
    if let Some(q) = query_part {
        let q = q.split('#').next().unwrap_or(q);
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k.trim() == "code"
            {
                let decoded = percent_decode_query_val(v.trim());
                if !decoded.trim().is_empty() {
                    return decoded.trim().to_string();
                }
            }
        }
    }
    trimmed.to_string()
}

async fn streamlabs_auth_exchange(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let raw_code = body
        .get("codeOrUrl")
        .or_else(|| body.get("code"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let code = extract_streamlabs_code(raw_code);
    if code.is_empty() {
        return Err(ApiError(P9xError::BadRequest(
            "Falta 'codeOrUrl' o 'code' de autorización Streamlabs.".into(),
        )));
    }
    let verifier = body
        .get("codeVerifier")
        .or_else(|| body.get("verifier"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if verifier.is_empty() {
        return Err(ApiError(P9xError::BadRequest(
            "Falta 'codeVerifier' de Streamlabs.".into(),
        )));
    }
    let res = run_tiktok_command(
        &state.tiktok,
        &state.vpn,
        state.use_vpn,
        vec![
            "--streamlabs-auth-exchange".into(),
            "--code".into(),
            code,
            "--verifier".into(),
            verifier.into(),
        ],
        25,
    )
    .await?;
    Ok(Json(res))
}

async fn streamlabs_categories(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let account = state.store.get_account_raw(&id)
        .ok_or_else(|| ApiError(P9xError::NotFound(format!("Cuenta '{id}' no encontrada"))))?;
    if account.platform != "tiktok" || account.auth_type != "streamlabs" {
        return Err(P9xError::BadRequest("La cuenta no usa Streamlabs TikTok.".into()).into());
    }
    let search: String = query.get("q").map_or("", |q| q.trim()).chars().take(25).collect();
    let use_vpn = resolve_live_use_vpn(None, account.use_vpn, &account.platform, state.use_vpn);
    let token_file_opt = state.store.ensure_streamlabs_token_file(&account)?;
    let categories = if use_vpn {
        assert_vpn_ready(&state.vpn).await?;
        let token_file = token_file_opt
            .ok_or_else(|| P9xError::ServiceUnavailable("Falta el token OAuth de Streamlabs.".into()))?;
        let accounts_dir = state.paths.tiktok_accounts_dir.canonicalize()
            .map_err(|_| P9xError::ServiceUnavailable("Directorio de cuentas de TikTok no disponible.".into()))?;
        let canonical = token_file.canonicalize()
            .ok().filter(|p| p.starts_with(&accounts_dir) && p.is_file()
                && p.extension().is_some_and(|ext| ext == "json"))
            .ok_or_else(|| P9xError::ServiceUnavailable("Archivo de Streamlabs no disponible.".into()))?;
        let mut args = vec!["--streamlabs-categories".into(), "--token-file".into(), canonical.to_string_lossy().into_owned()];
        if !search.is_empty() {
            args.extend(["--query".into(), search]);
        }
        let result = run_tiktok_command(&state.tiktok, &state.vpn, true, args, 25).await?;
        result.get("categories").filter(|v| v.is_array()).cloned()
            .ok_or_else(|| P9xError::ServiceUnavailable("Streamlabs no devolvió un catálogo.".into()))?
    } else {
        let token = if !account.streamlabs_token.trim().is_empty() {
            account.streamlabs_token.trim().to_string()
        } else if let Some(tf) = token_file_opt {
            p9x_tiktok::streamlabs::load_token_from_file(&tf)
                .map_err(|_| P9xError::ServiceUnavailable("No se pudo leer el token de Streamlabs.".into()))?
        } else {
            return Err(P9xError::ServiceUnavailable("Falta el token OAuth de Streamlabs.".into()).into());
        };
        let client = p9x_tiktok::streamlabs::StreamlabsClient::new(&token, 20)
            .map_err(|_| P9xError::ServiceUnavailable("No se pudo inicializar Streamlabs.".into()))?;
        let categories = client.search_categories(&search).await
            .map_err(|_| P9xError::ServiceUnavailable("No se pudo consultar el catálogo de Streamlabs.".into()))?;
        serde_json::to_value(categories).map_err(P9xError::from)?
    };
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "accountId": id, "categories": categories })))
}

fn extract_cookies_raw(body: &mut serde_json::Value) -> Option<String> {
    let map = body.as_object_mut()?;
    let raw = map
        .remove("cookiesJson")
        .or_else(|| map.remove("cookiesRaw"))
        .or_else(|| map.remove("cookies"))
        .and_then(|v| v.as_str().map(String::from));
    // Strip any remaining alias keys so raw cookies never leak into Account.extra / config.json.
    map.remove("cookiesRaw");
    map.remove("cookies");
    raw
}

fn apply_account_patch(acc: &mut Account, body: serde_json::Value) -> Result<(), String> {
    let obj = body
        .as_object()
        .ok_or_else(|| "El cuerpo debe ser un objeto JSON".to_string())?;
    for (k, v) in obj {
        match k.as_str() {
            "id" | "cookiesJson" | "cookiesRaw" | "cookies" => {}
            "name" => {
                if let Some(s) = v.as_str()
                    && !s.trim().is_empty()
                {
                    acc.name = s.trim().to_string();
                }
            }
            "platform" => {
                if let Some(s) = v.as_str()
                    && !s.trim().is_empty()
                {
                    acc.platform = s.trim().to_string();
                }
            }
            "authType" => {
                if let Some(s) = v.as_str()
                    && !s.trim().is_empty()
                {
                    acc.auth_type = s.trim().to_string();
                }
            }
            "cookiesFile" => {
                if let Some(s) = v.as_str()
                    && !s.trim().is_empty()
                {
                    acc.cookies_file = s.trim().to_string();
                }
            }
            "rtmpServer" => {
                if let Some(s) = v.as_str() {
                    acc.rtmp_server = s.trim().to_string();
                }
            }
            "streamKey" => {
                if let Some(s) = v.as_str()
                    && !s.trim().is_empty()
                {
                    acc.stream_key = s.trim().to_string();
                }
            }
            "verified" => {
                if let Some(b) = v.as_bool() {
                    acc.verified = b;
                }
            }
            "username" => {
                if let Some(s) = v.as_str() {
                    acc.username = s.trim().to_string();
                }
            }
            "topicId" => {
                if let Some(s) = v.as_str() {
                    acc.topic_id = s.trim().to_string();
                }
            }
            "streamlabsToken" => {
                if let Some(s) = v.as_str()
                    && !s.trim().is_empty()
                {
                    acc.streamlabs_token = s.trim().to_string();
                }
            }
            "useVpn" => {
                if v.is_null() {
                    acc.use_vpn = None;
                } else if let Some(b) = v.as_bool() {
                    acc.use_vpn = Some(b);
                }
            }
            "fbAccessToken" => {
                if let Some(s) = v.as_str()
                    && !s.trim().is_empty()
                {
                    acc.extra.insert(k.clone(), serde_json::Value::String(s.trim().to_string()));
                }
            }
            _ => {
                acc.extra.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(())
}

async fn create_account(
    State(state): State<AppState>,
    Json(mut body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let cookies_raw = extract_cookies_raw(&mut body);
    let acc: Account = serde_json::from_value(body)
        .map_err(|e| ApiError(P9xError::BadRequest(format!("Cuenta inválida: {e}"))))?;
    let safe = state.store.upsert_account(acc, cookies_raw.as_deref())?;
    Ok(Json(serde_json::json!({ "ok": true, "account": safe })))
}

async fn update_account(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let cookies_raw = extract_cookies_raw(&mut body);
    let mut acc = state
        .store
        .get_account_raw(&id)
        .ok_or_else(|| ApiError(P9xError::NotFound(format!("Cuenta '{id}' no encontrada"))))?;
    apply_account_patch(&mut acc, body)
        .map_err(|e| ApiError(P9xError::BadRequest(format!("Cuenta inválida: {e}"))))?;
    acc.id = id;
    let safe = state.store.upsert_account(acc, cookies_raw.as_deref())?;
    Ok(Json(serde_json::json!({ "ok": true, "account": safe })))
}

async fn delete_account(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.store.delete_account(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "deleted": deleted })))
}

async fn verify_and_persist_tiktok_account(
    state: &AppState,
    id: &str,
) -> Result<(serde_json::Value, serde_json::Value), P9xError> {
    let mut acc = state
        .store
        .get_account_raw(id)
        .ok_or_else(|| P9xError::NotFound(format!("Cuenta '{id}' no encontrada")))?;
    let use_vpn = resolve_live_use_vpn(None, acc.use_vpn, &acc.platform, state.use_vpn);
    if use_vpn {
        assert_vpn_ready(&state.vpn).await?;
    }

    let mut args = if acc.platform == "tiktok" && acc.auth_type == "streamlabs" {
        let token_file = state
            .store
            .ensure_streamlabs_token_file(&acc)?
            .ok_or_else(|| {
                P9xError::BadRequest(
                    "La cuenta Streamlabs TikTok no tiene token OAuth configurado.".into(),
                )
            })?;
        vec![
            "--verify".into(),
            "--auth-mode".into(),
            "streamlabs".into(),
            "--token-file".into(),
            token_file.to_string_lossy().into_owned(),
        ]
    } else {
        let cookies = state.store.account_cookies_abs_path(&acc);
        vec![
            "--verify".into(),
            "--cookies".into(),
            cookies.to_string_lossy().into(),
        ]
    };
    if !acc.username.trim().is_empty() {
        args.push("--handle".into());
        args.push(acc.username.trim().trim_start_matches('@').to_string());
    }
    let res = run_tiktok_command(&state.tiktok, &state.vpn, use_vpn, args, 25)
        .await
        .unwrap_or_else(|e| serde_json::json!({ "ok": false, "valid": false, "error": e.to_string() }));

    if let Some(can_stream) = res
        .get("can_stream")
        .or_else(|| res.get("canStream"))
        .and_then(|v| v.as_bool())
    {
        acc.verified = can_stream;
        acc.extra
            .insert("canStream".into(), serde_json::json!(can_stream));
    }
    if let Some(sess_ok) = res
        .get("session_valid")
        .or_else(|| res.get("sessionValid"))
        .or_else(|| res.get("valid"))
        .and_then(|v| v.as_bool())
    {
        acc.extra
            .insert("sessionValid".into(), serde_json::json!(sess_ok));
    }
    if let Some(st_txt) = res
        .get("status_text")
        .or_else(|| res.get("statusText"))
        .and_then(|v| v.as_str())
        && !st_txt.trim().is_empty()
    {
        acc.extra
            .insert("statusText".into(), serde_json::json!(st_txt.trim()));
    }
    if let Some(followers) = res
        .get("followers_count")
        .or_else(|| res.get("followersCount"))
        .and_then(|v| v.as_u64())
    {
        acc.extra
            .insert("followersCount".into(), serde_json::json!(followers));
    }
    if let Some(uname) = res
        .get("username")
        .or_else(|| res.get("account"))
        .and_then(|v| v.as_str())
        && !uname.trim().is_empty()
    {
        acc.username = uname.trim().trim_start_matches('@').to_string();
    }

    let safe = state.store.upsert_account(acc, None)?;
    Ok((res, serde_json::to_value(safe).unwrap_or_default()))
}

async fn verify_account(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let (res, safe) = verify_and_persist_tiktok_account(&state, &id).await?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "accountId": id,
        "account": safe,
        "result": res,
    })))
}

async fn verify_all_accounts(State(state): State<AppState>) -> Json<serde_json::Value> {
    let all = state.store.list_accounts_safe();
    let mut checked = 0usize;
    let mut ok_count = 0usize;
    let mut expired = 0usize;
    let mut missing = 0usize;
    let mut results = Vec::new();
    let mut issues = Vec::new();
    for a in &all {
        if a.platform == "tiktok" && matches!(a.auth_type.as_str(), "cookies" | "streamlabs") {
            checked += 1;
            match verify_and_persist_tiktok_account(&state, &a.id).await {
                Ok((res, _)) => {
                    let valid = res
                        .get("valid")
                        .or_else(|| res.get("session_valid"))
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let can_stream = res
                        .get("can_stream")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let status_text = res
                        .get("status_text")
                        .or_else(|| res.get("error"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if valid {
                        ok_count += 1;
                    } else {
                        expired += 1;
                        issues.push(serde_json::json!({
                            "id": a.id,
                            "name": a.name,
                            "message": if status_text.is_empty() { "Sesión inválida o expirada" } else { &status_text },
                        }));
                    }
                    results.push(serde_json::json!({
                        "accountId": a.id,
                        "name": a.name,
                        "valid": valid,
                        "canStream": can_stream,
                        "statusText": status_text,
                    }));
                }
                Err(err) => {
                    missing += 1;
                    let msg = err.to_string();
                    issues.push(serde_json::json!({
                        "id": a.id,
                        "name": a.name,
                        "message": msg,
                    }));
                    results.push(serde_json::json!({
                        "accountId": a.id,
                        "name": a.name,
                        "valid": false,
                        "canStream": false,
                        "error": err.to_string(),
                    }));
                }
            }
        }
    }
    let refreshed = state.store.list_accounts_safe();
    Json(serde_json::json!({
        "ok": true,
        "checked": checked,
        "accounts": refreshed,
        "results": results,
        "cookieHealth": {
            "total": checked,
            "ok": ok_count,
            "expired": expired,
            "missing": missing,
            "expiringSoon": 0,
            "issues": issues,
        },
    }))
}

// ── Donations & Streams ──────────────────────────────────────────────────────

async fn patch_donation_defaults(
    State(state): State<AppState>,
    Json(body): Json<DonationDefaults>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.store.update_config(|cfg| {
        cfg.donation_defaults = body.clone();
        Ok(cfg.donation_defaults.clone())
    })?;
    Ok(Json(serde_json::json!({ "ok": true, "donationDefaults": updated })))
}

async fn patch_stream_donation(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let paused = body
        .get("paused")
        .and_then(|v| v.as_bool())
        .or_else(|| body.get("enabled").and_then(|v| v.as_bool()).map(|e| !e));
    let text = body.get("text").and_then(|v| v.as_str()).map(String::from);
    let summary = state.streams.update_donation(&id, paused, text)?;
    let donation = summary.config.donation.clone();
    Ok(Json(serde_json::json!({
        "ok": true,
        "stream": summary,
        "donation": donation,
    })))
}

async fn list_streams(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "streams": state.streams.list_streams() }))
}

async fn stream_logs(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "id": id, "logs": state.streams.get_logs(&id) }))
}

async fn start_stream(
    State(state): State<AppState>,
    Json(cfg): Json<StreamConfig>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let acc = state
        .store
        .get_account_raw(&cfg.account_id)
        .ok_or_else(|| ApiError(P9xError::NotFound("Cuenta destino no encontrada".into())))?;
    let summary = state.streams.create_and_start_stream(cfg, acc).await?;
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "ok": true, "stream": summary }))))
}

async fn stop_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let summary = state.streams.stop_stream(&id).await?;
    Ok(Json(serde_json::json!({ "ok": true, "stream": summary })))
}

async fn remove_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let removed = state.streams.remove_stream(&id)?;
    Ok(Json(serde_json::json!({ "ok": true, "removed": removed })))
}

async fn patch_dance_config(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.streams.update_dance_config(&id, body)?;
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "id": id, "danceConfig": updated, "danceParty": updated })))
}

async fn set_live_goal(
    State(state): State<AppState>, Path(id): Path<String>, Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let slot = state.streams.list_streams().into_iter().find(|slot| slot.id == id)
        .ok_or_else(|| P9xError::NotFound("Directo no encontrado.".into()))?;
    if slot.status != "running" || slot.platform != "tiktok" {
        return Err(P9xError::Conflict("La meta requiere un directo TikTok activo.".into()).into());
    }
    let account = state.store.get_account_raw(&slot.account_id).filter(|account| account.auth_type == "cookies")
        .ok_or_else(|| P9xError::FailedDependency("La meta requiere una cuenta TikTok con cookies.".into()))?;
    let cookies = state.store.account_cookies_abs_path(&account);
    if !cookies.is_file() {
        return Err(P9xError::FailedDependency("Archivo de sesión TikTok no disponible.".into()).into());
    }
    let _guard = state.live_goal_lock.try_lock()
        .map_err(|_| P9xError::Conflict("Ya hay una actualización LIVE Goal en curso.".into()))?;
    let enabled = body["enabled"].as_bool().unwrap_or(true);
    let description = body["description"].as_str().filter(|text| !text.trim().is_empty()).unwrap_or("Meta de la comunidad");
    let description: String = description.trim().chars().take(80).collect();
    let mut args = vec![
        (if enabled { "--set-live-goal" } else { "--cancel-live-goal" }).into(),
        "--session-id".into(), id.clone(), "--cookies".into(), cookies.to_string_lossy().into_owned(),
    ];
    if enabled {
        args.extend(["--live-goal-desc".into(), description.clone()]);
    }
    let slot_use_vpn = state
        .streams
        .is_slot_using_vpn(&id)
        .unwrap_or_else(|| resolve_live_use_vpn(None, account.use_vpn, &account.platform, state.use_vpn));
    if slot_use_vpn {
        assert_vpn_ready(&state.vpn).await?;
    }
    let session = crate::state::run_tiktok_command(&state.tiktok, &state.vpn, slot_use_vpn, args, 50).await
        .map_err(|err| match err {
            P9xError::ServiceUnavailable(_) => err,
            _ => P9xError::BadGateway("TikTok no confirmó la modificación de LIVE Goal.".into()),
        })?;
    if session["ok"] != true || (enabled && session["liveGoalPinned"] != true)
        || (!enabled && session["liveGoalCancelled"] != true)
    {
        return Err(P9xError::BadGateway("TikTok no confirmó la modificación de LIVE Goal.".into()).into());
    }
    let live_goal = serde_json::json!({ "enabled": enabled, "description": description });
    let mut snapshot = serde_json::to_value(slot).map_err(P9xError::from)?;
    snapshot["tiktokSession"] = session.clone();
    snapshot["config"] = serde_json::json!({ "liveGoal": live_goal });
    state.bus.emit("stream_status", snapshot);
    Ok(Json(serde_json::json!({ "success": true, "tiktokSession": session, "liveGoal": live_goal })))
}

async fn dance_test(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let sent = state.streams.dispatch_dance_event(&id, &body)?;
    if !sent {
        return Err(P9xError::ServiceUnavailable("El worker de Dance Party no está disponible para esta transmisión.".into()).into());
    }
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "id": id, "sent": sent, "dispatched": body })))
}

async fn policy_check(Json(body): Json<serde_json::Value>) -> Json<serde_json::Value> {
    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let mode = body.get("mode").and_then(|v| v.as_str()).unwrap_or("dance_party");
    Json(serde_json::to_value(validate_tiktok_policy_compliance(title, mode)).unwrap_or_default())
}

// ── Dance Music & Preview ────────────────────────────────────────────────────

async fn list_dance_music(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "tracks": state.streams.dance_music_catalog() }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DanceMusicUpload {
    filename: String,
    data_base64: String,
}

#[cfg_attr(feature = "hotpath", hotpath::measure)]
async fn upload_dance_music(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
    bytes: Bytes,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let json = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(';').next() == Some("application/json"));
    let (name, audio) = if json {
        let upload: DanceMusicUpload = serde_json::from_slice(&bytes)
            .map_err(|_| P9xError::BadRequest("Datos de música inválidos.".into()))?;
        let encoded = upload.data_base64
            .strip_prefix("data:")
            .and_then(|url| url.split_once(";base64,"))
            .map_or(upload.data_base64.as_str(), |(_, content)| content);
        let decoded = STANDARD.decode(encoded)
            .map_err(|_| P9xError::BadRequest("Audio base64 inválido.".into()))?;
        (upload.filename, decoded)
    } else {
        (q.get("filename").cloned().unwrap_or_else(|| "track.mp3".into()), bytes.to_vec())
    };

    let extension = dance_music_extension(&name)
        .ok_or_else(|| P9xError::BadRequest("Formato de audio no soportado.".into()))?;
    if !(128..=12 * 1024 * 1024).contains(&audio.len()) {
        return Err(P9xError::BadRequest("El audio debe pesar entre 128 bytes y 12 MB.".into()).into());
    }
    if name.contains(['/', '\\']) || name.contains("..") {
        return Err(P9xError::BadRequest("Nombre de archivo inválido.".into()).into());
    }
    let stem: String = name.rsplit_once('.').map_or("track", |(stem, _)| stem)
        .chars().take(48)
        .map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') { ch } else { '_' })
        .collect();
    let filename = format!("{}_{stem}.{extension}", p9x_core::short_id("music"));
    let dir = &state.paths.dance_music_dir;
    fs::create_dir_all(dir).map_err(P9xError::from)?;
    atomic_write_bytes(&dir.join(&filename), &audio, None)?;
    Ok((StatusCode::CREATED, Json(serde_json::json!({
        "ok": true,
        "success": true,
        "filename": filename,
        "bytes": audio.len(),
        "track": { "filename": filename, "isDefault": false, "sizeBytes": audio.len() },
        "tracks": state.streams.dance_music_catalog(),
    }))))
}

async fn delete_dance_music(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    if !state.streams.delete_dance_music_track(&filename)? {
        return Err(P9xError::NotFound("Pista no encontrada.".into()).into());
    }
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "deleted": filename,
        "tracks": state.streams.dance_music_catalog(),
    })))
}

async fn dance_preview(Query(q): Query<HashMap<String, String>>) -> ApiResult<Response> {
    let opts = DancePreviewOptions {
        style: q.get("style").cloned().unwrap_or_else(|| "arena_royale".into()),
        lang: q.get("lang").cloned().unwrap_or_else(|| "es".into()),
        ..Default::default()
    };
    let png = tokio::task::spawn_blocking(move || render_dance_preview_png(&opts))
        .await
        .map_err(|e| ApiError(P9xError::Internal(format!("dance preview task: {e}"))))?
        .map_err(|e| ApiError(P9xError::Internal(format!("dance preview: {e}"))))?;
    let mut resp = png.into_response();
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("image/png"));
    Ok(resp)
}

// ── VTuber ───────────────────────────────────────────────────────────────────

async fn list_vtuber_profiles(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let profiles = state.vtuber.list_profiles()?;
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "profiles": profiles })))
}

async fn save_vtuber_profile(
    State(state): State<AppState>,
    Json(profile): Json<VtuberProfile>,
) -> ApiResult<Json<serde_json::Value>> {
    let saved = state.vtuber.save_profile(profile)?;
    let profiles = state.vtuber.list_profiles()?;
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "profile": saved, "profiles": profiles })))
}

async fn delete_vtuber_profile(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    state.vtuber.delete_profile(&id)?;
    let profiles = state.vtuber.list_profiles()?;
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "profiles": profiles })))
}

async fn upload_vtuber_clip(
    State(state): State<AppState>,
    Path((id, clip_state)): Path<(String, String)>,
    bytes: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let path = state.vtuber.save_clip(&id, &clip_state, &bytes)?;
    let profiles = state.vtuber.list_profiles()?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "path": path.to_string_lossy(),
        "profiles": profiles,
    })))
}

async fn delete_vtuber_clip(
    State(state): State<AppState>,
    Path((id, clip_state)): Path<(String, String)>,
) -> ApiResult<Json<serde_json::Value>> {
    state.vtuber.delete_clip(&id, &clip_state)?;
    let profiles = state.vtuber.list_profiles()?;
    Ok(Json(serde_json::json!({ "ok": true, "success": true, "profiles": profiles })))
}

async fn vtuber_flow_prompts(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let subj = body.get("subject").and_then(|v| v.as_str()).unwrap_or("");
    let style = body.get("style").and_then(|v| v.as_str()).unwrap_or("");
    let mut out = state.vtuber.build_google_flow_prompts(subj, style);
    if let Some(obj) = out.as_object_mut() {
        obj.insert("ok".into(), serde_json::json!(true));
        obj.insert("success".into(), serde_json::json!(true));
    }
    Json(out)
}

// ── Monitors & Discovery ─────────────────────────────────────────────────────

async fn discovery_metrics(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(state.discovery.metrics_snapshot()).unwrap_or_default())
}

async fn youtube_websub_verify(
    Query(q): Query<HashMap<String, String>>,
) -> Result<String, ApiError> {
    let mode = q.get("hub.mode").map(String::as_str).unwrap_or("");
    let challenge = q.get("hub.challenge").map(String::as_str).unwrap_or("");
    if !matches!(mode, "subscribe" | "unsubscribe") || challenge.is_empty() || challenge.len() > 256 {
        return Err(P9xError::BadRequest("Parámetros WebSub inválidos.".into()).into());
    }
    Ok(challenge.to_string())
}

async fn youtube_websub_notify(
    State(state): State<AppState>,
    body: String,
) -> Json<serde_json::Value> {
    let accepted = state.discovery.ingest_websub_atom(&body);
    Json(serde_json::json!({
        "ok": true,
        "accepted": accepted.len(),
        "entries": accepted.into_iter().map(|(ch, vid)| serde_json::json!({
            "channelId": ch,
            "videoId": vid
        })).collect::<Vec<_>>()
    }))
}

async fn list_monitors(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "monitors": state.monitors.list_with_status() }))
}

async fn create_monitor(
    State(state): State<AppState>,
    Json(mon): Json<AutoMonitor>,
) -> ApiResult<Json<serde_json::Value>> {
    if state.store.get_account_raw(&mon.account_id).is_none() {
        return Err(ApiError(P9xError::BadRequest("Cuenta destino inexistente. Selecciona una cuenta válida.".into())));
    }
    let saved = state.store.upsert_monitor(mon)?;
    state.monitors.emit_update();
    Ok(Json(serde_json::json!({ "ok": true, "monitor": saved })))
}

async fn update_monitor(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut mon): Json<AutoMonitor>,
) -> ApiResult<Json<serde_json::Value>> {
    mon.id = id;
    if state.store.get_account_raw(&mon.account_id).is_none() {
        return Err(ApiError(P9xError::BadRequest("Cuenta destino inexistente. Selecciona una cuenta válida.".into())));
    }
    let saved = state.store.upsert_monitor(mon)?;
    state.monitors.emit_update();
    Ok(Json(serde_json::json!({ "ok": true, "monitor": saved })))
}

async fn toggle_monitor(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut mon = state
        .store
        .list_monitors()
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| ApiError(P9xError::NotFound("Monitor no encontrado".into())))?;
    mon.enabled = !mon.enabled;
    let saved = state.store.upsert_monitor(mon)?;
    state.monitors.emit_update();
    Ok(Json(serde_json::json!({ "ok": true, "monitor": saved })))
}

async fn check_monitor(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let rt = state.monitors.check_monitor(&id).await?;
    Ok(Json(serde_json::json!({ "ok": true, "runtime": rt })))
}

async fn delete_monitor(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.store.delete_monitor(&id)?;
    state.monitors.emit_update();
    Ok(Json(serde_json::json!({ "ok": true, "deleted": deleted })))
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default, rename = "minViewers")]
    min_viewers: u64,
    #[serde(default)]
    refresh: bool,
}
fn default_limit() -> usize {
    20
}

async fn discovery_search(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = state
        .discovery
        .search_live(&q.q, q.limit, q.min_viewers, q.refresh)
        .await?;
    Ok(Json(serde_json::to_value(res).unwrap_or_default()))
}

async fn discovery_lookup(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let target = q.get("target").or_else(|| q.get("url")).map(String::as_str).unwrap_or("");
    let item = state.discovery.lookup_target(target).await?;
    if let Some(ref it) = item {
        Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "handle": it.channel_handle,
            "id": it.id,
            "title": it.title,
            "url": it.url,
            "channelName": it.channel_name,
            "channelUrl": it.channel_url,
            "thumbnailUrl": it.thumbnail_url,
            "viewers": it.viewers,
            "is_live": it.is_live,
            "isLive": it.is_live,
            "item": it,
        })))
    } else {
        Ok(Json(serde_json::json!({
            "ok": true,
            "success": true,
            "handle": target,
            "is_live": false,
            "isLive": false,
            "item": serde_json::Value::Null,
        })))
    }
}

async fn discovery_radar(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let refresh = q.get("refresh").is_some_and(|v| v == "1" || v == "true");
    let res = state.discovery.check_radar(refresh).await?;
    let creators = state.store.list_radar();
    Ok(Json(serde_json::json!({
        "ok": true,
        "creators": creators,
        "radar": creators,
        "channelErrors": res.channel_errors,
        "live": res.items,
        "items": res.items,
    })))
}

async fn add_radar(
    State(state): State<AppState>,
    Json(item): Json<RadarCreator>,
) -> ApiResult<Json<serde_json::Value>> {
    let saved = state.store.upsert_radar(item)?;
    let radar = state.store.list_radar();
    Ok(Json(serde_json::json!({
        "ok": true,
        "creator": saved,
        "entry": saved,
        "radar": radar,
    })))
}

async fn patch_radar(
    State(state): State<AppState>,
    Path(handle): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let clean = p9x_core::clean_handle(&handle);
    let mut existing = state
        .store
        .list_radar()
        .into_iter()
        .find(|r| r.handle.eq_ignore_ascii_case(&clean))
        .ok_or_else(|| ApiError(P9xError::NotFound(format!("Creador '{handle}' no encontrado en el radar"))))?;
    let obj = body
        .as_object()
        .ok_or_else(|| ApiError(P9xError::BadRequest("El cuerpo debe ser un objeto JSON".into())))?;
    for (k, v) in obj {
        match k.as_str() {
            "handle" => {}
            "label" => {
                if let Some(s) = v.as_str() {
                    existing.label = s.trim().to_string();
                }
            }
            "category" => {
                if let Some(s) = v.as_str() {
                    existing.category = s.trim().to_string();
                }
            }
            "notes" | "note" => {
                if let Some(s) = v.as_str() {
                    existing.notes = s.trim().to_string();
                }
            }
            _ => {
                existing.extra.insert(k.clone(), v.clone());
            }
        }
    }
    let saved = state.store.upsert_radar(existing)?;
    let radar = state.store.list_radar();
    Ok(Json(serde_json::json!({
        "ok": true,
        "creator": saved,
        "entry": saved,
        "radar": radar,
    })))
}

async fn delete_radar(
    State(state): State<AppState>,
    Path(handle): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.store.delete_radar(&handle)?;
    let radar = state.store.list_radar();
    Ok(Json(serde_json::json!({
        "ok": true,
        "deleted": deleted,
        "radar": radar,
    })))
}

// ── VPN ──────────────────────────────────────────────────────────────────────

async fn vpn_status(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<serde_json::Value>> {
    let check = query.get("checkIp").is_some_and(|v| matches!(v.as_str(), "1" | "true"));
    let status = state.vpn.get_status_with_exit_ip(check).await?;
    Ok(Json(status))
}

async fn vpn_toggle(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let enable = body.get("enable").and_then(|v| v.as_bool()).unwrap_or(true);
    let res = state.vpn.toggle(enable).await?;
    state.bus.emit("vpn_status", res.clone());
    Ok(Json(res))
}

async fn vpn_upload_profile(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(state.vpn.upload_profile(body).await?))
}

async fn vpn_activate_profile(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(state.vpn.activate_profile(&id).await?))
}

async fn vpn_delete_profile(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(state.vpn.delete_profile(&id).await?))
}

async fn vpn_credentials(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(state.vpn.set_credentials(body).await?))
}

async fn vpn_reset_traffic(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let network = state.vpn.sample_traffic(true).await?;
    let mut telemetry = crate::sse::read_system_telemetry();
    telemetry["network"] = network.clone();
    state.bus.emit("system", telemetry);
    Ok(Json(serde_json::json!({ "success": true, "network": network })))
}

async fn vpn_logs(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(state.vpn.get_logs().await?))
}

async fn vpn_watchdog_get(State(state): State<AppState>) -> Json<serde_json::Value> {
    let wd = state.vpn_watchdog_snapshot();
    Json(serde_json::json!({
        "ok": true,
        "config": wd["config"],
        "state": wd["state"],
        "watchdog": wd,
    }))
}

async fn vpn_watchdog_patch(
    State(state): State<AppState>,
    Json(body): Json<VpnWatchdogConfig>,
) -> ApiResult<Json<serde_json::Value>> {
    let updated = state.store.update_config(|cfg| {
        cfg.vpn_watchdog = body.clone();
        Ok(cfg.vpn_watchdog.clone())
    })?;
    let wd = state.vpn_watchdog_snapshot();
    state.bus.emit("vpn_watchdog", wd.clone());
    Ok(Json(serde_json::json!({
        "ok": true,
        "config": updated,
        "watchdog": wd,
    })))
}

async fn vpn_failover(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let mut res = state.vpn.failover().await?;
    state.vpn.record_watchdog_event("info", "Failover manual ejecutado");
    if let Ok(mut rt) = state.vpn_watchdog_runtime.lock() {
        rt.consecutive_failures = 0;
        rt.failover_count = rt.failover_count.saturating_add(1);
        rt.last_failover_at = Some(chrono::Utc::now().to_rfc3339());
        rt.last_failover_instant = Some(std::time::Instant::now());
        rt.last_result = "manual_failover_ok".into();
    }
    let wd = state.vpn_watchdog_snapshot();
    state.bus.emit("vpn_watchdog", wd.clone());
    if let Some(obj) = res.as_object_mut() {
        obj.insert("watchdog".into(), wd);
    }
    Ok(Json(res))
}

// ── Live Analytics & Schedules ───────────────────────────────────────────────

async fn analytics_live(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(state.analytics.summary_json())
}

async fn analytics_csv(State(state): State<AppState>) -> Response {
    let csv = state.analytics.to_csv();
    let mut resp = csv.into_response();
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
    resp
}

async fn analytics_clear(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    state.analytics.clear()?;
    let summary = state.analytics.summary_json();
    state.bus.emit("analytics_updated", summary.clone());
    Ok(Json(serde_json::json!({
        "ok": true,
        "success": true,
        "analytics": summary,
    })))
}

async fn list_schedules(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "schedules": state.store.list_live_schedules() }))
}

async fn create_schedule(
    State(state): State<AppState>,
    Json(sched): Json<LiveSchedule>,
) -> ApiResult<Json<serde_json::Value>> {
    let saved = state.store.upsert_live_schedule(sched)?;
    let list = state.store.list_live_schedules();
    state.bus.emit(
        "schedules_updated",
        serde_json::to_value(&list).unwrap_or_default(),
    );
    Ok(Json(serde_json::json!({
        "ok": true,
        "schedule": saved,
        "schedules": list,
    })))
}

fn apply_schedule_patch(sched: &mut LiveSchedule, body: serde_json::Value) -> Result<(), String> {
    let obj = body
        .as_object()
        .ok_or_else(|| "El cuerpo debe ser un objeto JSON".to_string())?;
    for (k, v) in obj {
        match k.as_str() {
            "id" => {}
            "name" => {
                if let Some(s) = v.as_str() {
                    sched.name = s.trim().to_string();
                }
            }
            "accountId" => {
                if let Some(s) = v.as_str() {
                    sched.account_id = s.trim().to_string();
                }
            }
            "extraAccountIds" => {
                if let Some(arr) = v.as_array() {
                    sched.extra_account_ids = arr
                        .iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect();
                }
            }
            "enabled" => {
                if let Some(b) = v.as_bool() {
                    sched.enabled = b;
                }
            }
            "startTime" => {
                if let Some(s) = v.as_str() {
                    sched.start_time = s.trim().to_string();
                }
            }
            "endTime" => {
                if let Some(s) = v.as_str() {
                    sched.end_time = s.trim().to_string();
                }
            }
            "daysOfWeek" => {
                if let Some(arr) = v.as_array() {
                    sched.days_of_week = arr
                        .iter()
                        .filter_map(|x| x.as_u64().map(|n| n as u32))
                        .filter(|&d| d <= 6)
                        .collect();
                }
            }
            "mode" => {
                if let Some(s) = v.as_str() {
                    sched.mode = s.trim().to_string();
                }
            }
            "quality" => {
                if let Some(s) = v.as_str() {
                    sched.quality = s.trim().to_string();
                }
            }
            "sourceUrl" => {
                if let Some(s) = v.as_str() {
                    sched.source_url = s.trim().to_string();
                }
            }
            "tiktokTitle" => {
                if let Some(s) = v.as_str() {
                    sched.tiktok_title = s.trim().to_string();
                }
            }
            "topicId" => {
                if let Some(s) = v.as_str() {
                    sched.topic_id = s.trim().to_string();
                }
            }
            "danceStyle" => {
                if let Some(s) = v.as_str() {
                    sched.dance_style = s.trim().to_string();
                }
            }
            "useVpn" => {
                if v.is_null() {
                    sched.use_vpn = None;
                } else if let Some(b) = v.as_bool() {
                    sched.use_vpn = Some(b);
                }
            }
            _ => {
                sched.extra.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(())
}

async fn patch_schedule(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut existing = state
        .store
        .list_live_schedules()
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| ApiError(P9xError::NotFound(format!("Horario '{id}' no encontrado"))))?;
    apply_schedule_patch(&mut existing, body)
        .map_err(|e| ApiError(P9xError::BadRequest(format!("Horario inválido: {e}"))))?;
    existing.id = id;
    let saved = state.store.upsert_live_schedule(existing)?;
    let list = state.store.list_live_schedules();
    state.bus.emit(
        "schedules_updated",
        serde_json::to_value(&list).unwrap_or_default(),
    );
    Ok(Json(serde_json::json!({
        "ok": true,
        "schedule": saved,
        "schedules": list,
    })))
}

async fn delete_schedule(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let deleted = state.store.delete_live_schedule(&id)?;
    let list = state.store.list_live_schedules();
    state.bus.emit(
        "schedules_updated",
        serde_json::to_value(&list).unwrap_or_default(),
    );
    Ok(Json(serde_json::json!({
        "ok": true,
        "deleted": deleted,
        "schedules": list,
    })))
}

async fn tick_schedules(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let started = crate::sse::tick_live_schedules(&state).await?;
    Ok(Json(serde_json::json!({
        "success": true, "startedStreamIds": started, "schedules": state.store.list_live_schedules()
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_deserializes_without_id_and_extracts_cookies_json() {
        let mut body = serde_json::json!({
            "name": "Hades888",
            "platform": "tiktok",
            "authType": "cookies",
            "username": "hadess888",
            "cookiesJson": "[{\"name\":\"sessionid\",\"value\":\"abc\"}]"
        });
        let raw = extract_cookies_raw(&mut body);
        assert_eq!(raw.as_deref(), Some("[{\"name\":\"sessionid\",\"value\":\"abc\"}]"));
        let acc: Account = serde_json::from_value(body).expect("account without id should deserialize");
        assert!(acc.id.is_empty());
        assert_eq!(acc.name, "Hades888");
        assert!(!acc.extra.contains_key("cookiesJson"));
    }

    #[test]
    fn account_patch_preserves_existing_fields_on_partial_cookie_update() {
        let mut acc = Account {
            id: "acc-tiktok-principal".into(),
            name: "Hades888".into(),
            platform: "tiktok".into(),
            auth_type: "cookies".into(),
            cookies_file: "tiktok/accounts/acc-tiktok-principal/cookies.json".into(),
            stream_key: "secret-key".into(),
            verified: true,
            username: "hadess888".into(),
            ..Default::default()
        };
        let mut body = serde_json::json!({
            "name": "Hades888",
            "username": "hadess888",
            "cookiesJson": "[{\"name\":\"sessionid\",\"value\":\"new\"}]"
        });
        let raw = extract_cookies_raw(&mut body);
        assert!(raw.is_some());
        apply_account_patch(&mut acc, body).expect("patch should succeed");
        assert_eq!(acc.platform, "tiktok");
        assert_eq!(acc.auth_type, "cookies");
        assert_eq!(acc.stream_key, "secret-key");
        assert!(acc.verified);
        assert!(!acc.extra.contains_key("cookiesJson"));
    }

    #[tokio::test]
    async fn safety_record_persists_entry_and_emits_safety_alert_event() {
        let root = std::env::temp_dir().join(p9x_core::short_id("p9x-safety-persist"));
        let mut paths = p9x_core::AppPaths::new(&root);
        paths.kids_shorts_base_dir = root.join("kids");
        let state = AppState::bootstrap(paths.clone()).unwrap();
        let acc = Account {
            id: "acc-safety-1".into(),
            name: "Canal Safety".into(),
            platform: "tiktok".into(),
            auth_type: "cookies".into(),
            username: "canalsafety".into(),
            ..Default::default()
        };
        state.store.upsert_account(acc.clone(), None).unwrap();

        let mut rx = state.bus.subscribe_main();
        let raw = serde_json::json!({
            "ok": true,
            "score": 82.0,
            "score_max": 100.0,
            "score_available": true,
            "active_violations": [{ "title": "Alerta Test", "reason": "Motivo prueba" }]
        });
        let entry = record_safety_result_and_alert(&state, &acc, &raw).unwrap();
        assert!(entry.ok);
        assert_eq!(entry.active_count, 1);
        assert_eq!(entry.status, "active_violation");

        let ev = rx.try_recv().expect("safety_alert SSE event expected");
        assert_eq!(ev.event, "safety_alert");
        assert_eq!(ev.data["type"], "active_violation");
        assert_eq!(ev.data["accountId"], "acc-safety-1");

        // Reload from disk to verify persistence
        let reloaded = p9x_core::SafetyMonitor::load(paths.safety_state_json).unwrap();
        let persisted = reloaded.snapshot();
        assert_eq!(persisted.by_account["acc-safety-1"].active_count, 1);
        assert_eq!(persisted.alerts_log.len(), 1);

        let _ = std::fs::remove_dir_all(root);
    }
}
