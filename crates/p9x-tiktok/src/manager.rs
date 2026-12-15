//! Multi-account TikTok LIVE room manager, safety monitor, heartbeat controller,
//! and CLI-compatible dispatcher matching the `p9x-vpnd` contract.
//! Faithful port of `tiktok/tiktok_manager.py`.

use crate::device_gen::register_desktop_device_identifiers;
use crate::headless::{CreateStreamParams, TikTokStreamClient, load_cookies_dict};
use crate::sei_proxy::{
    SeiProxyConfig, SeiProxyHandle, SeiSignerParams, spawn_sei_proxy, spawn_transparent_rtmp_relay,
};
use crate::streamlabs::{
    StreamlabsClient, exchange_code_for_token, generate_pkce_pair, load_token_from_file,
};
use crate::xframe_sign::XFrameSign;
use p9x_core::{AppPaths, RapidApiQuotaData, RapidApiQuotaStore, atomic_write_json};
use rand::Rng;
use regex::Regex;
use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, COOKIE, HeaderMap, HeaderValue, REFERER, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

pub const DEFAULT_LIVE_GOAL_SUBGOALS: [(u64, u32, u32); 3] = [
    (5655, 1, 50),
    (5487, 1, 15),
    (5879, 1, 5),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicProfileStats {
    pub followers_count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub following_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub likes_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub videos_count: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveGoalSubgoal {
    pub id: u64,
    #[serde(rename = "type", default = "default_subgoal_type")]
    pub kind: u32,
    pub target: u32,
}

fn default_subgoal_type() -> u32 {
    1
}

pub fn safe_session_id(session_id: &str) -> String {
    let cleaned: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

pub fn normalize_subgoals(raw: Option<Vec<LiveGoalSubgoal>>) -> Vec<LiveGoalSubgoal> {
    let list = raw.unwrap_or_default();
    let cleaned: Vec<LiveGoalSubgoal> = list
        .into_iter()
        .take(3)
        .filter(|item| item.id > 0)
        .map(|item| LiveGoalSubgoal {
            id: item.id,
            kind: item.kind,
            target: item.target.clamp(1, 999_999),
        })
        .collect();
    if cleaned.is_empty() {
        DEFAULT_LIVE_GOAL_SUBGOALS
            .iter()
            .map(|&(id, kind, target)| LiveGoalSubgoal { id, kind, target })
            .collect()
    } else {
        cleaned
    }
}

pub fn compute_heartbeat_interval_sec(
    snapshot: Option<&RapidApiQuotaData>,
    env_base: Option<u64>,
) -> u64 {
    let base = env_base
        .or_else(|| {
            std::env::var("P9X_HEARTBEAT_INTERVAL_SEC")
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
        })
        .unwrap_or(20)
        .clamp(15, 45);

    if let Some(snap) = snapshot
        && let Some(rem) = snap.remaining
    {
        if rem <= 200 {
            return base.max(40);
        }
        let low_pct = snap
            .limit
            .filter(|&l| l > 0)
            .is_some_and(|l| (rem as f64 / l as f64) < 0.15);
        if rem <= 1000 || low_pct {
            return base.max(30);
        }
    }
    base
}

pub fn score_tier_label(score: Option<i64>, available: bool) -> &'static str {
    let Some(s) = score.filter(|_| available) else {
        return "Sin historial";
    };
    if s >= 90 {
        "Excelente"
    } else if s >= 80 {
        "Bueno"
    } else if s >= 60 {
        "Atención"
    } else if s >= 40 {
        "Riesgo"
    } else {
        "Crítico"
    }
}

pub async fn fetch_public_profile_stats(
    handle: &str,
    cookies_path: Option<&Path>,
) -> Option<PublicProfileStats> {
    let clean = handle
        .trim()
        .trim_start_matches('@')
        .split('/')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    let valid_re = Regex::new(r"^[a-zA-Z0-9._-]{2,64}$").ok()?;
    if clean.is_empty() || !valid_re.is_match(clean) {
        return None;
    }

    let cookie_header = cookies_path
        .and_then(|p| load_cookies_dict(p).ok())
        .map(|map| {
            map.into_iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ")
        });

    let client = reqwest::Client::new();
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    );
    headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));
    headers.insert(REFERER, HeaderValue::from_static("https://www.tiktok.com/"));
    headers.insert(
        USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        ),
    );

    let url = format!("https://www.tiktok.com/@{clean}");
    let re_followers = Regex::new(r#""followerCount"\s*:\s*(\d+)"#).ok()?;
    let re_following = Regex::new(r#""followingCount"\s*:\s*(\d+)"#).ok()?;
    let re_hearts = Regex::new(r#""heartCount"\s*:\s*(\d+)"#).ok()?;
    let re_heart = Regex::new(r#""heart"\s*:\s*(\d+)"#).ok()?;
    let re_videos = Regex::new(r#""videoCount"\s*:\s*(\d+)"#).ok()?;

    let attempts: Vec<Option<&str>> = match cookie_header.as_deref() {
        Some(ck) if !ck.is_empty() => vec![None, Some(ck)],
        _ => vec![None],
    };

    for ck_opt in attempts {
        let mut h = headers.clone();
        if let Some(ck) = ck_opt
            && let Ok(val) = HeaderValue::from_str(ck)
        {
            h.insert(COOKIE, val);
        }
        if let Ok(resp) = client
            .get(&url)
            .headers(h)
            .timeout(std::time::Duration::from_secs(12))
            .send()
            .await
            && resp.status().is_success()
            && let Ok(html) = resp.text().await
            && let Some(cap) = re_followers.captures(&html)
            && let Ok(followers) = cap[1].parse::<u64>()
        {
            let following_count = re_following
                .captures(&html)
                .and_then(|c| c[1].parse::<u64>().ok());
            let likes_count = re_hearts
                .captures(&html)
                .or_else(|| re_heart.captures(&html))
                .and_then(|c| c[1].parse::<u64>().ok());
            let videos_count = re_videos
                .captures(&html)
                .and_then(|c| c[1].parse::<u64>().ok());
            return Some(PublicProfileStats {
                followers_count: followers,
                following_count,
                likes_count,
                videos_count,
            });
        }
    }
    None
}

pub async fn get_or_register_device_identity(cookies_path: &Path) -> (String, String) {
    let parent = cookies_path.parent().unwrap_or_else(|| Path::new("."));
    let ident_file = parent.join("device_identity.json");
    if let Ok(text) = fs::read_to_string(&ident_file)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
    {
        let did = val
            .get("device_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let iid = val
            .get("install_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if did.len() >= 15
            && did.chars().all(|c| c.is_ascii_digit())
            && iid.len() >= 15
            && iid.chars().all(|c| c.is_ascii_digit())
        {
            return (did, iid);
        }
    }

    if let Ok((did, iid)) = register_desktop_device_identifiers(15).await {
        let payload = serde_json::json!({
            "device_id": did,
            "install_id": iid,
            "registered": true,
            "created_at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        });
        let _ = atomic_write_json(&ident_file, &payload, Some(0o600));
        return (did, iid);
    }

    // Stable local fallback device_id
    let dev_file = parent.join("device_id.txt");
    if let Ok(raw) = fs::read_to_string(&dev_file) {
        let trimmed = raw.trim().to_string();
        if trimmed.len() >= 15 && trimmed.chars().all(|c| c.is_ascii_digit()) {
            return (trimmed, String::new());
        }
    }
    let mut rng = rand::thread_rng();
    let new_id = rng
        .gen_range(7_100_000_000_000_000_000u64..=7_499_999_999_999_999_999u64)
        .to_string();
    let _ = fs::write(&dev_file, format!("{new_id}\n"));
    (new_id, String::new())
}

struct ActiveSessionTasks {
    proxy: Option<SeiProxyHandle>,
    heartbeat_stop: Option<watch::Sender<bool>>,
}

#[derive(Debug, Clone)]
pub struct CreateRoomRequest {
    pub title: String,
    pub topic_id: String,
    pub cookies_path: Option<PathBuf>,
    pub session_id: String,
    pub listen_port: u16,
    pub listen_host: String,
    pub fps: u32,
    pub resolution: String,
    pub auth_mode: String,
    pub token_file: Option<PathBuf>,
    pub category: String,
    pub audience_type: String,
    pub live_goal_desc: String,
    pub live_goal_subgoals: Option<Vec<LiveGoalSubgoal>>,
}

impl Default for CreateRoomRequest {
    fn default() -> Self {
        Self {
            title: "En Vivo ahora | Gaming y Comunidad".into(),
            topic_id: "5".into(),
            cookies_path: None,
            session_id: "default".into(),
            listen_port: 19350,
            listen_host: "127.0.0.1".into(),
            fps: 30,
            resolution: "1080x1920".into(),
            auth_mode: "cookies".into(),
            token_file: None,
            category: String::new(),
            audience_type: "0".into(),
            live_goal_desc: String::new(),
            live_goal_subgoals: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DaemonSessionParams {
    pub session_id: String,
    pub cookies_path: Option<PathBuf>,
    pub room_id: String,
    pub stream_id: String,
    pub device_id: String,
    pub install_id: String,
    pub listen_host: String,
    pub listen_port: u16,
    pub output_url: String,
    pub uid: String,
    pub width: u32,
    pub height: u32,
}

fn is_pid_alive(pid: u32) -> bool {
    let stat_path = format!("/proc/{pid}/stat");
    let Ok(raw) = fs::read_to_string(&stat_path) else {
        return false;
    };
    if let Some(rparen) = raw.rfind(')') {
        let rest = raw.get(rparen + 2..).unwrap_or("");
        if let Some(st) = rest.split_whitespace().next()
            && matches!(st, "Z" | "X")
        {
            return false;
        }
    }
    true
}

fn is_tcp_listening(port: u16) -> bool {
    let suffix = format!(":{port:04X}");
    for proc_file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(raw) = fs::read_to_string(proc_file) else {
            continue;
        };
        for line in raw.lines().skip(1) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 && parts[3] == "0A" && parts[1].to_ascii_uppercase().ends_with(&suffix) {
                return true;
            }
        }
    }
    false
}

async fn wait_for_proxy_listening(port: u16, handle: &SeiProxyHandle, timeout_secs: u64) -> Result<(), String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    while std::time::Instant::now() < deadline {
        if !handle.is_alive() {
            return Err(format!(
                "Proxy RTMP local se cerró al iniciar en el puerto {port}."
            ));
        }
        if is_tcp_listening(port) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    }
    Err(format!(
        "Proxy RTMP local no abrió el puerto {port} en {timeout_secs}s."
    ))
}

fn kill_pid_graceful(pid: u32) {
    if !is_pid_alive(pid) {
        return;
    }
    let pgid = format!("-{pid}");
    let pid_s = pid.to_string();
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &pgid])
        .status();
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &pid_s])
        .status();
    for _ in 0..10 {
        if !is_pid_alive(pid) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = std::process::Command::new("kill")
        .args(["-KILL", &pgid])
        .status();
    let _ = std::process::Command::new("kill")
        .args(["-KILL", &pid_s])
        .status();
}

/// Manages active TikTok LIVE rooms, in-process SEI proxies, heartbeat loops, and safety checks.
pub struct TikTokManager {
    pub paths: AppPaths,
    pub queue_root: PathBuf,
    pub quota: Arc<RapidApiQuotaStore>,
    pub daemonize: bool,
    active_tasks: Arc<Mutex<HashMap<String, ActiveSessionTasks>>>,
}

impl TikTokManager {
    pub fn new(paths: AppPaths) -> Self {
        let queue_root = paths.tiktok_dir.join("queue");
        let _ = fs::create_dir_all(&queue_root);
        let _ = fs::create_dir_all(&paths.tiktok_logs_dir);
        let quota = Arc::new(RapidApiQuotaStore::new(paths.rapidapi_quota_json.clone()));
        Self {
            paths,
            queue_root,
            quota,
            daemonize: false,
            active_tasks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_daemonize(mut self, daemonize: bool) -> Self {
        self.daemonize = daemonize;
        self
    }

    fn session_dir(&self, session_id: &str) -> PathBuf {
        let dir = self.queue_root.join(safe_session_id(session_id));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn session_file(&self, session_id: &str) -> PathBuf {
        self.session_dir(session_id).join("tiktok_live_session.json")
    }

    fn daemon_pid_file(&self, session_id: &str) -> PathBuf {
        self.session_dir(session_id).join("daemon.pid")
    }

    fn daemon_log_file(&self, session_id: &str) -> PathBuf {
        self.session_dir(session_id).join("daemon.log")
    }

    pub async fn verify_session(
        &self,
        cookies_path: Option<&Path>,
        handle: Option<&str>,
        auth_mode: &str,
        token_file: Option<&Path>,
    ) -> serde_json::Value {
        let mode = if auth_mode.trim().is_empty() && token_file.is_some() && cookies_path.is_none() {
            "streamlabs"
        } else {
            auth_mode.trim()
        };

        if mode.eq_ignore_ascii_case("streamlabs") {
            let Some(tf) = token_file else {
                return serde_json::json!({
                    "valid": false,
                    "authenticated": false,
                    "auth_mode": "streamlabs",
                    "can_stream": false,
                    "status_text": "Falta el archivo de token Streamlabs",
                    "error": "No se especificó token_file de Streamlabs.",
                });
            };
            match load_token_from_file(tf)
                .and_then(|tok| StreamlabsClient::new(&tok, 20))
            {
                Ok(client) => match client.verify_account().await {
                    Ok(info) => {
                        let uname = info
                            .username
                            .clone()
                            .or_else(|| handle.map(|h| h.trim().trim_start_matches('@').to_string()))
                            .unwrap_or_default();
                        let followers = if !uname.is_empty() {
                            fetch_public_profile_stats(&uname, None)
                                .await
                                .map(|s| s.followers_count)
                        } else {
                            None
                        };
                        let mut out = serde_json::json!({
                            "valid": info.valid,
                            "authenticated": true,
                            "auth_mode": "streamlabs",
                            "can_stream": info.can_stream,
                            "status_text": info.status_text,
                            "application_status": info.application_status,
                            "account": uname,
                            "categories": info.categories,
                        });
                        if let Some(f) = followers {
                            out["followers_count"] = serde_json::json!(f);
                        }
                        return out;
                    }
                    Err(e) => {
                        return serde_json::json!({
                            "valid": false,
                            "authenticated": false,
                            "auth_mode": "streamlabs",
                            "can_stream": false,
                            "status_text": "Token Streamlabs inválido o sin conexión",
                            "error": e.to_string(),
                        });
                    }
                },
                Err(e) => {
                    return serde_json::json!({
                        "valid": false,
                        "authenticated": false,
                        "auth_mode": "streamlabs",
                        "can_stream": false,
                        "status_text": "Token Streamlabs inválido o sin conexión",
                        "error": e.to_string(),
                    });
                }
            }
        }

        if cookies_path.is_none()
            && let Some(h) = handle.filter(|s| !s.trim().is_empty())
        {
            let clean = h.trim().trim_start_matches('@');
            return match fetch_public_profile_stats(clean, None).await {
                Some(stats) => serde_json::json!({
                    "valid": true,
                    "authenticated": false,
                    "can_stream": false,
                    "account": clean,
                    "followers_count": stats.followers_count,
                    "following_count": stats.following_count,
                    "likes_count": stats.likes_count,
                    "videos_count": stats.videos_count,
                    "status_text": format!("Perfil público verificado ({} seguidores)", stats.followers_count),
                }),
                None => serde_json::json!({
                    "valid": false,
                    "authenticated": false,
                    "can_stream": false,
                    "account": clean,
                    "status_text": "No se pudo leer el perfil público de TikTok",
                    "error": format!("No se encontró el conteo público de seguidores para @{clean}"),
                }),
            };
        }

        let cpath = cookies_path
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.paths.tiktok_legacy_cookies_json.clone());
        let mut stream = match TikTokStreamClient::new(&cpath, self.paths.clone()) {
            Ok(s) => s,
            Err(e) => {
                return serde_json::json!({
                    "valid": false,
                    "authenticated": false,
                    "can_stream": false,
                    "error": e,
                });
            }
        };
        let (dev_id, inst_id) = get_or_register_device_identity(&cpath).await;
        let info = match stream.get_account_info(&dev_id, &inst_id, "", false).await {
            Ok(i) => i,
            Err(e) => {
                return serde_json::json!({
                    "valid": false,
                    "authenticated": false,
                    "can_stream": false,
                    "error": e.to_string(),
                });
            }
        };

        let acct = info.get("account").cloned().unwrap_or_else(|| serde_json::json!({}));
        let username = acct
            .get("username")
            .or_else(|| acct.get("screen_name"))
            .or_else(|| acct.get("email"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let uid = acct
            .get("user_id_str")
            .or_else(|| acct.get("user_id"))
            .map(|v| match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        let can_go_live = info
            .get("can_go_live")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        if username.is_empty() && uid.is_empty() {
            if can_go_live {
                let fb = handle.unwrap_or("").trim().trim_start_matches('@');
                return serde_json::json!({
                    "valid": true,
                    "authenticated": true,
                    "can_stream": true,
                    "status_text": info.get("status").and_then(|v| v.as_str()).unwrap_or("Ready"),
                    "account": fb,
                    "owner_user_id": "",
                });
            }
            return serde_json::json!({
                "valid": false,
                "authenticated": false,
                "can_stream": false,
                "status_text": "Sesión expirada o inválida",
                "error": "TikTok no reconoció la sesión (cookies expiradas, revocadas o sin login activo).",
            });
        }

        let mut out = serde_json::json!({
            "valid": true,
            "authenticated": true,
            "can_stream": can_go_live,
            "status_text": info.get("status").and_then(|v| v.as_str()).unwrap_or(""),
            "account": username,
            "owner_user_id": uid,
        });
        let lookup = if !username.is_empty() {
            username.as_str()
        } else {
            handle.unwrap_or("")
        };
        if !lookup.is_empty()
            && let Some(stats) = fetch_public_profile_stats(lookup, None).await
        {
            out["followers_count"] = serde_json::json!(stats.followers_count);
        }
        out
    }

    pub async fn create_live_room(&self, req: CreateRoomRequest) -> Result<serde_json::Value, String> {
        let sid = safe_session_id(&req.session_id);
        self.end_live_room(
            &sid,
            req.cookies_path.as_deref(),
            req.token_file.as_deref(),
        )
        .await;

        let listen_host = if req.listen_host.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            req.listen_host.trim().to_string()
        };
        let listen_url = format!("rtmp://{}:{}/live/obs", listen_host, req.listen_port);
        let sfile = self.session_file(&sid);

        if req.auth_mode.eq_ignore_ascii_case("streamlabs") {
            let tf = req
                .token_file
                .as_ref()
                .ok_or_else(|| "Se requiere --token-file para crear sala vía Streamlabs.".to_string())?;
            let token = load_token_from_file(tf).map_err(|e| e.to_string())?;
            let client = StreamlabsClient::new(&token, 20).map_err(|e| e.to_string())?;
            let sl = client
                .start_stream(&req.title, &req.category, &req.audience_type)
                .await
                .map_err(|e| e.to_string())?;
            let (width, height) = req
                .resolution
                .split_once('x')
                .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
                .unwrap_or((1080, 1920));
            let mut session_data = serde_json::json!({
                "session_id": sid,
                "auth_mode": "streamlabs",
                "token_file": tf.to_string_lossy(),
                "room_id": "",
                "stream_id": sl.stream_id,
                "stream_url": sl.stream_url,
                "base_stream_url": sl.rtmp,
                "stream_key": sl.key,
                "share_url": "",
                "owner_user_id": "",
                "category": req.category,
                "local_proxy_url": if self.daemonize { listen_url.clone() } else { String::new() },
                "rtmp_url": if self.daemonize { listen_url.clone() } else { sl.stream_url.clone() },
                "listen_port": req.listen_port,
                "created_at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                "status": "active",
            });
            atomic_write_json(&sfile, &session_data, Some(0o600)).map_err(|e| e.to_string())?;
            if self.daemonize {
                match self
                    .spawn_detached_daemon(DaemonSessionParams {
                        session_id: sid.clone(),
                        cookies_path: None,
                        room_id: String::new(),
                        stream_id: sl.stream_id.clone(),
                        device_id: String::new(),
                        install_id: String::new(),
                        listen_host,
                        listen_port: req.listen_port,
                        output_url: sl.stream_url.clone(),
                        uid: String::new(),
                        width,
                        height,
                    })
                    .await
                {
                    Ok(pid) => {
                        session_data["daemon_pid"] = serde_json::json!(pid);
                        atomic_write_json(&sfile, &session_data, Some(0o600))
                            .map_err(|e| e.to_string())?;
                    }
                    Err(err) => {
                        self.end_live_room(&sid, None, Some(tf)).await;
                        return Err(err);
                    }
                }
            }
            return Ok(session_data);
        }

        let cpath = req
            .cookies_path
            .clone()
            .unwrap_or_else(|| self.paths.tiktok_legacy_cookies_json.clone());
        let (device_id, install_id) = get_or_register_device_identity(&cpath).await;

        let game_tag = if !req.category.is_empty() && req.category.chars().all(|c| c.is_ascii_digit())
        {
            req.category.clone()
        } else if req.topic_id == "5" && req.title.to_ascii_lowercase().contains("roblox") {
            "110".to_string()
        } else {
            "0".to_string()
        };

        let mut stream = TikTokStreamClient::new(&cpath, self.paths.clone())?;
        let room = stream
            .create_stream(CreateStreamParams {
                title: req.title.clone(),
                hashtag_id: req.topic_id.clone(),
                game_tag_id: game_tag,
                device_id: device_id.clone(),
                install_id: install_id.clone(),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;

        let (width, height) = req
            .resolution
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
            .unwrap_or((1080, 1920));

        let mut session_data = serde_json::json!({
            "session_id": sid,
            "auth_mode": "cookies",
            "cookies_path": cpath.to_string_lossy(),
            "device_id": device_id,
            "install_id": install_id,
            "room_id": room.room_id,
            "stream_id": room.stream_id,
            "stream_url": room.stream_url,
            "base_stream_url": room.base_stream_url,
            "stream_key": room.stream_key,
            "share_url": room.stream_share_url,
            "owner_user_id": room.owner_user_id,
            "owner_sec_uid": room.owner_sec_uid,
            "local_proxy_url": listen_url,
            "rtmp_url": listen_url,
            "listen_port": req.listen_port,
            "created_at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            "status": "active",
        });
        atomic_write_json(&sfile, &session_data, Some(0o600)).map_err(|e| e.to_string())?;

        if self.daemonize {
            match self.spawn_detached_daemon(DaemonSessionParams {
                session_id: sid.clone(),
                cookies_path: Some(cpath.clone()),
                room_id: room.room_id.clone(),
                stream_id: room.stream_id.clone(),
                device_id: device_id.clone(),
                install_id: install_id.clone(),
                listen_host: listen_host.clone(),
                listen_port: req.listen_port,
                output_url: room.stream_url.clone(),
                uid: room.owner_user_id.clone(),
                width,
                height,
            })
            .await
            {
                Ok(pid) => {
                    session_data["daemon_pid"] = serde_json::json!(pid);
                    atomic_write_json(&sfile, &session_data, Some(0o600))
                        .map_err(|e| e.to_string())?;
                }
                Err(err) => {
                    self.end_live_room(&sid, Some(&cpath), req.token_file.as_deref())
                        .await;
                    return Err(err);
                }
            }
            return Ok(session_data);
        }

        let xframe = XFrameSign::from_paths(&self.paths);
        let proxy_handle = spawn_sei_proxy(
            SeiProxyConfig {
                ffmpeg_bin: "/usr/bin/ffmpeg".to_string(),
                listen_host: listen_host.clone(),
                listen_port: req.listen_port,
                output_url: room.stream_url.clone(),
                signer_params: SeiSignerParams {
                    uid: room.owner_user_id.clone(),
                    device_id: device_id.clone(),
                    room_id: room.room_id.clone(),
                    aid: "8311".to_string(),
                    width,
                    height,
                },
                listen_timeout_secs: 300,
            },
            xframe,
        );

        if let Err(err) = wait_for_proxy_listening(req.listen_port, &proxy_handle, 12).await {
            proxy_handle.stop();
            self.end_live_room(&sid, Some(&cpath), req.token_file.as_deref())
                .await;
            return Err(err);
        }

        let (hb_stop_tx, hb_stop_rx) = watch::channel(false);
        self.spawn_heartbeat_task(
            sid.clone(),
            room.room_id.clone(),
            room.stream_id.clone(),
            cpath.clone(),
            device_id.clone(),
            install_id.clone(),
            hb_stop_rx,
        );

        if let Ok(mut guard) = self.active_tasks.lock() {
            guard.insert(
                sid.clone(),
                ActiveSessionTasks {
                    proxy: Some(proxy_handle),
                    heartbeat_stop: Some(hb_stop_tx),
                },
            );
        }

        Ok(session_data)
    }

    async fn spawn_detached_daemon(&self, params: DaemonSessionParams) -> Result<u32, String> {
        use std::os::unix::process::CommandExt;

        let exe = std::env::current_exe()
            .map_err(|e| format!("No se pudo resolver current_exe para daemon SEI: {e}"))?;
        let log_path = self.daemon_log_file(&params.session_id);
        let log_out = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| format!("No se pudo abrir daemon.log: {e}"))?;
        let log_err = log_out
            .try_clone()
            .map_err(|e| format!("No se pudo clonar handle de daemon.log: {e}"))?;

        let mut cmd = std::process::Command::new(exe);
        cmd.arg("tiktok-daemon")
            .arg("--session-id")
            .arg(&params.session_id)
            .arg("--room-id")
            .arg(&params.room_id)
            .arg("--stream-id")
            .arg(&params.stream_id)
            .arg("--device-id")
            .arg(&params.device_id)
            .arg("--install-id")
            .arg(&params.install_id)
            .arg("--listen-host")
            .arg(&params.listen_host)
            .arg("--listen-port")
            .arg(params.listen_port.to_string())
            .arg("--output-url")
            .arg(&params.output_url)
            .arg("--uid")
            .arg(&params.uid)
            .arg("--width")
            .arg(params.width.to_string())
            .arg("--height")
            .arg(params.height.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::from(log_out))
            .stderr(std::process::Stdio::from(log_err))
            .process_group(0);
        if let Some(ref cpath) = params.cookies_path {
            cmd.arg("--cookies").arg(cpath);
        }

        let child = cmd
            .spawn()
            .map_err(|e| format!("No se pudo lanzar daemon SEI/heartbeat: {e}"))?;
        let pid = child.id();
        let _ = fs::write(self.daemon_pid_file(&params.session_id), format!("{pid}\n"));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
        while std::time::Instant::now() < deadline {
            if !is_pid_alive(pid) {
                let tail = fs::read_to_string(&log_path)
                    .unwrap_or_default()
                    .lines()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" | ");
                return Err(format!(
                    "Daemon SEI se cerró al iniciar ({})",
                    if tail.is_empty() { "sin detalle" } else { &tail }
                ));
            }
            if is_tcp_listening(params.listen_port) {
                return Ok(pid);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Err(format!(
            "Proxy SEI no abrió el puerto RTMP {} en 12s.",
            params.listen_port
        ))
    }

    /// Runs the detached SEI proxy / transparent RTMP relay + optional heartbeat daemon
    /// (invoked by `projecto-9x tiktok-daemon`).
    pub async fn run_daemon_session(&self, params: DaemonSessionParams) -> Result<(), String> {
        let sid = safe_session_id(&params.session_id);
        let sfile = self.session_file(&sid);
        let is_proxy_only = fs::read_to_string(&sfile)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| v.get("auth_mode").and_then(|m| m.as_str()).map(String::from))
            .is_some_and(|m| m.eq_ignore_ascii_case("proxy_only") || m.eq_ignore_ascii_case("streamlabs"));
        let use_transparent_relay =
            is_proxy_only || (params.room_id.trim().is_empty() && params.uid.trim().is_empty());

        let proxy_handle = if use_transparent_relay {
            spawn_transparent_rtmp_relay(
                "/usr/bin/ffmpeg".to_string(),
                params.listen_host.clone(),
                params.listen_port,
                params.output_url.clone(),
                300,
            )
        } else {
            let xframe = XFrameSign::from_paths(&self.paths);
            spawn_sei_proxy(
                SeiProxyConfig {
                    ffmpeg_bin: "/usr/bin/ffmpeg".to_string(),
                    listen_host: params.listen_host.clone(),
                    listen_port: params.listen_port,
                    output_url: params.output_url.clone(),
                    signer_params: SeiSignerParams {
                        uid: params.uid.clone(),
                        device_id: params.device_id.clone(),
                        room_id: params.room_id.clone(),
                        aid: "8311".to_string(),
                        width: params.width,
                        height: params.height,
                    },
                    listen_timeout_secs: 300,
                },
                xframe,
            )
        };

        let mut hb_stop_tx_opt = None;
        if let Some(cpath) = params.cookies_path.clone()
            && !params.room_id.is_empty()
            && !params.stream_id.is_empty()
        {
            let (hb_stop_tx, hb_stop_rx) = watch::channel(false);
            self.spawn_heartbeat_task(
                sid.clone(),
                params.room_id,
                params.stream_id,
                cpath,
                params.device_id,
                params.install_id,
                hb_stop_rx,
            );
            hb_stop_tx_opt = Some(hb_stop_tx);
        }

        #[cfg(unix)]
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();

        loop {
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {
                    if !sfile.exists() || !proxy_handle.is_alive() {
                        break;
                    }
                }
                _ = tokio::signal::ctrl_c() => {
                    break;
                }
                _ = async {
                    #[cfg(unix)]
                    if let Some(ref mut s) = sigterm {
                        s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                    #[cfg(not(unix))]
                    std::future::pending::<()>().await;
                } => {
                    break;
                }
            }
        }

        proxy_handle.stop();
        if let Some(tx) = hb_stop_tx_opt {
            let _ = tx.send(true);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_heartbeat_task(
        &self,
        session_id: String,
        room_id: String,
        stream_id: String,
        cookies_path: PathBuf,
        device_id: String,
        install_id: String,
        mut stop_rx: watch::Receiver<bool>,
    ) {
        let paths = self.paths.clone();
        let quota = Arc::clone(&self.quota);
        let sfile = self.session_file(&session_id);

        tokio::spawn(async move {
            let Ok(mut stream) = TikTokStreamClient::new(&cookies_path, paths) else {
                return;
            };
            let mut sent_prepare = false;
            let mut consecutive_errors = 0u32;

            while !*stop_rx.borrow() {
                if !sfile.exists() {
                    break;
                }
                let cooldown = quota.rate_limit_wait_seconds();
                if cooldown > 0.0 {
                    let wait = (cooldown as u64 + 1).min(60);
                    tokio::select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(wait)) => {}
                        _ = stop_rx.changed() => break,
                    }
                    continue;
                }

                let res = if !sent_prepare {
                    stream
                        .prepare_stream(&device_id, &install_id, &room_id, &stream_id)
                        .await
                } else {
                    stream
                        .live_heartbeat(&device_id, &install_id, &room_id, &stream_id)
                        .await
                };

                match res {
                    Ok(_) => {
                        sent_prepare = true;
                        consecutive_errors = 0;
                    }
                    Err(err) => {
                        consecutive_errors += 1;
                        let low = err.message.to_ascii_lowercase();
                        if [
                            "not living",
                            "room_close",
                            "ended",
                            "finished",
                            "invalid room",
                            "20003",
                            "30001",
                            "30003",
                        ]
                        .iter()
                        .any(|k| low.contains(k))
                            || consecutive_errors >= 8
                        {
                            break;
                        }
                        let backoff = (2 * consecutive_errors as u64).min(15);
                        tokio::select! {
                            _ = tokio::time::sleep(std::time::Duration::from_secs(backoff)) => {}
                            _ = stop_rx.changed() => break,
                        }
                        continue;
                    }
                }

                let snap = quota.snapshot();
                let interval = compute_heartbeat_interval_sec(Some(&snap), None);
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(interval)) => {}
                    _ = stop_rx.changed() => break,
                }
            }
        });
    }

    pub async fn end_live_room(
        &self,
        session_id: &str,
        cookies_path: Option<&Path>,
        token_file: Option<&Path>,
    ) {
        let sid = safe_session_id(session_id);
        if let Ok(mut guard) = self.active_tasks.lock()
            && let Some(tasks) = guard.remove(&sid)
        {
            if let Some(p) = tasks.proxy {
                p.stop();
            }
            if let Some(tx) = tasks.heartbeat_stop {
                let _ = tx.send(true);
            }
        }

        let sfile = self.session_file(&sid);
        let pid_file = self.daemon_pid_file(&sid);
        if let Ok(raw_pid) = fs::read_to_string(&pid_file)
            && let Ok(pid) = raw_pid.trim().parse::<u32>()
        {
            kill_pid_graceful(pid);
        }
        let _ = fs::remove_file(&pid_file);

        if let Ok(raw) = fs::read_to_string(&sfile)
            && let Ok(data) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            if let Some(pid) = data.get("daemon_pid").and_then(|v| v.as_u64()) {
                kill_pid_graceful(pid as u32);
            }
            let mode = data
                .get("auth_mode")
                .and_then(|v| v.as_str())
                .unwrap_or("cookies");
            let stream_id = data
                .get("stream_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if mode.eq_ignore_ascii_case("streamlabs") {
                let tf = token_file
                    .map(Path::to_path_buf)
                    .or_else(|| data.get("token_file").and_then(|v| v.as_str()).map(PathBuf::from));
                if let Some(tf) = tf
                    && !stream_id.is_empty()
                    && let Ok(tok) = load_token_from_file(&tf)
                    && let Ok(client) = StreamlabsClient::new(&tok, 20)
                {
                    let _ = client.end_stream(stream_id).await;
                }
            } else {
                let room_id = data.get("room_id").and_then(|v| v.as_str()).unwrap_or("");
                let cpath = cookies_path
                    .map(Path::to_path_buf)
                    .or_else(|| data.get("cookies_path").and_then(|v| v.as_str()).map(PathBuf::from));
                let did = data.get("device_id").and_then(|v| v.as_str()).unwrap_or("");
                let iid = data.get("install_id").and_then(|v| v.as_str()).unwrap_or("");
                if let Some(cpath) = cpath
                    && !room_id.is_empty()
                    && !stream_id.is_empty()
                    && let Ok(mut stream) = TikTokStreamClient::new(&cpath, self.paths.clone())
                {
                    let _ = stream.end_stream(did, iid, room_id, stream_id).await;
                }
            }
        }
        let _ = fs::remove_file(&sfile);
    }

    pub async fn cleanup_stale_sessions(&self) -> Vec<String> {
        let mut cleaned = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.queue_root) {
            for entry in entries.flatten() {
                if !entry.path().is_dir() {
                    continue;
                }
                let sid = entry.file_name().to_string_lossy().to_string();
                self.end_live_room(&sid, None, None).await;
                let _ = fs::remove_dir_all(entry.path());
                cleaned.push(sid);
            }
        }
        XFrameSign::prune_disk_cache(&self.paths.tiktok_logs_dir.join("frame_sign_cache.json"));
        cleaned
    }

    pub async fn check_account_safety(
        &self,
        cookies_path: Option<&Path>,
        room_id: &str,
        light: bool,
    ) -> serde_json::Value {
        let Some(cpath) = cookies_path else {
            return serde_json::json!({
                "ok": false,
                "error": "Falta --cookies para consultar infracciones."
            });
        };
        if !cpath.exists() {
            return serde_json::json!({
                "ok": false,
                "error": format!("No existe el archivo de cookies: {}", cpath.display())
            });
        }
        let mut stream = match TikTokStreamClient::new(cpath, self.paths.clone()) {
            Ok(s) => s,
            Err(e) => return serde_json::json!({ "ok": false, "error": e }),
        };
        let (dev_id, inst_id) = get_or_register_device_identity(cpath).await;
        let mut errors: Vec<String> = Vec::new();

        let active_list = match stream.get_eco_violation_list(&dev_id, &inst_id, 0).await {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("active_violations: {e}"));
                serde_json::json!({})
            }
        };
        let standing = match stream
            .get_standing_score(&dev_id, &inst_id, !light, !light, 10)
            .await
        {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("standing_score: {e}"));
                serde_json::json!({})
            }
        };
        let history_list = if !light {
            match stream.get_eco_violation_list(&dev_id, &inst_id, 1).await {
                Ok(v) => v,
                Err(e) => {
                    errors.push(format!("history_violations: {e}"));
                    serde_json::json!({})
                }
            }
        } else {
            serde_json::json!({})
        };

        let mut room_flags = serde_json::json!({
            "community_flagged": false,
            "community_review": false,
            "violations_entrance": false,
        });
        if !room_id.trim().is_empty() && room_id.trim().chars().all(|c| c.is_ascii_digit()) {
            match stream.get_room_info(&dev_id, &inst_id, room_id.trim()).await {
                Ok(rinfo) => {
                    room_flags["community_flagged"] = serde_json::json!(
                        rinfo.pointer("/room_auth/CommunityFlagged").and_then(|v| v.as_bool()).unwrap_or(false)
                    );
                    room_flags["community_review"] = serde_json::json!(
                        rinfo.pointer("/room_auth/CommunityFlaggedReview").and_then(|v| v.as_bool()).unwrap_or(false)
                    );
                    room_flags["violations_entrance"] = serde_json::json!(
                        rinfo.pointer("/perception_info/show_violations_entrance").and_then(|v| v.as_bool()).unwrap_or(false)
                    );
                }
                Err(e) => errors.push(format!("room_info: {e}")),
            }
        }

        let active_count = active_list
            .get("active_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .max(
                active_list
                    .get("server_active_count")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
            );
        let history_count = history_list
            .get("history_count")
            .or_else(|| active_list.get("history_count"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let raw_score = standing.get("user_score").and_then(|v| v.as_i64());
        let tx_total = standing
            .get("transactions_total")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let score_available = raw_score
            .is_some_and(|s| s > 0 || tx_total > 0 || history_count > 0 || active_count > 0);
        let score_val = if score_available { raw_score } else { None };
        let revoked_perms = standing
            .get("revoked_permissions")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let alarm_type = standing
            .get("alarm_type")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);

        let status = if active_count > 0 {
            "active_violation"
        } else if !revoked_perms.is_empty() || alarm_type > 0 {
            "restricted"
        } else if room_flags["community_flagged"].as_bool().unwrap_or(false)
            || room_flags["community_review"].as_bool().unwrap_or(false)
            || room_flags["violations_entrance"].as_bool().unwrap_or(false)
            || score_val.is_some_and(|s| s < 80)
        {
            "warning"
        } else {
            "ok"
        };

        serde_json::json!({
            "ok": true,
            "light": light,
            "checked_at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            "status": status,
            "score": score_val,
            "score_max": 100,
            "score_available": score_available,
            "score_tier": score_tier_label(score_val, score_available),
            "alarm_type": alarm_type,
            "alarm_end_time": standing.get("alarm_end_time").and_then(|v| v.as_i64()).unwrap_or(0),
            "latest_updated_time": standing.get("latest_updated_time").and_then(|v| v.as_i64()).unwrap_or(0),
            "revoked_permissions": revoked_perms,
            "active_count": active_count,
            "history_count": history_count,
            "active_violations": active_list.get("active_records").cloned().unwrap_or_else(|| serde_json::json!([])),
            "history_violations": history_list.get("records").cloned().unwrap_or_else(|| serde_json::json!([])),
            "transactions_total": tx_total,
            "score_transactions": standing.get("transactions").cloned().unwrap_or_else(|| serde_json::json!([])),
            "room_flags": room_flags,
            "errors": errors,
        })
    }

    async fn update_session_live_goal(
        &self,
        session_id: &str,
        cookies: &Path,
        enabled: bool,
        description: &str,
        subgoals: Option<Vec<LiveGoalSubgoal>>,
    ) -> Result<serde_json::Value, String> {
        let file = self.session_file(&safe_session_id(session_id));
        let load = || -> Result<serde_json::Value, String> {
            serde_json::from_slice(&fs::read(&file).map_err(|_| "No existe sesión TikTok activa.")?)
                .map_err(|_| "La sesión TikTok no es válida.".into())
        };
        let session = load()?;
        if session["status"] != "active" || session["auth_mode"] != "cookies"
            || session["cookies_path"].as_str().map(Path::new) != Some(cookies)
        {
            return Err("El LIVE Goal requiere la misma sesión TikTok activa con cookies.".into());
        }
        let room = session["room_id"].as_str().unwrap_or_default();
        let room_id = room.parse::<u64>().ok().filter(|id| *id > 0)
            .ok_or("La sesión no tiene una sala TikTok válida.")?;
        let device = session["device_id"].as_str().filter(|value| !value.is_empty()).ok_or("Falta el dispositivo de la sesión.")?;
        let install = session["install_id"].as_str().unwrap_or_default();
        let owner = session["owner_user_id"].as_str().unwrap_or_default();
        let sec_owner = session["owner_sec_uid"].as_str().unwrap_or_default();
        let mut stream = TikTokStreamClient::new(cookies, self.paths.clone())?;
        let current = stream.get_live_goal(room, owner, sec_owner, device, install).await
            .map_err(|_| "TikTok no confirmó el estado actual del LIVE Goal.")?;
        if current["status_code"].as_i64() != Some(0) {
            return Err("TikTok rechazó la consulta de LIVE Goal.".into());
        }
        let object_id = |value: &serde_json::Value| {
            value["id"].as_u64().or_else(|| value["id_str"].as_str()?.parse().ok()).filter(|id| *id > 0)
        };
        let existing = object_id(&current["data"]["ongoing_goal"]);
        let subgoals = normalize_subgoals(subgoals.or_else(|| serde_json::from_value(session["live_goal_subgoals"].clone()).ok()));
        let description: String = description.trim().chars().take(80).collect();
        let mut goal_id = None;
        if enabled || existing.is_some() {
            let goals = enabled.then(|| subgoals.iter().map(|goal| serde_json::json!(goal)).collect());
            let committed = stream.set_live_goal(&description, goals, room_id, if enabled { 2 } else { 4 }, existing, device, install)
                .await.map_err(|_| "TikTok no confirmó la actualización de LIVE Goal.")?;
            if committed["status_code"].as_i64() != Some(0) {
                return Err("TikTok rechazó la actualización de LIVE Goal.".into());
            }
            if enabled {
                let goal = committed["data"]["goal"].as_object().map(|_| &committed["data"]["goal"]);
                let id = goal.and_then(object_id).or(existing).ok_or("TikTok no devolvió el ID de la meta.")?;
                let sub_id = goal.and_then(|goal| goal["subgoals"].as_array())
                    .and_then(|goals| goals.first()).and_then(object_id);
                let pin = stream.pin_live_goal(room_id, id, sub_id, device, install).await
                    .map_err(|_| "TikTok guardó la meta pero no confirmó que esté fijada.")?;
                if pin["status_code"].as_i64() != Some(0) {
                    return Err("TikTok guardó la meta pero rechazó fijarla.".into());
                }
                goal_id = Some(id.to_string());
            }
        }
        let mut saved = load()?;
        if saved["room_id"] != session["room_id"] || saved["status"] != "active" {
            return Err("La sesión activa cambió durante la actualización.".into());
        }
        saved["live_goal_enabled"] = serde_json::json!(enabled);
        saved["live_goal_ok"] = serde_json::json!(enabled);
        saved["live_goal_pinned"] = serde_json::json!(enabled);
        saved["live_goal_desc"] = serde_json::json!(description);
        saved["live_goal_id"] = serde_json::json!(goal_id);
        saved["live_goal_subgoals"] = serde_json::json!(subgoals);
        atomic_write_json(&file, &saved, Some(0o600)).map_err(|_| "No se pudo guardar el estado de LIVE Goal.")?;
        Ok(serde_json::json!({
            "ok": true, "roomId": room, "liveGoalOk": enabled,
            "liveGoalPinned": enabled, "liveGoalId": goal_id,
            "liveGoalCancelled": !enabled
        }))
    }

    pub fn get_session_status(&self, session_id: &str) -> serde_json::Value {
        let sid = safe_session_id(session_id);
        let sfile = self.session_file(&sid);
        let in_proc_alive = self
            .active_tasks
            .lock()
            .ok()
            .and_then(|g| g.get(&sid).and_then(|t| t.proxy.as_ref().map(|p| p.is_alive())))
            .unwrap_or(false);
        let daemon_alive = fs::read_to_string(self.daemon_pid_file(&sid))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .is_some_and(is_pid_alive);
        let proxy_alive = in_proc_alive || daemon_alive;
        if let Ok(raw) = fs::read_to_string(&sfile)
            && let Ok(mut data) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            data["proxy_alive"] = serde_json::json!(proxy_alive);
            return data;
        }
        serde_json::json!({
            "status": "no_active_session",
            "proxy_alive": false,
            "heartbeat_alive": false,
            "listen_port_open": false,
        })
    }

    pub fn get_quota_snapshot(&self) -> serde_json::Value {
        let snap = self.quota.snapshot();
        let interval = compute_heartbeat_interval_sec(Some(&snap), None);
        serde_json::json!({
            "quota": snap,
            "heartbeat_interval_sec": interval,
        })
    }

    /// CLI-compatible dispatcher matching every `p9x-vpnd` allowlisted flag in `#8`.
    pub async fn run_cli_args(&self, args: &[String]) -> Result<serde_json::Value, String> {
        let has_flag = |f: &str| args.iter().any(|a| a == f);
        let get_val = |f: &str| -> Option<String> {
            args.iter()
                .position(|a| a == f)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };

        let cookies = get_val("--cookies").map(PathBuf::from);
        let token_file = get_val("--token-file").map(PathBuf::from);
        let session_id = get_val("--session-id").unwrap_or_else(|| "default".into());
        let handle = get_val("--handle");
        let auth_mode = get_val("--auth-mode").unwrap_or_else(|| "cookies".into());

        if has_flag("--cleanup-stale") {
            let cleaned = self.cleanup_stale_sessions().await;
            return Ok(serde_json::json!({ "cleaned": cleaned }));
        }
        if has_flag("--quota") {
            return Ok(self.get_quota_snapshot());
        }
        if has_flag("--streamlabs-auth-start") {
            let pair = generate_pkce_pair(None);
            return Ok(serde_json::json!({
                "ok": true,
                "code_verifier": pair.code_verifier,
                "code_challenge": pair.code_challenge,
                "port": pair.port,
                "auth_url": pair.auth_url,
            }));
        }
        if has_flag("--streamlabs-auth-exchange") {
            let code = get_val("--code").unwrap_or_default();
            let verifier = get_val("--verifier").unwrap_or_default();
            let token = exchange_code_for_token(&code, &verifier, 20)
                .await
                .map_err(|e| e.to_string())?;
            return Ok(serde_json::json!({ "ok": true, "oauth_token": token }));
        }
        if has_flag("--streamlabs-categories") {
            let tf = token_file
                .as_ref()
                .ok_or_else(|| "Falta --token-file para buscar categorías de Streamlabs.".to_string())?;
            let token = load_token_from_file(tf).map_err(|e| e.to_string())?;
            let cats = StreamlabsClient::new(&token, 20)
                .map_err(|e| e.to_string())?
                .search_categories(&get_val("--query").unwrap_or_default())
                .await
                .map_err(|e| e.to_string())?;
            return Ok(serde_json::json!({ "ok": true, "categories": cats }));
        }
        if has_flag("--public-stats") {
            let h = handle.as_deref().unwrap_or("").trim().trim_start_matches('@');
            return match fetch_public_profile_stats(h, cookies.as_deref()).await {
                Some(stats) => Ok(serde_json::json!({
                    "valid": true,
                    "authenticated": false,
                    "can_stream": false,
                    "account": h,
                    "followers_count": stats.followers_count,
                    "following_count": stats.following_count,
                    "likes_count": stats.likes_count,
                    "videos_count": stats.videos_count,
                    "status_text": format!("Perfil verificado ({} seguidores)", stats.followers_count),
                })),
                None => Ok(serde_json::json!({
                    "valid": false,
                    "authenticated": false,
                    "can_stream": false,
                    "account": h,
                    "status_text": "No se pudo leer el perfil de TikTok",
                    "error": format!("No se encontró el conteo de seguidores para @{h}"),
                })),
            };
        }
        if has_flag("--verify") {
            return Ok(self
                .verify_session(
                    cookies.as_deref(),
                    handle.as_deref(),
                    &auth_mode,
                    token_file.as_deref(),
                )
                .await);
        }
        if has_flag("--set-live-goal") || has_flag("--cancel-live-goal") {
            let cookies = cookies.as_deref().ok_or("Falta la sesión TikTok.")?;
            let description = get_val("--live-goal-desc").unwrap_or_default();
            let subgoals = get_val("--live-goal-subgoals")
                .map(|raw| serde_json::from_str(&raw).map_err(|_| "Submetas LIVE Goal inválidas."))
                .transpose()?;
            return self.update_session_live_goal(&session_id, cookies, !has_flag("--cancel-live-goal"), &description, subgoals).await;
        }
        if has_flag("--check-violations") {
            let light = has_flag("--light")
                || matches!(
                    get_val("--light-mode").as_deref(),
                    Some("1" | "true" | "yes")
                );
            let room_id = get_val("--room-id").unwrap_or_default();
            return Ok(self
                .check_account_safety(cookies.as_deref(), &room_id, light)
                .await);
        }
        if let Some(output_url) = get_val("--proxy-only") {
            let listen_host = get_val("--listen-host").unwrap_or_else(|| "127.0.0.1".into());
            let listen_port = get_val("--listen-port")
                .and_then(|v| v.parse().ok())
                .unwrap_or(19350);
            let listen_url = format!("rtmp://{}:{}/live/obs", listen_host.trim(), listen_port);
            let sid = safe_session_id(&session_id);
            self.end_live_room(&sid, None, None).await;
            let sfile = self.session_file(&sid);
            let mut session_data = serde_json::json!({
                "session_id": sid,
                "auth_mode": "proxy_only",
                "stream_url": output_url,
                "local_proxy_url": listen_url,
                "rtmp_url": listen_url,
                "listen_port": listen_port,
                "status": "active",
            });
            atomic_write_json(&sfile, &session_data, Some(0o600)).map_err(|e| e.to_string())?;
            let (width, height) = get_val("--resolution")
                .unwrap_or_else(|| "1080x1920".into())
                .split_once('x')
                .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
                .unwrap_or((1080, 1920));
            if self.daemonize {
                match self
                    .spawn_detached_daemon(DaemonSessionParams {
                        session_id: sid.clone(),
                        cookies_path: cookies,
                        room_id: String::new(),
                        stream_id: String::new(),
                        device_id: String::new(),
                        install_id: String::new(),
                        listen_host,
                        listen_port,
                        output_url,
                        uid: String::new(),
                        width,
                        height,
                    })
                    .await
                {
                    Ok(pid) => {
                        session_data["daemon_pid"] = serde_json::json!(pid);
                        atomic_write_json(&sfile, &session_data, Some(0o600))
                            .map_err(|e| e.to_string())?;
                    }
                    Err(err) => {
                        self.end_live_room(&sid, None, None).await;
                        return Err(err);
                    }
                }
            } else {
                let proxy_handle = spawn_transparent_rtmp_relay(
                    "/usr/bin/ffmpeg".to_string(),
                    listen_host,
                    listen_port,
                    output_url,
                    300,
                );
                if let Err(err) = wait_for_proxy_listening(listen_port, &proxy_handle, 12).await {
                    proxy_handle.stop();
                    let _ = fs::remove_file(&sfile);
                    return Err(err);
                }
                if let Ok(mut guard) = self.active_tasks.lock() {
                    guard.insert(
                        sid,
                        ActiveSessionTasks {
                            proxy: Some(proxy_handle),
                            heartbeat_stop: None,
                        },
                    );
                }
            }
            return Ok(session_data);
        }
        if has_flag("--create") {
            let req = CreateRoomRequest {
                title: get_val("--title")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "En Vivo ahora | Gaming y Comunidad".into()),
                topic_id: get_val("--topic").unwrap_or_else(|| "5".into()),
                cookies_path: cookies,
                session_id,
                listen_port: get_val("--listen-port")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(19350),
                listen_host: get_val("--listen-host").unwrap_or_else(|| "127.0.0.1".into()),
                fps: get_val("--fps").and_then(|v| v.parse().ok()).unwrap_or(30),
                resolution: get_val("--resolution").unwrap_or_else(|| "1080x1920".into()),
                auth_mode,
                token_file,
                category: get_val("--category").unwrap_or_default(),
                audience_type: get_val("--audience-type").unwrap_or_else(|| "0".into()),
                live_goal_desc: get_val("--live-goal-desc").unwrap_or_default(),
                live_goal_subgoals: get_val("--live-goal-subgoals")
                    .and_then(|s| serde_json::from_str(&s).ok()),
            };
            return self.create_live_room(req).await;
        }
        if has_flag("--end") {
            self.end_live_room(&session_id, cookies.as_deref(), token_file.as_deref())
                .await;
            return Ok(serde_json::json!({
                "status": "ended",
                "session_id": safe_session_id(&session_id),
            }));
        }
        if has_flag("--status") {
            return Ok(self.get_session_status(&session_id));
        }

        Err("Modo CLI de p9x-tiktok no reconocido o sin flags de acción.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_heartbeat_interval_and_helpers() {
        assert_eq!(safe_session_id("slot/1@foo!"), "slot1foo");
        assert_eq!(safe_session_id(""), "default");
        assert_eq!(score_tier_label(Some(95), true), "Excelente");
        assert_eq!(score_tier_label(Some(70), true), "Atención");
        assert_eq!(score_tier_label(Some(95), false), "Sin historial");

        assert_eq!(compute_heartbeat_interval_sec(None, Some(20)), 20);
        let low = RapidApiQuotaData {
            limit: Some(5000),
            remaining: Some(150),
            ..Default::default()
        };
        assert_eq!(compute_heartbeat_interval_sec(Some(&low), Some(20)), 40);

        let sgs = normalize_subgoals(None);
        assert_eq!(sgs.len(), 3);
        assert_eq!(sgs[0].id, 5655);
    }
}
