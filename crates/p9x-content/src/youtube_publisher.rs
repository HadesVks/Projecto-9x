//! Native Rust YouTube Data API v3 Resumable OAuth2 Publisher.
//!
//! Replaces the `youtube_publisher.py` subprocess hop for Kids Shorts and Growth Studio clips:
//! - Streams MP4 bytes in bounded chunks (`Content-Range`) without loading whole files into RAM.
//! - Integrates directly with `PublicationLedger` (`rendered -> sent -> processing -> confirmed | uncertain`).
//! - Probes and resumes interrupted uploads (`308 Resume Incomplete` + `Range: bytes=0-<last>`)
//!   using the persisted `upload_uri`, preventing duplicate YouTube uploads.
//! - Handles OAuth2 token refresh (`invalid_grant` -> `oauth_expired`), quota circuit breaker
//!   (`403 quotaExceeded` / `uploadLimitExceeded` / `429`), explicit status verification
//!   (`videos.list?part=status`), and optional top comment (`commentThreads.insert`) without ever
//!   reverting a confirmed `video_id`.
//! - Records `WorkerStage::Upload` / `WorkerRuntime::Rust` metrics with `external_wait_ms`.

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use p9x_core::{
    FailureReason, IsolationMode, P9xError, P9xResult, PublicationLedger, PublicationState,
    StageMetricRecord, StageOutcome, WorkerRuntime, WorkerStage, atomic_write_json,
    global_resource_budget,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

const DEFAULT_YT_API_BASE: &str = "https://www.googleapis.com";
const DEFAULT_YT_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// 8 MiB chunk size (exact multiple of Google's 256 KiB resumable upload granularity).
const DEFAULT_CHUNK_SIZE_BYTES: usize = 8 * 1024 * 1024;
const QUOTA_COOLDOWN_HOURS: i64 = 6;

#[derive(Debug, Clone)]
pub struct YouTubePublisherConfig {
    pub api_base: String,
    pub oauth_token_url: String,
    pub chunk_size_bytes: usize,
    pub status_poll_attempts: usize,
    pub status_poll_interval: Duration,
    pub request_timeout: Duration,
    pub retry_backoff_base: Duration,
}

impl Default for YouTubePublisherConfig {
    fn default() -> Self {
        let api_base = std::env::var("YT_API_BASE")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_YT_API_BASE.to_string());
        let oauth_token_url = std::env::var("YT_OAUTH_TOKEN_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_YT_OAUTH_TOKEN_URL.to_string());
        let status_poll_attempts = std::env::var("YT_STATUS_POLL_ATTEMPTS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(3)
            .max(1);
        let status_poll_interval_ms = std::env::var("YT_STATUS_POLL_INTERVAL_SEC")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .map(|sec| (sec.max(0.01) * 1000.0) as u64)
            .unwrap_or(1000);
        Self {
            api_base,
            oauth_token_url,
            chunk_size_bytes: DEFAULT_CHUNK_SIZE_BYTES,
            status_poll_attempts,
            status_poll_interval: Duration::from_millis(status_poll_interval_ms),
            request_timeout: Duration::from_secs(180),
            retry_backoff_base: Duration::from_secs(2),
        }
    }
}

#[derive(Debug, Clone)]
pub struct YouTubePublishRequest<'a> {
    pub video_path: &'a Path,
    pub account_id: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub tags: &'a [String],
    pub privacy: &'a str,
    pub idempotency_key: &'a str,
    pub pinned_comment: Option<&'a str>,
    pub meta_file: Option<&'a Path>,
    pub oauth_file: &'a Path,
    pub ledger_path: PathBuf,
}

#[derive(Debug)]
enum TokenRefreshOutcome {
    AccessToken(String),
    OAuthExpired(String),
    Unconfigured,
    TransientError(String),
}

#[derive(Debug)]
enum ProbeOutcome {
    Completed { video_id: String },
    Resume { next_offset: u64 },
    Expired,
    OAuthExpired(String),
    QuotaExceeded(String),
    Uncertain(String),
}

#[derive(Debug)]
enum VerifyOutcome {
    Confirmed(String),
    Processing(String),
    Rejected(String),
    Uncertain(String),
}

struct NormalizedMeta {
    title: String,
    description: String,
    tags: Vec<String>,
    pinned_comment: String,
    privacy: String,
}

fn read_oauth_map(oauth_file: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(oauth_file)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn write_oauth_map(
    oauth_file: &Path,
    map: &serde_json::Map<String, serde_json::Value>,
) -> P9xResult<()> {
    if let Some(parent) = oauth_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    atomic_write_json(oauth_file, map, Some(0o600))
}

fn normalize_metadata(req: &YouTubePublishRequest<'_>) -> NormalizedMeta {
    let sidecar: serde_json::Value = req
        .meta_file
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(serde_json::Value::Null);

    let raw_title = if !req.title.trim().is_empty() {
        req.title.to_string()
    } else {
        sidecar["title"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Reto Viral Gamer #Shorts")
            .to_string()
    };
    let mut title = raw_title.replace('\n', " ").trim().to_string();
    if !title.to_ascii_lowercase().contains("#shorts") {
        let prefix: String = title.chars().take(91).collect();
        title = format!("{} #Shorts", prefix.trim());
    }
    let title: String = title.chars().take(100).collect();

    let raw_desc = if !req.description.trim().is_empty() {
        req.description.to_string()
    } else {
        sidecar["description"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("¡Comenta tu respuesta! #Shorts #Gaming")
            .to_string()
    };
    let description: String = raw_desc.trim().chars().take(4800).collect();

    let raw_tags: Vec<String> = if !req.tags.is_empty() {
        req.tags.to_vec()
    } else if let Some(arr) = sidecar["tags"].as_array() {
        arr.iter()
            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
            .collect()
    } else {
        vec!["Shorts".into(), "Gaming".into(), "Retos".into()]
    };
    let mut tags: Vec<String> = Vec::new();
    for t in raw_tags {
        let clean = t.trim().trim_start_matches('#');
        if !clean.is_empty()
            && !clean.eq_ignore_ascii_case("kids")
            && !tags.iter().any(|existing| existing == clean)
        {
            tags.push(clean.chars().take(30).collect());
            if tags.len() >= 12 {
                break;
            }
        }
    }
    if tags.is_empty() {
        tags = vec!["Shorts".into(), "Gaming".into()];
    }

    let raw_comment = req
        .pinned_comment
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            sidecar["pinned_comment"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");
    let pinned_comment: String = raw_comment.trim().chars().take(500).collect();

    let privacy = match req.privacy.trim() {
        "unlisted" => "unlisted",
        "private" => "private",
        _ => "public",
    }
    .to_string();

    NormalizedMeta {
        title,
        description,
        tags,
        pinned_comment,
        privacy,
    }
}

fn check_quota_circuit_breaker(oauth_file: &Path, account_id: &str) -> Option<String> {
    let raw = read_oauth_map(oauth_file);
    let until = raw
        .get(account_id)
        .and_then(|v| v.get("quota_blocked_until"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let parsed = DateTime::parse_from_rfc3339(until).ok()?;
    if Utc::now() < parsed.with_timezone(&Utc) {
        Some(until.to_string())
    } else {
        None
    }
}

fn trip_quota_circuit_breaker(oauth_file: &Path, account_id: &str, reason: &str) {
    let mut raw = read_oauth_map(oauth_file);
    let until = (Utc::now() + ChronoDuration::hours(QUOTA_COOLDOWN_HOURS))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    let entry = raw
        .entry(account_id.to_string())
        .or_insert_with(|| serde_json::json!({}));
    if let Some(obj) = entry.as_object_mut() {
        obj.insert("quota_blocked_until".into(), serde_json::json!(until));
        obj.insert(
            "last_quota_error".into(),
            serde_json::json!(reason.chars().take(240).collect::<String>()),
        );
    }
    let _ = write_oauth_map(oauth_file, &raw);
}

fn is_quota_error(status: u16, body: &str) -> bool {
    status == 429
        || (status == 403
            && (body.contains("quotaExceeded")
                || body.contains("uploadLimitExceeded")
                || body.contains("rateLimitExceeded")))
}

fn parse_range_next_offset(range_header: Option<&str>) -> u64 {
    let Some(rng) = range_header else {
        return 0;
    };
    let trimmed = rng.trim();
    if let Some(rest) = trimmed.strip_prefix("bytes=")
        && let Some((_, end_str)) = rest.split_once('-')
        && let Ok(last_byte) = end_str.trim().parse::<u64>()
    {
        return last_byte.saturating_add(1);
    }
    0
}

async fn refresh_access_token(
    http: &reqwest::Client,
    cfg: &YouTubePublisherConfig,
    oauth_file: &Path,
    account_id: &str,
    external_wait_ms: &mut u64,
) -> TokenRefreshOutcome {
    let mut raw = read_oauth_map(oauth_file);
    let acc = raw
        .get(account_id)
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let env_prefix = format!("YT_{}_", account_id.to_ascii_uppercase());
    let pick = |field: &str, env_suffix: &str| -> String {
        acc.get(field)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                std::env::var(format!("{env_prefix}{env_suffix}"))
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_default()
    };

    let client_id = pick("client_id", "CLIENT_ID");
    let client_secret = pick("client_secret", "CLIENT_SECRET");
    let refresh_token = pick("refresh_token", "REFRESH_TOKEN");

    if refresh_token.is_empty() || client_id.is_empty() {
        if acc.get("oauth_expired").and_then(|v| v.as_bool()) == Some(true) {
            return TokenRefreshOutcome::OAuthExpired(
                "Token OAuth expirado. Reconecta el canal OAuth2.".into(),
            );
        }
        return TokenRefreshOutcome::Unconfigured;
    }

    let form = [
        ("client_id", client_id.as_str()),
        ("client_secret", client_secret.as_str()),
        ("refresh_token", refresh_token.as_str()),
        ("grant_type", "refresh_token"),
    ];

    let mut last_status: Option<u16> = None;
    let mut last_body = String::new();
    let mut last_err = String::new();

    for attempt in 0..3usize {
        let t0 = Instant::now();
        let res = http
            .post(&cfg.oauth_token_url)
            .form(&form)
            .timeout(Duration::from_secs(15))
            .send()
            .await;
        *external_wait_ms = external_wait_ms.saturating_add(t0.elapsed().as_millis() as u64);

        match res {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                last_status = Some(status);
                last_body = body;
                if status == 200 || status == 400 || status == 401 {
                    break;
                }
            }
            Err(err) => {
                last_err = err.to_string();
                if attempt == 2 {
                    return TokenRefreshOutcome::TransientError(format!(
                        "Error de red refrescando OAuth: {last_err}"
                    ));
                }
            }
        }
        let backoff = cfg
            .retry_backoff_base
            .saturating_mul((attempt as u32) + 1)
            .min(Duration::from_secs(4));
        tokio::time::sleep(backoff).await;
    }

    match last_status {
        Some(200) => {
            let token = serde_json::from_str::<serde_json::Value>(&last_body)
                .ok()
                .and_then(|v| v["access_token"].as_str().map(ToOwned::to_owned))
                .unwrap_or_default();
            if token.is_empty() {
                return TokenRefreshOutcome::TransientError(
                    "OAuth2 devolvió HTTP 200 sin access_token.".into(),
                );
            }
            let mut updated = acc;
            updated.insert("client_id".into(), serde_json::json!(client_id));
            updated.insert("client_secret".into(), serde_json::json!(client_secret));
            updated.insert("refresh_token".into(), serde_json::json!(refresh_token));
            updated.insert("access_token".into(), serde_json::json!(token));
            updated.insert(
                "token_refreshed_at".into(),
                serde_json::json!(Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()),
            );
            updated.insert("oauth_expired".into(), serde_json::json!(false));
            updated.insert("last_oauth_error".into(), serde_json::json!(""));
            raw.insert(account_id.to_string(), serde_json::Value::Object(updated));
            let _ = write_oauth_map(oauth_file, &raw);
            TokenRefreshOutcome::AccessToken(token)
        }
        Some(400 | 401) => {
            let is_invalid_grant = serde_json::from_str::<serde_json::Value>(&last_body)
                .ok()
                .and_then(|v| v["error"].as_str().map(|s| s == "invalid_grant"))
                .unwrap_or(false)
                || last_status == Some(401);
            if is_invalid_grant {
                let mut updated = acc;
                updated.insert("oauth_expired".into(), serde_json::json!(true));
                updated.insert(
                    "last_oauth_error".into(),
                    serde_json::json!(
                        "Token OAuth expirado (Google Testing 7d). Reconecta el canal."
                    ),
                );
                raw.insert(account_id.to_string(), serde_json::Value::Object(updated));
                let _ = write_oauth_map(oauth_file, &raw);
            }
            TokenRefreshOutcome::OAuthExpired(format!(
                "Token OAuth expirado o rechazado (HTTP {}). Reconecta el canal OAuth2.",
                last_status.unwrap_or(401)
            ))
        }
        Some(code) => TokenRefreshOutcome::TransientError(format!(
            "Error HTTP {code} refrescando OAuth: {}",
            last_body.chars().take(200).collect::<String>()
        )),
        None => TokenRefreshOutcome::TransientError(format!(
            "Error de red refrescando OAuth: {last_err}"
        )),
    }
}

async fn probe_resumable_upload(
    http: &reqwest::Client,
    session_url: &str,
    token: &str,
    file_size: u64,
    external_wait_ms: &mut u64,
) -> ProbeOutcome {
    let t0 = Instant::now();
    let res = http
        .put(session_url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Length", "0")
        .header("Content-Range", format!("bytes */{file_size}"))
        .timeout(Duration::from_secs(20))
        .send()
        .await;
    *external_wait_ms = external_wait_ms.saturating_add(t0.elapsed().as_millis() as u64);

    let resp = match res {
        Ok(r) => r,
        Err(err) => {
            return ProbeOutcome::Uncertain(format!(
                "Error de red consultando sesión resumible: {err}"
            ));
        }
    };

    let status = resp.status().as_u16();
    let range_hdr = resp
        .headers()
        .get("range")
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let body = resp.text().await.unwrap_or_default();

    if status == 200 || status == 201 {
        let vid = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v["id"].as_str().map(|s| s.trim().to_string()))
            .unwrap_or_default();
        if !vid.is_empty() {
            return ProbeOutcome::Completed { video_id: vid };
        }
        return ProbeOutcome::Uncertain("Sesión resumible devolvió 200 sin video_id".into());
    }
    if status == 308 {
        let next_offset = parse_range_next_offset(range_hdr.as_deref()).min(file_size);
        return ProbeOutcome::Resume { next_offset };
    }
    if status == 404 || status == 410 {
        return ProbeOutcome::Expired;
    }
    if status == 401 {
        return ProbeOutcome::OAuthExpired(format!(
            "HTTP 401 consultando sesión resumible: {}",
            body.chars().take(200).collect::<String>()
        ));
    }
    if is_quota_error(status, &body) {
        return ProbeOutcome::QuotaExceeded(format!(
            "HTTP {status} cuota/límite YouTube: {}",
            body.chars().take(200).collect::<String>()
        ));
    }
    ProbeOutcome::Uncertain(format!(
        "HTTP {status} consultando sesión resumible: {}",
        body.chars().take(200).collect::<String>()
    ))
}

async fn verify_youtube_video_status(
    http: &reqwest::Client,
    cfg: &YouTubePublisherConfig,
    token: &str,
    video_id: &str,
    external_wait_ms: &mut u64,
) -> VerifyOutcome {
    let url = format!("{}/youtube/v3/videos", cfg.api_base.trim_end_matches('/'));
    let attempts = cfg.status_poll_attempts.max(1);
    for attempt in 0..attempts {
        let t0 = Instant::now();
        let res = http
            .get(&url)
            .header("Authorization", format!("Bearer {token}"))
            .query(&[("part", "status"), ("id", video_id)])
            .timeout(Duration::from_secs(20))
            .send()
            .await;
        *external_wait_ms = external_wait_ms.saturating_add(t0.elapsed().as_millis() as u64);

        let resp = match res {
            Ok(r) => r,
            Err(err) => {
                return VerifyOutcome::Uncertain(format!(
                    "Error de red consultando videos.list: {err}"
                ));
            }
        };
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        if status != 200 {
            if status >= 500 {
                return VerifyOutcome::Uncertain(format!(
                    "HTTP {status} consultando videos.list"
                ));
            }
            return VerifyOutcome::Rejected(format!(
                "HTTP {status} verificando video {video_id}: {}",
                body.chars().take(200).collect::<String>()
            ));
        }

        let parsed = serde_json::from_str::<serde_json::Value>(&body).unwrap_or_default();
        let items = parsed["items"].as_array();
        let Some(first) = items.and_then(|arr| arr.first()) else {
            if attempt + 1 < attempts {
                tokio::time::sleep(cfg.status_poll_interval).await;
                continue;
            }
            return VerifyOutcome::Processing("Video aún no indexado en videos.list".into());
        };
        let st = &first["status"];
        let upload_status = st["uploadStatus"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase();
        let proc_status = st["processingStatus"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(upload_status.as_str(), "rejected" | "failed" | "deleted") {
            let reason = st["rejectionReason"]
                .as_str()
                .or_else(|| st["failureReason"].as_str())
                .unwrap_or(&upload_status);
            return VerifyOutcome::Rejected(reason.to_string());
        }
        if upload_status == "processed"
            || (upload_status == "uploaded" && proc_status != "processing")
        {
            return VerifyOutcome::Confirmed(if upload_status.is_empty() {
                "processed".into()
            } else {
                upload_status
            });
        }
        if attempt + 1 < attempts {
            tokio::time::sleep(cfg.status_poll_interval).await;
        }
    }
    VerifyOutcome::Processing("uploading/processing".into())
}

async fn post_top_comment(
    http: &reqwest::Client,
    cfg: &YouTubePublisherConfig,
    token: &str,
    video_id: &str,
    comment_text: &str,
    external_wait_ms: &mut u64,
) -> Result<(), String> {
    let url = format!(
        "{}/youtube/v3/commentThreads?part=snippet",
        cfg.api_base.trim_end_matches('/')
    );
    let payload = serde_json::json!({
        "snippet": {
            "videoId": video_id,
            "topLevelComment": {
                "snippet": {
                    "textOriginal": comment_text
                }
            }
        }
    });
    let t0 = Instant::now();
    let res = http
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json; charset=UTF-8")
        .json(&payload)
        .timeout(Duration::from_secs(15))
        .send()
        .await;
    *external_wait_ms = external_wait_ms.saturating_add(t0.elapsed().as_millis() as u64);

    match res {
        Ok(resp) => {
            let status = resp.status().as_u16();
            if status == 200 || status == 201 {
                Ok(())
            } else {
                let txt = resp.text().await.unwrap_or_default();
                Err(format!(
                    "HTTP {status}: {}",
                    txt.chars().take(180).collect::<String>()
                ))
            }
        }
        Err(err) => Err(format!("Error de red publicando comentario: {err}")),
    }
}

fn record_upload_metric(
    account_id: &str,
    started: Instant,
    external_wait_ms: u64,
    outcome: StageOutcome,
    failure_reason: FailureReason,
    reason: Option<String>,
) {
    global_resource_budget().record_metric(StageMetricRecord {
        timestamp: Utc::now().to_rfc3339(),
        stage: WorkerStage::Upload,
        runtime: WorkerRuntime::Rust,
        job_name: format!("kids_shorts.upload.{account_id}"),
        duration_ms: started.elapsed().as_millis() as u64,
        queue_wait_ms: 0,
        time_to_first_output_ms: None,
        external_wait_ms,
        cpu_user_ms: None,
        cpu_sys_ms: None,
        peak_rss_kb: None,
        peak_pss_kb: None,
        temp_bytes: None,
        media_duration_ms: None,
        rtf: None,
        exit_code: None,
        outcome,
        failure_reason,
        isolation_mode: IsolationMode::InProcess,
        reason,
    });
}

/// Executes a native Rust resumable OAuth2 upload to YouTube Data API v3,
/// backed by `PublicationLedger` for durability, resumption (`308`), and idempotency.
pub async fn publish_video_resumable(
    http: &reqwest::Client,
    cfg: &YouTubePublisherConfig,
    req: YouTubePublishRequest<'_>,
) -> P9xResult<serde_json::Value> {
    let started = Instant::now();
    let mut external_wait_ms = 0u64;
    let cid = req.account_id.trim().to_ascii_lowercase();
    let meta = normalize_metadata(&req);

    // 1. Ensure durable rendered record and verify MP4 exists on disk.
    let ledger = PublicationLedger::new(req.ledger_path.clone());
    let rec = ledger.ensure_rendered(
        "youtube",
        &cid,
        req.idempotency_key,
        req.video_path,
        None,
        None,
    )?;
    let file_size = rec.media_size;

    // 2. Idempotent fast-path: already confirmed with a real remote video_id -> 0 HTTP calls.
    if rec.state == PublicationState::Confirmed
        && let Some(ref vid) = rec.remote_id
        && !vid.trim().is_empty()
    {
        record_upload_metric(
            &cid,
            started,
            0,
            StageOutcome::Ok,
            FailureReason::Completed,
            Some("idempotent_hit".into()),
        );
        return Ok(serde_json::json!({
            "status": "success",
            "state": "confirmed",
            "video_id": vid,
            "channel": cid,
            "title": meta.title,
            "idempotent": true,
            "engine": "oauth2",
            "thumbnail_uploaded": false,
        }));
    }

    // 3. Quota circuit breaker check before touching OAuth/upload APIs.
    if let Some(blocked_until) = check_quota_circuit_breaker(req.oauth_file, &cid) {
        let err = format!("Circuit breaker de cuota activo hasta {blocked_until}");
        record_upload_metric(
            &cid,
            started,
            0,
            StageOutcome::Failed,
            FailureReason::ExternalError,
            Some("quota_circuit_breaker".into()),
        );
        return Ok(serde_json::json!({
            "status": "quota_exceeded",
            "state": rec.state.as_str(),
            "video_id": "",
            "channel": cid,
            "error": err,
        }));
    }

    // 4. Refresh OAuth2 access token.
    let token = match refresh_access_token(http, cfg, req.oauth_file, &cid, &mut external_wait_ms)
        .await
    {
        TokenRefreshOutcome::AccessToken(t) => t,
        TokenRefreshOutcome::OAuthExpired(err) => {
            let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &err);
            record_upload_metric(
                &cid,
                started,
                external_wait_ms,
                StageOutcome::Failed,
                FailureReason::ExternalError,
                Some("oauth_expired".into()),
            );
            return Ok(serde_json::json!({
                "status": "oauth_expired",
                "state": "rendered",
                "video_id": "",
                "channel": cid,
                "title": meta.title,
                "error": err,
                "pinned_comment": meta.pinned_comment,
            }));
        }
        TokenRefreshOutcome::Unconfigured => {
            let fname = req
                .video_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("video.mp4");
            record_upload_metric(
                &cid,
                started,
                external_wait_ms,
                StageOutcome::Ok,
                FailureReason::Completed,
                Some("simulated_no_oauth".into()),
            );
            return Ok(serde_json::json!({
                "status": "simulated",
                "state": "rendered",
                "video_id": format!("simulated_{cid}_{fname}"),
                "channel": cid,
                "title": meta.title,
                "pinned_comment": meta.pinned_comment,
            }));
        }
        TokenRefreshOutcome::TransientError(err) => {
            let _ = ledger.mark_uncertain(
                "youtube",
                &cid,
                req.idempotency_key,
                &err,
                rec.upload_uri.clone(),
                rec.upload_session_id.clone(),
            );
            record_upload_metric(
                &cid,
                started,
                external_wait_ms,
                StageOutcome::Failed,
                FailureReason::ExternalError,
                Some("oauth_network_error".into()),
            );
            return Ok(serde_json::json!({
                "status": "uncertain",
                "state": "uncertain",
                "channel": cid,
                "upload_uri": rec.upload_uri,
                "error": err,
            }));
        }
    };

    // 5. Probe existing resumable session if `upload_uri` is present without `remote_id`.
    let mut video_id = rec.remote_id.clone().unwrap_or_default().trim().to_string();
    let mut session_url = rec.upload_uri.clone().unwrap_or_default().trim().to_string();
    let mut start_offset: u64 = 0;

    if video_id.is_empty()
        && !session_url.is_empty()
        && matches!(rec.state, PublicationState::Sent | PublicationState::Uncertain)
    {
        match probe_resumable_upload(http, &session_url, &token, file_size, &mut external_wait_ms)
            .await
        {
            ProbeOutcome::Completed { video_id: vid } => {
                video_id = vid;
                ledger.mark_processing(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    Some(video_id.clone()),
                    Some("uploaded".into()),
                )?;
            }
            ProbeOutcome::Resume { next_offset } => {
                start_offset = next_offset.min(file_size);
                ledger.mark_sent(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    Some(session_url.clone()),
                    None,
                    start_offset,
                    false,
                )?;
            }
            ProbeOutcome::Expired => {
                session_url.clear();
                start_offset = 0;
                let _ = ledger.mark_rejected(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    "Sesión resumible expirada; reiniciando subida",
                );
            }
            ProbeOutcome::OAuthExpired(err) => {
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &err);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some("probe_oauth_401".into()),
                );
                return Ok(serde_json::json!({
                    "status": "oauth_expired",
                    "state": "rendered",
                    "channel": cid,
                    "error": err,
                }));
            }
            ProbeOutcome::QuotaExceeded(err) => {
                trip_quota_circuit_breaker(req.oauth_file, &cid, &err);
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &err);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some("probe_quota_exceeded".into()),
                );
                return Ok(serde_json::json!({
                    "status": "quota_exceeded",
                    "state": "rendered",
                    "channel": cid,
                    "error": err,
                }));
            }
            ProbeOutcome::Uncertain(err) => {
                let _ = ledger.mark_uncertain(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    &err,
                    Some(session_url.clone()),
                    None,
                );
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some("probe_uncertain".into()),
                );
                return Ok(serde_json::json!({
                    "status": "uncertain",
                    "state": "uncertain",
                    "channel": cid,
                    "upload_uri": session_url,
                    "error": err,
                }));
            }
        }
    }

    // 6. Initialize new resumable upload session if needed.
    if video_id.is_empty() && session_url.is_empty() {
        let init_url = format!(
            "{}/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status",
            cfg.api_base.trim_end_matches('/')
        );
        let init_body = serde_json::json!({
            "snippet": {
                "title": meta.title,
                "description": meta.description,
                "tags": meta.tags,
                "categoryId": "20",
                "defaultLanguage": "es",
            },
            "status": {
                "privacyStatus": meta.privacy,
                "selfDeclaredMadeForKids": false,
            },
        });

        let mut init_status: Option<u16> = None;
        let mut init_location = String::new();
        let mut init_err_body = String::new();
        let mut init_net_err = String::new();

        for attempt in 0..3usize {
            let t0 = Instant::now();
            let res = http
                .post(&init_url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json; charset=UTF-8")
                .header("X-Upload-Content-Type", "video/mp4")
                .header("X-Upload-Content-Length", file_size.to_string())
                .json(&init_body)
                .timeout(Duration::from_secs(25))
                .send()
                .await;
            external_wait_ms =
                external_wait_ms.saturating_add(t0.elapsed().as_millis() as u64);

            match res {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    init_status = Some(status);
                    if let Some(loc) = resp
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                    {
                        init_location = loc.trim().to_string();
                    }
                    init_err_body = resp.text().await.unwrap_or_default();
                    if status == 200 || status < 500 {
                        break;
                    }
                }
                Err(err) => {
                    init_net_err = err.to_string();
                    if attempt == 2 {
                        break;
                    }
                }
            }
            let backoff = cfg
                .retry_backoff_base
                .saturating_mul((attempt as u32) + 1)
                .min(Duration::from_secs(4));
            tokio::time::sleep(backoff).await;
        }

        match init_status {
            Some(200) if !init_location.is_empty() => {
                session_url = init_location;
                start_offset = 0;
                ledger.mark_sent(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    Some(session_url.clone()),
                    None,
                    0,
                    false,
                )?;
            }
            Some(200) => {
                let err = "YouTube no devolvió header Location para subida resumible.".to_string();
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &err);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some("missing_location".into()),
                );
                return Ok(serde_json::json!({
                    "status": "error",
                    "state": "rendered",
                    "channel": cid,
                    "error": err,
                }));
            }
            Some(401) => {
                let err = format!(
                    "HTTP 401 no autorizado iniciando subida: {}",
                    init_err_body.chars().take(240).collect::<String>()
                );
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &err);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some("init_http_401".into()),
                );
                return Ok(serde_json::json!({
                    "status": "oauth_expired",
                    "state": "rendered",
                    "channel": cid,
                    "error": err,
                }));
            }
            Some(code) if is_quota_error(code, &init_err_body) => {
                let err = format!(
                    "HTTP {code} quota/limit: {}",
                    init_err_body.chars().take(220).collect::<String>()
                );
                trip_quota_circuit_breaker(req.oauth_file, &cid, &err);
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &err);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some(format!("init_quota_{code}")),
                );
                return Ok(serde_json::json!({
                    "status": "quota_exceeded",
                    "state": "rendered",
                    "channel": cid,
                    "error": err,
                }));
            }
            Some(code) => {
                let err = format!(
                    "HTTP {code}: {}",
                    init_err_body.chars().take(300).collect::<String>()
                );
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &err);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some(format!("init_http_{code}")),
                );
                return Ok(serde_json::json!({
                    "status": "error",
                    "state": "rendered",
                    "channel": cid,
                    "error": err,
                }));
            }
            None => {
                let err = format!("Error de red iniciando subida YouTube: {init_net_err}");
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some("init_network_error".into()),
                );
                return Ok(serde_json::json!({
                    "status": "error",
                    "state": "rendered",
                    "channel": cid,
                    "error": err,
                }));
            }
        }
    }

    // 7. Stream MP4 in bounded chunks (`Content-Range`) without loading entire file into RAM.
    if video_id.is_empty() {
        let mut file = tokio::fs::File::open(req.video_path).await.map_err(|e| {
            P9xError::NotFound(format!(
                "No se pudo abrir MP4 para subir ({}): {e}",
                req.video_path.display()
            ))
        })?;
        let chunk_cap = cfg.chunk_size_bytes.max(1);
        let mut offset = start_offset;

        while offset < file_size {
            file.seek(std::io::SeekFrom::Start(offset)).await?;
            let remaining = (file_size - offset) as usize;
            let to_read = remaining.min(chunk_cap);
            let mut buf = vec![0u8; to_read];
            let mut filled = 0usize;
            while filled < to_read {
                let n = file.read(&mut buf[filled..]).await?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled == 0 {
                break;
            }
            buf.truncate(filled);

            let end_byte = offset + (filled as u64) - 1;
            let content_range = format!("bytes {offset}-{end_byte}/{file_size}");

            let t0 = Instant::now();
            let put_res = http
                .put(&session_url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "video/mp4")
                .header("Content-Length", filled.to_string())
                .header("Content-Range", &content_range)
                .body(buf)
                .timeout(cfg.request_timeout)
                .send()
                .await;
            external_wait_ms = external_wait_ms.saturating_add(t0.elapsed().as_millis() as u64);

            let resp = match put_res {
                Ok(r) => r,
                Err(err) => {
                    let is_timeout = err.is_timeout();
                    let reason = format!("Timeout/red en PUT resumible: {err}");
                    let _ = ledger.mark_uncertain(
                        "youtube",
                        &cid,
                        req.idempotency_key,
                        &reason,
                        Some(session_url.clone()),
                        None,
                    );
                    record_upload_metric(
                        &cid,
                        started,
                        external_wait_ms,
                        if is_timeout {
                            StageOutcome::Timeout
                        } else {
                            StageOutcome::Failed
                        },
                        if is_timeout {
                            FailureReason::Timeout
                        } else {
                            FailureReason::ExternalError
                        },
                        Some("put_network_error".into()),
                    );
                    return Ok(serde_json::json!({
                        "status": "uncertain",
                        "state": "uncertain",
                        "channel": cid,
                        "upload_uri": session_url,
                        "bytes_sent": offset,
                        "error": reason,
                    }));
                }
            };

            let status = resp.status().as_u16();
            let range_hdr = resp
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned);
            let body = resp.text().await.unwrap_or_default();

            if status == 200 || status == 201 {
                let vid = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v["id"].as_str().map(|s| s.trim().to_string()))
                    .unwrap_or_default();
                if vid.is_empty() {
                    let reason = "PUT 200 sin video_id en respuesta".to_string();
                    let _ = ledger.mark_uncertain(
                        "youtube",
                        &cid,
                        req.idempotency_key,
                        &reason,
                        Some(session_url.clone()),
                        None,
                    );
                    record_upload_metric(
                        &cid,
                        started,
                        external_wait_ms,
                        StageOutcome::Failed,
                        FailureReason::ExternalError,
                        Some("put_200_missing_id".into()),
                    );
                    return Ok(serde_json::json!({
                        "status": "uncertain",
                        "state": "uncertain",
                        "channel": cid,
                        "upload_uri": session_url,
                        "error": reason,
                    }));
                }
                video_id = vid;
                ledger.mark_processing(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    Some(video_id.clone()),
                    Some("uploaded".into()),
                )?;
                break;
            } else if status == 308 {
                let next = if range_hdr.is_some() {
                    parse_range_next_offset(range_hdr.as_deref())
                } else {
                    end_byte + 1
                };
                if next <= offset || next >= file_size {
                    // Server returned 308 without advancing or after final byte -> uncertain so next retry probes cleanly.
                    let reason = format!(
                        "Upload PUT HTTP 308 sin avance concluyente (offset={offset}, next={next})"
                    );
                    let _ = ledger.mark_uncertain(
                        "youtube",
                        &cid,
                        req.idempotency_key,
                        &reason,
                        Some(session_url.clone()),
                        None,
                    );
                    record_upload_metric(
                        &cid,
                        started,
                        external_wait_ms,
                        StageOutcome::Failed,
                        FailureReason::ExternalError,
                        Some("put_308_stalled".into()),
                    );
                    return Ok(serde_json::json!({
                        "status": "uncertain",
                        "state": "uncertain",
                        "channel": cid,
                        "upload_uri": session_url,
                        "bytes_sent": next.min(file_size),
                        "error": reason,
                    }));
                }
                offset = next;
                ledger.mark_sent(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    Some(session_url.clone()),
                    None,
                    offset,
                    false,
                )?;
            } else if status >= 500 {
                let reason = format!("Upload PUT HTTP {status}");
                let _ = ledger.mark_uncertain(
                    "youtube",
                    &cid,
                    req.idempotency_key,
                    &reason,
                    Some(session_url.clone()),
                    None,
                );
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some(format!("put_http_{status}")),
                );
                return Ok(serde_json::json!({
                    "status": "uncertain",
                    "state": "uncertain",
                    "channel": cid,
                    "upload_uri": session_url,
                    "bytes_sent": offset,
                    "error": reason,
                }));
            } else if status == 401 {
                let reason = format!(
                    "Upload PUT HTTP 401: {}",
                    body.chars().take(250).collect::<String>()
                );
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &reason);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some("put_http_401".into()),
                );
                return Ok(serde_json::json!({
                    "status": "oauth_expired",
                    "state": "rendered",
                    "channel": cid,
                    "error": reason,
                }));
            } else if is_quota_error(status, &body) {
                let reason = format!(
                    "Upload PUT HTTP {status} quota/limit: {}",
                    body.chars().take(220).collect::<String>()
                );
                trip_quota_circuit_breaker(req.oauth_file, &cid, &reason);
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &reason);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some(format!("put_quota_{status}")),
                );
                return Ok(serde_json::json!({
                    "status": "quota_exceeded",
                    "state": "rendered",
                    "channel": cid,
                    "error": reason,
                }));
            } else {
                let reason = format!(
                    "Upload PUT HTTP {status}: {}",
                    body.chars().take(250).collect::<String>()
                );
                let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &reason);
                record_upload_metric(
                    &cid,
                    started,
                    external_wait_ms,
                    StageOutcome::Failed,
                    FailureReason::ExternalError,
                    Some(format!("put_http_{status}")),
                );
                return Ok(serde_json::json!({
                    "status": "error",
                    "state": "rendered",
                    "channel": cid,
                    "error": reason,
                }));
            }
        }
    }

    // 8. Explicit provider verification via `videos.list(part=status)`.
    match verify_youtube_video_status(http, cfg, &token, &video_id, &mut external_wait_ms).await {
        VerifyOutcome::Confirmed(detail) => {
            ledger.mark_confirmed(
                "youtube",
                &cid,
                req.idempotency_key,
                video_id.clone(),
                Some(detail.clone()),
            )?;
            let mut comment_posted = false;
            let mut comment_warning: Option<String> = None;
            if !meta.pinned_comment.is_empty() {
                match post_top_comment(
                    http,
                    cfg,
                    &token,
                    &video_id,
                    &meta.pinned_comment,
                    &mut external_wait_ms,
                )
                .await
                {
                    Ok(()) => comment_posted = true,
                    Err(warn) => comment_warning = Some(warn),
                }
            }
            record_upload_metric(
                &cid,
                started,
                external_wait_ms,
                StageOutcome::Ok,
                FailureReason::Completed,
                None,
            );
            let mut out = serde_json::json!({
                "status": "success",
                "state": "confirmed",
                "video_id": video_id,
                "channel": cid,
                "title": meta.title,
                "provider_status": detail,
                "engine": "oauth2",
                "thumbnail_uploaded": false,
                "comment_posted": comment_posted,
            });
            if let Some(warn) = comment_warning {
                out["comment_warning"] = serde_json::json!(warn);
            }
            Ok(out)
        }
        VerifyOutcome::Processing(detail) => {
            ledger.mark_processing(
                "youtube",
                &cid,
                req.idempotency_key,
                Some(video_id.clone()),
                Some(detail.clone()),
            )?;
            record_upload_metric(
                &cid,
                started,
                external_wait_ms,
                StageOutcome::Ok,
                FailureReason::Completed,
                Some("processing".into()),
            );
            Ok(serde_json::json!({
                "status": "processing",
                "state": "processing",
                "video_id": video_id,
                "channel": cid,
                "title": meta.title,
                "provider_status": detail,
                "engine": "oauth2",
            }))
        }
        VerifyOutcome::Rejected(detail) => {
            let reason = format!("YouTube rechazó el video: {detail}");
            let _ = ledger.mark_rejected("youtube", &cid, req.idempotency_key, &reason);
            record_upload_metric(
                &cid,
                started,
                external_wait_ms,
                StageOutcome::Failed,
                FailureReason::ExternalError,
                Some("provider_rejected".into()),
            );
            Ok(serde_json::json!({
                "status": "error",
                "state": "rendered",
                "channel": cid,
                "error": reason,
            }))
        }
        VerifyOutcome::Uncertain(detail) => {
            let _ = ledger.mark_uncertain(
                "youtube",
                &cid,
                req.idempotency_key,
                &detail,
                if session_url.is_empty() {
                    None
                } else {
                    Some(session_url.clone())
                },
                None,
            );
            record_upload_metric(
                &cid,
                started,
                external_wait_ms,
                StageOutcome::Failed,
                FailureReason::ExternalError,
                Some("verify_uncertain".into()),
            );
            Ok(serde_json::json!({
                "status": "uncertain",
                "state": "uncertain",
                "video_id": video_id,
                "channel": cid,
                "upload_uri": session_url,
                "error": detail,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_http_request(sock: &mut tokio::net::TcpStream) -> (String, String, Vec<u8>) {
        let mut raw = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut header_end = None;
        let mut content_length = 0usize;

        while let Ok(n) = sock.read(&mut tmp).await {
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&tmp[..n]);
            if header_end.is_none()
                && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
            {
                header_end = Some(pos + 4);
                let hdr_str = String::from_utf8_lossy(&raw[..pos]);
                for line in hdr_str.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_length = v.trim().parse::<usize>().unwrap_or(0);
                    }
                }
            }
            if let Some(he) = header_end
                && raw.len() >= he + content_length
            {
                break;
            }
        }
        let he = header_end.unwrap_or(raw.len());
        let hdr_str = String::from_utf8_lossy(&raw[..he]).to_string();
        let first_line = hdr_str.lines().next().unwrap_or("").to_string();
        let body = if he < raw.len() {
            raw[he..raw.len().min(he + content_length)].to_vec()
        } else {
            Vec::new()
        };
        (first_line, hdr_str, body)
    }

    fn write_test_oauth(path: &Path) {
        std::fs::write(
            path,
            serde_json::json!({
                "hades": {
                    "channel_name": "Hades",
                    "client_id": "test-client-id",
                    "client_secret": "test-client-secret",
                    "refresh_token": "test-refresh-token",
                    "access_token": ""
                }
            })
            .to_string(),
        )
        .unwrap();
    }

    fn test_cfg(base_url: &str, chunk_size: usize) -> YouTubePublisherConfig {
        YouTubePublisherConfig {
            api_base: base_url.to_string(),
            oauth_token_url: format!("{base_url}/token"),
            chunk_size_bytes: chunk_size,
            status_poll_attempts: 2,
            status_poll_interval: Duration::from_millis(10),
            request_timeout: Duration::from_secs(5),
            retry_backoff_base: Duration::from_millis(10),
        }
    }

    #[tokio::test]
    async fn resumable_chunked_upload_with_comment_and_idempotent_retry() {
        let tmp = std::env::temp_dir().join(format!("p9x-yt-pub-ok-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4 = tmp.join("short.mp4");
        let payload = b"0123456789abcdef0123456789ABCDEF0123456789"; // 42 bytes -> 3 chunks of 16 bytes
        std::fs::write(&mp4, payload).unwrap();
        let oauth_file = tmp.join("youtube_accounts.json");
        write_test_oauth(&oauth_file);
        let ledger_path = tmp.join("publication_ledger.json");

        let init_calls = Arc::new(AtomicUsize::new(0));
        let put_calls = Arc::new(AtomicUsize::new(0));
        let status_calls = Arc::new(AtomicUsize::new(0));
        let comment_calls = Arc::new(AtomicUsize::new(0));
        let received = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());

        let ic = init_calls.clone();
        let pc = put_calls.clone();
        let sc = status_calls.clone();
        let cc = comment_calls.clone();
        let rx_buf = received.clone();
        let base_srv = base_url.clone();

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let ic = ic.clone();
                let pc = pc.clone();
                let sc = sc.clone();
                let cc = cc.clone();
                let rx_buf = rx_buf.clone();
                let base_srv = base_srv.clone();
                tokio::spawn(async move {
                    let (first, _hdrs, body) = read_http_request(&mut sock).await;
                    let resp = if first.starts_with("POST /token") {
                        let b = r#"{"access_token":"ya29.rust_tok"}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            b.len(),
                            b
                        )
                    } else if first.starts_with("POST /upload/youtube/v3/videos") {
                        ic.fetch_add(1, Ordering::SeqCst);
                        format!(
                            "HTTP/1.1 200 OK\r\nLocation: {base_srv}/upload-session/s1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                    } else if first.starts_with("PUT /upload-session/s1") {
                        pc.fetch_add(1, Ordering::SeqCst);
                        let mut g = rx_buf.lock().unwrap();
                        g.extend_from_slice(&body);
                        let len = g.len();
                        drop(g);
                        if len < 42 {
                            format!(
                                "HTTP/1.1 308 Resume Incomplete\r\nRange: bytes=0-{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                len - 1
                            )
                        } else {
                            let b = r#"{"id":"yt_rust_vid_1"}"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                b.len(),
                                b
                            )
                        }
                    } else if first.starts_with("GET /youtube/v3/videos") {
                        sc.fetch_add(1, Ordering::SeqCst);
                        let b = r#"{"items":[{"id":"yt_rust_vid_1","status":{"uploadStatus":"processed","processingStatus":"succeeded"}}]}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            b.len(),
                            b
                        )
                    } else if first.starts_with("POST /youtube/v3/commentThreads") {
                        cc.fetch_add(1, Ordering::SeqCst);
                        let b = r#"{"id":"cmt_1"}"#;
                        format!(
                            "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            b.len(),
                            b
                        )
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .into()
                    };
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let http = reqwest::Client::new();
        let cfg = test_cfg(&base_url, 16);
        let res = publish_video_resumable(
            &http,
            &cfg,
            YouTubePublishRequest {
                video_path: &mp4,
                account_id: "hades",
                title: "Reto Rust",
                description: "Desc",
                tags: &["Gaming".into(), "kids".into(), "#Shorts".into()],
                privacy: "public",
                idempotency_key: "yt-rust-ok-1",
                pinned_comment: Some("¿Quién gana?"),
                meta_file: None,
                oauth_file: &oauth_file,
                ledger_path: ledger_path.clone(),
            },
        )
        .await
        .expect("publish ok");

        assert_eq!(res["status"], "success", "{res}");
        assert_eq!(res["state"], "confirmed");
        assert_eq!(res["video_id"], "yt_rust_vid_1");
        assert_eq!(res["comment_posted"], true);
        assert_eq!(init_calls.load(Ordering::SeqCst), 1);
        assert_eq!(put_calls.load(Ordering::SeqCst), 3);
        assert_eq!(comment_calls.load(Ordering::SeqCst), 1);
        assert_eq!(received.lock().unwrap().as_slice(), payload);

        // Idempotent retry: 0 new HTTP calls
        let res2 = publish_video_resumable(
            &http,
            &cfg,
            YouTubePublishRequest {
                video_path: &mp4,
                account_id: "hades",
                title: "Reto Rust",
                description: "Desc",
                tags: &[],
                privacy: "public",
                idempotency_key: "yt-rust-ok-1",
                pinned_comment: Some("¿Quién gana?"),
                meta_file: None,
                oauth_file: &oauth_file,
                ledger_path: ledger_path.clone(),
            },
        )
        .await
        .expect("idempotent retry");
        assert_eq!(res2["status"], "success");
        assert_eq!(res2["idempotent"], true);
        assert_eq!(res2["video_id"], "yt_rust_vid_1");
        assert_eq!(init_calls.load(Ordering::SeqCst), 1);
        assert_eq!(put_calls.load(Ordering::SeqCst), 3);
        assert_eq!(status_calls.load(Ordering::SeqCst), 1);
        assert_eq!(comment_calls.load(Ordering::SeqCst), 1);

        // Verify resource_budget recorded stage=upload, runtime=rust
        let snap = global_resource_budget().snapshot();
        assert!(
            snap.recent
                .iter()
                .any(|m| m.stage == WorkerStage::Upload
                    && m.runtime == WorkerRuntime::Rust
                    && m.job_name == "kids_shorts.upload.hades")
        );

        srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn interrupted_mid_upload_marks_uncertain_then_resumes_from_308_offset_without_duplicate() {
        let tmp = std::env::temp_dir().join(format!("p9x-yt-pub-res-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4 = tmp.join("short.mp4");
        let payload = b"AAAAAAAAAAAAAAAA_BBBBBBBBBBBBBBBB"; // 33 bytes
        std::fs::write(&mp4, payload).unwrap();
        let oauth_file = tmp.join("youtube_accounts.json");
        write_test_oauth(&oauth_file);
        let ledger_path = tmp.join("publication_ledger.json");

        let init_calls = Arc::new(AtomicUsize::new(0));
        let probe_calls = Arc::new(AtomicUsize::new(0));
        let put_calls = Arc::new(AtomicUsize::new(0));
        let received = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());

        let ic = init_calls.clone();
        let prc = probe_calls.clone();
        let pc = put_calls.clone();
        let rx_buf = received.clone();
        let base_srv = base_url.clone();

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let ic = ic.clone();
                let prc = prc.clone();
                let pc = pc.clone();
                let rx_buf = rx_buf.clone();
                let base_srv = base_srv.clone();
                tokio::spawn(async move {
                    let (first, hdrs, body) = read_http_request(&mut sock).await;
                    if first.starts_with("POST /token") {
                        let b = r#"{"access_token":"ya29.tok2"}"#;
                        let r = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            b.len(),
                            b
                        );
                        let _ = sock.write_all(r.as_bytes()).await;
                    } else if first.starts_with("POST /upload/youtube/v3/videos") {
                        ic.fetch_add(1, Ordering::SeqCst);
                        let r = format!(
                            "HTTP/1.1 200 OK\r\nLocation: {base_srv}/upload-session/res1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = sock.write_all(r.as_bytes()).await;
                    } else if first.starts_with("PUT /upload-session/res1") {
                        if hdrs.to_ascii_lowercase().contains("content-range: bytes */") {
                            prc.fetch_add(1, Ordering::SeqCst);
                            let len = rx_buf.lock().unwrap().len();
                            let r = format!(
                                "HTTP/1.1 308 Resume Incomplete\r\nRange: bytes=0-{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                len - 1
                            );
                            let _ = sock.write_all(r.as_bytes()).await;
                        } else {
                            let n = pc.fetch_add(1, Ordering::SeqCst);
                            if n == 0 {
                                // First chunk accepted (bytes 0..15)
                                rx_buf.lock().unwrap().extend_from_slice(&body);
                                let r = "HTTP/1.1 308 Resume Incomplete\r\nRange: bytes=0-15\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                let _ = sock.write_all(r.as_bytes()).await;
                            } else if n == 1 {
                                // Drop connection mid-upload on second chunk
                                drop(sock);
                                return;
                            } else {
                                // Resumed chunk(s) from offset 16 onward
                                let len = {
                                    let mut g = rx_buf.lock().unwrap();
                                    g.extend_from_slice(&body);
                                    g.len()
                                };
                                if len < 33 {
                                    let r = format!(
                                        "HTTP/1.1 308 Resume Incomplete\r\nRange: bytes=0-{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                        len - 1
                                    );
                                    let _ = sock.write_all(r.as_bytes()).await;
                                } else {
                                    let b = r#"{"id":"yt_resumed_308"}"#;
                                    let r = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                        b.len(),
                                        b
                                    );
                                    let _ = sock.write_all(r.as_bytes()).await;
                                }
                            }
                        }
                    } else if first.starts_with("GET /youtube/v3/videos") {
                        let b = r#"{"items":[{"id":"yt_resumed_308","status":{"uploadStatus":"processed"}}]}"#;
                        let r = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            b.len(),
                            b
                        );
                        let _ = sock.write_all(r.as_bytes()).await;
                    }
                    let _ = sock.shutdown().await;
                });
            }
        });

        let http = reqwest::Client::new();
        let cfg = test_cfg(&base_url, 16);

        // Attempt 1: chunk 1 succeeds, chunk 2 drops -> uncertain with upload_uri & MP4 preserved
        let r1 = publish_video_resumable(
            &http,
            &cfg,
            YouTubePublishRequest {
                video_path: &mp4,
                account_id: "hades",
                title: "Resume Test",
                description: "",
                tags: &[],
                privacy: "public",
                idempotency_key: "yt-res-308",
                pinned_comment: None,
                meta_file: None,
                oauth_file: &oauth_file,
                ledger_path: ledger_path.clone(),
            },
        )
        .await
        .expect("attempt 1");
        assert_eq!(r1["status"], "uncertain", "{r1}");
        assert!(mp4.is_file());
        let ledger = PublicationLedger::new(&ledger_path);
        let rec = ledger.get("youtube", "hades", "yt-res-308").unwrap();
        assert_eq!(rec.state, PublicationState::Uncertain);
        assert!(rec.upload_uri.as_deref().unwrap().ends_with("/upload-session/res1"));

        // Attempt 2: probes 308 -> resumes from byte 16 without creating a 2nd session
        let r2 = publish_video_resumable(
            &http,
            &cfg,
            YouTubePublishRequest {
                video_path: &mp4,
                account_id: "hades",
                title: "Resume Test",
                description: "",
                tags: &[],
                privacy: "public",
                idempotency_key: "yt-res-308",
                pinned_comment: None,
                meta_file: None,
                oauth_file: &oauth_file,
                ledger_path: ledger_path.clone(),
            },
        )
        .await
        .expect("attempt 2");
        assert_eq!(r2["status"], "success", "{r2}");
        assert_eq!(r2["state"], "confirmed");
        assert_eq!(r2["video_id"], "yt_resumed_308");
        assert_eq!(init_calls.load(Ordering::SeqCst), 1, "must not duplicate upload session");
        assert_eq!(probe_calls.load(Ordering::SeqCst), 1, "must probe 308 offset");
        assert_eq!(received.lock().unwrap().as_slice(), payload);

        srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn comment_failure_after_confirm_keeps_video_confirmed_with_warning() {
        let tmp = std::env::temp_dir().join(format!("p9x-yt-pub-cmt-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4 = tmp.join("short.mp4");
        std::fs::write(&mp4, b"short-payload-bytes").unwrap();
        let oauth_file = tmp.join("youtube_accounts.json");
        write_test_oauth(&oauth_file);
        let ledger_path = tmp.join("publication_ledger.json");

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let base_srv = base_url.clone();

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let base_srv = base_srv.clone();
                tokio::spawn(async move {
                    let (first, _, _) = read_http_request(&mut sock).await;
                    let r = if first.starts_with("POST /token") {
                        let b = r#"{"access_token":"ya29.tok"}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else if first.starts_with("POST /upload/youtube/v3/videos") {
                        format!("HTTP/1.1 200 OK\r\nLocation: {base_srv}/up/1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    } else if first.starts_with("PUT /up/1") {
                        let b = r#"{"id":"yt_confirmed_cmt_fail"}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else if first.starts_with("GET /youtube/v3/videos") {
                        let b = r#"{"items":[{"id":"yt_confirmed_cmt_fail","status":{"uploadStatus":"processed"}}]}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else if first.starts_with("POST /youtube/v3/commentThreads") {
                        let b = r#"{"error":{"message":"commentsDisabled"}}"#;
                        format!("HTTP/1.1 403 Forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
                    };
                    let _ = sock.write_all(r.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let res = publish_video_resumable(
            &reqwest::Client::new(),
            &test_cfg(&base_url, 1024),
            YouTubePublishRequest {
                video_path: &mp4,
                account_id: "hades",
                title: "Comment Warn Test",
                description: "",
                tags: &[],
                privacy: "public",
                idempotency_key: "yt-cmt-warn-1",
                pinned_comment: Some("Comenta!"),
                meta_file: None,
                oauth_file: &oauth_file,
                ledger_path: ledger_path.clone(),
            },
        )
        .await
        .expect("confirmed despite comment failure");

        assert_eq!(res["status"], "success", "{res}");
        assert_eq!(res["state"], "confirmed");
        assert_eq!(res["video_id"], "yt_confirmed_cmt_fail");
        assert_eq!(res["comment_posted"], false);
        assert!(res["comment_warning"].as_str().unwrap_or("").contains("HTTP 403"));
        let rec = PublicationLedger::new(&ledger_path)
            .get("youtube", "hades", "yt-cmt-warn-1")
            .unwrap();
        assert_eq!(rec.state, PublicationState::Confirmed);
        assert_eq!(rec.remote_id.as_deref(), Some("yt_confirmed_cmt_fail"));

        srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn quota_403_429_and_oauth_401_reject_without_confirming_and_preserve_mp4() {
        let tmp = std::env::temp_dir().join(format!("p9x-yt-pub-err-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4 = tmp.join("short.mp4");
        std::fs::write(&mp4, b"payload-preserved").unwrap();
        let oauth_file = tmp.join("youtube_accounts.json");
        let ledger_path = tmp.join("publication_ledger.json");

        let mode = Arc::new(AtomicUsize::new(0)); // 0=403 quotaExceeded, 1=401 invalid_grant
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let m_srv = mode.clone();

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let m = m_srv.load(Ordering::SeqCst);
                tokio::spawn(async move {
                    let (first, _, _) = read_http_request(&mut sock).await;
                    let r = if first.starts_with("POST /token") {
                        if m == 1 {
                            let b = r#"{"error":"invalid_grant"}"#;
                            format!("HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                        } else {
                            let b = r#"{"access_token":"ya29.tok"}"#;
                            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                        }
                    } else if first.starts_with("POST /upload/youtube/v3/videos") {
                        let b = r#"{"error":{"errors":[{"reason":"quotaExceeded"}]}}"#;
                        format!("HTTP/1.1 403 Forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else {
                        "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
                    };
                    let _ = sock.write_all(r.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let http = reqwest::Client::new();
        let cfg = test_cfg(&base_url, 1024);

        // Case 1: 403 quotaExceeded -> trips circuit breaker, not confirmed, MP4 preserved
        write_test_oauth(&oauth_file);
        let r_quota = publish_video_resumable(
            &http,
            &cfg,
            YouTubePublishRequest {
                video_path: &mp4,
                account_id: "hades",
                title: "Quota Test",
                description: "",
                tags: &[],
                privacy: "public",
                idempotency_key: "yt-err-quota",
                pinned_comment: None,
                meta_file: None,
                oauth_file: &oauth_file,
                ledger_path: ledger_path.clone(),
            },
        )
        .await
        .expect("quota response");
        assert_eq!(r_quota["status"], "quota_exceeded", "{r_quota}");
        assert!(mp4.is_file());
        let rec_q = PublicationLedger::new(&ledger_path)
            .get("youtube", "hades", "yt-err-quota")
            .unwrap();
        assert_ne!(rec_q.state, PublicationState::Confirmed);
        let creds_after = read_oauth_map(&oauth_file);
        assert!(creds_after["hades"]["quota_blocked_until"].as_str().is_some());

        // Case 2: 401 invalid_grant -> marks oauth_expired, not confirmed, MP4 preserved
        write_test_oauth(&oauth_file);
        mode.store(1, Ordering::SeqCst);
        let r_auth = publish_video_resumable(
            &http,
            &cfg,
            YouTubePublishRequest {
                video_path: &mp4,
                account_id: "hades",
                title: "Auth Test",
                description: "",
                tags: &[],
                privacy: "public",
                idempotency_key: "yt-err-auth",
                pinned_comment: None,
                meta_file: None,
                oauth_file: &oauth_file,
                ledger_path: ledger_path.clone(),
            },
        )
        .await
        .expect("auth response");
        assert_eq!(r_auth["status"], "oauth_expired", "{r_auth}");
        assert!(mp4.is_file());
        let creds_auth = read_oauth_map(&oauth_file);
        assert_eq!(creds_auth["hades"]["oauth_expired"], true);

        srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
