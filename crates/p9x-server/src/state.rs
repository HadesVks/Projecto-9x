use crate::roblox_ingest::RobloxIngestHub;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use p9x_content::{
    CdramaEngine, ClipSearchProvider, FacebookReelsStudio, GrowthStudio, KidsShortsBridge,
    RemotionStudioBridge, TikTokUploadProvider, YouTubeZendriverHook,
};
use p9x_core::{
    Account, AccountStore, AppPaths, EventBus, LiveAnalyticsStore, LlmClient, P9xError, P9xResult,
    SafetyMonitor, TtsClient, VpnManager, VtuberStore,
};
use p9x_dance::{DanceConfig, DanceEvent, DanceStyle, DanceWorkerHandle, resolve_dance_style, spawn_dance_worker};
use p9x_interactive::{
    AlertEngine, LiveTtsCoHost, RobloxBridge, StreamContextProvider, WarmupBusyChecker,
    WarmupCommandOutput, WarmupEngine, WarmupRunner,
};
use p9x_stealth::{
    TikTokVisibility, WarmupConfig, WarmupIntensity, YouTubePrivacy,
    YouTubeUploadOptions, check_youtube_session, run_warmup,
    upload_video_to_youtube,
};
use p9x_stream::{
    ChannelMonitor, DailymotionScraper, DanceFeedControl, StreamConfig, StreamManager,
    StreamPlatformHooks, YouTubeAnalyticsConfig, YouTubeAnalyticsStore, YouTubeDiscoveryService,
};
use p9x_stream::engine::{BoxFuture, ResolvedStreamTarget};
use p9x_tiktok::TikTokManager;
use std::future::Future;
use std::net::TcpListener as StdTcpListener;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use tokio::sync::watch;

static NEXT_SEI_PORT: AtomicU16 = AtomicU16::new(19350);

pub const SEI_PORT_MIN: u16 = 19350;
pub const SEI_PORT_COUNT: u16 = 150; // 19350..=19499 matching p9x-vpnd

pub fn next_sei_listen_port() -> u16 {
    for _ in 0..SEI_PORT_COUNT {
        let cur = NEXT_SEI_PORT.fetch_add(1, Ordering::Relaxed);
        let port = SEI_PORT_MIN + (cur.wrapping_sub(SEI_PORT_MIN) % SEI_PORT_COUNT);
        if StdTcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    let cur = NEXT_SEI_PORT.fetch_add(1, Ordering::Relaxed);
    SEI_PORT_MIN + (cur.wrapping_sub(SEI_PORT_MIN) % SEI_PORT_COUNT)
}

/// Strict VPN route precedence for all Lives:
/// request override (`useVpn`) > account preference (`Account.use_vpn`) > platform default
/// (`true` for TikTok when `P9X_USE_VPN=1`, `false` for YouTube/Kick/Twitch/Facebook/Custom).
pub fn resolve_live_use_vpn(
    request_override: Option<bool>,
    account_use_vpn: Option<bool>,
    platform: &str,
    global_use_vpn: bool,
) -> bool {
    if let Some(v) = request_override {
        return v;
    }
    if let Some(v) = account_use_vpn {
        return v;
    }
    platform.eq_ignore_ascii_case("tiktok") && global_use_vpn
}

pub fn route_label(use_vpn: bool) -> &'static str {
    if use_vpn { "p9x-vpn" } else { "direct" }
}

/// Builds the exact allowlisted `--proxy-only` argument vector expected by `p9x-vpnd`.
pub fn build_proxy_only_args(
    rtmp_url: &str,
    session_id: &str,
    listen_host: &str,
    listen_port: u16,
    resolution: &str,
) -> Vec<String> {
    let clean_res = if resolution.trim().is_empty() {
        "1080x1920"
    } else {
        resolution.trim()
    };
    vec![
        "--proxy-only".into(),
        rtmp_url.trim().to_string(),
        "--session-id".into(),
        session_id.to_string(),
        "--listen-host".into(),
        listen_host.trim().to_string(),
        "--listen-port".into(),
        listen_port.to_string(),
        "--resolution".into(),
        clean_res.to_string(),
    ]
}

/// Verifies `tun-p9x` is UP inside `p9x-vpn`. Fails explicitly with `503` — zero silent fallback.
pub async fn assert_vpn_ready(vpn: &VpnManager) -> P9xResult<()> {
    let status = vpn.get_status().await.map_err(|err| {
        P9xError::ServiceUnavailable(format!(
            "VPN ProtonVPN no disponible (tun-p9x inactivo): {err}"
        ))
    })?;
    if status.get("tunUp").and_then(|v| v.as_bool()) != Some(true) {
        return Err(P9xError::ServiceUnavailable(
            "VPN ProtonVPN apagada o desconectada (tun-p9x inactivo). Enciende el VPN o cambia la ruta del directo a Directo.".into(),
        ));
    }
    Ok(())
}

/// Runs a `projecto-9x tiktok ...` command via `p9x-vpnd` (isolated VPN netns) when `use_vpn`
/// is active, or directly in-process otherwise, unwrapping `p9x-vpnd`'s `{ stdout }` envelope.
pub async fn run_tiktok_command(
    tiktok: &TikTokManager,
    vpn: &VpnManager,
    use_vpn: bool,
    args: Vec<String>,
    timeout_sec: u64,
) -> P9xResult<serde_json::Value> {
    if use_vpn {
        let env_res = vpn.run_tiktok(args, timeout_sec).await?;
        let stdout = env_res
            .get("stdout")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !stdout.is_empty()
            && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(stdout)
        {
            if parsed.get("ok") == Some(&serde_json::Value::Bool(false))
                && let Some(err) = parsed.get("error").and_then(|v| v.as_str())
            {
                return Err(P9xError::Internal(err.to_string()));
            }
            return Ok(parsed);
        }
        return Ok(env_res);
    }
    tiktok
        .run_cli_args(&args)
        .await
        .map_err(P9xError::Internal)
}

