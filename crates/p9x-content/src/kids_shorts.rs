//! Kids Shorts Bridge — YouTube Shorts channel management, OAuth2 PKCE flow,
//! Zendriver fallback cookies, video gallery, disk cleanup, schedule management,
//! and pluggable YouTube upload hooks.
//!
//! Port of `kids_shorts_bridge.js`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{Local, Timelike, Utc};
use p9x_core::{
    AppPaths, EventBus, P9xError, P9xResult, atomic_write_json, local_date_key, mask_secret,
    parse_cookies_input,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const KIDS_SHORTS_DEFAULT_BASE_DIR: &str = "/home/hades/youtube_shorts_basura";

const YT_AUTH_COOKIE_NAMES: &[&str] = &[
    "SID",
    "HSID",
    "SSID",
    "APISID",
    "SAPISID",
    "__Secure-1PSID",
    "__Secure-3PSID",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KidsChannelMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub niche: &'static str,
    pub voice: &'static str,
    pub accent: &'static str,
}

pub const KIDS_SHORTS_CHANNELS: &[KidsChannelMeta] = &[
    KidsChannelMeta {
        id: "hades",
        name: "Hades",
        niche: "Terror & Lore (FNAF · Doors · Poppy · Banban)",
        voice: "qwen3:ryan:fear",
        accent: "#ef4444",
    },
    KidsChannelMeta {
        id: "angel",
        name: "Angel",
        niche: "Retos & Speedrun (Minecraft · Brawl · Fortnite · Roblox)",
        voice: "qwen3:aiden:joy",
        accent: "#38bdf8",
    },
    KidsChannelMeta {
        id: "itskacks",
        name: "Itskacks",
        niche: "Misterio & Cartoon (Digital Circus · Rainbow · Among Us)",
        voice: "qwen3:vivian:joy",
        accent: "#c084fc",
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KidsTemplateMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
}

pub const KIDS_SHORTS_TEMPLATES: &[KidsTemplateMeta] = &[
    KidsTemplateMeta { id: "mystery_doors", label: "Puertas Misteriosas", desc: "Puerta ganadora 1/2/3 + 2 monstruos trampa" },
    KidsTemplateMeta { id: "who_is_impostor", label: "¿Quién es el Impostor?", desc: "4 celdas numeradas + pista visual" },
    KidsTemplateMeta { id: "would_you_rather", label: "¿Qué Prefieres?", desc: "Dilema gamer con barras de porcentaje" },
    KidsTemplateMeta { id: "pause_challenge", label: "Reto de Pausa", desc: "Ruleta multi-velocidad con personaje objetivo" },
    KidsTemplateMeta { id: "trivia_quiz", label: "Trivia Gamer A/B/C", desc: "Pregunta por dificultad + reloj y revelación" },
    KidsTemplateMeta { id: "memory_challenge", label: "Test de Memoria", desc: "3 fases: Memoriza → Puertas → Revelación" },
    KidsTemplateMeta { id: "shadow_guess", label: "¿Quién es la Sombra?", desc: "Silueta neón + escáner láser + opciones A/B/C" },
    KidsTemplateMeta { id: "power_battle", label: "Batalla de Poder 1v1", desc: "Escudos hexagonales + barras de poder animadas" },
    KidsTemplateMeta { id: "odd_one_out", label: "Encuentra al Intruso 3x3", desc: "Cuadrícula 3x3 con escáner + zoom al intruso" },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSlot {
    pub time: String,
    pub account: String,
    #[serde(default)]
    pub template: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

pub fn default_kids_schedule() -> Vec<ScheduleSlot> {
    let rows = [
        ("09:10", "hades"),
        ("10:45", "angel"),
        ("12:20", "itskacks"),
        ("14:05", "hades"),
        ("15:50", "angel"),
        ("17:35", "itskacks"),
        ("19:20", "hades"),
        ("21:05", "angel"),
        ("22:40", "itskacks"),
    ];
    rows.into_iter()
        .map(|(t, a)| ScheduleSlot {
            time: t.to_string(),
            account: a.to_string(),
            template: String::new(),
            enabled: true,
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsShortsSettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub auto_upload: bool,
    #[serde(default = "default_max_videos")]
    pub max_output_videos: usize,
    #[serde(default = "default_jitter")]
    pub jitter_min: u32,
    #[serde(default = "default_gap")]
    pub min_global_gap_min: u32,
    #[serde(default = "default_kids_schedule")]
    pub schedule: Vec<ScheduleSlot>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_max_videos() -> usize {
    35
}
fn default_jitter() -> u32 {
    14
}
fn default_gap() -> u32 {
    25
}

impl Default for KidsShortsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_upload: true,
            max_output_videos: 35,
            jitter_min: 14,
            min_global_gap_min: 25,
            schedule: default_kids_schedule(),
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct YouTubeChannelOAuth {
    #[serde(default)]
    pub channel_name: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub oauth_expired: bool,
    #[serde(default)]
    pub last_oauth_error: String,
    #[serde(default)]
    pub quota_blocked_until: String,
    #[serde(default)]
    pub last_quota_error: String,
    #[serde(default)]
    pub token_refreshed_at: String,
    #[serde(default)]
    pub youtube_channel_id: String,
    #[serde(default)]
    pub youtube_title: String,
    #[serde(default)]
    pub youtube_handle: String,
    #[serde(default)]
    pub subscriber_count: Option<u64>,
    #[serde(default)]
    pub verified_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GoogleAppEntry {
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default = "default_client_type")]
    pub client_type: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChannelOAuthPatch {
    pub channel_name: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub clear: bool,
}

fn default_client_type() -> String {
    "installed".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsVideoItem {
    pub filename: String,
    pub video_url: String,
    pub thumb_url: String,
    pub size_mb: f64,
    pub created_at: String,
    pub title: String,
    pub account: String,
    pub template: String,
    pub character: String,
    pub duration: f64,
    pub upload_status: String,
    pub youtube_video_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsLogEntry {
    pub ts: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone)]
struct PendingOAuthFlow {
    channel_id: String,
    code_verifier: String,
    redirect_uri: String,
    client_id: String,
    client_secret: String,
    created_at: Instant,
}

/// Optional async hook for Zendriver-based YouTube Studio cookie verification & upload
/// (wired by `p9x-server` to `p9x-stealth::youtube_uploader` in Stage 2C).
pub trait YouTubeZendriverHook: Send + Sync {
    fn verify_cookies<'a>(
        &'a self,
        cookies_path: &'a Path,
    ) -> Pin<Box<dyn Future<Output = P9xResult<serde_json::Value>> + Send + 'a>>;

    fn upload_video<'a>(
        &'a self,
        cookies_path: &'a Path,
        video_path: &'a Path,
        title: &'a str,
        description: &'a str,
    ) -> Pin<Box<dyn Future<Output = P9xResult<serde_json::Value>> + Send + 'a>>;
}

fn is_valid_channel(cid: &str) -> bool {
    KIDS_SHORTS_CHANNELS.iter().any(|c| c.id == cid)
}

#[derive(Debug)]
struct InnerKids {
    settings: KidsShortsSettings,
    is_producing: bool,
    current_job: Option<serde_json::Value>,
    last_result: Option<serde_json::Value>,
    logs: Vec<KidsLogEntry>,
    pending_oauth: HashMap<String, PendingOAuthFlow>,
    triggered_slots_today: HashSet<String>,
    triggered_slots_date: String,
    last_scheduled_run: Option<Instant>,
}

#[derive(Clone)]
pub struct KidsShortsBridge {
    pub base_dir: PathBuf,
    worker_path: PathBuf,
    worker_gate: Arc<tokio::sync::Mutex<()>>,
    trending_gate: Arc<tokio::sync::Mutex<()>>,
    pub zendriver_data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub output_dir: PathBuf,
    pub oauth_file: PathBuf,
    pub settings_file: PathBuf,
    pub trending_file: PathBuf,
    bus: EventBus,
    http: reqwest::Client,
    zendriver_hook: Option<Arc<dyn YouTubeZendriverHook>>,
    inner: Arc<Mutex<InnerKids>>,
}

impl KidsShortsBridge {
    pub fn new(
        paths: &AppPaths,
        bus: EventBus,
        zendriver_hook: Option<Arc<dyn YouTubeZendriverHook>>,
    ) -> Self {
        let base_dir = paths.kids_shorts_base_dir.clone();
        let config_dir = base_dir.join("config");
        let data_dir = base_dir.join("data");
        let output_dir = base_dir.join("output");
        let oauth_file = config_dir.join("youtube_accounts.json");
        let settings_file = config_dir.join("engine_settings.json");
        let trending_file = data_dir.join("trending_characters.json");

        let settings = std::fs::read_to_string(&settings_file)
            .ok()
            .and_then(|s| serde_json::from_str::<KidsShortsSettings>(&s).ok())
            .unwrap_or_default();

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default();

        Self {
            base_dir,
            worker_path: paths.root.join("kids_shorts_worker.mjs"),
            worker_gate: Arc::new(tokio::sync::Mutex::new(())),
            trending_gate: Arc::new(tokio::sync::Mutex::new(())),
            zendriver_data_dir: paths.data_dir.clone(),
            config_dir,
            data_dir,
            output_dir,
            oauth_file,
            settings_file,
            trending_file,
            bus,
            http,
            zendriver_hook,
            inner: Arc::new(Mutex::new(InnerKids {
                settings,
                is_producing: false,
                current_job: None,
                last_result: None,
                logs: Vec::new(),
                pending_oauth: HashMap::new(),
                triggered_slots_today: HashSet::new(),
                triggered_slots_date: String::new(),
                last_scheduled_run: None,
            })),
        }
    }

    fn push_log(&self, level: &str, message: &str) {
        let entry = KidsLogEntry {
            ts: Utc::now().to_rfc3339(),
            level: level.to_string(),
            message: message.to_string(),
        };
        {
            let mut g = self.inner.lock().unwrap();
            g.logs.push(entry.clone());
            if g.logs.len() > 100 {
                g.logs.remove(0);
            }
        }
        if let Ok(v) = serde_json::to_value(&entry) {
            self.bus.emit("kids_shorts_log", v);
        }
    }

    pub fn update_settings(&self, patch: serde_json::Value) -> P9xResult<KidsShortsSettings> {
        let saved = {
            let mut g = self.inner.lock().unwrap();
            if let Some(v) = patch.get("enabled").and_then(|x| x.as_bool()) {
                g.settings.enabled = v;
            }
            if let Some(v) = patch.get("autoUpload").and_then(|x| x.as_bool()) {
                g.settings.auto_upload = v;
            }
            if let Some(v) = patch.get("maxOutputVideos").and_then(|x| x.as_u64()) {
                g.settings.max_output_videos = (v as usize).clamp(5, 100);
            }
            if let Some(v) = patch.get("jitterMin").and_then(|x| x.as_u64()) {
                g.settings.jitter_min = (v as u32).min(30);
            }
            if let Some(v) = patch.get("minGlobalGapMin").and_then(|x| x.as_u64()) {
                g.settings.min_global_gap_min = (v as u32).min(120);
            }
            if let Some(sched) = patch.get("schedule")
                && let Ok(mut list) = serde_json::from_value::<Vec<ScheduleSlot>>(sched.clone())
            {
                list.retain(|s| s.time.len() == 5 && is_valid_channel(&s.account));
                list.sort_by(|a, b| a.time.cmp(&b.time));
                g.settings.schedule = list;
            }
            std::fs::create_dir_all(&self.config_dir)?;
            atomic_write_json(&self.settings_file, &g.settings, None)?;
            g.settings.clone()
        };
        self.push_log(
            "info",
            &format!(
                "Configuración Kids Shorts guardada (auto={}, slots={}).",
                if saved.enabled { "ON" } else { "PAUSA" },
                saved.schedule.len()
            ),
        );
        self.emit_state();
        Ok(saved)
    }

    fn read_oauth_raw(&self) -> serde_json::Map<String, serde_json::Value> {
        std::fs::read_to_string(&self.oauth_file)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&s).ok())
            .unwrap_or_default()
    }

    fn write_oauth_raw(&self, raw: &serde_json::Map<String, serde_json::Value>) -> P9xResult<()> {
        std::fs::create_dir_all(&self.config_dir)?;
        atomic_write_json(&self.oauth_file, raw, Some(0o600))
    }

    pub fn get_google_app_summary(&self) -> serde_json::Value {
        let raw = self.read_oauth_raw();
        let app = raw.get("_google_app").and_then(|v| v.as_object());
        let cid = app
            .and_then(|a| a.get("client_id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let csec = app
            .and_then(|a| a.get("client_secret"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let ctype = app
            .and_then(|a| a.get("client_type"))
            .and_then(|v| v.as_str())
            .unwrap_or("installed");
        serde_json::json!({
            "configured": !cid.is_empty() && !csec.is_empty(),
            "clientIdMasked": mask_secret(cid),
            "hasClientSecret": !csec.is_empty(),
            "clientType": ctype,
        })
    }

    pub fn save_google_app_credentials(
        &self,
        raw_json: Option<&str>,
        client_id: Option<&str>,
        client_secret: Option<&str>,
        clear: bool,
    ) -> P9xResult<serde_json::Value> {
        let guard = self.inner.lock().unwrap();
        let mut raw = self.read_oauth_for_edit()?;
        if clear {
            raw.remove("_google_app");
            self.write_oauth_raw(&raw)?;
            drop(guard);
            self.push_log("info", "Credenciales de Google App limpiadas.");
            self.emit_state();
            return Ok(self.get_google_app_summary());
        }

        let mut next_cid = client_id.unwrap_or("").trim().to_string();
        let mut next_csec = client_secret.unwrap_or("").trim().to_string();
        let mut next_type = "installed".to_string();

        if let Some(rj) = raw_json.map(str::trim).filter(|s| !s.is_empty()) {
            let parsed: serde_json::Value = serde_json::from_str(rj).map_err(|_| {
                P9xError::BadRequest("El archivo client_secret.json no es un JSON válido.".into())
            })?;
            let root = parsed
                .get("installed")
                .or_else(|| parsed.get("web"))
                .unwrap_or(&parsed);
            next_cid = root
                .get("client_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            next_csec = root
                .get("client_secret")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if parsed.get("web").is_some() {
                next_type = "web".to_string();
            }
        }

        if let Some(prev) = raw.get("_google_app").and_then(|v| v.as_object()) {
            if next_cid.is_empty() || next_cid.contains("****") {
                next_cid = prev
                    .get("client_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            if next_csec.is_empty() || next_csec.contains("****") {
                next_csec = prev
                    .get("client_secret")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
        }
        if next_cid.is_empty() || next_csec.is_empty() {
            return Err(P9xError::BadRequest(
                "Debes indicar Client ID y Client Secret (o subir client_secret.json).".into(),
            ));
        }

        raw.insert(
            "_google_app".to_string(),
            serde_json::json!({
                "client_id": next_cid,
                "client_secret": next_csec,
                "client_type": next_type,
            }),
        );
        self.write_oauth_raw(&raw)?;
        drop(guard);
        self.push_log("info", "App de Google YouTube configurada.");
        self.emit_state();
        Ok(self.get_google_app_summary())
    }

    pub fn zendriver_cookies_path(&self, channel_id: &str) -> P9xResult<PathBuf> {
        let cid = channel_id.trim().to_lowercase();
        if !is_valid_channel(&cid) {
            return Err(P9xError::BadRequest(
                "Canal YouTube inválido (usa hades, angel o itskacks).".into(),
            ));
        }
        Ok(self
            .zendriver_data_dir
            .join(format!("youtube_cookies_{cid}.json")))
    }

    pub fn save_zendriver_cookies(
        &self,
        channel_id: &str,
        raw_input: &str,
    ) -> P9xResult<serde_json::Value> {
        let cid = channel_id.trim().to_lowercase();
        let path = self.zendriver_cookies_path(&cid)?;
        let parsed = parse_cookies_input(raw_input, ".youtube.com")?;
        let has_auth = parsed
            .iter()
            .any(|c| YT_AUTH_COOKIE_NAMES.contains(&c.name.as_str()) && !c.value.is_empty());
        if !has_auth {
            return Err(P9xError::BadRequest(
                "Las cookies deben incluir sesión activa de Google/YouTube (SID, SAPISID o __Secure-3PSID)."
                    .into(),
            ));
        }
        atomic_write_json(
            &path,
            &serde_json::json!({
                "cookies": parsed,
                "updatedAt": Utc::now().to_rfc3339(),
            }),
            Some(0o600),
        )?;
        self.push_log(
            "ok",
            &format!(
                "Cookies Zendriver guardadas para '{cid}' ({} cookies).",
                parsed.len()
            ),
        );
        self.emit_state();
        Ok(serde_json::json!({ "ok": true, "channelId": cid, "count": parsed.len() }))
    }

    pub fn delete_zendriver_cookies(&self, channel_id: &str) -> P9xResult<serde_json::Value> {
        let cid = channel_id.trim().to_lowercase();
        let path = self.zendriver_cookies_path(&cid)?;
        if path.exists() {
            let _ = std::fs::remove_file(&path);
            self.push_log("info", &format!("Cookies Zendriver eliminadas para '{cid}'."));
        }
        self.emit_state();
        Ok(serde_json::json!({ "ok": true, "channelId": cid }))
    }

    pub async fn verify_zendriver_cookies(&self, channel_id: &str) -> P9xResult<serde_json::Value> {
        let cid = channel_id.trim().to_lowercase();
        let path = self.zendriver_cookies_path(&cid)?;
        if !path.exists() {
            return Err(P9xError::NotFound(format!(
                "No hay cookies Zendriver guardadas para '{cid}'."
            )));
        }
        let Some(ref hook) = self.zendriver_hook else {
            return Err(P9xError::ServiceUnavailable(
                "Verificador Zendriver no está conectado en este runtime.".into(),
            ));
        };
        let res = hook.verify_cookies(&path).await?;
        self.emit_state();
        Ok(res)
    }

    pub fn start_youtube_oauth(
        &self,
        channel_id: &str,
        redirect_uri: Option<&str>,
    ) -> P9xResult<serde_json::Value> {
        let cid = channel_id.trim().to_lowercase();
        if !is_valid_channel(&cid) {
            return Err(P9xError::BadRequest(
                "Canal YouTube Kids Shorts inválido.".into(),
            ));
        }
        let mut guard = self.inner.lock().unwrap();
        let raw = self.read_oauth_for_edit()?;
        let ch_entry = raw.get(&cid).and_then(|v| v.as_object());
        let app_cfg = raw.get("_google_app").and_then(|v| v.as_object());
        let client_id = ch_entry
            .and_then(|c| c.get("client_id"))
            .and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty())
            .or_else(|| app_cfg.and_then(|a| a.get("client_id")).and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim()
            .to_string();
        let client_secret = ch_entry
            .and_then(|c| c.get("client_secret"))
            .and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty())
            .or_else(|| app_cfg.and_then(|a| a.get("client_secret")).and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim()
            .to_string();
        if client_id.is_empty() || client_secret.is_empty() {
            return Err(P9xError::BadRequest(
                "Primero guarda tu App de Google (Client ID + Secret).".into(),
            ));
        }

        let clean_redir = redirect_uri
            .map(str::trim)
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .unwrap_or("http://127.0.0.1:9090/oauth/youtube/callback")
            .to_string();

        let mut verifier_bytes = [0_u8; 32];
        rand::thread_rng().fill_bytes(&mut verifier_bytes);
        let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
        let challenge_hash = Sha256::digest(code_verifier.as_bytes());
        let code_challenge = URL_SAFE_NO_PAD.encode(challenge_hash);
        let state = uuid::Uuid::new_v4().simple().to_string();

        guard.pending_oauth
            .retain(|_, v| v.created_at.elapsed() < Duration::from_secs(15 * 60));
        guard.pending_oauth.insert(
            state.clone(),
            PendingOAuthFlow {
                channel_id: cid.clone(),
                code_verifier,
                redirect_uri: clean_redir.clone(),
                client_id: client_id.clone(),
                client_secret,
                created_at: Instant::now(),
            },
        );
        drop(guard);

        let scope = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.force-ssl https://www.googleapis.com/auth/youtube.readonly";
        let auth_url = url::Url::parse_with_params(
            "https://accounts.google.com/o/oauth2/v2/auth",
            &[
                ("client_id", client_id.as_str()),
                ("redirect_uri", clean_redir.as_str()),
                ("response_type", "code"),
                ("scope", scope),
                ("access_type", "offline"),
                ("prompt", "consent select_account"),
                ("include_granted_scopes", "true"),
                ("code_challenge", code_challenge.as_str()),
                ("code_challenge_method", "S256"),
                ("state", state.as_str()),
            ],
        )
        .map(|u| u.to_string())
        .unwrap_or_default();

        Ok(serde_json::json!({
            "ok": true,
            "channelId": cid,
            "state": state,
            "redirectUri": clean_redir,
            "authUrl": auth_url,
        }))
    }

    pub async fn complete_youtube_oauth(
        &self,
        code_or_url: &str,
        state: Option<&str>,
        channel_id: Option<&str>,
    ) -> P9xResult<serde_json::Value> {
        let raw_in = code_or_url.trim();
        if raw_in.is_empty() {
            return Err(P9xError::BadRequest(
                "Falta el código OAuth o la URL de retorno de Google.".into(),
            ));
        }

        let mut code = raw_in.to_string();
        let mut parsed_state = state.unwrap_or("").trim().to_string();
        if raw_in.contains("://") || raw_in.contains('?') || raw_in.contains("code=") {
            let full = if raw_in.starts_with("http") {
                raw_in.to_string()
            } else {
                format!(
                    "http://localhost/{}",
                    if raw_in.starts_with('?') {
                        raw_in.to_string()
                    } else {
                        format!("?{raw_in}")
                    }
                )
            };
            if let Ok(u) = url::Url::parse(&full) {
                for (k, v) in u.query_pairs() {
                    if k == "error" && !v.is_empty() {
                        return Err(P9xError::BadRequest(format!(
                            "Google rechazó la autorización: {v}"
                        )));
                    }
                    if k == "code" {
                        code = v.to_string();
                    }
                    if k == "state" && parsed_state.is_empty() {
                        parsed_state = v.to_string();
                    }
                }
            }
        }

        let (flow, previous) = {
            let mut g = self.inner.lock().unwrap();
            g.pending_oauth
                .retain(|_, v| v.created_at.elapsed() < Duration::from_secs(15 * 60));
            let flow = if !parsed_state.is_empty() {
                let requested = channel_id.map(|id| id.trim().to_ascii_lowercase());
                if !g.pending_oauth.get(&parsed_state).is_some_and(|flow|
                    requested.as_ref().is_none_or(|id| *id == flow.channel_id))
                {
                    return Err(P9xError::BadRequest("La sesión OAuth expiró o no coincide.".into()));
                }
                g.pending_oauth.remove(&parsed_state).expect("validated OAuth state")
            } else if let Some(req_ch) = channel_id.map(|s| s.trim().to_lowercase()) {
                let key = g
                    .pending_oauth
                    .iter()
                    .filter(|(_, v)| v.channel_id == req_ch)
                    .max_by_key(|(_, v)| v.created_at)
                    .map(|(k, _)| k.clone());
                key.and_then(|k| g.pending_oauth.remove(&k)).ok_or_else(|| {
                    P9xError::BadRequest(
                        "La sesión OAuth expiró. Pulsa \"Conectar con Google\" de nuevo.".into(),
                    )
                })?
            } else {
                return Err(P9xError::BadRequest(
                    "La sesión OAuth expiró o no coincide.".into(),
                ));
            };
            let previous = self.read_oauth_for_edit()?.remove(&flow.channel_id);
            (flow, previous)
        };

        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("code", code.as_str()),
                ("client_id", flow.client_id.as_str()),
                ("client_secret", flow.client_secret.as_str()),
                ("redirect_uri", flow.redirect_uri.as_str()),
                ("grant_type", "authorization_code"),
                ("code_verifier", flow.code_verifier.as_str()),
            ])
            .timeout(Duration::from_secs(20))
            .send()
            .await?;
        let ok = resp.status().is_success();
        let tok_data: serde_json::Value = resp.json().await.unwrap_or_default();
        let access_token = tok_data
            .get("access_token")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !ok || access_token.is_empty() {
            let msg = tok_data
                .get("error_description")
                .or_else(|| tok_data.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("token exchange falló");
            return Err(P9xError::BadRequest(format!(
                "Google no entregó el token: {msg}"
            )));
        }

        {
        let _guard = self.inner.lock().unwrap();
        let mut raw = self.read_oauth_for_edit()?;
        if raw.get(&flow.channel_id) != previous.as_ref() {
            return Err(P9xError::Conflict("Las credenciales cambiaron durante la conexión.".into()));
        }
        let prev_refresh = raw
            .get(&flow.channel_id)
            .and_then(|v| v.get("refresh_token"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let refresh_token = tok_data
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .filter(|s| !s.is_empty())
            .unwrap_or(prev_refresh);

        let current = raw.entry(flow.channel_id.clone()).or_insert_with(|| serde_json::json!({
            "channel_name": flow.channel_id,
        })).as_object_mut().ok_or_else(|| P9xError::BadRequest("Registro OAuth inválido.".into()))?;
        current.extend(
            serde_json::json!({
                "client_id": flow.client_id,
                "client_secret": flow.client_secret,
                "refresh_token": refresh_token,
                "access_token": access_token,
                "oauth_expired": false,
                "last_oauth_error": "",
                "token_refreshed_at": Utc::now().to_rfc3339(),
                "verified_at": "",
                "youtube_channel_id": "",
                "youtube_title": "",
                "youtube_handle": "",
                "subscriber_count": null,
            }).as_object().expect("OAuth fields").clone(),
        );
        self.write_oauth_raw(&raw)?;
        }
        self.push_log(
            "ok",
            &format!("Canal YouTube '{}' conectado vía OAuth2.", flow.channel_id),
        );
        self.emit_state();
        Ok(serde_json::json!({ "ok": true, "channelId": flow.channel_id }))
    }

    pub fn update_channel_oauth(
        &self,
        channel_id: &str,
        patch: ChannelOAuthPatch,
    ) -> P9xResult<Vec<serde_json::Value>> {
        let cid = channel_id.trim().to_ascii_lowercase();
        if !is_valid_channel(&cid) {
            return Err(P9xError::BadRequest("Canal YouTube inválido.".into()));
        }
        {
            let mut guard = self.inner.lock().unwrap();
            let mut raw = self.read_oauth_for_edit()?;
            let app = raw.get("_google_app").cloned().unwrap_or_default();
            let mut entry: YouTubeChannelOAuth = raw.remove(&cid)
                .map(serde_json::from_value).transpose()?.unwrap_or_default();
            if let Some(name) = patch.channel_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                entry.channel_name = name.chars().take(80).collect();
            }
            if entry.channel_name.is_empty() {
                entry.channel_name.clone_from(&cid);
            }
            let before = (entry.client_id.clone(), entry.client_secret.clone(), entry.refresh_token.clone());
            for (key, field, value) in [
                ("client_id", &mut entry.client_id, patch.client_id),
                ("client_secret", &mut entry.client_secret, patch.client_secret),
                ("refresh_token", &mut entry.refresh_token, patch.refresh_token),
            ] {
                if patch.clear {
                    field.clear();
                } else if let Some(value) = value.as_deref().map(str::trim)
                    .filter(|s| !s.is_empty() && !s.contains("****"))
                {
                    *field = value.to_owned();
                } else if key != "refresh_token" && field.is_empty()
                    && let Some(value) = app.get(key).and_then(serde_json::Value::as_str)
                {
                    *field = value.to_owned();
                }
            }
            let credentials_changed = before.0 != entry.client_id
                || before.1 != entry.client_secret || before.2 != entry.refresh_token;
            if patch.clear || credentials_changed {
                entry.access_token.clear();
                entry.oauth_expired = false;
                entry.last_oauth_error.clear();
                entry.verified_at.clear();
                entry.token_refreshed_at.clear();
                entry.youtube_channel_id.clear();
                entry.youtube_title.clear();
                entry.youtube_handle.clear();
                entry.subscriber_count = None;
            }
            if patch.clear {
                entry.quota_blocked_until.clear();
                entry.last_quota_error.clear();
            }
            raw.insert(cid.clone(), serde_json::to_value(entry)?);
            self.write_oauth_raw(&raw)?;
            if patch.clear || credentials_changed {
                guard.pending_oauth.retain(|_, flow| flow.channel_id != cid);
            }
        }
        self.emit_state();
        Ok(self.get_oauth_summary())
    }

    fn read_oauth_for_edit(&self) -> P9xResult<serde_json::Map<String, serde_json::Value>> {
        match std::fs::read_to_string(&self.oauth_file) {
            Ok(raw) => Ok(serde_json::from_str(&raw)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub async fn verify_channel_oauth(&self, channel_id: &str) -> P9xResult<serde_json::Value> {
        self.verify_channel_oauth_at(
            channel_id,
            "https://oauth2.googleapis.com/token",
            "https://www.googleapis.com/youtube/v3/channels",
        ).await
    }

    async fn verify_channel_oauth_at(
        &self,
        channel_id: &str,
        token_url: &str,
        channels_url: &str,
    ) -> P9xResult<serde_json::Value> {
        let cid = channel_id.trim().to_ascii_lowercase();
        if !is_valid_channel(&cid) {
            return Err(P9xError::BadRequest("Canal YouTube inválido.".into()));
        }
        let record = self.read_oauth_for_edit()?.remove(&cid)
            .ok_or_else(|| P9xError::BadRequest("Canal sin credenciales OAuth configuradas.".into()))?;
        let entry: YouTubeChannelOAuth = serde_json::from_value(record.clone())?;
        if entry.client_id.is_empty() || entry.client_secret.is_empty() || entry.refresh_token.is_empty() {
            return Err(P9xError::BadRequest("Canal sin credenciales OAuth configuradas.".into()));
        }

        let response = self.http.post(token_url)
            .form(&[
                ("client_id", entry.client_id.as_str()),
                ("client_secret", entry.client_secret.as_str()),
                ("refresh_token", entry.refresh_token.as_str()),
                ("grant_type", "refresh_token"),
            ])
            .timeout(Duration::from_secs(20)).send().await?;
        let status = response.status();
        let token: serde_json::Value = response.json().await.unwrap_or_default();
        let expired = token["error"].as_str() == Some("invalid_grant");
        let mut meta = serde_json::Value::Null;
        let mut fields = serde_json::json!({
            "oauth_expired": true,
            "last_oauth_error": "Google rechazó el token de renovación. Reconecta el canal.",
            "access_token": "",
        });
        if !expired {
            let access_token = token["access_token"].as_str().filter(|s| !s.is_empty())
                .filter(|_| status.is_success())
                .ok_or_else(|| P9xError::BadRequest(format!("Google no renovó el token (HTTP {status}).")))?;
            let response = self.http.get(channels_url)
                .query(&[("part", "snippet,statistics"), ("mine", "true")])
                .bearer_auth(access_token)
                .timeout(Duration::from_secs(20)).send().await?;
            if !response.status().is_success() {
                return Err(P9xError::BadRequest(format!("YouTube no verificó el canal (HTTP {}).", response.status())));
            }
            let channels: serde_json::Value = response.json().await?;
            let channel = &channels["items"][0];
            let id = channel["id"].as_str().filter(|s| !s.is_empty())
                .ok_or_else(|| P9xError::BadRequest("Google no devolvió un canal de YouTube.".into()))?;
            let subscribers = channel["statistics"]["subscriberCount"].as_str().and_then(|s| s.parse::<u64>().ok());
            meta = serde_json::json!({
                "id": id, "title": channel["snippet"]["title"],
                "handle": channel["snippet"]["customUrl"], "subscribers": subscribers,
            });
            let now = Utc::now().to_rfc3339();
            fields = serde_json::json!({
                "access_token": access_token, "oauth_expired": false, "last_oauth_error": "",
                "token_refreshed_at": now, "verified_at": now, "youtube_channel_id": id,
                "youtube_title": meta["title"].as_str().unwrap_or_default(),
                "youtube_handle": meta["handle"].as_str().unwrap_or_default(),
                "subscriber_count": subscribers,
            });
            if let Some(new_refresh) = token["refresh_token"].as_str().filter(|s| !s.is_empty()) {
                fields["refresh_token"] = serde_json::json!(new_refresh);
            }
        }
        {
            let _guard = self.inner.lock().unwrap();
            let mut raw = self.read_oauth_for_edit()?;
            let current = raw.get_mut(&cid).filter(|value| **value == record)
                .and_then(serde_json::Value::as_object_mut)
                .ok_or_else(|| P9xError::BadRequest("Las credenciales cambiaron durante la verificación.".into()))?;
            current.extend(fields.as_object().expect("OAuth fields").clone());
            self.write_oauth_raw(&raw)?;
        }
        self.emit_state();
        if expired {
            return Err(P9xError::BadRequest("Google rechazó el token de renovación. Reconecta el canal.".into()));
        }
        Ok(serde_json::json!({ "ok": true, "channelId": cid, "meta": meta }))
    }

    pub fn reset_quota_breaker(&self, channel_id: &str) -> P9xResult<serde_json::Value> {
        let cid = channel_id.trim().to_lowercase();
        if !is_valid_channel(&cid) {
            return Err(P9xError::BadRequest("Canal inválido.".into()));
        }
        let guard = self.inner.lock().unwrap();
        let mut raw = self.read_oauth_for_edit()?;
        if let Some(obj) = raw.get_mut(&cid).and_then(|v| v.as_object_mut()) {
            obj.remove("quota_blocked_until");
            obj.insert("last_quota_error".into(), serde_json::Value::String(String::new()));
            self.write_oauth_raw(&raw)?;
        }
        drop(guard);
        self.push_log(
            "info",
            &format!("Circuit Breaker de cuota reiniciado para '{cid}'."),
        );
        self.emit_state();
        Ok(serde_json::json!({ "ok": true, "channel": cid }))
    }

    pub fn list_output_videos(&self) -> Vec<KidsVideoItem> {
        let Ok(entries) = std::fs::read_dir(&self.output_dir) else {
            return Vec::new();
        };
        let mut videos = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("mp4") {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let meta_stat = entry.metadata().ok();
            let size_mb = meta_stat
                .as_ref()
                .map(|m| ((m.len() as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0)
                .unwrap_or(0.0);
            let meta_path = PathBuf::from(format!("{}.meta.json", p.to_string_lossy()));
            let meta: serde_json::Value = std::fs::read_to_string(&meta_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

            videos.push(KidsVideoItem {
                filename: fname.to_string(),
                video_url: format!("/kids-shorts-videos/{fname}"),
                thumb_url: format!("/kids-shorts-videos/{fname}.thumb.jpg"),
                size_mb,
                created_at: meta
                    .get("created_at")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                title: meta
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(fname)
                    .to_string(),
                account: meta
                    .get("account")
                    .and_then(|v| v.as_str())
                    .unwrap_or("hades")
                    .to_string(),
                template: meta
                    .get("template")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                character: meta
                    .get("character")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                duration: meta.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0),
                upload_status: meta
                    .get("upload_status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("pending")
                    .to_string(),
                youtube_video_id: meta
                    .get("youtube_video_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
        videos.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        videos
    }

    pub fn delete_video(&self, filename: &str) -> P9xResult<serde_json::Value> {
        let safe = Path::new(filename)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| s.ends_with(".mp4"))
            .ok_or_else(|| P9xError::BadRequest("Nombre de video inválido.".into()))?;
        let mp4 = self.output_dir.join(safe);
        if !mp4.exists() {
            return Err(P9xError::NotFound("Video no encontrado.".into()));
        }
        let _ = std::fs::remove_file(&mp4);
        let _ = std::fs::remove_file(format!("{}.meta.json", mp4.to_string_lossy()));
        let _ = std::fs::remove_file(format!("{}.thumb.jpg", mp4.to_string_lossy()));
        self.push_log("info", &format!("Video eliminado: {safe}"));
        self.emit_state();
        Ok(serde_json::json!({ "deleted": true, "filename": safe }))
    }

    pub fn get_oauth_summary(&self) -> Vec<serde_json::Value> {
        let raw = self.read_oauth_raw();
        KIDS_SHORTS_CHANNELS
            .iter()
            .map(|ch| {
                let entry = raw.get(ch.id).and_then(|v| v.as_object());
                let cid = entry
                    .and_then(|e| e.get("client_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let has_secret = entry
                    .and_then(|e| e.get("client_secret"))
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.trim().is_empty());
                let has_refresh = entry
                    .and_then(|e| e.get("refresh_token"))
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.trim().is_empty());
                let connected = !cid.trim().is_empty() && has_secret && has_refresh;
                let oauth_expired = entry
                    .and_then(|e| e.get("oauth_expired"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let has_zd = self
                    .zendriver_cookies_path(ch.id)
                    .map(|p| p.exists())
                    .unwrap_or(false);
                let mode = if connected && !oauth_expired {
                    "live_oauth"
                } else if has_zd {
                    "zendriver_fallback"
                } else if oauth_expired {
                    "oauth_expired"
                } else {
                    "simulated"
                };
                serde_json::json!({
                    "id": ch.id,
                    "channelName": entry.and_then(|e| e.get("channel_name")).and_then(|v| v.as_str()).filter(|name| !name.is_empty()).unwrap_or(ch.name),
                    "youtubeChannelId": entry.and_then(|e| e.get("youtube_channel_id")),
                    "youtubeTitle": entry.and_then(|e| e.get("youtube_title")),
                    "youtubeHandle": entry.and_then(|e| e.get("youtube_handle")),
                    "subscriberCount": entry.and_then(|e| e.get("subscriber_count")),
                    "verifiedAt": entry.and_then(|e| e.get("verified_at")),
                    "niche": ch.niche,
                    "voice": ch.voice,
                    "accent": ch.accent,
                    "connected": connected,
                    "oauthExpired": oauth_expired,
                    "hasZendriverCookies": has_zd,
                    "canUpload": (connected && !oauth_expired) || has_zd,
                    "mode": mode,
                    "clientIdMasked": mask_secret(cid),
                    "hasClientSecret": has_secret,
                    "hasRefreshToken": has_refresh,
                })
            })
            .collect()
    }

    async fn run_publishing_worker(
        &self,
        action: &str,
        payload: serde_json::Value,
    ) -> P9xResult<serde_json::Value> {
        use std::process::Stdio;
        use tokio::io::AsyncWriteExt;
        let mut child = tokio::process::Command::new("node")
            .arg(&self.worker_path)
            .arg(action)
            .arg(&self.base_dir)
            .arg(&self.zendriver_data_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&serde_json::to_vec(&payload)?).await?;
        }
        let output = child.wait_with_output().await?;
        let reply = String::from_utf8_lossy(&output.stdout);
        let response: serde_json::Value = serde_json::from_str(
            reply.lines().last().unwrap_or_default(),
        ).map_err(|_| P9xError::Internal("El motor de Shorts no devolvió un resultado.".into()))?;
        if !output.status.success() || response["ok"] != true {
            return Err(P9xError::BadRequest(response["error"].as_str()
                .unwrap_or("La operación de Shorts falló.").to_owned()));
        }
        Ok(response["result"].clone())
    }

    pub fn publishing_available(&self) -> bool {
        self.worker_path.is_file() && self.base_dir.join("scripts/ai_viral_director.py").is_file()
    }

    pub fn start_production(&self, payload: serde_json::Value) -> P9xResult<serde_json::Value> {
        if !self.publishing_available() {
            return Err(P9xError::ServiceUnavailable("Motor de Shorts no disponible.".into()));
        }
        let account = payload["account"].as_str().unwrap_or("rotate");
        if !matches!(account, "all" | "rotate") && !is_valid_channel(account) {
            return Err(P9xError::BadRequest("Canal YouTube inválido.".into()));
        }
        let gate = self.worker_gate.clone().try_lock_owned()
            .map_err(|_| P9xError::Conflict("Ya hay una operación de Shorts en curso.".into()))?;
        let job = serde_json::json!({
            "account": account, "queue": [account], "startedAt": Utc::now().to_rfc3339(),
            "template": payload["template"], "character": payload["character"],
        });
        {
            let mut inner = self.inner.lock().unwrap();
            inner.is_producing = true;
            inner.current_job = Some(job.clone());
        }
        let bridge = self.clone();
        tokio::spawn(async move {
            let _gate = gate;
            let result = bridge.run_publishing_worker("produce", payload).await;
            let output = match result {
                Ok(value) => value,
                Err(error) => serde_json::json!({ "status": "error", "error": error.to_string() }),
            };
            {
                let mut inner = bridge.inner.lock().unwrap();
                inner.current_job = None;
                inner.is_producing = false;
                inner.last_result = Some(output);
            }
            bridge.emit_state();
        });
        self.emit_state();
        Ok(job)
    }

    pub async fn publish_existing(&self, action: &str, payload: serde_json::Value) -> P9xResult<serde_json::Value> {
        if !self.publishing_available() {
            return Err(P9xError::ServiceUnavailable("Motor de Shorts no disponible.".into()));
        }
        let _gate = self.worker_gate.try_lock()
            .map_err(|_| P9xError::Conflict("Ya hay una operación de Shorts en curso.".into()))?;
        let result = self.run_publishing_worker(action, payload).await?;
        self.emit_state();
        Ok(result)
    }

    /// Check if any scheduled slot is due right now (called by background scheduler).
    pub fn check_due_schedule_slot(&self) -> Option<ScheduleSlot> {
        if !self.publishing_available() || self.worker_gate.try_lock().is_err() {
            return None;
        }
        let mut g = self.inner.lock().unwrap();
        if !g.settings.enabled || g.is_producing
            || g.last_scheduled_run.is_some_and(|last| last.elapsed() < Duration::from_secs(u64::from(g.settings.min_global_gap_min) * 60))
        {
            return None;
        }
        let today = local_date_key();
        if g.triggered_slots_date != today {
            g.triggered_slots_date = today;
            g.triggered_slots_today.clear();
        }
        let now = Local::now();
        let hhmm = format!("{:02}:{:02}", now.hour(), now.minute());
        for slot in g.settings.schedule.clone() {
            if !slot.enabled {
                continue;
            }
            let key = format!("{}@{}", slot.time, slot.account);
            if slot.time == hhmm && !g.triggered_slots_today.contains(&key) {
                g.triggered_slots_today.insert(key);
                g.last_scheduled_run = Some(Instant::now());
                return Some(slot);
            }
        }
        None
    }

    fn read_trending_characters(&self) -> Option<serde_json::Value> {
        std::fs::read(&self.trending_file).ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .filter(|value| value["characters"].is_array())
    }

    pub fn trending_characters(&self) -> serde_json::Value {
        let catalog = self.read_trending_characters();
        let available = catalog.is_some();
        let mut state = catalog.unwrap_or_else(|| serde_json::json!({ "characters": [] }));
        state["available"] = serde_json::json!(available);
        state["isSyncing"] = serde_json::json!(self.trending_gate.try_lock().is_err());
        state
    }

    pub async fn sync_trending(&self, limit: u64) -> P9xResult<serde_json::Value> {
        let guard = self.lock_trending()?;
        let result = self.run_trending_worker(&["--weekly-sync".into(), "--download-top".into(), limit.min(8).to_string()], 240).await?;
        if self.read_trending_characters().is_none() {
            return Err(P9xError::BadGateway("El radar no guardó el catálogo de personajes.".into()));
        }
        drop(guard);
        self.emit_state();
        Ok(result)
    }

    pub async fn download_character(&self, body: &serde_json::Value) -> P9xResult<serde_json::Value> {
        let id = body["id"].as_str().unwrap_or_default().trim().to_ascii_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric() && c != '_', "_");
        if id.is_empty() || id.len() > 100 {
            return Err(P9xError::BadRequest("Indica un ID de personaje válido.".into()));
        }
        let mut args = vec!["--download".into(), id.clone()];
        if let Some(raw) = body["url"].as_str().filter(|s| !s.trim().is_empty()) {
            let url = p9x_core::assert_safe_media_source_url(raw)?;
            if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty()
                || url.password().is_some() || !url.host_str().is_some_and(|host| {
                    host == "static.wikia.nocookie.net" || host.ends_with(".rbxcdn.com") || host == "images.unsplash.com"
                })
            {
                return Err(P9xError::BadRequest("Usa una URL HTTPS de un CDN de imágenes admitido.".into()));
            }
            args.push(format!("--url={url}"));
        }
        for field in ["name", "game", "channel", "role"] {
            if let Some(value) = body[field].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if (field == "channel" && !is_valid_channel(value)) || (field == "role" && !matches!(value, "hero" | "monster")) {
                    return Err(P9xError::BadRequest(format!("{field} inválido.")));
                }
                args.push(format!("--{field}={value}"));
            }
        }
        if body["force"] == true {
            args.push("--force".into());
        }
        let guard = self.lock_trending()?;
        let result = self.run_trending_worker(&args, 90).await?;
        if result["ok"] != true {
            return Err(P9xError::BadGateway("El motor de Shorts no confirmó el sprite.".into()));
        }
        if let Ok(bytes) = std::fs::read(&self.trending_file) {
            let mut catalog: serde_json::Value = serde_json::from_slice(&bytes)?;
            if let Some(characters) = catalog["characters"].as_array_mut() {
                for character in characters.iter_mut().filter(|character| character["id"] == id) {
                    character["installed"] = serde_json::json!(true);
                }
                catalog["installedCount"] = serde_json::json!(characters.iter().filter(|character| character["installed"] == true).count());
                atomic_write_json(&self.trending_file, &catalog, None)?;
            }
        }
        drop(guard);
        self.emit_state();
        Ok(result)
    }

    fn lock_trending(&self) -> P9xResult<tokio::sync::MutexGuard<'_, ()>> {
        self.trending_gate.try_lock().map_err(|_| P9xError::Conflict("Ya hay una operación de personajes en curso.".into()))
    }

    async fn run_trending_worker(&self, args: &[String], seconds: u64) -> P9xResult<serde_json::Value> {
        let scripts = self.base_dir.join("scripts");
        let script = scripts.join("trending_characters.py");
        if !script.is_file() {
            return Err(P9xError::FailedDependency("Falta el motor externo de tendencias de Shorts.".into()));
        }
        std::fs::create_dir_all(&self.data_dir)?;
        let output = tokio::time::timeout(Duration::from_secs(seconds),
            tokio::process::Command::new("/usr/bin/python3").kill_on_drop(true)
                .arg(script).args(args).current_dir(&self.base_dir).env("PYTHONPATH", scripts).output()
        ).await.map_err(|_| P9xError::ServiceUnavailable("El motor de tendencias excedió el tiempo permitido.".into()))?
            .map_err(|_| P9xError::ServiceUnavailable("No se pudo iniciar Python para el motor de tendencias.".into()))?;
        if !output.status.success() {
            return Err(P9xError::BadGateway("El motor de tendencias terminó con error.".into()));
        }
        let result: serde_json::Value = String::from_utf8_lossy(&output.stdout).lines().rev()
            .find_map(|line| serde_json::from_str(line).ok())
            .ok_or_else(|| P9xError::BadGateway("El motor de tendencias devolvió una respuesta inválida.".into()))?;
        if result["ok"] == false {
            return Err(P9xError::BadGateway("El motor de tendencias no completó la operación.".into()));
        }
        Ok(result)
    }

    pub fn get_state_snapshot(&self) -> serde_json::Value {
        let g = self.inner.lock().unwrap();
        let videos = self.list_output_videos();
        serde_json::json!({
            "available": self.base_dir.exists(),
            "publishingAvailable": self.publishing_available(),
            "isProducing": g.is_producing,
            "currentJob": g.current_job,
            "lastResult": g.last_result,
            "settings": g.settings,
            "googleApp": self.get_google_app_summary(),
            "channels": self.get_oauth_summary(),
            "templates": KIDS_SHORTS_TEMPLATES,
            "trendingCharacters": self.trending_characters(),
            "videos": videos,
            "logs": g.logs.iter().rev().take(40).rev().collect::<Vec<_>>(),
        })
    }

    pub fn emit_state(&self) {
        self.bus
            .emit("kids_shorts_state", self.get_state_snapshot());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn oauth_patch_preserves_legacy_fields_and_rejects_mismatched_state() {
        let root = std::env::temp_dir().join(format!("p9x_oauth_{}", uuid::Uuid::new_v4()));
        let mut paths = AppPaths::new(&root);
        paths.kids_shorts_base_dir = root.join("kids");
        let bridge = KidsShortsBridge::new(&paths, EventBus::default(), None);
        let original = serde_json::json!({
            "_google_app": { "client_id": "test-id", "client_secret": "test-secret" },
            "hades": { "legacy_setting": true },
        });
        bridge.write_oauth_raw(original.as_object().unwrap()).unwrap();
        let channels = bridge.update_channel_oauth("hades", ChannelOAuthPatch {
            channel_name: Some("Prueba".into()), refresh_token: Some("test-refresh".into()),
            ..Default::default()
        }).unwrap();
        let summary = channels.iter().find(|channel| channel["id"] == "hades").unwrap();
        assert_eq!(summary["channelName"], "Prueba");
        assert_eq!(summary["connected"], true);
        assert!(!summary.to_string().contains("test-refresh"));
        bridge.update_channel_oauth("hades", ChannelOAuthPatch {
            refresh_token: Some("****".into()), ..Default::default()
        }).unwrap();
        assert_eq!(bridge.read_oauth_raw()["hades"]["refresh_token"], "test-refresh");
        let oauth = bridge.start_youtube_oauth("hades", Some("http://127.0.0.1:9091/oauth/youtube/callback")).unwrap();
        let state = oauth["state"].as_str().unwrap();
        assert!(bridge.complete_youtube_oauth("test-code", Some(state), Some("angel")).await.is_err());
        assert!(bridge.complete_youtube_oauth("test-code", Some("mismatch"), Some("hades")).await.is_err());
        assert!(bridge.inner.lock().unwrap().pending_oauth.contains_key(state));
        bridge.update_channel_oauth("hades", ChannelOAuthPatch { clear: true, ..Default::default() }).unwrap();
        assert!(!bridge.inner.lock().unwrap().pending_oauth.contains_key(state));
        assert!(bridge.verify_channel_oauth("hades").await.is_err());
        let raw = bridge.read_oauth_raw();
        assert_eq!(raw["hades"]["legacy_setting"], true);
        assert_eq!(raw["hades"]["refresh_token"], "");
        assert_eq!(raw["_google_app"], original["_google_app"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn oauth_verification_refreshes_and_records_channel_metadata() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let root = std::env::temp_dir().join(format!("p9x_oauth_{}", uuid::Uuid::new_v4()));
        let mut paths = AppPaths::new(&root);
        paths.kids_shorts_base_dir = root.join("kids");
        let bridge = KidsShortsBridge::new(&paths, EventBus::default(), None);
        bridge.update_channel_oauth("hades", ChannelOAuthPatch {
            client_id: Some("mock-id".into()), client_secret: Some("mock-secret".into()),
            refresh_token: Some("mock-refresh".into()), ..Default::default()
        }).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mock = tokio::spawn(async move {
            let cases = [
                ("POST /token ", 200, r#"{"access_token":"mock-access"}"#),
                ("GET /channels?", 200, r#"{"items":[{"id":"mock-channel","snippet":{"title":"Canal de prueba"},"statistics":{"subscriberCount":"12"}}]}"#),
                ("POST /token ", 400, r#"{"error":"invalid_grant"}"#),
            ];
            for (prefix, status, body) in cases {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut raw = Vec::new();
                loop {
                    raw.push(socket.read_u8().await.unwrap());
                    if raw.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let headers = String::from_utf8(raw).unwrap();
                assert!(headers.starts_with(prefix));
                if let Some(size) = headers.lines().find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length").then(|| value.trim().parse::<usize>().unwrap())
                }) {
                    let mut body = vec![0; size];
                    socket.read_exact(&mut body).await.unwrap();
                    assert!(String::from_utf8(body).unwrap().contains("grant_type=refresh_token"));
                } else {
                    assert!(headers.to_ascii_lowercase().contains("authorization: bearer mock-access"));
                    assert!(headers.contains("mine=true"));
                }
                let reply = format!(
                    "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let token = format!("{base}/token");
        let channels = format!("{base}/channels");
        let verified = bridge.verify_channel_oauth_at("hades", &token, &channels).await.unwrap();
        assert_eq!(verified["meta"]["subscribers"], 12);
        assert_eq!(bridge.read_oauth_raw()["hades"]["youtube_channel_id"], "mock-channel");
        assert!(bridge.verify_channel_oauth_at("hades", &token, &channels).await.is_err());
        let record = bridge.read_oauth_raw();
        assert_eq!(record["hades"]["oauth_expired"], true);
        assert_eq!(record["hades"]["access_token"], "");
        mock.await.unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn test_kids_shorts_settings_oauth_and_cookies() {
        let tmp = std::env::temp_dir().join(format!("p9x_kids_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut paths = AppPaths::new(&tmp);
        paths.kids_shorts_base_dir = tmp.join("kids_base");
        let bridge = KidsShortsBridge::new(&paths, EventBus::default(), None);

        let st = bridge
            .update_settings(serde_json::json!({ "enabled": false, "maxOutputVideos": 50 }))
            .unwrap();
        assert!(!st.enabled);
        assert_eq!(st.max_output_videos, 50);

        let app = bridge
            .save_google_app_credentials(None, Some("12345-client.apps.googleusercontent.com"), Some("GOCSPX-secret123"), false)
            .unwrap();
        assert_eq!(app["configured"], true);

        let oauth = bridge.start_youtube_oauth("hades", None).unwrap();
        assert!(oauth["authUrl"].as_str().unwrap().contains("accounts.google.com"));

        let ck = bridge
            .save_zendriver_cookies("hades", "SID=abc123; SAPISID=xyz789")
            .unwrap();
        assert_eq!(ck["count"], 2);
        bridge.delete_zendriver_cookies("hades").unwrap();

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
