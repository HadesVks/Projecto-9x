//! Facebook Reels Publishing & Scheduling Manager (Meta Graph API v25.0).
//!
//! Port of `facebook_reels.js`:
//! - `verify_facebook_page`, `exchange_for_long_lived_user_token`, `discover_facebook_pages`, `inspect_facebook_token`.
//! - 3-phase Facebook Reels publishing (`start` -> binary `rupload.facebook.com` -> `finish`).
//! - `FacebookReelsStudio`: Meta App config, discovered page cache, campaign CRUD, follower sync,
//!   autopilot scheduler tick, and SSE `facebook_state` emission.

use crate::growth::{ClipRenderRequest, GrowthStudio};
use chrono::{Local, Timelike, Utc};
use p9x_core::{
    Account, AccountStore, EventBus, P9xError, P9xResult, PublicationLedger, PublicationState,
    atomic_write_json, local_date_key, short_id,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const GRAPH_API_VERSION: &str = "v25.0";
pub const GRAPH_API_BASE: &str = "https://graph.facebook.com/v25.0";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MetaAppConfig {
    #[serde(default)]
    pub app_id: String,
    #[serde(default)]
    pub app_secret: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaAppSummary {
    pub configured: bool,
    pub app_id: String,
    pub has_app_secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredFacebookPage {
    pub page_id: String,
    pub page_name: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub access_token: String,
    pub followers_count: u64,
    pub fan_count: u64,
    pub link: String,
    pub can_publish: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FacebookPageInfo {
    pub ok: bool,
    pub valid: bool,
    #[serde(default)]
    pub page_id: String,
    #[serde(default)]
    pub page_name: String,
    #[serde(default)]
    pub followers_count: u64,
    #[serde(default)]
    pub fan_count: u64,
    #[serde(default)]
    pub link: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FacebookTokenInfo {
    pub ok: bool,
    pub is_valid: bool,
    #[serde(default)]
    pub r#type: String,
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub never_expires: Option<bool>,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub app_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FacebookPublishResult {
    pub ok: bool,
    pub status: String,
    pub video_id: String,
    pub page_id: String,
    pub post_id: String,
    pub published_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FacebookCampaign {
    #[serde(default)]
    pub id: String,
    pub account_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub page_id: String,
    #[serde(default = "default_niche")]
    pub niche: String,
    #[serde(default)]
    pub topic_query: String,
    #[serde(default = "default_goal_followers")]
    pub goal_followers: u64,
    #[serde(default)]
    pub current_followers: u64,
    #[serde(default)]
    pub last_followers_sync_at: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub auto_publish: bool,
    #[serde(default = "default_videos_per_day")]
    pub videos_per_day: u32,
    #[serde(default = "default_interval_min")]
    pub interval_min: u32,
    #[serde(default = "default_start_hour")]
    pub active_start_hour: u32,
    #[serde(default = "default_end_hour")]
    pub active_end_hour: u32,
    #[serde(default = "default_clip_dur")]
    pub clip_duration_sec: u32,
    #[serde(default = "default_quality")]
    pub quality: String,
    #[serde(default)]
    pub uploads_today: u32,
    #[serde(default)]
    pub uploads_today_date: String,
    #[serde(default)]
    pub total_published: u64,
    #[serde(default)]
    pub next_run_at: Option<String>,
    #[serde(default)]
    pub last_run_at: Option<String>,
    #[serde(default)]
    pub last_error: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_niche() -> String {
    "entretenimiento".to_string()
}
fn default_goal_followers() -> u64 {
    10_000
}
fn default_true() -> bool {
    true
}
fn default_videos_per_day() -> u32 {
    3
}
fn default_interval_min() -> u32 {
    180
}
fn default_start_hour() -> u32 {
    9
}
fn default_end_hour() -> u32 {
    22
}
fn default_clip_dur() -> u32 {
    22
}
fn default_quality() -> String {
    "720p30".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FacebookPublishRecord {
    pub id: String,
    pub account_id: String,
    pub account_name: String,
    pub page_id: String,
    pub clip_id: String,
    pub filename: String,
    pub video_id: String,
    pub post_id: String,
    pub description: String,
    pub published_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FacebookActivityLog {
    pub ts: String,
    pub level: String,
    pub account: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FacebookReelsStateFile {
    #[serde(default)]
    pub campaigns: Vec<FacebookCampaign>,
    #[serde(default)]
    pub publish_history: Vec<FacebookPublishRecord>,
    #[serde(default)]
    pub activity_logs: Vec<FacebookActivityLog>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone)]
struct DiscoveredCacheEntry {
    created_at: Instant,
    exchanged_long_lived: bool,
    token_info: Option<FacebookTokenInfo>,
    pages: Vec<DiscoveredFacebookPage>,
}

fn is_numeric_id(val: &str) -> bool {
    let s = val.trim();
    (5..=30).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

pub async fn verify_facebook_page(
    http: &reqwest::Client,
    page_id: &str,
    access_token: &str,
) -> P9xResult<FacebookPageInfo> {
    let pid = page_id.trim();
    let token = access_token.trim();
    if !is_numeric_id(pid) {
        return Err(P9xError::BadRequest(
            "Page ID de Facebook inválido (debe ser numérico).".into(),
        ));
    }
    if token.len() < 20 {
        return Err(P9xError::BadRequest(
            "Page Access Token de Facebook inválido o vacío.".into(),
        ));
    }

    let resp = http
        .get(format!("{GRAPH_API_BASE}/{pid}"))
        .query(&[
            ("fields", "id,name,followers_count,fan_count,link"),
            ("access_token", token),
        ])
        .timeout(Duration::from_secs(15))
        .send()
        .await?;

    let ok_http = resp.status().is_success();
    let status_code = resp.status();
    let data: serde_json::Value = resp.json().await.unwrap_or_default();
    if !ok_http || data.get("error").is_some() {
        let msg = data
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("HTTP {status_code}"));
        return Ok(FacebookPageInfo {
            ok: false,
            valid: false,
            page_id: pid.to_string(),
            page_name: String::new(),
            followers_count: 0,
            fan_count: 0,
            link: String::new(),
            error: Some(format!("Graph API rechazó el token/Page ID: {msg}")),
        });
    }

    let fan_count = data.get("fan_count").and_then(|v| v.as_u64()).unwrap_or(0);
    let followers = data
        .get("followers_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(fan_count);
    Ok(FacebookPageInfo {
        ok: true,
        valid: true,
        page_id: data
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(pid)
            .to_string(),
        page_name: data
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        followers_count: followers,
        fan_count,
        link: data
            .get("link")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        error: None,
    })
}

pub async fn exchange_for_long_lived_user_token(
    http: &reqwest::Client,
    app_id: &str,
    app_secret: &str,
    short_token: &str,
) -> P9xResult<(String, u64)> {
    let clean_id: String = app_id.chars().filter(|c| c.is_ascii_digit()).collect();
    let clean_sec = app_secret.trim();
    let clean_tok = short_token.trim();
    if !is_numeric_id(&clean_id) {
        return Err(P9xError::BadRequest(
            "Meta App ID inválido (debe ser numérico).".into(),
        ));
    }
    if clean_sec.len() < 10 || clean_tok.len() < 20 {
        return Err(P9xError::BadRequest(
            "Meta App Secret o Token inválido.".into(),
        ));
    }

    let resp = http
        .get(format!("{GRAPH_API_BASE}/oauth/access_token"))
        .query(&[
            ("grant_type", "fb_exchange_token"),
            ("client_id", clean_id.as_str()),
            ("client_secret", clean_sec),
            ("fb_exchange_token", clean_tok),
        ])
        .timeout(Duration::from_secs(15))
        .send()
        .await?;
    let status = resp.status();
    let data: serde_json::Value = resp.json().await.unwrap_or_default();
    if !status.is_success() || data.get("access_token").is_none() {
        let msg = data
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(P9xError::BadRequest(format!(
            "Meta rechazó el canje a token largo: {msg}"
        )));
    }
    let token = data["access_token"].as_str().unwrap_or("").to_string();
    let expires_in = data.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(0);
    Ok((token, expires_in))
}

pub async fn discover_facebook_pages(
    http: &reqwest::Client,
    access_token: &str,
) -> P9xResult<Vec<DiscoveredFacebookPage>> {
    let token = access_token.trim();
    if token.len() < 20 {
        return Err(P9xError::BadRequest("Token de acceso inválido.".into()));
    }
    let resp = http
        .get(format!("{GRAPH_API_BASE}/me/accounts"))
        .query(&[
            ("fields", "id,name,access_token,followers_count,fan_count,link,tasks"),
            ("limit", "50"),
            ("access_token", token),
        ])
        .timeout(Duration::from_secs(15))
        .send()
        .await?;
    let ok_http = resp.status().is_success();
    let data: serde_json::Value = resp.json().await.unwrap_or_default();

    if ok_http
        && data.get("error").is_none()
        && let Some(arr) = data.get("data").and_then(|v| v.as_array())
        && !arr.is_empty()
    {
        let pages: Vec<DiscoveredFacebookPage> = arr
            .iter()
            .filter_map(|p| {
                let pid = p.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
                if pid.is_empty() {
                    return None;
                }
                let fan = p.get("fan_count").and_then(|v| v.as_u64()).unwrap_or(0);
                let fol = p.get("followers_count").and_then(|v| v.as_u64()).unwrap_or(fan);
                let can_pub = p
                    .get("tasks")
                    .and_then(|t| t.as_array())
                    .map(|tasks| {
                        tasks.iter().any(|x| {
                            matches!(x.as_str(), Some("CREATE_CONTENT") | Some("MANAGE"))
                        })
                    })
                    .unwrap_or(true);
                Some(DiscoveredFacebookPage {
                    page_id: pid.to_string(),
                    page_name: p
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Página Facebook")
                        .to_string(),
                    access_token: p
                        .get("access_token")
                        .and_then(|v| v.as_str())
                        .unwrap_or(token)
                        .to_string(),
                    followers_count: fol,
                    fan_count: fan,
                    link: p
                        .get("link")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    can_publish: can_pub,
                })
            })
            .collect();
        if !pages.is_empty() {
            return Ok(pages);
        }
    }

    // Fallback: direct Page Access Token
    let me_resp = http
        .get(format!("{GRAPH_API_BASE}/me"))
        .query(&[
            ("fields", "id,name,followers_count,fan_count,link"),
            ("access_token", token),
        ])
        .timeout(Duration::from_secs(15))
        .send()
        .await?;
    let me_ok = me_resp.status().is_success();
    let me: serde_json::Value = me_resp.json().await.unwrap_or_default();
    if me_ok
        && me.get("error").is_none()
        && let Some(pid) = me.get("id").and_then(|v| v.as_str())
    {
        let fan = me.get("fan_count").and_then(|v| v.as_u64()).unwrap_or(0);
        let fol = me.get("followers_count").and_then(|v| v.as_u64()).unwrap_or(fan);
        return Ok(vec![DiscoveredFacebookPage {
            page_id: pid.to_string(),
            page_name: me
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Página Facebook")
                .to_string(),
            access_token: token.to_string(),
            followers_count: fol,
            fan_count: fan,
            link: me
                .get("link")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            can_publish: true,
        }]);
    }

    let err_msg = data
        .pointer("/error/message")
        .and_then(|v| v.as_str())
        .unwrap_or("No se encontraron Páginas administradas por este token.");
    Err(P9xError::BadRequest(err_msg.to_string()))
}

pub async fn inspect_facebook_token(
    http: &reqwest::Client,
    input_token: &str,
    app_id: &str,
    app_secret: &str,
) -> P9xResult<FacebookTokenInfo> {
    let tok = input_token.trim();
    if tok.len() < 20 {
        return Err(P9xError::BadRequest("Token vacío o demasiado corto.".into()));
    }
    let clean_id: String = app_id.chars().filter(|c| c.is_ascii_digit()).collect();
    let clean_sec = app_secret.trim();

    if !clean_id.is_empty() && !clean_sec.is_empty() {
        let app_tok = format!("{clean_id}|{clean_sec}");
        let resp = http
            .get(format!("{GRAPH_API_BASE}/debug_token"))
            .query(&[("input_token", tok), ("access_token", app_tok.as_str())])
            .timeout(Duration::from_secs(15))
            .send()
            .await?;
        let ok = resp.status().is_success();
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        if ok
            && let Some(d) = body.get("data")
            && d.get("error").is_none()
        {
            let exp = d.get("expires_at").and_then(|v| v.as_u64()).unwrap_or(0);
            let is_valid = d.get("is_valid").and_then(|v| v.as_bool()).unwrap_or(false);
            let scopes = d
                .get("scopes")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(ToString::to_string))
                        .collect()
                })
                .unwrap_or_default();
            return Ok(FacebookTokenInfo {
                ok: is_valid,
                is_valid,
                r#type: d
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("PAGE")
                    .to_string(),
                expires_at: Some(exp),
                never_expires: Some(exp == 0),
                scopes,
                app_id: d
                    .get("app_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&clean_id)
                    .to_string(),
                error: None,
            });
        }
    }

    let me = http
        .get(format!("{GRAPH_API_BASE}/me"))
        .query(&[("fields", "id,name"), ("access_token", tok)])
        .timeout(Duration::from_secs(15))
        .send()
        .await?;
    let ok = me.status().is_success();
    let body: serde_json::Value = me.json().await.unwrap_or_default();
    if !ok || body.get("error").is_some() {
        return Ok(FacebookTokenInfo {
            ok: false,
            is_valid: false,
            r#type: String::new(),
            expires_at: None,
            never_expires: None,
            scopes: Vec::new(),
            app_id: String::new(),
            error: body
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .map(ToString::to_string),
        });
    }
    Ok(FacebookTokenInfo {
        ok: true,
        is_valid: true,
        r#type: "PAGE_OR_USER".to_string(),
        expires_at: None,
        never_expires: None,
        scopes: Vec::new(),
        app_id: String::new(),
        error: None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FacebookRemoteStatus {
    Confirmed(String),
    Processing(String),
    UploadCompleteNeedsFinish,
    UploadPending,
    Rejected(String),
}

fn parse_facebook_video_status(data: &serde_json::Value) -> FacebookRemoteStatus {
    if let Some(err) = data.pointer("/error/message").and_then(|v| v.as_str()) {
        return FacebookRemoteStatus::Rejected(err.to_string());
    }
    let status = data.get("status").unwrap_or(data);
    let video_status = status
        .get("video_status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let pub_phase = status
        .pointer("/publishing_phase/status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let up_phase = status
        .pointer("/uploading_phase/status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let proc_phase = status
        .pointer("/processing_phase/status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if video_status == "error"
        || pub_phase == "error"
        || up_phase == "error"
        || proc_phase == "error"
    {
        let reason = status
            .pointer("/publishing_phase/errors/0/message")
            .or_else(|| status.pointer("/processing_phase/errors/0/message"))
            .or_else(|| status.pointer("/uploading_phase/errors/0/message"))
            .and_then(|v| v.as_str())
            .unwrap_or("rechazado por Facebook");
        return FacebookRemoteStatus::Rejected(reason.to_string());
    }

    if video_status == "ready" || pub_phase == "complete" {
        return FacebookRemoteStatus::Confirmed(if !pub_phase.is_empty() {
            pub_phase
        } else {
            video_status
        });
    }

    if pub_phase == "in_progress"
        || proc_phase == "in_progress"
        || video_status == "processing"
    {
        return FacebookRemoteStatus::Processing(if !video_status.is_empty() {
            video_status
        } else {
            "processing".to_string()
        });
    }

    if up_phase == "complete" {
        return FacebookRemoteStatus::UploadCompleteNeedsFinish;
    }

    FacebookRemoteStatus::UploadPending
}

async fn query_facebook_video_status(
    http: &reqwest::Client,
    api_base: &str,
    video_id: &str,
    token: &str,
) -> Result<FacebookRemoteStatus, String> {
    let url = format!("{api_base}/{video_id}");
    let resp = http
        .get(&url)
        .query(&[("fields", "status"), ("access_token", token)])
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("timeout/red consultando estado Facebook: {e}"))?;
    let ok = resp.status().is_success();
    let data: serde_json::Value = resp.json().await.unwrap_or_default();
    if !ok && data.get("error").is_none() {
        return Err("respuesta HTTP no exitosa consultando estado Facebook".into());
    }
    Ok(parse_facebook_video_status(&data))
}

/// Meta Graph API v25.0 — Recoverable, idempotent 4-step Facebook Reels Publishing:
/// `start` (persist `video_id`) -> `transfer` -> `finish` -> `poll_status` (explicit confirmation).
#[allow(clippy::too_many_arguments)]
pub async fn publish_facebook_reel_with_base(
    http: &reqwest::Client,
    api_base: &str,
    ledger: &PublicationLedger,
    account_id: &str,
    idempotency_key: &str,
    page_id: &str,
    access_token: &str,
    video_path: &Path,
    description: &str,
    poll_attempts: usize,
    poll_interval: Duration,
) -> P9xResult<FacebookPublishResult> {
    let pid = page_id.trim();
    let token = access_token.trim();
    if !is_numeric_id(pid) {
        return Err(P9xError::BadRequest("Page ID de Facebook inválido.".into()));
    }
    if token.len() < 20 {
        return Err(P9xError::BadRequest(
            "Page Access Token de Facebook requerido.".into(),
        ));
    }

    let mut rec = ledger.ensure_rendered("facebook", account_id, idempotency_key, video_path, None, None)?;

    // Idempotent fast-path: already confirmed on disk (even after process restart)
    if rec.state == PublicationState::Confirmed {
        let remote = rec
            .remote_id
            .clone()
            .or_else(|| rec.upload_session_id.clone())
            .unwrap_or_default();
        if !remote.is_empty() {
            return Ok(FacebookPublishResult {
                ok: true,
                status: "published".to_string(),
                video_id: rec.upload_session_id.unwrap_or_else(|| remote.clone()),
                page_id: pid.to_string(),
                post_id: remote,
                published_at: rec.confirmed_at.unwrap_or_else(|| Utc::now().to_rfc3339()),
            });
        }
    }

    let mut skip_transfer = rec.transfer_complete;
    let mut skip_finish = false;

    // Recovery path: if a previous attempt saved a video_id (`sent`/`processing`/`uncertain`),
    // inspect provider status first instead of blindly re-uploading the MP4.
    if let Some(existing_vid) = rec.upload_session_id.clone()
        && matches!(
            rec.state,
            PublicationState::Sent | PublicationState::Processing | PublicationState::Uncertain
        )
    {
        match query_facebook_video_status(http, api_base, &existing_vid, token).await {
            Ok(FacebookRemoteStatus::Confirmed(st)) => {
                let post_id = rec.remote_id.clone().unwrap_or_else(|| existing_vid.clone());
                let conf = ledger.mark_confirmed(
                    "facebook",
                    account_id,
                    idempotency_key,
                    post_id.clone(),
                    Some(st),
                )?;
                return Ok(FacebookPublishResult {
                    ok: true,
                    status: "published".to_string(),
                    video_id: existing_vid,
                    page_id: pid.to_string(),
                    post_id,
                    published_at: conf.confirmed_at.unwrap_or_else(|| Utc::now().to_rfc3339()),
                });
            }
            Ok(FacebookRemoteStatus::Processing(st)) => {
                ledger.mark_processing(
                    "facebook",
                    account_id,
                    idempotency_key,
                    Some(rec.remote_id.clone().unwrap_or_else(|| existing_vid.clone())),
                    Some(st),
                )?;
                skip_transfer = true;
                skip_finish = true;
            }
            Ok(FacebookRemoteStatus::UploadCompleteNeedsFinish) => {
                skip_transfer = true;
            }
            Ok(FacebookRemoteStatus::UploadPending) => {
                // Keep existing session (`video_id` + `upload_url`) if present and resume transfer.
            }
            Ok(FacebookRemoteStatus::Rejected(reason)) => {
                ledger.mark_rejected("facebook", account_id, idempotency_key, &reason)?;
                return Err(P9xError::ServiceUnavailable(format!(
                    "Facebook rechazó el Reel (MP4 conservado): {reason}"
                )));
            }
            Err(net_err) => {
                ledger.mark_uncertain(
                    "facebook",
                    account_id,
                    idempotency_key,
                    &net_err,
                    rec.upload_uri.clone(),
                    Some(existing_vid),
                )?;
                return Err(P9xError::ServiceUnavailable(format!(
                    "Estado incierto en Facebook Reels (sin reenvío a ciegas): {net_err}"
                )));
            }
        }
    }

    // Phase 1: Start upload session (only if we don't already have one)
    let (video_id, upload_url) = if let (Some(vid), Some(url)) =
        (rec.upload_session_id.clone(), rec.upload_uri.clone())
    {
        (vid, url)
    } else {
        let start_resp = match http
            .post(format!("{api_base}/{pid}/video_reels"))
            .form(&[("upload_phase", "start"), ("access_token", token)])
            .timeout(Duration::from_secs(25))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                return Err(P9xError::ServiceUnavailable(format!(
                    "Facebook Reels fase 1 (red): {e}"
                )));
            }
        };
        let start_ok = start_resp.status().is_success();
        let start_data: serde_json::Value = start_resp.json().await.unwrap_or_default();
        let vid = start_data
            .get("video_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let url = start_data
            .get("upload_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !start_ok || vid.is_empty() || url.is_empty() {
            let msg = start_data
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("fase 1 falló");
            ledger.mark_rejected("facebook", account_id, idempotency_key, msg)?;
            return Err(P9xError::ServiceUnavailable(format!(
                "Facebook Reels fase 1 falló: {msg}"
            )));
        }
        rec = ledger.mark_sent(
            "facebook",
            account_id,
            idempotency_key,
            Some(url.clone()),
            Some(vid.clone()),
            0,
            false,
        )?;
        (vid, url)
    };

    // Phase 2: Binary MP4 transfer (skipped if already transferred)
    if !skip_transfer {
        let meta = std::fs::metadata(video_path)
            .map_err(|_| P9xError::NotFound("Archivo MP4 del Reel no encontrado.".into()))?;
        let file_len = meta.len();
        let bytes = tokio::fs::read(video_path).await?;
        let up_resp = match http
            .post(&upload_url)
            .header("Authorization", format!("OAuth {token}"))
            .header("offset", "0")
            .header("file_size", file_len.to_string())
            .header("Content-Type", "application/octet-stream")
            .body(bytes)
            .timeout(Duration::from_secs(180))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                ledger.mark_uncertain(
                    "facebook",
                    account_id,
                    idempotency_key,
                    format!("timeout/red en transferencia: {e}"),
                    Some(upload_url),
                    Some(video_id),
                )?;
                return Err(P9xError::ServiceUnavailable(format!(
                    "Facebook Reels fase 2 en estado incierto (video_id conservado): {e}"
                )));
            }
        };
        let up_ok = up_resp.status().is_success();
        let up_data: serde_json::Value = up_resp.json().await.unwrap_or_default();
        if !up_ok
            || up_data.get("error").is_some()
            || up_data.get("success").and_then(|v| v.as_bool()) == Some(false)
        {
            let msg = up_data
                .pointer("/error/message")
                .or_else(|| up_data.pointer("/debug_info/message"))
                .and_then(|v| v.as_str())
                .unwrap_or("subida binaria falló");
            ledger.mark_rejected("facebook", account_id, idempotency_key, msg)?;
            return Err(P9xError::ServiceUnavailable(format!(
                "Facebook Reels fase 2 falló: {msg}"
            )));
        }
        rec = ledger.mark_sent(
            "facebook",
            account_id,
            idempotency_key,
            Some(upload_url.clone()),
            Some(video_id.clone()),
            file_len,
            true,
        )?;
    }

    // Phase 3: Finish & request publish (transitions to `processing`, NOT yet `confirmed`)
    let mut post_id = rec.remote_id.clone().unwrap_or_else(|| video_id.clone());
    if !skip_finish {
        let desc_cut: String = description.chars().take(2200).collect();
        let fin_resp = match http
            .post(format!("{api_base}/{pid}/video_reels"))
            .form(&[
                ("upload_phase", "finish"),
                ("video_id", video_id.as_str()),
                ("video_state", "PUBLISHED"),
                ("description", desc_cut.as_str()),
                ("access_token", token),
            ])
            .timeout(Duration::from_secs(35))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                ledger.mark_uncertain(
                    "facebook",
                    account_id,
                    idempotency_key,
                    format!("timeout/red en finish: {e}"),
                    Some(upload_url),
                    Some(video_id),
                )?;
                return Err(P9xError::ServiceUnavailable(format!(
                    "Facebook Reels fase 3 en estado incierto (video_id conservado): {e}"
                )));
            }
        };
        let fin_ok = fin_resp.status().is_success();
        let fin_data: serde_json::Value = fin_resp.json().await.unwrap_or_default();
        if !fin_ok
            || fin_data.get("error").is_some()
            || fin_data.get("success").and_then(|v| v.as_bool()) == Some(false)
        {
            let msg = fin_data
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("publicación falló");
            ledger.mark_rejected("facebook", account_id, idempotency_key, msg)?;
            return Err(P9xError::ServiceUnavailable(format!(
                "Facebook Reels fase 3 falló: {msg}"
            )));
        }
        post_id = fin_data
            .get("post_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&video_id)
            .to_string();
        ledger.mark_processing(
            "facebook",
            account_id,
            idempotency_key,
            Some(post_id.clone()),
            Some("processing".into()),
        )?;
    }

    // Phase 4: Poll provider processing status before marking `confirmed`
    let max_polls = poll_attempts.max(1);
    for attempt in 0..max_polls {
        match query_facebook_video_status(http, api_base, &video_id, token).await {
            Ok(FacebookRemoteStatus::Confirmed(st)) => {
                let conf = ledger.mark_confirmed(
                    "facebook",
                    account_id,
                    idempotency_key,
                    post_id.clone(),
                    Some(st),
                )?;
                return Ok(FacebookPublishResult {
                    ok: true,
                    status: "published".to_string(),
                    video_id,
                    page_id: pid.to_string(),
                    post_id,
                    published_at: conf.confirmed_at.unwrap_or_else(|| Utc::now().to_rfc3339()),
                });
            }
            Ok(FacebookRemoteStatus::Rejected(reason)) => {
                ledger.mark_rejected("facebook", account_id, idempotency_key, &reason)?;
                return Err(P9xError::ServiceUnavailable(format!(
                    "Facebook rechazó el procesamiento del Reel (MP4 conservado): {reason}"
                )));
            }
            Ok(FacebookRemoteStatus::Processing(st)) => {
                ledger.mark_processing(
                    "facebook",
                    account_id,
                    idempotency_key,
                    Some(post_id.clone()),
                    Some(st),
                )?;
                if attempt + 1 < max_polls && !poll_interval.is_zero() {
                    tokio::time::sleep(poll_interval).await;
                }
            }
            Ok(FacebookRemoteStatus::UploadCompleteNeedsFinish | FacebookRemoteStatus::UploadPending) => {
                if attempt + 1 < max_polls && !poll_interval.is_zero() {
                    tokio::time::sleep(poll_interval).await;
                }
            }
            Err(net_err) => {
                ledger.mark_uncertain(
                    "facebook",
                    account_id,
                    idempotency_key,
                    &net_err,
                    Some(upload_url),
                    Some(video_id),
                )?;
                return Err(P9xError::ServiceUnavailable(format!(
                    "Estado incierto verificando publicación en Facebook: {net_err}"
                )));
            }
        }
    }

    Err(P9xError::ServiceUnavailable(format!(
        "Facebook Reel {video_id} sigue en procesamiento (processing); reintenta para confirmar sin re-subir el MP4."
    )))
}

/// Meta Graph API v25.0 — 3-Phase Facebook Reels Publishing (legacy stateless wrapper).
pub async fn publish_facebook_reel(
    http: &reqwest::Client,
    page_id: &str,
    access_token: &str,
    video_path: &Path,
    description: &str,
) -> P9xResult<FacebookPublishResult> {
    let tmp_ledger = PublicationLedger::new(
        std::env::temp_dir().join(format!("p9x-fb-ephemeral-{}.json", short_id("pub"))),
    );
    let key = format!("fb-direct-{}", short_id("reel"));
    let res = publish_facebook_reel_with_base(
        http,
        GRAPH_API_BASE,
        &tmp_ledger,
        page_id,
        &key,
        page_id,
        access_token,
        video_path,
        description,
        3,
        Duration::from_secs(2),
    )
    .await;
    let _ = std::fs::remove_file(tmp_ledger.path());
    res
}

#[derive(Debug)]
struct InnerFb {
    data: FacebookReelsStateFile,
    busy: bool,
    discovered: HashMap<String, DiscoveredCacheEntry>,
}

fn extra_str(extra: &HashMap<String, serde_json::Value>, key: &str) -> String {
    extra
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn extra_u64(extra: &HashMap<String, serde_json::Value>, key: &str) -> u64 {
    extra.get(key).and_then(|v| v.as_u64()).unwrap_or(0)
}

#[derive(Clone)]
pub struct FacebookReelsStudio {
    store: Arc<AccountStore>,
    bus: EventBus,
    http: reqwest::Client,
    state_path: PathBuf,
    app_config_path: PathBuf,
    clips_dir: PathBuf,
    inner: Arc<Mutex<InnerFb>>,
}

impl FacebookReelsStudio {
    pub fn new(
        store: Arc<AccountStore>,
        bus: EventBus,
        state_path: PathBuf,
        clips_dir: PathBuf,
    ) -> Self {
        let app_config_path = state_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("facebook_app_config.json");
        let data = std::fs::read_to_string(&state_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default();
        Self {
            store,
            bus,
            http,
            state_path,
            app_config_path,
            clips_dir,
            inner: Arc::new(Mutex::new(InnerFb {
                data,
                busy: false,
                discovered: HashMap::new(),
            })),
        }
    }

    fn read_app_config(&self) -> MetaAppConfig {
        std::fs::read_to_string(&self.app_config_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn get_app_summary(&self) -> MetaAppSummary {
        let cfg = self.read_app_config();
        MetaAppSummary {
            configured: !cfg.app_id.is_empty() && !cfg.app_secret.is_empty(),
            app_id: cfg.app_id,
            has_app_secret: !cfg.app_secret.is_empty(),
        }
    }

    pub fn save_meta_app_config(
        &self,
        app_id: &str,
        app_secret: &str,
        clear: bool,
    ) -> P9xResult<MetaAppSummary> {
        if clear {
            let _ = std::fs::remove_file(&self.app_config_path);
            self.push_log("info", "Meta App", "Credenciales de Meta App eliminadas.");
            self.emit_state();
            return Ok(self.get_app_summary());
        }
        let prev = self.read_app_config();
        let clean_id: String = app_id.chars().filter(|c| c.is_ascii_digit()).collect();
        let next_id = if clean_id.is_empty() {
            prev.app_id
        } else {
            clean_id
        };
        let mut next_sec = app_secret.trim().to_string();
        if next_sec.is_empty() || next_sec.contains("****") {
            next_sec = prev.app_secret;
        }
        if !is_numeric_id(&next_id) {
            return Err(P9xError::BadRequest(
                "Meta App ID inválido (debe ser numérico).".into(),
            ));
        }
        if next_sec.len() < 10 {
            return Err(P9xError::BadRequest("Meta App Secret inválido.".into()));
        }
        atomic_write_json(
            &self.app_config_path,
            &MetaAppConfig {
                app_id: next_id.clone(),
                app_secret: next_sec,
            },
            Some(0o600),
        )?;
        self.push_log(
            "info",
            "Meta App",
            &format!("Meta App {next_id} guardada de forma segura."),
        );
        self.emit_state();
        Ok(self.get_app_summary())
    }

    fn save_state_locked(&self, data: &FacebookReelsStateFile) {
        let _ = atomic_write_json(&self.state_path, data, None);
    }

    fn push_log(&self, level: &str, account: &str, msg: &str) {
        let mut g = self.inner.lock().unwrap();
        g.data.activity_logs.insert(
            0,
            FacebookActivityLog {
                ts: Utc::now().to_rfc3339(),
                level: level.to_string(),
                account: account.to_string(),
                message: msg.chars().take(320).collect(),
            },
        );
        if g.data.activity_logs.len() > 80 {
            g.data.activity_logs.truncate(80);
        }
        self.save_state_locked(&g.data);
    }

    pub async fn exchange_and_discover_pages(
        &self,
        app_id: &str,
        app_secret: &str,
        token: &str,
        skip_exchange: bool,
    ) -> P9xResult<serde_json::Value> {
        let clean_tok = token.trim();
        if clean_tok.len() < 20 {
            return Err(P9xError::BadRequest(
                "Pega el Token temporal generado en Graph API Explorer o tu System User Token."
                    .into(),
            ));
        }
        if !app_id.trim().is_empty() && !app_secret.trim().is_empty() && !app_secret.contains("****") {
            let _ = self.save_meta_app_config(app_id, app_secret, false);
        }
        let cfg = self.read_app_config();
        let mut final_token = clean_tok.to_string();
        let mut exchanged = false;
        let mut expires_in = 0_u64;

        if !skip_exchange && !cfg.app_id.is_empty() && !cfg.app_secret.is_empty()
            && let Ok((long_tok, exp)) =
                exchange_for_long_lived_user_token(&self.http, &cfg.app_id, &cfg.app_secret, clean_tok)
                    .await
        {
            final_token = long_tok;
            exchanged = true;
            expires_in = exp;
        }

        let pages = discover_facebook_pages(&self.http, &final_token).await?;
        let token_info = if let Some(first) = pages.first() {
            inspect_facebook_token(&self.http, &first.access_token, &cfg.app_id, &cfg.app_secret)
                .await
                .ok()
        } else {
            None
        };

        let discovery_token = short_id("fbdisc");
        let permanent = token_info.as_ref().and_then(|t| t.never_expires) == Some(true) || exchanged;
        {
            let mut g = self.inner.lock().unwrap();
            g.discovered
                .retain(|_, v| v.created_at.elapsed() < Duration::from_secs(15 * 60));
            g.discovered.insert(
                discovery_token.clone(),
                DiscoveredCacheEntry {
                    created_at: Instant::now(),
                    exchanged_long_lived: permanent,
                    token_info: token_info.clone(),
                    pages: pages.clone(),
                },
            );
        }

        let existing_fb: HashMap<String, String> = self
            .store
            .list_accounts_safe()
            .into_iter()
            .filter(|a| a.platform == "facebook")
            .map(|a| (extra_str(&a.extra, "fbPageId"), a.id))
            .collect();

        let page_summaries: Vec<serde_json::Value> = pages
            .iter()
            .map(|p| {
                let existing_id = existing_fb.get(&p.page_id).cloned().unwrap_or_default();
                serde_json::json!({
                    "pageId": p.page_id,
                    "pageName": p.page_name,
                    "followersCount": p.followers_count,
                    "fanCount": p.fan_count,
                    "link": p.link,
                    "canPublish": p.can_publish,
                    "permanentToken": permanent,
                    "alreadyConnected": !existing_id.is_empty(),
                    "existingAccountId": existing_id,
                })
            })
            .collect();

        Ok(serde_json::json!({
            "ok": true,
            "discoveryToken": discovery_token,
            "exchangedLongLived": permanent,
            "expiresIn": expires_in,
            "tokenInfo": token_info,
            "pages": page_summaries,
        }))
    }

    pub fn connect_discovered_page(
        &self,
        discovery_token: &str,
        page_id: &str,
        name: Option<&str>,
        stream_key: Option<&str>,
    ) -> P9xResult<serde_json::Value> {
        let clean_pid: String = page_id.chars().filter(|c| c.is_ascii_digit()).collect();
        let (found, permanent) = {
            let mut g = self.inner.lock().unwrap();
            g.discovered
                .retain(|_, v| v.created_at.elapsed() < Duration::from_secs(15 * 60));
            let entry = g.discovered.get(discovery_token.trim()).ok_or_else(|| {
                P9xError::BadRequest(
                    "La lista de Páginas expiró. Pulsa \"Detectar Páginas\" nuevamente.".into(),
                )
            })?;
            let p = entry
                .pages
                .iter()
                .find(|x| x.page_id == clean_pid)
                .cloned()
                .ok_or_else(|| {
                    P9xError::BadRequest(
                        "La Página seleccionada no coincide con las descubiertas.".into(),
                    )
                })?;
            let perm = entry.exchanged_long_lived
                || entry.token_info.as_ref().and_then(|t| t.never_expires) == Some(true);
            (p, perm)
        };

        let existing = self
            .store
            .list_accounts_safe()
            .into_iter()
            .find(|a| a.platform == "facebook" && extra_str(&a.extra, "fbPageId") == clean_pid);

        let label = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&found.page_name)
            .to_string();

        let status_badge = if permanent {
            format!("Token Permanente · {} seg.", found.followers_count)
        } else {
            format!("Página OK · {} seg.", found.followers_count)
        };

        let mut acc = if let Some(ex) = existing {
            self.store
                .get_account_raw(&ex.id)
                .unwrap_or_else(|| Account {
                    id: ex.id,
                    ..Account::default()
                })
        } else {
            Account {
                id: short_id("acc"),
                platform: "facebook".to_string(),
                ..Account::default()
            }
        };
        acc.name = label.clone();
        acc.platform = "facebook".to_string();
        acc.verified = true;
        acc.extra
            .insert("fbPageId".into(), serde_json::json!(clean_pid));
        acc.extra
            .insert("fbAccessToken".into(), serde_json::json!(found.access_token));
        acc.extra
            .insert("fbPageName".into(), serde_json::json!(found.page_name));
        acc.extra.insert(
            "followersCount".into(),
            serde_json::json!(found.followers_count),
        );
        acc.extra
            .insert("statusText".into(), serde_json::json!(status_badge));
        if let Some(sk) = stream_key.map(str::trim).filter(|s| !s.is_empty()) {
            acc.stream_key = sk.to_string();
        }
        let saved = self.store.upsert_account(acc, None)?;

        self.push_log(
            "ok",
            &label,
            &format!(
                "Página conectada ({clean_pid}, {} seguidores).",
                found.followers_count
            ),
        );
        self.emit_state();

        let accounts = self.store.list_accounts_safe();
        Ok(serde_json::json!({
            "ok": true,
            "account": saved,
            "accounts": accounts,
        }))
    }

    pub async fn inspect_stored_account(&self, account_id: &str) -> P9xResult<serde_json::Value> {
        let mut raw = self
            .store
            .get_account_raw(account_id)
            .filter(|a| a.platform == "facebook")
            .ok_or_else(|| P9xError::NotFound("Cuenta de Facebook no encontrada.".into()))?;
        let fb_page_id = extra_str(&raw.extra, "fbPageId");
        let fb_access_token = extra_str(&raw.extra, "fbAccessToken");
        if fb_page_id.is_empty() || fb_access_token.is_empty() {
            return Err(P9xError::BadRequest(
                "Esta cuenta aún no tiene Page ID ni Token configurado.".into(),
            ));
        }

        let page_info = verify_facebook_page(&self.http, &fb_page_id, &fb_access_token).await?;
        if !page_info.ok {
            raw.verified = false;
            raw.extra.insert(
                "statusText".into(),
                serde_json::json!(page_info
                    .error
                    .clone()
                    .unwrap_or_else(|| "Token rechazado".into())),
            );
            let _ = self.store.upsert_account(raw, None);
            self.emit_state();
            return Err(P9xError::BadRequest(
                page_info
                    .error
                    .unwrap_or_else(|| "Meta rechazó el token.".into()),
            ));
        }

        let cfg = self.read_app_config();
        let token_info = inspect_facebook_token(
            &self.http,
            &fb_access_token,
            &cfg.app_id,
            &cfg.app_secret,
        )
        .await
        .ok();
        let perm_txt = if token_info.as_ref().and_then(|t| t.never_expires) == Some(true) {
            " (Token Permanente)"
        } else {
            ""
        };
        let status_text = format!("Página OK · {} seg.{perm_txt}", page_info.followers_count);
        raw.verified = true;
        raw.extra
            .insert("fbPageName".into(), serde_json::json!(page_info.page_name));
        raw.extra.insert(
            "followersCount".into(),
            serde_json::json!(page_info.followers_count),
        );
        raw.extra
            .insert("statusText".into(), serde_json::json!(status_text));
        let acc_safe = self.store.upsert_account(raw, None)?;
        self.emit_state();

        Ok(serde_json::json!({
            "ok": true,
            "pageInfo": page_info,
            "tokenInfo": token_info,
            "statusText": status_text,
            "account": acc_safe,
            "accounts": self.store.list_accounts_safe(),
        }))
    }

    pub fn upsert_campaign(
        &self,
        mut payload: FacebookCampaign,
        existing_id: Option<&str>,
    ) -> P9xResult<FacebookCampaign> {
        let acc = self
            .store
            .get_account_raw(&payload.account_id)
            .filter(|a| a.platform == "facebook")
            .ok_or_else(|| {
                P9xError::BadRequest("La cuenta seleccionada no es de Facebook.".into())
            })?;

        let target_id = existing_id
            .map(ToString::to_string)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                if payload.id.is_empty() {
                    None
                } else {
                    Some(payload.id.clone())
                }
            });

        payload.page_id = extra_str(&acc.extra, "fbPageId");
        if payload.name.trim().is_empty() {
            payload.name = acc.name.clone();
        }
        payload.goal_followers = payload.goal_followers.clamp(100, 10_000_000);
        payload.videos_per_day = payload.videos_per_day.clamp(1, 12);
        payload.interval_min = payload.interval_min.clamp(30, 720);
        payload.active_start_hour = payload.active_start_hour.min(23);
        payload.active_end_hour = payload.active_end_hour.min(23);
        payload.clip_duration_sec = payload.clip_duration_sec.clamp(10, 60);
        if payload.quality != "1080p30" {
            payload.quality = "720p30".to_string();
        }
        payload.status = if payload.enabled {
            "waiting".to_string()
        } else {
            "paused".to_string()
        };
        if payload.enabled && payload.next_run_at.is_none() {
            payload.next_run_at = Some(Utc::now().to_rfc3339());
        }

        let saved = {
            let mut g = self.inner.lock().unwrap();
            if let Some(ref tid) = target_id
                && let Some(pos) = g.data.campaigns.iter().position(|c| &c.id == tid)
            {
                payload.id = tid.clone();
                if payload.created_at.is_empty() {
                    payload.created_at = g.data.campaigns[pos].created_at.clone();
                }
                g.data.campaigns[pos] = payload.clone();
            } else {
                payload.id = short_id("fb-camp");
                payload.created_at = Utc::now().to_rfc3339();
                g.data.campaigns.insert(0, payload.clone());
            }
            self.save_state_locked(&g.data);
            payload
        };

        self.push_log(
            "info",
            &saved.name,
            &format!(
                "Campaña Facebook Reels guardada (piloto={}, {}/día).",
                if saved.enabled { "ON" } else { "PAUSA" },
                saved.videos_per_day
            ),
        );
        self.emit_state();
        Ok(saved)
    }

    pub fn delete_campaign(&self, id: &str) -> P9xResult<String> {
        let removed_name = {
            let mut g = self.inner.lock().unwrap();
            let pos = g
                .data
                .campaigns
                .iter()
                .position(|c| c.id == id)
                .ok_or_else(|| P9xError::NotFound("Campaña Facebook no encontrada.".into()))?;
            let rem = g.data.campaigns.remove(pos);
            self.save_state_locked(&g.data);
            rem.name
        };
        self.push_log("info", &removed_name, "Campaña Facebook eliminada.");
        self.emit_state();
        Ok(id.to_string())
    }

    pub fn delete_campaigns_by_account(&self, account_id: &str) -> Vec<String> {
        let removed: Vec<(String, String)> = {
            let mut g = self.inner.lock().unwrap();
            let mut rem = Vec::new();
            g.data.campaigns.retain(|c| {
                if c.account_id == account_id {
                    rem.push((c.id.clone(), c.name.clone()));
                    false
                } else {
                    true
                }
            });
            if !rem.is_empty() {
                self.save_state_locked(&g.data);
            }
            rem
        };
        for (_, name) in &removed {
            self.push_log(
                "info",
                name,
                "Campaña Facebook eliminada al borrar la cuenta vinculada.",
            );
        }
        if !removed.is_empty() {
            self.emit_state();
        }
        removed.into_iter().map(|(id, _)| id).collect()
    }

    pub async fn sync_page_followers(&self, campaign_id: &str) -> P9xResult<FacebookPageInfo> {
        let (account_id, camp_name, goal) = {
            let g = self.inner.lock().unwrap();
            let c = g
                .data
                .campaigns
                .iter()
                .find(|x| x.id == campaign_id)
                .ok_or_else(|| P9xError::NotFound("Campaña Facebook no encontrada.".into()))?;
            (c.account_id.clone(), c.name.clone(), c.goal_followers)
        };
        let mut acc = self
            .store
            .get_account_raw(&account_id)
            .ok_or_else(|| P9xError::NotFound("Cuenta Facebook no encontrada.".into()))?;
        let fb_page_id = extra_str(&acc.extra, "fbPageId");
        let fb_access_token = extra_str(&acc.extra, "fbAccessToken");
        if fb_page_id.is_empty() || fb_access_token.is_empty() {
            return Err(P9xError::BadRequest(
                "Configura Page ID y Page Access Token primero.".into(),
            ));
        }

        let info = verify_facebook_page(&self.http, &fb_page_id, &fb_access_token).await?;
        if !info.ok {
            return Err(P9xError::BadRequest(
                info.error.unwrap_or_else(|| "Error verificando página".into()),
            ));
        }

        {
            let mut g = self.inner.lock().unwrap();
            if let Some(c) = g.data.campaigns.iter_mut().find(|x| x.id == campaign_id) {
                c.current_followers = info.followers_count;
                c.last_followers_sync_at = Some(Utc::now().to_rfc3339());
                c.last_error.clear();
            }
            self.save_state_locked(&g.data);
        }

        acc.verified = true;
        acc.extra.insert(
            "followersCount".into(),
            serde_json::json!(info.followers_count),
        );
        acc.extra.insert(
            "statusText".into(),
            serde_json::json!(format!("Página OK ({} seg.)", info.followers_count)),
        );
        let _ = self.store.upsert_account(acc, None);

        self.push_log(
            "ok",
            &camp_name,
            &format!(
                "Seguidores sincronizados: {} (meta {goal}).",
                info.followers_count
            ),
        );
        self.emit_state();
        Ok(info)
    }

    pub async fn upload_clip_file(
        &self,
        clip_id: &str,
        filename: &str,
        account_id: &str,
        description: &str,
    ) -> P9xResult<FacebookPublishResult> {
        let safe_name = Path::new(filename)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if safe_name.is_empty() {
            return Err(P9xError::BadRequest("Nombre de archivo MP4 inválido.".into()));
        }
        let video_path = self.clips_dir.join(safe_name);
        if !video_path.is_file() {
            return Err(P9xError::NotFound(
                "Archivo MP4 del clip ya no existe en disco.".into(),
            ));
        }
        let acc = self
            .store
            .get_account_raw(account_id)
            .filter(|a| a.platform == "facebook")
            .ok_or_else(|| P9xError::BadRequest("Selecciona una cuenta de Facebook válida.".into()))?;
        let fb_page_id = extra_str(&acc.extra, "fbPageId");
        let fb_access_token = extra_str(&acc.extra, "fbAccessToken");
        if fb_page_id.is_empty() || fb_access_token.is_empty() {
            return Err(P9xError::BadRequest(
                "Esta cuenta de Facebook no tiene Page ID + Token configurado.".into(),
            ));
        }

        self.push_log(
            "info",
            &acc.name,
            &format!("Subiendo Reel a Facebook Page {fb_page_id}..."),
        );
        let ledger = PublicationLedger::new(
            self.state_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("publication_ledger.json"),
        );
        let idempotency_key = if clip_id.trim().is_empty() {
            format!("fb-file:{safe_name}")
        } else {
            format!("fb-clip:{}", clip_id.trim())
        };
        let pub_res = publish_facebook_reel_with_base(
            &self.http,
            GRAPH_API_BASE,
            &ledger,
            &acc.id,
            &idempotency_key,
            &fb_page_id,
            &fb_access_token,
            &video_path,
            description,
            5,
            Duration::from_secs(3),
        )
        .await?;

        {
            let mut g = self.inner.lock().unwrap();
            let already_recorded = g
                .data
                .publish_history
                .iter()
                .any(|r| r.account_id == acc.id && r.video_id == pub_res.video_id);
            if !already_recorded {
                g.data.publish_history.insert(
                    0,
                    FacebookPublishRecord {
                        id: short_id("fbpub"),
                        account_id: acc.id.clone(),
                        account_name: acc.name.clone(),
                        page_id: fb_page_id,
                        clip_id: clip_id.to_string(),
                        filename: safe_name.to_string(),
                        video_id: pub_res.video_id.clone(),
                        post_id: pub_res.post_id.clone(),
                        description: description.chars().take(180).collect(),
                        published_at: pub_res.published_at.clone(),
                        source_url: None,
                    },
                );
                if g.data.publish_history.len() > 100 {
                    g.data.publish_history.truncate(100);
                }
                self.save_state_locked(&g.data);
            }
        }
        let _ = ledger.mark_queue_advanced("facebook", &acc.id, &idempotency_key);

        self.push_log(
            "ok",
            &acc.name,
            &format!("Reel publicado en Facebook (Video ID: {}).", pub_res.video_id),
        );
        self.emit_state();
        Ok(pub_res)
    }

    /// Find the next due campaign eligible to run right now (called by background scheduler).
    pub fn patch_campaign(&self, id: &str, patch: serde_json::Value) -> P9xResult<FacebookCampaign> {
        let campaign = self.inner.lock().unwrap().data.campaigns.iter()
            .find(|item| item.id == id).cloned()
            .ok_or_else(|| P9xError::NotFound("Campaña no encontrada.".into()))?;
        let mut value = serde_json::to_value(campaign)?;
        let object = patch.as_object()
            .ok_or_else(|| P9xError::BadRequest("Cambios de campaña inválidos.".into()))?;
        for key in ["name", "accountId", "niche", "topicQuery", "goalFollowers", "enabled", "autoPublish",
                    "videosPerDay", "intervalMin", "activeStartHour", "activeEndHour", "clipDurationSec", "quality"] {
            if let Some(field) = object.get(key) {
                value[key] = field.clone();
            }
        }
        self.upsert_campaign(serde_json::from_value(value)?, Some(id))
    }

    pub fn start_campaign(
        self: &Arc<Self>,
        id: &str,
        growth: Arc<GrowthStudio>,
        root: PathBuf,
    ) -> P9xResult<()> {
        let campaign = {
            let mut inner = self.inner.lock().unwrap();
            if inner.busy {
                return Err(P9xError::Conflict("Ya hay una campaña de Reels en curso.".into()));
            }
            let campaign = inner.data.campaigns.iter_mut().find(|item| item.id == id)
                .ok_or_else(|| P9xError::NotFound("Campaña no encontrada.".into()))?;
            if campaign.auto_publish {
                let ready = self.store.get_account_raw(&campaign.account_id)
                    .filter(|account| account.platform == "facebook")
                    .is_some_and(|account| !extra_str(&account.extra, "fbPageId").is_empty()
                        && !extra_str(&account.extra, "fbAccessToken").is_empty());
                if !ready {
                    return Err(P9xError::BadRequest("Conecta una página de Facebook para publicar automáticamente.".into()));
                }
            }
            let now = Utc::now();
            campaign.status = "running".into();
            campaign.last_error.clear();
            campaign.last_run_at = Some(now.to_rfc3339());
            campaign.next_run_at = Some((now + chrono::Duration::minutes(i64::from(campaign.interval_min.max(30)))).to_rfc3339());
            let snapshot = campaign.clone();
            inner.busy = true;
            self.save_state_locked(&inner.data);
            snapshot
        };
        self.emit_state();
        let studio = self.clone();
        tokio::spawn(async move {
            let result = studio.render_campaign_clip(&campaign, &growth, &root).await;
            {
                let mut inner = studio.inner.lock().unwrap();
                if let Some(current) = inner.data.campaigns.iter_mut().find(|item| item.id == campaign.id) {
                    match &result {
                        Ok(published) => {
                            let today = local_date_key();
                            if current.uploads_today_date != today {
                                current.uploads_today_date = today;
                                current.uploads_today = 0;
                            }
                            current.uploads_today += 1;
                            current.total_published += u64::from(*published);
                            current.status = if current.enabled { "waiting" } else { "paused" }.into();
                        }
                        Err(error) => {
                            current.status = "error".into();
                            current.last_error = match error {
                                P9xError::Http(_) => "No se pudo completar la solicitud a Facebook.".into(),
                                error => error.to_string(),
                            };
                        }
                    }
                }
                inner.busy = false;
                studio.save_state_locked(&inner.data);
            }
            studio.emit_state();
        });
        Ok(())
    }

    async fn render_campaign_clip(
        &self,
        campaign: &FacebookCampaign,
        growth: &GrowthStudio,
        root: &Path,
    ) -> P9xResult<bool> {
        let query = if campaign.topic_query.trim().is_empty() {
            format!("{} shorts", campaign.niche)
        } else {
            campaign.topic_query.clone()
        };
        let venv = root.join("venv/bin/yt-dlp");
        let program = if venv.is_file() { venv.as_os_str() } else { std::ffi::OsStr::new("yt-dlp") };
        let mut search = tokio::process::Command::new(program);
        search.args(["--ignore-config", "--flat-playlist", "--dump-single-json", "--", &format!("ytsearch12:{query}")])
            .kill_on_drop(true);
        let output = tokio::time::timeout(Duration::from_secs(45), search.output())
            .await.map_err(|_| P9xError::BadRequest("La búsqueda de vídeos agotó el tiempo de espera.".into()))??;
        if !output.status.success() {
            return Err(P9xError::BadRequest("No se pudo buscar un vídeo para la campaña.".into()));
        }
        let videos: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let old = growth.list_clips();
        let (source_id, title) = videos["entries"].as_array().into_iter().flatten()
            .filter_map(|video| Some((video["id"].as_str()?, video["title"].as_str().unwrap_or(&query))))
            .find(|(id, _)| id.len() == 11 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                && !old.iter().any(|clip| clip.source_url == format!("https://www.youtube.com/watch?v={id}")))
            .ok_or_else(|| P9xError::BadRequest("No se encontró un vídeo nuevo para la campaña.".into()))?;
        let request: ClipRenderRequest = serde_json::from_value(serde_json::json!({
            "sourceUrl": format!("https://www.youtube.com/watch?v={source_id}"),
            "sourceTitle": title,
            "niche": campaign.niche,
            "durationSec": campaign.clip_duration_sec,
            "quality": campaign.quality,
            "hookText": title,
            "caption": title,
        }))?;
        let clip = growth.render_clip_sync(request).await?;
        if campaign.auto_publish {
            self.upload_clip_file(&clip.id, &clip.filename, &campaign.account_id, &clip.caption).await?;
        }
        Ok(campaign.auto_publish)
    }

    pub fn find_due_campaign_id(&self) -> Option<String> {
        let g = self.inner.lock().unwrap();
        if g.busy {
            return None;
        }
        let now = Local::now();
        let hour = now.hour();
        let today = local_date_key();
        let now_utc = Utc::now();

        for camp in &g.data.campaigns {
            if !camp.enabled {
                continue;
            }
            let in_hours = if camp.active_start_hour <= camp.active_end_hour {
                hour >= camp.active_start_hour && hour <= camp.active_end_hour
            } else {
                hour >= camp.active_start_hour || hour <= camp.active_end_hour
            };
            if !in_hours {
                continue;
            }
            let uploads_today = if camp.uploads_today_date == today {
                camp.uploads_today
            } else {
                0
            };
            if uploads_today >= camp.videos_per_day.max(1) {
                continue;
            }
            if let Some(ref next_iso) = camp.next_run_at
                && let Ok(dt) = chrono::DateTime::parse_from_rfc3339(next_iso)
                && dt.with_timezone(&Utc) > now_utc
            {
                continue;
            }
            return Some(camp.id.clone());
        }
        None
    }

    pub fn get_state_snapshot(&self) -> serde_json::Value {
        let fb_accounts: Vec<_> = self
            .store
            .list_accounts_safe()
            .into_iter()
            .filter(|a| a.platform == "facebook")
            .collect();
        let today = local_date_key();
        let g = self.inner.lock().unwrap();
        let published_today = g
            .data
            .publish_history
            .iter()
            .filter(|p| p.published_at.starts_with(&today))
            .count();
        let connected_pages = fb_accounts
            .iter()
            .filter(|a| {
                let has_tok = a
                    .extra
                    .get("hasFbToken")
                    .and_then(|v| v.as_bool())
                    .unwrap_or_else(|| !extra_str(&a.extra, "fbAccessToken").is_empty());
                has_tok && !extra_str(&a.extra, "fbPageId").is_empty()
            })
            .count();
        let total_followers: u64 = fb_accounts
            .iter()
            .map(|a| extra_u64(&a.extra, "followersCount"))
            .sum();

        serde_json::json!({
            "busy": g.busy,
            "publishingAvailable": true,
            "metaApp": self.get_app_summary(),
            "accounts": fb_accounts,
            "campaigns": g.data.campaigns,
            "publishHistory": g.data.publish_history.iter().take(40).collect::<Vec<_>>(),
            "activityLogs": g.data.activity_logs.iter().take(40).collect::<Vec<_>>(),
            "summary": {
                "accountsCount": fb_accounts.len(),
                "connectedPages": connected_pages,
                "activeAutopilots": g.data.campaigns.iter().filter(|c| c.enabled).count(),
                "totalFollowers": total_followers,
                "publishedToday": published_today,
                "totalPublished": g.data.publish_history.len(),
            }
        })
    }

    pub fn emit_state(&self) {
        self.bus.emit("facebook_state", self.get_state_snapshot());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p9x_core::AppPaths;

    #[test]
    fn test_facebook_campaign_persistence_and_snapshot() {
        let tmp = std::env::temp_dir().join(format!("p9x_fb_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let paths = AppPaths::new(&tmp);
        let store = Arc::new(AccountStore::load(paths).unwrap());
        let mut extra = HashMap::new();
        extra.insert("fbPageId".into(), serde_json::json!("1234567890"));
        extra.insert(
            "fbAccessToken".into(),
            serde_json::json!("EAABsbCS1iHgBAtesttoken1234567890"),
        );
        let acc = store
            .upsert_account(
                Account {
                    id: "acc_fb_1".into(),
                    name: "Hades FB".into(),
                    platform: "facebook".into(),
                    extra,
                    ..Account::default()
                },
                None,
            )
            .unwrap();

        let studio = FacebookReelsStudio::new(
            store,
            EventBus::default(),
            tmp.join("facebook_reels_state.json"),
            tmp.join("growth_clips"),
        );

        let camp = studio
            .upsert_campaign(
                FacebookCampaign {
                    account_id: acc.id.clone(),
                    name: "Gaming Reels".into(),
                    enabled: true,
                    videos_per_day: 4,
                    ..FacebookCampaign::default()
                },
                None,
            )
            .unwrap();
        assert_eq!(camp.status, "waiting");
        assert_eq!(camp.videos_per_day, 4);

        let snap = studio.get_state_snapshot();
        assert_eq!(snap["summary"]["activeAutopilots"], 1);
        assert_eq!(snap["summary"]["connectedPages"], 1);

        studio.delete_campaign(&camp.id).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn facebook_reel_recovers_from_lost_response_processing_and_idempotent_restart() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = std::env::temp_dir().join(short_id("p9x-fb-recover"));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4 = tmp.join("reel.mp4");
        std::fs::write(&mp4, b"synthetic-mp4-facebook-fixture-bytes").unwrap();
        let ledger_path = tmp.join("publication_ledger.json");

        let start_calls = Arc::new(AtomicUsize::new(0));
        let transfer_calls = Arc::new(AtomicUsize::new(0));
        let finish_calls = Arc::new(AtomicUsize::new(0));
        let status_calls = Arc::new(AtomicUsize::new(0));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");

        let sc = start_calls.clone();
        let tc = transfer_calls.clone();
        let fc = finish_calls.clone();
        let stc = status_calls.clone();
        let base_for_srv = base_url.clone();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let sc = sc.clone();
                let tc = tc.clone();
                let fc = fc.clone();
                let stc = stc.clone();
                let base_for_srv = base_for_srv.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 16384];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = req.lines().next().unwrap_or("");
                    let body_part = req.split("\r\n\r\n").nth(1).unwrap_or("");

                    if first_line.starts_with("POST /123456789/video_reels")
                        && body_part.contains("upload_phase=start")
                    {
                        sc.fetch_add(1, Ordering::SeqCst);
                        let resp_body = serde_json::json!({
                            "video_id": "fb_vid_777",
                            "upload_url": format!("{base_for_srv}/rupload/fb_vid_777")
                        })
                        .to_string();
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp_body.len(),
                            resp_body
                        );
                        let _ = sock.write_all(raw.as_bytes()).await;
                    } else if first_line.starts_with("POST /rupload/fb_vid_777") {
                        tc.fetch_add(1, Ordering::SeqCst);
                        let resp_body = r#"{"success":true}"#;
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp_body.len(),
                            resp_body
                        );
                        let _ = sock.write_all(raw.as_bytes()).await;
                    } else if first_line.starts_with("POST /123456789/video_reels")
                        && body_part.contains("upload_phase=finish")
                    {
                        let n_fin = fc.fetch_add(1, Ordering::SeqCst);
                        if n_fin == 0 {
                            // Simulate dropped connection / lost response after finish
                            drop(sock);
                            return;
                        }
                        let resp_body = r#"{"success":true,"post_id":"fb_post_777"}"#;
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp_body.len(),
                            resp_body
                        );
                        let _ = sock.write_all(raw.as_bytes()).await;
                    } else if first_line.starts_with("GET /fb_vid_777") {
                        let call_idx = stc.fetch_add(1, Ordering::SeqCst);
                        // 1st poll: processing; 2nd poll: ready (confirmed)
                        let resp_body = if call_idx == 0 {
                            r#"{"status":{"video_status":"processing","publishing_phase":{"status":"in_progress"}}}"#
                        } else {
                            r#"{"status":{"video_status":"ready","publishing_phase":{"status":"complete"}}}"#
                        };
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp_body.len(),
                            resp_body
                        );
                        let _ = sock.write_all(raw.as_bytes()).await;
                    }
                    let _ = sock.shutdown().await;
                });
            }
        });

        let http = reqwest::Client::new();
        let ledger = PublicationLedger::new(&ledger_path);
        let token = "EAABsbCS1iHgBAtesttoken1234567890";

        // Attempt 1: finish drops connection -> transitions to `uncertain`, keeps `video_id` & MP4
        let err1 = publish_facebook_reel_with_base(
            &http,
            &base_url,
            &ledger,
            "acc_fb_1",
            "clip-fb-1",
            "123456789",
            token,
            &mp4,
            "Reel test",
            1,
            Duration::from_millis(10),
        )
        .await
        .unwrap_err();
        assert!(err1.to_string().contains("incierto"), "err1={err1}");
        let rec1 = ledger.get("facebook", "acc_fb_1", "clip-fb-1").unwrap();
        assert_eq!(rec1.state, PublicationState::Uncertain);
        assert_eq!(rec1.upload_session_id.as_deref(), Some("fb_vid_777"));
        assert!(mp4.is_file());
        assert_eq!(start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(transfer_calls.load(Ordering::SeqCst), 1);

        // Attempt 2: recovers via status poll -> 1st poll `processing`, 2nd poll `ready` -> `confirmed`
        // without re-running `start` or re-uploading the MP4!
        let res2 = publish_facebook_reel_with_base(
            &http,
            &base_url,
            &ledger,
            "acc_fb_1",
            "clip-fb-1",
            "123456789",
            token,
            &mp4,
            "Reel test",
            2,
            Duration::from_millis(10),
        )
        .await
        .unwrap();
        assert_eq!(res2.video_id, "fb_vid_777");
        assert_eq!(start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(transfer_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            ledger.get("facebook", "acc_fb_1", "clip-fb-1").unwrap().state,
            PublicationState::Confirmed
        );

        // Attempt 3: simulated process restart (new ledger instance) -> idempotent, zero new HTTP calls
        let calls_before = status_calls.load(Ordering::SeqCst);
        let reloaded_ledger = PublicationLedger::new(&ledger_path);
        let res3 = publish_facebook_reel_with_base(
            &http,
            &base_url,
            &reloaded_ledger,
            "acc_fb_1",
            "clip-fb-1",
            "123456789",
            token,
            &mp4,
            "Reel test",
            1,
            Duration::from_millis(10),
        )
        .await
        .unwrap();
        assert_eq!(res3.video_id, "fb_vid_777");
        assert_eq!(status_calls.load(Ordering::SeqCst), calls_before);
        assert_eq!(transfer_calls.load(Ordering::SeqCst), 1);

        server.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn facebook_reel_provider_rejection_preserves_mp4_and_blocks_confirmation() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = std::env::temp_dir().join(short_id("p9x-fb-reject"));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4 = tmp.join("reel.mp4");
        std::fs::write(&mp4, b"synthetic-mp4-reject").unwrap();
        let ledger = PublicationLedger::new(tmp.join("publication_ledger.json"));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");

        let server = tokio::spawn(async move {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0_u8; 4096];
            let _ = sock.read(&mut buf).await;
            let body = r#"{"error":{"message":"Unsupported video codec"}}"#;
            let raw = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(raw.as_bytes()).await;
            let _ = sock.shutdown().await;
        });

        let err = publish_facebook_reel_with_base(
            &reqwest::Client::new(),
            &base_url,
            &ledger,
            "acc_fb_1",
            "clip-reject-1",
            "123456789",
            "EAABsbCS1iHgBAtesttoken1234567890",
            &mp4,
            "Reel test",
            1,
            Duration::from_millis(10),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("Unsupported video codec"));
        assert!(mp4.is_file(), "MP4 must be preserved on provider rejection");
        let rec = ledger.get("facebook", "acc_fb_1", "clip-reject-1").unwrap();
        assert_eq!(rec.state, PublicationState::Rendered);
        assert_eq!(rec.provider_status.as_deref(), Some("rejected"));

        server.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