/// Extracts non-secret metadata for UI stream cards from a TikTok session JSON payload.
fn sanitize_tiktok_session_meta(res: &serde_json::Value) -> Option<serde_json::Value> {
    let room_id = res.get("room_id").and_then(|v| v.as_str()).unwrap_or("");
    let stream_id = res.get("stream_id").and_then(|v| v.as_str()).unwrap_or("");
    let share_url = res.get("share_url").and_then(|v| v.as_str()).unwrap_or("");
    let auth_mode = res.get("auth_mode").and_then(|v| v.as_str()).unwrap_or("");
    if room_id.is_empty() && stream_id.is_empty() && share_url.is_empty() && auth_mode.is_empty() {
        return None;
    }
    Some(serde_json::json!({
        "roomId": room_id,
        "streamId": stream_id,
        "shareUrl": share_url,
        "authMode": auth_mode,
        "liveGoalOk": res.get("live_goal_ok").and_then(|v| v.as_bool()).unwrap_or(false),
        "liveGoalPinned": res.get("live_goal_pinned").and_then(|v| v.as_bool()).unwrap_or(false),
        "liveGoalId": res.get("live_goal_id").cloned().unwrap_or(serde_json::Value::Null),
    }))
}

/// Creates a TikTok LIVE room + SEI proxy (honoring `use_vpn` netns) and returns
/// `(rtmp_target, listen_port, sanitized_session)`.
#[allow(clippy::too_many_arguments)]
pub async fn create_tiktok_live_target(
    tiktok: &TikTokManager,
    vpn: &VpnManager,
    use_vpn: bool,
    session_id: &str,
    cookies_abs: &Path,
    title: &str,
    topic_id: &str,
    category: &str,
    resolution: &str,
) -> P9xResult<(String, u16, Option<serde_json::Value>)> {
    if use_vpn {
        assert_vpn_ready(vpn).await?;
    }
    let port = next_sei_listen_port();
    let listen_host = if use_vpn { "10.200.9.2" } else { "127.0.0.1" };
    let cookies_str = cookies_abs.to_string_lossy().to_string();
    let clean_title = if title.trim().is_empty() {
        "En Vivo ahora | Projecto 9x"
    } else {
        title.trim()
    };
    let clean_topic = if topic_id.trim().is_empty() {
        "5"
    } else {
        topic_id.trim()
    };
    let clean_res = if resolution.trim().is_empty() {
        "1080x1920"
    } else {
        resolution.trim()
    };

    let mut args = vec![
        "--create".into(),
        "--cookies".into(),
        cookies_str.clone(),
        "--session-id".into(),
        session_id.to_string(),
        "--listen-host".into(),
        listen_host.into(),
        "--listen-port".into(),
        port.to_string(),
        "--title".into(),
        clean_title.to_string(),
        "--topic".into(),
        clean_topic.to_string(),
        "--fps".into(),
        "30".into(),
        "--resolution".into(),
        clean_res.to_string(),
    ];
    if !category.trim().is_empty() {
        args.push("--category".into());
        args.push(category.trim().to_string());
    }

    let res = run_tiktok_command(tiktok, vpn, use_vpn, args, 38).await?;
    let rtmp = res
        .get("local_proxy_url")
        .or_else(|| res.get("rtmp_url"))
        .or_else(|| res.get("rtmpUrl"))
        .or_else(|| res.get("stream_url"))
        .or_else(|| res.get("base_stream_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let key = res
        .get("stream_key")
        .or_else(|| res.get("streamKey"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    if rtmp.is_empty() {
        end_tiktok_live_target(tiktok, vpn, use_vpn, session_id, Some(cookies_abs), None).await;
        let msg = res
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("TikTok no devolvió URL RTMP válida");
        return Err(P9xError::Internal(msg.to_string()));
    }

    let full = if rtmp.starts_with("rtmp://127.0.0.1:")
        || rtmp.starts_with("rtmp://10.200.9.2:")
        || key.is_empty()
        || rtmp.ends_with(&key)
    {
        rtmp
    } else {
        format!("{}/{}", rtmp.trim_end_matches('/'), key)
    };
    Ok((full, port, sanitize_tiktok_session_meta(&res)))
}

/// Creates a Streamlabs TikTok LIVE session, using transparent relay inside `p9x-vpn` when
/// `use_vpn` is true, or pushing directly to `sl.stream_url` when `use_vpn` is false.
#[allow(clippy::too_many_arguments)]
pub async fn create_streamlabs_live_target(
    tiktok: &TikTokManager,
    vpn: &VpnManager,
    use_vpn: bool,
    session_id: &str,
    token_file: &Path,
    title: &str,
    category: &str,
    resolution: &str,
) -> P9xResult<(String, Option<u16>, Option<serde_json::Value>)> {
    if use_vpn {
        assert_vpn_ready(vpn).await?;
    }
    let port = next_sei_listen_port();
    let listen_host = if use_vpn { "10.200.9.2" } else { "127.0.0.1" };
    let clean_title = if title.trim().is_empty() {
        "En Vivo ahora | Projecto 9x"
    } else {
        title.trim()
    };
    let clean_res = if resolution.trim().is_empty() {
        "1080x1920"
    } else {
        resolution.trim()
    };
    let mut args = vec![
        "--create".into(),
        "--auth-mode".into(),
        "streamlabs".into(),
        "--token-file".into(),
        token_file.to_string_lossy().into_owned(),
        "--session-id".into(),
        session_id.to_string(),
        "--listen-host".into(),
        listen_host.into(),
        "--listen-port".into(),
        port.to_string(),
        "--title".into(),
        clean_title.to_string(),
        "--resolution".into(),
        clean_res.to_string(),
    ];
    if !category.trim().is_empty() {
        args.push("--category".into());
        args.push(category.trim().to_string());
    }

    let res = run_tiktok_command(tiktok, vpn, use_vpn, args, 38).await?;
    let rtmp = if use_vpn {
        res.get("local_proxy_url")
            .or_else(|| res.get("rtmp_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    } else {
        res.get("stream_url")
            .or_else(|| res.get("rtmp_url"))
            .or_else(|| res.get("base_stream_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    if rtmp.is_empty() {
        end_tiktok_live_target(tiktok, vpn, use_vpn, session_id, None, Some(token_file)).await;
        let msg = res
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Streamlabs no devolvió URL RTMP válida");
        return Err(P9xError::Internal(msg.to_string()));
    }
    let proxy_port = if use_vpn { Some(port) } else { None };
    Ok((rtmp, proxy_port, sanitize_tiktok_session_meta(&res)))
}

pub async fn end_tiktok_live_target(
    tiktok: &TikTokManager,
    vpn: &VpnManager,
    use_vpn: bool,
    session_id: &str,
    cookies_abs: Option<&Path>,
    token_file: Option<&Path>,
) {
    let mut args = vec!["--end".into(), "--session-id".into(), session_id.to_string()];
    if let Some(c) = cookies_abs {
        args.push("--cookies".into());
        args.push(c.to_string_lossy().to_string());
    }
    if let Some(tf) = token_file {
        args.push("--token-file".into());
        args.push(tf.to_string_lossy().to_string());
    }
    let _ = run_tiktok_command(tiktok, vpn, use_vpn, args, 15).await;
}

/// Unified RTMP target resolver for any platform (TikTok cookies/streamlabs/manual, YouTube, Kick,
/// Twitch, Facebook, Custom) with explicit `p9x-vpn` vs `direct` routing and zero silent fallback.
#[allow(clippy::too_many_arguments)]
pub async fn resolve_account_rtmp_target(
    store: &AccountStore,
    tiktok: &TikTokManager,
    vpn: &VpnManager,
    global_use_vpn: bool,
    slot_id: &str,
    account: &Account,
    request_use_vpn: Option<bool>,
    title: &str,
    topic_id: &str,
    resolution: &str,
) -> P9xResult<ResolvedStreamTarget> {
    let use_vpn = resolve_live_use_vpn(
        request_use_vpn,
        account.use_vpn,
        &account.platform,
        global_use_vpn,
    );
    let route = route_label(use_vpn).to_string();

    if use_vpn {
        assert_vpn_ready(vpn).await?;
    }

    if account.platform == "tiktok" && account.auth_type == "cookies" {
        let cookies_abs = store.account_cookies_abs_path(account);
        let (url, port, session) = create_tiktok_live_target(
            tiktok,
            vpn,
            use_vpn,
            slot_id,
            &cookies_abs,
            title,
            topic_id,
            "",
            resolution,
        )
        .await?;
        return Ok(ResolvedStreamTarget {
            rtmp_target: url,
            sei_port: Some(port),
            requested_route: route.clone(),
            effective_route: route,
            used_vpn: use_vpn,
            tiktok_session: session,
        });
    }

    if account.platform == "tiktok" && account.auth_type == "streamlabs" {
        let token_file = store
            .ensure_streamlabs_token_file(account)?
            .ok_or_else(|| {
                P9xError::BadRequest(
                    "La cuenta Streamlabs TikTok no tiene token OAuth configurado.".into(),
                )
            })?;
        let category = account
            .extra
            .get("streamlabsCategory")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let (url, port, session) = create_streamlabs_live_target(
            tiktok,
            vpn,
            use_vpn,
            slot_id,
            &token_file,
            title,
            category,
            resolution,
        )
        .await?;
        return Ok(ResolvedStreamTarget {
            rtmp_target: url,
            sei_port: port,
            requested_route: route.clone(),
            effective_route: route,
            used_vpn: use_vpn,
            tiktok_session: session,
        });
    }

    let server = account.rtmp_server.trim().trim_end_matches('/');
    let key = account.stream_key.trim();
    if server.is_empty() || key.is_empty() {
        return Err(P9xError::BadRequest(
            "Cuenta sin servidor RTMP o Stream Key configurados".into(),
        ));
    }
    let direct_url = format!("{server}/{key}");
    if use_vpn {
        let port = next_sei_listen_port();
        let args = build_proxy_only_args(&direct_url, slot_id, "10.200.9.2", port, resolution);
        let res = run_tiktok_command(tiktok, vpn, true, args, 25).await?;
        let proxy_url = res
            .get("local_proxy_url")
            .or_else(|| res.get("rtmp_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if proxy_url.is_empty() {
            end_tiktok_live_target(tiktok, vpn, true, slot_id, None, None).await;
            return Err(P9xError::ServiceUnavailable(
                "El relay RTMP en p9x-vpn no devolvió una dirección local válida.".into(),
            ));
        }
        return Ok(ResolvedStreamTarget {
            rtmp_target: proxy_url,
            sei_port: Some(port),
            requested_route: route.clone(),
            effective_route: route,
            used_vpn: true,
            tiktok_session: None,
        });
    }

    Ok(ResolvedStreamTarget {
        rtmp_target: direct_url,
        sei_port: None,
        requested_route: route.clone(),
        effective_route: route,
        used_vpn: false,
        tiktok_session: None,
    })
}

/// Tears down any remote room or VPN transparent relay opened for `slot_id` using the
/// exact `used_vpn` route with which that stream started.
pub async fn end_account_rtmp_target(
    store: &AccountStore,
    tiktok: &TikTokManager,
    vpn: &VpnManager,
    slot_id: &str,
    account: &Account,
    used_vpn: bool,
) {
    if account.platform == "tiktok" && account.auth_type == "cookies" {
        let cookies_abs = store.account_cookies_abs_path(account);
        end_tiktok_live_target(tiktok, vpn, used_vpn, slot_id, Some(&cookies_abs), None).await;
    } else if account.platform == "tiktok" && account.auth_type == "streamlabs" {
        let token_file = store.account_streamlabs_abs_path(account);
        let tf_opt = token_file.is_file().then_some(token_file);
        end_tiktok_live_target(tiktok, vpn, used_vpn, slot_id, None, tf_opt.as_deref()).await;
    } else if used_vpn {
        end_tiktok_live_target(tiktok, vpn, true, slot_id, None, None).await;
    }
}

/// Unified API error wrapper converting `P9xError` into JSON `{ "error": "..." }` HTTP responses.
pub struct ApiError(pub P9xError);

impl From<P9xError> for ApiError {
    fn from(e: P9xError) -> Self {
        Self(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = StatusCode::from_u16(self.0.status_code())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let message = match &self.0 {
            P9xError::Http(_) => "No se pudo completar la comunicación con el servicio externo.".to_owned(),
            error => error.to_string(),
        };
        let vpn_down = code == StatusCode::SERVICE_UNAVAILABLE
            && (message.contains("tun-p9x")
                || message.contains("p9x-vpnd")
                || message.contains("ProtonVPN"));
        let mut body = serde_json::json!({
            "ok": false,
            "success": false,
            "error": message,
        });
        if vpn_down {
            body["vpnDown"] = serde_json::json!(true);
        }
        (code, Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

// ── Cross-Crate Hook Implementations ─────────────────────────────────────────

struct ServerDanceFeed {
    handle: DanceWorkerHandle,
}

impl DanceFeedControl for ServerDanceFeed {
    fn send_json_command(&self, payload: &serde_json::Value) -> bool {
        if let Ok(ev) = serde_json::from_value::<DanceEvent>(payload.clone()) {
            return self.handle.send_event(ev);
        }
        false
    }

    fn stop(&self) {
        self.handle.stop();
    }
}

struct ServerPlatformHooks {
    store: Arc<AccountStore>,
    paths: AppPaths,
    tiktok: Arc<TikTokManager>,
    vpn: Arc<VpnManager>,
    use_vpn: bool,
}

impl StreamPlatformHooks for ServerPlatformHooks {
    fn resolve_rtmp_target<'a>(
        &'a self,
        slot_id: &'a str,
        account: &'a Account,
        cfg: &'a StreamConfig,
    ) -> BoxFuture<'a, P9xResult<ResolvedStreamTarget>> {
        let slot_id = slot_id.to_string();
        let account = account.clone();
        let cfg = cfg.clone();
        Box::pin(async move {
            let res = match cfg.quality.as_str() {
                "480p30" => "480x854",
                "720p30" => "720x1280",
                _ => "1080x1920",
            };
            resolve_account_rtmp_target(
                &self.store,
                &self.tiktok,
                &self.vpn,
                self.use_vpn,
                &slot_id,
                &account,
                cfg.use_vpn,
                &cfg.tiktok_title,
                &cfg.topic_id,
                res,
            )
            .await
        })
    }

    fn on_stream_stopped<'a>(
        &'a self,
        slot_id: &'a str,
        account: &'a Account,
        used_vpn: bool,
    ) -> BoxFuture<'a, ()> {
        let slot_id = slot_id.to_string();
        let account = account.clone();
        Box::pin(async move {
            end_account_rtmp_target(
                &self.store,
                &self.tiktok,
                &self.vpn,
                &slot_id,
                &account,
                used_vpn,
            )
            .await;
        })
    }

    fn start_dance_producer(
        &self,
        _slot_id: &str,
        cfg: &StreamConfig,
        ffmpeg_stdin: tokio::process::ChildStdin,
    ) -> Option<Arc<dyn DanceFeedControl>> {
        let dp = cfg.dance_party.as_ref();
        let raw_style = dp
            .and_then(|d| d.get("style"))
            .and_then(|v| v.as_str())
            .unwrap_or(&cfg.mode);
        let style = resolve_dance_style(raw_style, DanceStyle::ArenaRoyale);
        let lang = dp
            .and_then(|d| d.get("lang"))
            .and_then(|v| v.as_str())
            .unwrap_or("es")
            .to_string();
        let goal_coins = dp
            .and_then(|d| d.get("goalCoins"))
            .and_then(|v| v.as_u64())
            .unwrap_or(500)
            .clamp(100, 50_000) as u32;
        let team_a = dp
            .and_then(|d| d.get("teamA"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let team_b = dp
            .and_then(|d| d.get("teamB"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let vtuber_profile = dp
            .and_then(|d| d.get("vtuberProfile"))
            .and_then(|v| v.as_str())
            .unwrap_or("default")
            .to_string();
        let ambient_bots = dp
            .and_then(|d| d.get("ambientBots"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let sfx_enabled = dp
            .and_then(|d| d.get("sfxEnabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        let dcfg = DanceConfig {
            fps: if cfg.quality == "1080p60" { 30 } else { 24 },
            lang,
            style,
            goal_coins,
            ambient_bots,
            team_a,
            team_b,
            vtuber_profile,
            sfx_enabled,
            vtuber_profiles_dir: self.paths.vtuber_profiles_dir.clone(),
            ..Default::default()
        };
        let handle = spawn_dance_worker(dcfg, ffmpeg_stdin, None);
        Some(Arc::new(ServerDanceFeed { handle }))
    }
}

struct ServerStreamContext {
    streams: Arc<StreamManager>,
}

fn normalize_stream_lang(raw: &str) -> Option<String> {
    let low = raw.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    if low == "en" || low.starts_with("en-") || low.starts_with("en_") || low == "english" {
        return Some("en".to_string());
    }
    if low == "es" || low.starts_with("es-") || low.starts_with("es_") || low == "spanish" || low == "español" {
        return Some("es".to_string());
    }
    Some(low)
}

impl StreamContextProvider for ServerStreamContext {
    fn resolve_stream_lang(&self, stream_id: &str) -> Option<String> {
        let cfg = self.streams.get_stream_config(stream_id)?;
        let from_dance = cfg
            .dance_party
            .as_ref()
            .and_then(|v| v.get("lang").or_else(|| v.get("language")))
            .and_then(|v| v.as_str())
            .and_then(normalize_stream_lang);
        if from_dance.is_some() {
            return from_dance;
        }
        let from_extra = cfg
            .extra
            .get("lang")
            .or_else(|| cfg.extra.get("language"))
            .and_then(|v| v.as_str())
            .and_then(normalize_stream_lang);
        Some(from_extra.unwrap_or_else(|| "es".to_string()))
    }

    fn is_goku_live_stream(&self, stream_id: &str) -> bool {
        self.streams
            .get_stream(stream_id)
            .is_some_and(|s| s.mode == "goku_host")
    }

    fn vtuber_profile_id(&self, stream_id: &str) -> Option<String> {
        let summary = self.streams.get_stream(stream_id)?;
        if summary.mode != "vtuber_live" {
            return None;
        }
        let from_dance = summary
            .config
            .dance_party
            .as_ref()
            .and_then(|v| v.get("vtuberProfileId").or_else(|| v.get("vtuber_profile_id")))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if from_dance.is_some() {
            return from_dance;
        }
        let from_extra = summary
            .config
            .extra
            .get("vtuberProfileId")
            .or_else(|| summary.config.extra.get("vtuber_profile_id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        Some(from_extra.unwrap_or_else(|| "default".to_string()))
    }

    fn play_tts_on_stream(
        &self,
        stream_id: &str,
        file_path: &Path,
        volume_pct: u32,
        duck_music_pct: u32,
    ) -> usize {
        self.streams
            .play_tts_on_stream(stream_id, file_path, volume_pct, duck_music_pct)
    }
}

struct ServerWarmupRunner;

impl WarmupRunner for ServerWarmupRunner {
    fn run(
        &self,
        args: Vec<String>,
        _timeout_sec: u64,
    ) -> Pin<Box<dyn Future<Output = P9xResult<WarmupCommandOutput>> + Send + '_>> {
        Box::pin(async move {
            let get_val = |f: &str| -> Option<String> {
                args.iter()
                    .position(|a| a == f)
                    .and_then(|i| args.get(i + 1))
                    .cloned()
            };
            let cookies_path = PathBuf::from(get_val("--cookies").unwrap_or_default());
            let handle = get_val("--handle").unwrap_or_else(|| "unknown".into());
            let niche = get_val("--niche").unwrap_or_else(|| "cdrama".into());
            let intensity = match get_val("--intensity").as_deref() {
                Some("light") => WarmupIntensity::Light,
                Some("revive") | Some("deep") | Some("heavy") => WarmupIntensity::Revive,
                _ => WarmupIntensity::Normal,
            };
            let dry_run = args.iter().any(|a| a == "--dry-run");
            let cli_args = p9x_stealth::WarmupCliArgs {
                cookies: cookies_path,
                handle,
                niche,
                intensity,
                duration_sec: get_val("--duration-sec").and_then(|s| s.parse().ok()),
                max_likes: get_val("--max-likes").and_then(|s| s.parse().ok()),
                max_comments: get_val("--max-comments").and_then(|s| s.parse().ok()),
                max_bookmarks: get_val("--max-bookmarks").and_then(|s| s.parse().ok()),
                max_searches: get_val("--max-searches").and_then(|s| s.parse().ok()),
                max_follows: get_val("--max-follows").and_then(|s| s.parse().ok()),
                dry_run,
            };
            let cfg = WarmupConfig::from(cli_args);
            let res = run_warmup(cfg).await;
            let stdout = serde_json::to_string(&res).unwrap_or_else(|_| "{}".into());
            Ok(WarmupCommandOutput {
                stdout,
                stderr: String::new(),
            })
        })
    }
}

struct ServerWarmupBusy {
    streams: Arc<StreamManager>,
    growth_upload_lock: Arc<tokio::sync::Mutex<()>>,
    cdrama_operation: Arc<tokio::sync::Mutex<()>>,
    cdrama_ingest: Arc<std::sync::Mutex<serde_json::Value>>,
}

impl WarmupBusyChecker for ServerWarmupBusy {
    fn check_growth_busy(&self) -> Option<String> {
        if self.growth_upload_lock.try_lock().is_err() {
            return Some("Growth Studio está ejecutando o subiendo un clip.".into());
        }
        if self.cdrama_operation.try_lock().is_err() {
            return Some("C-Drama Studio tiene una operación activa.".into());
        }
        if let Ok(ingest) = self.cdrama_ingest.lock()
            && ingest.get("running").and_then(|v| v.as_bool()) == Some(true)
        {
            return Some("C-Drama Studio está analizando una serie.".into());
        }
        None
    }

    fn is_account_streaming_live(&self, account_id: &str) -> bool {
        self.streams.is_account_in_use(account_id)
    }
}

struct ServerClipSearch {
    discovery: Arc<YouTubeDiscoveryService>,
}

impl ClipSearchProvider for ServerClipSearch {
    fn search_clips<'a>(
        &'a self,
        query: &'a str,
        short_only: bool,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = P9xResult<Vec<serde_json::Value>>> + Send + 'a>> {
        Box::pin(async move {
            let items = self.discovery.search_recordings(query, limit, short_only).await?;
            Ok(items
                .into_iter()
                .filter_map(|i| serde_json::to_value(i).ok())
                .collect())
        })
    }
}

struct ServerTikTokUpload {
    store: Arc<AccountStore>,
    vpn: Arc<VpnManager>,
}

impl TikTokUploadProvider for ServerTikTokUpload {
    fn upload_clip<'a>(
        &'a self,
        account_id: &'a str,
        video_path: &'a Path,
        caption: &'a str,
        options: &'a p9x_content::growth::GrowthUploadOptions,
    ) -> Pin<Box<dyn Future<Output = P9xResult<serde_json::Value>> + Send + 'a>> {
        Box::pin(async move {
            let account = self.store.get_account_raw(account_id)
                .filter(|acc| acc.platform == "tiktok" && acc.auth_type == "cookies")
                .ok_or_else(|| P9xError::FailedDependency("La campaña requiere una cuenta TikTok con cookies.".into()))?;
            let cookies = self.store.account_cookies_abs_path(&account);
            if !cookies.is_file() {
                return Err(P9xError::FailedDependency("Archivo de sesión TikTok no disponible.".into()));
            }
            let visibility = TikTokVisibility::parse(&options.visibility)?;
            let caption_file = video_path.with_file_name(format!("{}.txt", p9x_core::short_id("caption")));
            p9x_core::atomic_write_bytes(&caption_file, caption.as_bytes(), Some(0o600))?;
            let binary_flag = |enabled| if enabled { "1".into() } else { "0".into() };
            let mut args = vec![
                "--upload-video".into(),
                "--cookies".into(), cookies.to_string_lossy().into_owned(),
                "--video".into(), video_path.to_string_lossy().into_owned(),
                "--caption-file".into(), caption_file.to_string_lossy().into_owned(),
                "--visibility".into(), visibility.as_str().into(),
                "--dry-run".into(), binary_flag(options.dry_run),
                "--allow-comments".into(), binary_flag(options.allow_comments.unwrap_or(true)),
                "--allow-duet".into(), binary_flag(options.allow_duet.unwrap_or(true)),
                "--allow-stitch".into(), binary_flag(options.allow_stitch.unwrap_or(true)),
            ];
            if !account.username.trim().is_empty() {
                args.extend(["--handle".into(), account.username.trim().trim_start_matches('@').into()]);
            }
            let response = self.vpn.run_tiktok(args, 240).await;
            let _ = std::fs::remove_file(caption_file);
            let response = response?;
            if response["exitCode"].as_i64() != Some(0) {
                return Err(P9xError::BadGateway("El proceso de subida TikTok terminó con error en la VPN.".into()));
            }
            let stdout = response["stdout"].as_str().unwrap_or_default();
            stdout.lines().rev().find_map(|line| serde_json::from_str(line.trim()).ok()).ok_or_else(|| P9xError::BadGateway(
                "El proceso de subida TikTok devolvió una respuesta inválida.".into()
            ))
        })
    }
}

struct ServerYouTubeZendriver;

impl YouTubeZendriverHook for ServerYouTubeZendriver {
    fn verify_cookies<'a>(
        &'a self,
        cookies_path: &'a Path,
    ) -> Pin<Box<dyn Future<Output = P9xResult<serde_json::Value>> + Send + 'a>> {
        let path = cookies_path.to_path_buf();
        Box::pin(async move {
            let res = check_youtube_session(&path).await;
            Ok(serde_json::to_value(res)?)
        })
    }

    fn upload_video<'a>(
        &'a self,
        cookies_path: &'a Path,
        video_path: &'a Path,
        title: &'a str,
        description: &'a str,
    ) -> Pin<Box<dyn Future<Output = P9xResult<serde_json::Value>> + Send + 'a>> {
        let opts = YouTubeUploadOptions {
            cookies_path: cookies_path.to_path_buf(),
            video_path: video_path.to_path_buf(),
            title: title.to_string(),
            description: description.to_string(),
            privacy: YouTubePrivacy::Public,
            tags: Vec::new(),
            made_for_kids: false,
        };
        Box::pin(async move {
            let res = upload_video_to_youtube(&opts).await;
            Ok(serde_json::to_value(res)?)
        })
    }
}

// ── Shared Application State ─────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct WatchdogRuntimeState {
    pub consecutive_failures: u32,
    pub failover_count: u32,
    pub last_check_at: Option<String>,
    pub last_failover_at: Option<String>,
    pub last_failover_instant: Option<std::time::Instant>,
    pub last_result: String,
}

#[derive(Clone)]
pub struct AppState {
    pub paths: AppPaths,
    pub store: Arc<AccountStore>,
    pub bus: EventBus,
    pub analytics: Arc<LiveAnalyticsStore>,
    pub safety: Arc<SafetyMonitor>,
    pub vtuber: Arc<VtuberStore>,
    pub vpn: Arc<VpnManager>,
    pub vpn_status_cache: Arc<std::sync::RwLock<serde_json::Value>>,
    pub vpn_watchdog_runtime: Arc<std::sync::Mutex<WatchdogRuntimeState>>,
    pub llm: LlmClient,
    pub tts: TtsClient,
    pub tiktok: Arc<TikTokManager>,
    pub streams: Arc<StreamManager>,
    pub discovery: Arc<YouTubeDiscoveryService>,
    pub monitors: Arc<ChannelMonitor>,
    pub dailymotion: DailymotionScraper,
    pub yt_analytics: Arc<YouTubeAnalyticsStore>,
    pub alerts: Arc<AlertEngine>,
    pub manual_chats: Arc<tokio::sync::Mutex<std::collections::HashMap<String, Arc<p9x_tiktok::WebcastConnection>>>>,
    pub roblox_chat: Arc<tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
    pub roblox_chat_generation: Arc<std::sync::atomic::AtomicU64>,
    pub roblox: Arc<RobloxBridge>,
    pub roblox_ingest: Arc<RobloxIngestHub>,
    pub tts_cohost: Arc<LiveTtsCoHost>,
    pub warmup: Arc<WarmupEngine>,
    pub growth: Arc<GrowthStudio>,
    pub live_goal_lock: Arc<tokio::sync::Mutex<()>>,
    pub schedule_tick: Arc<tokio::sync::Mutex<()>>,
    pub growth_upload_lock: Arc<tokio::sync::Mutex<()>>,
    pub yt_analytics_lock: Arc<tokio::sync::Mutex<()>>,
    pub cdrama: Arc<CdramaEngine>,
    pub cdrama_operation: Arc<tokio::sync::Mutex<()>>,
    pub cdrama_ingest: Arc<std::sync::Mutex<serde_json::Value>>,
    pub facebook: Arc<FacebookReelsStudio>,
    pub kids_shorts: Arc<KidsShortsBridge>,
    pub remotion: Arc<RemotionStudioBridge>,
    pub use_vpn: bool,
    pub shutdown_tx: watch::Sender<bool>,
}

impl AppState {
    pub fn bootstrap(paths: AppPaths) -> P9xResult<Self> {
        let _ = paths.ensure_runtime_dirs();
        let store = Arc::new(AccountStore::load(paths.clone())?);
        let bus = EventBus::new(1024);
        let analytics = Arc::new(LiveAnalyticsStore::load(paths.live_analytics_json.clone())?);
        let safety = Arc::new(SafetyMonitor::load(paths.safety_state_json.clone())?);
        let vtuber = Arc::new(VtuberStore::new(paths.clone()));
        let vpn = Arc::new(VpnManager::new(None));
        let llm = LlmClient::default();
        let tts = TtsClient::default();
        let tiktok = Arc::new(TikTokManager::new(paths.clone()));
        let use_vpn = std::env::var("P9X_USE_VPN").as_deref() == Ok("1");
        let (shutdown_tx, _) = watch::channel(false);

        let platform_hooks = Arc::new(ServerPlatformHooks {
            store: store.clone(),
            paths: paths.clone(),
            tiktok: tiktok.clone(),
            vpn: vpn.clone(),
            use_vpn,
        });
        let streams = Arc::new(StreamManager::new(
            store.clone(),
            bus.clone(),
            Some(platform_hooks),
        ));
        let discovery = Arc::new(YouTubeDiscoveryService::new(store.clone()));
        let monitors = Arc::new(ChannelMonitor::new(
            store.clone(),
            streams.clone(),
            discovery.clone(),
            bus.clone(),
        ));
        let dailymotion = DailymotionScraper::new();
        let yt_analytics = Arc::new(YouTubeAnalyticsStore::with_config(
            paths.youtube_analytics_cache_json.clone(),
            600.0,
            YouTubeAnalyticsConfig::for_paths(paths.root.clone(), &paths.kids_shorts_base_dir),
        ));

        let alerts = AlertEngine::new(store.clone(), bus.clone());
        let roblox = RobloxBridge::load(
            paths.roblox_bridge_config_json.clone(),
            paths.roblox_links_json.clone(),
            bus.clone(),
        );
        let stream_ctx = Arc::new(ServerStreamContext {
            streams: streams.clone(),
        });
        let tts_cohost = LiveTtsCoHost::new(
            store.clone(),
            bus.clone(),
            llm.clone(),
            tts.clone(),
            Some(vtuber.clone()),
            Some(stream_ctx),
        );
        tts_cohost.wire_alert_engine(&alerts);
        let growth_upload_lock = Arc::new(tokio::sync::Mutex::new(()));
        let cdrama_operation = Arc::new(tokio::sync::Mutex::new(()));
        let cdrama_ingest = Arc::new(std::sync::Mutex::new(serde_json::json!({ "running": false })));
        let warmup = WarmupEngine::load(
            store.clone(),
            Some(vpn.clone()),
            Some(Arc::new(ServerWarmupRunner)),
            Some(Arc::new(ServerWarmupBusy {
                streams: streams.clone(),
                growth_upload_lock: growth_upload_lock.clone(),
                cdrama_operation: cdrama_operation.clone(),
                cdrama_ingest: cdrama_ingest.clone(),
            })),
            bus.clone(),
        );
        let growth = Arc::new(GrowthStudio::new(
            paths.clone(),
            store.clone(),
            bus.clone(),
            llm.clone(),
            tts.clone(),
            Some(Arc::new(ServerClipSearch {
                discovery: discovery.clone(),
            })),
            Some(Arc::new(ServerTikTokUpload {
                store: store.clone(),
                vpn: vpn.clone(),
            })),
        ));
        let cdrama = Arc::new(CdramaEngine::new(paths.clone(), llm.clone()));
        let facebook = Arc::new(FacebookReelsStudio::new(
            store.clone(),
            bus.clone(),
            paths.data_dir.join("facebook_reels_state.json"),
            growth.clips_dir.clone(),
        ));
        let kids_shorts = Arc::new(
            KidsShortsBridge::new(
                &paths,
                bus.clone(),
                Some(Arc::new(ServerYouTubeZendriver)),
            )
            .with_log_sink(Arc::new(|level, message| match level {
                "error" => tracing::error!(target: "kids_shorts", "{message}"),
                "warn" => tracing::warn!(target: "kids_shorts", "{message}"),
                _ => tracing::info!(target: "kids_shorts", "{message}"),
            })),
        );
        let remotion = Arc::new(RemotionStudioBridge::new(
            paths.clone(),
            bus.clone(),
            llm.clone(),
            tts.clone(),
        ));

        let roblox_ingest = RobloxIngestHub::new(bus.clone(), 19550);

        Ok(Self {
            paths,
            store,
            bus,
            analytics,
            safety,
            vtuber,
            vpn,
            vpn_status_cache: Arc::new(std::sync::RwLock::new(serde_json::json!({
                "serviceActive": false,
                "serviceState": "unknown",
                "tunUp": false,
                "profiles": [],
                "useTikTokVpn": use_vpn,
            }))),
            vpn_watchdog_runtime: Arc::new(std::sync::Mutex::new(WatchdogRuntimeState {
                last_result: "idle".into(),
                ..Default::default()
            })),
            llm,
            tts,
            tiktok,
            streams,
            discovery,
            monitors,
            dailymotion,
            yt_analytics,
            alerts,
            manual_chats: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            roblox_chat: Arc::new(tokio::sync::Mutex::new(None)),
            roblox_chat_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            roblox,
            roblox_ingest,
            tts_cohost,
            warmup,
            growth,
            live_goal_lock: Arc::new(tokio::sync::Mutex::new(())),
            schedule_tick: Arc::new(tokio::sync::Mutex::new(())),
            growth_upload_lock,
            yt_analytics_lock: Arc::new(tokio::sync::Mutex::new(())),
            cdrama,
            cdrama_operation,
            cdrama_ingest,
            facebook,
            kids_shorts,
            remotion,
            use_vpn,
            shutdown_tx,
        })
    }

    pub fn vpn_watchdog_snapshot(&self) -> serde_json::Value {
        let cfg = self.store.snapshot().vpn_watchdog;
        let events = self.vpn.watchdog_state().events;
        let rt = self
            .vpn_watchdog_runtime
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let state_obj = serde_json::json!({
            "consecutiveFailures": rt.consecutive_failures,
            "failoverCount": rt.failover_count,
            "lastCheckAt": rt.last_check_at,
            "lastFailoverAt": rt.last_failover_at,
            "lastResult": if rt.last_result.is_empty() { "idle" } else { &rt.last_result },
            "events": events,
        });
        serde_json::json!({
            "config": cfg,
            "state": state_obj,
            "consecutiveFailures": rt.consecutive_failures,
            "failoverCount": rt.failover_count,
            "lastCheckAt": rt.last_check_at,
            "lastFailoverAt": rt.last_failover_at,
            "lastResult": if rt.last_result.is_empty() { "idle" } else { &rt.last_result },
            "events": state_obj["events"],
        })
    }

    /// Re-wires `StreamManager` hooks after tests swap `state.vpn` or `state.use_vpn`.
    #[cfg(test)]
    pub fn sync_stream_hooks(&mut self) {
        let hooks = Arc::new(ServerPlatformHooks {
            store: self.store.clone(),
            paths: self.paths.clone(),
            tiktok: self.tiktok.clone(),
            vpn: self.vpn.clone(),
            use_vpn: self.use_vpn,
        });
        self.streams = Arc::new(StreamManager::new(
            self.store.clone(),
            self.bus.clone(),
            Some(hooks),
        ));
    }

    /// Returns accounts from `config.json` plus read-only YouTube channel projections from
    /// `youtube_accounts.json` (`source: "kids_shorts_oauth"`), without exposing secrets or
    /// mutating `AccountStore`.
    pub fn list_unified_accounts_safe(&self) -> Vec<p9x_core::AccountSafe> {
        let mut accounts = self.store.list_accounts_safe();
        let existing_ids: std::collections::HashSet<String> =
            accounts.iter().map(|a| a.id.clone()).collect();
        for yt in self.kids_shorts.projected_youtube_accounts() {
            if !existing_ids.contains(&yt.id) {
                accounts.push(yt);
            }
        }
        accounts
    }

    pub fn roblox_bridge_key(&self) -> String {
        let secret = self.store.session_secret().unwrap_or_default();
        p9x_core::sign_session_token(&secret, "p9x-roblox-bridge")
            .ok()
            .and_then(|signed| signed.rsplit_once('.').map(|(_, sig)| sig.to_string()))
            .map(|sig| sig.chars().take(28).collect())
            .unwrap_or_default()
    }

    pub fn build_safety_snapshot_json(&self) -> serde_json::Value {
        let raw = self.safety.snapshot();
        let all_accounts = self.store.list_accounts_safe();
        let mut accounts_out = Vec::new();
        let mut total_active_violations: usize = 0;
        let mut primary_score: Option<f64> = None;

        for acc in all_accounts.into_iter().filter(|a| a.platform == "tiktok") {
            let entry = raw.by_account.get(&acc.id).cloned().unwrap_or_default();
            total_active_violations = total_active_violations.saturating_add(entry.active_count);
            if primary_score.is_none() && entry.score_available && entry.score.is_some() {
                primary_score = entry.score;
            }
            let status = if !entry.status.is_empty() {
                entry.status.clone()
            } else if entry.active_count > 0 {
                "active_violation".into()
            } else if !entry.checked_at.is_empty() {
                "clean".into()
            } else {
                "unchecked".into()
            };
            accounts_out.push(serde_json::json!({
                "accountId": acc.id,
                "name": acc.name,
                "username": acc.username,
                "ok": entry.ok,
                "status": status,
                "checkedAt": entry.checked_at,
                "score": entry.score,
                "scoreMax": entry.score_max.unwrap_or(100.0),
                "scoreAvailable": entry.score_available,
                "scoreTier": entry.score_tier,
                "alarmType": entry.alarm_type,
                "alarmEndTime": entry.alarm_end_time,
                "latestUpdatedTime": entry.latest_updated_time,
                "revokedPermissions": entry.revoked_permissions,
                "activeCount": entry.active_count,
                "historyCount": entry.history_count,
                "activeViolations": entry.active_violations,
                "historyViolations": entry.history_violations,
                "transactionsTotal": entry.transactions_total,
                "scoreTransactions": entry.score_transactions,
                "roomFlags": entry.room_flags,
                "errors": entry.errors,
                "error": entry.error,
                "lastErrorAt": entry.last_error_at,
            }));
        }

        serde_json::json!({
            "updatedAt": raw.updated_at,
            "totalActiveViolations": total_active_violations,
            "primaryScore": primary_score,
            "accounts": accounts_out,
            "byAccount": raw.by_account,
            "alertsLog": raw.alerts_log,
        })
    }

    pub async fn refresh_vpn_status_cache(&self) -> serde_json::Value {
        if let Ok(mut st) = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            self.vpn.get_status(),
        )
        .await
        .unwrap_or_else(|_| Err(P9xError::ServiceUnavailable("timeout".into())))
        {
            if let Some(obj) = st.as_object_mut() {
                obj.insert("useTikTokVpn".into(), serde_json::json!(self.use_vpn));
            }
            if let Ok(mut g) = self.vpn_status_cache.write() {
                *g = st.clone();
            }
            return st;
        }
        self.vpn_status_cache
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| serde_json::json!({ "tunUp": false, "serviceActive": false, "profiles": [] }))
    }

    pub async fn build_bootstrap_payload_async(&self) -> serde_json::Value {
        let _ = self.refresh_vpn_status_cache().await;
        self.build_bootstrap_payload()
    }

    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn build_bootstrap_payload(&self) -> serde_json::Value {
        let cfg = self.store.snapshot();
        static CATALOG: std::sync::LazyLock<serde_json::Value> = std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("bootstrap_catalog.json"))
                .expect("valid bootstrap catalog")
        });
        let vpn_snap = self
            .vpn_status_cache
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| serde_json::json!({ "tunUp": false, "serviceActive": false, "profiles": [] }));
        serde_json::json!({
            "qualityProfiles": CATALOG["qualityProfiles"],
            "donationStyles": CATALOG["donationStyles"],
            "tiktokTopics": CATALOG["tiktokTopics"],
            "danceStyles": CATALOG["danceStyles"],
            "ok": true,
            "version": "3.0.0-rust",
            "accounts": self.list_unified_accounts_safe(),
            "savedPresets": cfg.saved_presets,
            "presets": cfg.saved_presets,
            "donationDefaults": cfg.donation_defaults,
            "streams": self.streams.list_streams(),
            "monitors": self.monitors.list_with_status(),
            "radarCreators": cfg.radar_creators,
            "radar": cfg.radar_creators,
            "schedules": cfg.live_schedules,
            "liveSchedules": cfg.live_schedules,
            "safety": self.build_safety_snapshot_json(),
            "analytics": self.analytics.summary_json(),
            "alerts": self.alerts.get_status_snapshot(),
            "alertsStatus": self.alerts.get_status_snapshot(),
            "alertsConfig": self.alerts.get_config_safe(),
            "alertSounds": self.alerts.list_sounds(),
            "danceMusic": self.streams.dance_music_catalog(),
            "roblox": self.roblox.get_state_snapshot(),
            "robloxState": self.roblox.get_state_snapshot(),
            "robloxBridgeKey": self.roblox_bridge_key(),
            "robloxIngest": self.roblox_ingest.status_json(),
            "tts": self.tts_cohost.get_state_snapshot(),
            "warmup": self.warmup.get_status(),
            "growth": self.growth.get_state_snapshot(),
            "facebook": self.facebook.get_state_snapshot(),
            "kidsShorts": self.kids_shorts.get_state_snapshot(),
            "remotion": self.remotion.get_state(),
            "vpn": vpn_snap,
            "vpnWatchdog": self.vpn_watchdog_snapshot(),
            "lastConfig": cfg.last_config,
            "pinEnabled": self.store.is_pin_enabled(),
            "useTikTokVpn": self.use_vpn,
            "system": crate::sse::read_system_telemetry_for_state(self),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_live_use_vpn_respects_strict_precedence() {
        // Platform defaults when neither request nor account specifies use_vpn
        assert!(resolve_live_use_vpn(None, None, "tiktok", true));
        assert!(!resolve_live_use_vpn(None, None, "tiktok", false));
        assert!(!resolve_live_use_vpn(None, None, "youtube", true));
        assert!(!resolve_live_use_vpn(None, None, "kick", true));

        // Account override beats platform default
        assert!(!resolve_live_use_vpn(None, Some(false), "tiktok", true));
        assert!(resolve_live_use_vpn(None, Some(true), "youtube", false));

        // Request override beats account override
        assert!(resolve_live_use_vpn(Some(true), Some(false), "tiktok", false));
        assert!(!resolve_live_use_vpn(Some(false), Some(true), "youtube", true));
    }

    #[test]
    fn build_proxy_only_args_matches_vpnd_allowlist() {
        let args = build_proxy_only_args(
            "rtmp://a.rtmp.youtube.com/live2/fixture-key",
            "stream_123",
            "10.200.9.2",
            19352,
            "1080x1920",
        );
        assert_eq!(
            args,
            vec![
                "--proxy-only",
                "rtmp://a.rtmp.youtube.com/live2/fixture-key",
                "--session-id",
                "stream_123",
                "--listen-host",
                "10.200.9.2",
                "--listen-port",
                "19352",
                "--resolution",
                "1080x1920",
            ]
        );
    }
}
