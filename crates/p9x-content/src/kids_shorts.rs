//! Kids Shorts Bridge — YouTube Shorts channel management, OAuth2 PKCE flow,
//! Zendriver fallback cookies, video gallery, disk cleanup, schedule management,
//! and pluggable YouTube upload hooks.
//!
//! Port of `kids_shorts_bridge.js`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Local, Timelike, Utc};
use p9x_core::{
    AccountSafe, AppPaths, EventBus, FailureReason, IsolationMode, P9xError, P9xResult,
    ProcessGroupSampler, ProcessTreeGuard, PublicationLedger, StageMetricRecord,
    StageOutcome, WorkerRuntime, WorkerStage, apply_worker_thread_env, atomic_write_json,
    global_resource_budget, local_date_key, mask_secret, parse_cookies_input, resolve_python_bin,
    terminate_process_group,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

pub type KidsLogSink = Arc<dyn Fn(&str, &str) + Send + Sync>;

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
pub struct KidsCharacterMeta {
    pub id: String,
    pub label: String,
    pub group: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dynamic: bool,
}

const STATIC_KIDS_CHARACTERS: &[(&str, &str, &str)] = &[
    ("roblox_seek", "Seek (Doors)", "hades"),
    ("roblox_figure", "Figure (Doors)", "hades"),
    ("roblox_screech", "Screech (Doors)", "hades"),
    ("poppy_huggy", "Huggy Wuggy (Poppy)", "hades"),
    ("poppy_catnap", "CatNap (Poppy)", "hades"),
    ("fnaf_freddy", "Freddy Fazbear (FNAF)", "hades"),
    ("fnaf_foxy", "Foxy (FNAF)", "hades"),
    ("fnaf_springtrap", "Springtrap (FNAF)", "hades"),
    ("banban_red", "Banban (Garten of Banban)", "hades"),
    ("minecraft_creeper", "Creeper (Minecraft)", "angel"),
    ("minecraft_enderman", "Enderman (Minecraft)", "angel"),
    ("minecraft_warden", "Warden (Minecraft)", "angel"),
    ("minecraft_steve", "Steve (Minecraft)", "angel"),
    ("brawl_spike", "Spike (Brawl Stars)", "angel"),
    ("brawl_leon", "Leon (Brawl Stars)", "angel"),
    ("fortnite_peely", "Peely (Fortnite)", "angel"),
    ("roblox_noob", "Roblox Noob (Roblox)", "angel"),
    ("digital_pomni", "Pomni (Digital Circus)", "itskacks"),
    ("digital_jax", "Jax (Digital Circus)", "itskacks"),
    ("digital_caine", "Caine (Digital Circus)", "itskacks"),
    ("digital_ragatha", "Ragatha (Digital Circus)", "itskacks"),
    ("rainbow_blue", "Blue (Rainbow Friends)", "itskacks"),
    ("rainbow_green", "Green (Rainbow Friends)", "itskacks"),
    ("rainbow_orange", "Orange (Rainbow Friends)", "itskacks"),
    ("among_impostor", "Impostor (Among Us)", "itskacks"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KidsVideoItem {
    pub filename: String,
    pub url: String,
    pub video_url: String,
    pub thumb_url: String,
    pub size_mb: f64,
    pub created_at: String,
    pub title: String,
    pub account: String,
    pub template: String,
    pub character: String,
    pub game: String,
    pub duration: f64,
    pub status: String,
    pub upload_status: String,
    pub youtube_video_id: String,
    pub vlm_score: String,
    pub hook_text: String,
    pub reveal_text: String,
    pub description: String,
    pub ai_used: bool,
    pub qa_note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KidsHistoryEntry {
    date: String,
    account: String,
    template: String,
    character: String,
    video: String,
    vlm_score: String,
    status: String,
    title: String,
}

#[derive(Debug, Clone)]
struct ResolvedChannelMeta {
    id: String,
    name: String,
    niche: String,
    voice: String,
    accent: String,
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

fn is_valid_channel_id_syntax(cid: &str) -> bool {
    !cid.is_empty()
        && cid.len() <= 40
        && !cid.starts_with('_')
        && cid
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Deterministic daily human-jitter effective time for a schedule slot (mirrors `kids_shorts_bridge.js`).
pub fn effective_slot_time_for_date(
    slot: &ScheduleSlot,
    slot_index: usize,
    date_key: &str,
    jitter_min: u32,
) -> String {
    let mut parts = slot.time.split(':');
    let hh = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(12)
        .clamp(0, 23);
    let mm = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(0, 59);
    let jitter = jitter_min.min(30);
    if jitter == 0 {
        return format!("{hh:02}:{mm:02}");
    }
    let base_min = hh * 60 + mm;
    let seed = format!("{date_key}|{slot_index}|{}|{}", slot.account, slot.time);
    let mut h: i32 = 2_166_136_261_u32 as i32;
    for ch in seed.encode_utf16() {
        h ^= i32::from(ch);
        h = h.wrapping_mul(16_777_619);
    }
    let span = u64::from(jitter) * 2 + 1;
    let offset = (i64::from(h).unsigned_abs() % span) as i64 - i64::from(jitter);
    let mut target_min = (base_min + offset).clamp(5, 23 * 60 + 54);
    if target_min % 15 == 0 {
        let shift = if (i64::from(h >> 3)).unsigned_abs().is_multiple_of(2) {
            2
        } else {
            -2
        };
        target_min = (target_min + shift).min(23 * 60 + 54);
    }
    let th = target_min / 60;
    let tm = target_min % 60;
    format!("{th:02}:{tm:02}")
}

fn infer_log_level(line: &str, fallback: &str) -> &'static str {
    let upper = line.to_ascii_uppercase();
    if upper.contains("ERROR")
        || upper.contains("CRITICAL")
        || upper.contains("TRACEBACK")
        || upper.contains("KEYERROR")
        || upper.contains("RUNTIMEERROR")
        || upper.contains("EXCEPTION")
    {
        "error"
    } else if upper.contains("WARNING") || line.contains("⚠") {
        "warn"
    } else if fallback == "ok" {
        "ok"
    } else if fallback == "warn" {
        "warn"
    } else if fallback == "error" {
        "error"
    } else {
        "info"
    }
}

#[cfg(unix)]
fn signal_process_group(pid: u32, sig: &str) {
    let target = format!("-{pid}");
    let status = std::process::Command::new("/bin/kill")
        .args([sig, "--", &target])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if status.is_err() {
        let _ = std::process::Command::new("kill")
            .args([sig, "--", &target])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(not(unix))]
fn signal_process_group(_pid: u32, _sig: &str) {}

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
    active_worker_pid: Option<u32>,
    cancel_requested: bool,
    production_started_at: Option<SystemTime>,
}

#[derive(Clone)]
pub struct KidsShortsBridge {
    pub base_dir: PathBuf,
    production_timeout: Option<Duration>,
    worker_gate: Arc<tokio::sync::Mutex<()>>,
    trending_gate: Arc<tokio::sync::Mutex<()>>,
    pub zendriver_data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub output_dir: PathBuf,
    pub oauth_file: PathBuf,
    pub settings_file: PathBuf,
    pub trending_file: PathBuf,
    yt_publisher_config: crate::youtube_publisher::YouTubePublisherConfig,
    bus: EventBus,
    http: reqwest::Client,
    zendriver_hook: Option<Arc<dyn YouTubeZendriverHook>>,
    log_sink: Option<KidsLogSink>,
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
            production_timeout: None,
            worker_gate: Arc::new(tokio::sync::Mutex::new(())),
            trending_gate: Arc::new(tokio::sync::Mutex::new(())),
            zendriver_data_dir: paths.data_dir.clone(),
            config_dir,
            data_dir,
            output_dir,
            oauth_file,
            settings_file,
            trending_file,
            yt_publisher_config: crate::youtube_publisher::YouTubePublisherConfig::default(),
            bus,
            http,
            zendriver_hook,
            log_sink: None,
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
                active_worker_pid: None,
                cancel_requested: false,
                production_started_at: None,
            })),
        }
    }

    pub fn with_log_sink(mut self, sink: KidsLogSink) -> Self {
        self.log_sink = Some(sink);
        self
    }

    pub fn with_production_timeout(mut self, timeout: Duration) -> Self {
        self.production_timeout = Some(timeout);
        self
    }

    pub fn with_youtube_publisher_config(
        mut self,
        cfg: crate::youtube_publisher::YouTubePublisherConfig,
    ) -> Self {
        self.yt_publisher_config = cfg;
        self
    }

    fn known_channels(&self, raw: &serde_json::Map<String, serde_json::Value>) -> Vec<ResolvedChannelMeta> {
        let mut out: Vec<ResolvedChannelMeta> = KIDS_SHORTS_CHANNELS
            .iter()
            .map(|c| ResolvedChannelMeta {
                id: c.id.to_string(),
                name: c.name.to_string(),
                niche: c.niche.to_string(),
                voice: c.voice.to_string(),
                accent: c.accent.to_string(),
            })
            .collect();
        let mut seen: HashSet<String> = out.iter().map(|c| c.id.clone()).collect();
        let mut extra_keys: Vec<&String> = raw
            .keys()
            .filter(|k| is_valid_channel_id_syntax(k) && !seen.contains(k.as_str()))
            .collect();
        extra_keys.sort();
        for key in extra_keys {
            let Some(obj) = raw.get(key).and_then(|v| v.as_object()) else {
                continue;
            };
            seen.insert(key.clone());
            let name = obj
                .get("channel_name")
                .or_else(|| obj.get("youtube_title"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    let mut chars = key.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                        None => key.clone(),
                    }
                });
            let niche = obj
                .get("niche")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("YouTube Shorts")
                .to_string();
            let voice = obj
                .get("voice")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("qwen3:ryan:fear")
                .to_string();
            let accent = obj
                .get("accent")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("#f59e0b")
                .to_string();
            out.push(ResolvedChannelMeta {
                id: key.clone(),
                name,
                niche,
                voice,
                accent,
            });
        }
        out
    }

    pub fn is_valid_channel(&self, cid: &str) -> bool {
        let clean = cid.trim().to_ascii_lowercase();
        if KIDS_SHORTS_CHANNELS.iter().any(|c| c.id == clean) {
            return true;
        }
        if !is_valid_channel_id_syntax(&clean) {
            return false;
        }
        self.read_oauth_raw()
            .get(&clean)
            .is_some_and(serde_json::Value::is_object)
    }

    pub fn push_log(&self, level: &str, message: &str) {
        let trimmed: String = message.trim().chars().take(320).collect();
        if trimmed.is_empty() {
            return;
        }
        let entry = KidsLogEntry {
            ts: Utc::now().to_rfc3339(),
            level: level.to_string(),
            message: trimmed.clone(),
        };
        {
            let mut g = self.inner.lock().unwrap();
            g.logs.push(entry.clone());
            if g.logs.len() > 100 {
                g.logs.remove(0);
            }
        }
        if let Some(ref sink) = self.log_sink {
            sink(level, &trimmed);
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
                list.retain(|s| s.time.len() == 5 && self.is_valid_channel(&s.account));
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
        if !self.is_valid_channel(&cid) {
            return Err(P9xError::BadRequest(
                "Canal YouTube inválido (usa un canal configurado como hades, angel o itskacks)."
                    .into(),
            ));
        }
        Ok(self
            .zendriver_data_dir
            .join(format!("youtube_cookies_{cid}.json")))
    }

    fn inspect_zendriver_cookies(&self, channel_id: &str) -> (bool, usize, String) {
        let Ok(path) = self.zendriver_cookies_path(channel_id) else {
            return (false, 0, String::new());
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return (false, 0, String::new());
        };
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return (true, 0, String::new());
        };
        let count = parsed
            .get("cookies")
            .and_then(|v| v.as_array())
            .map(Vec::len)
            .unwrap_or(0);
        let updated_at = parsed
            .get("updatedAt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        (true, count, updated_at)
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
        if std::fs::symlink_metadata(&path).is_ok() {
            let verified =
                p9x_core::util::ensure_existing_path_within(&self.zendriver_data_dir, &path)?;
            let _ = std::fs::remove_file(verified);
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
        if !self.is_valid_channel(&cid) {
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
        if !self.is_valid_channel(&cid) {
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
        if !self.is_valid_channel(&cid) {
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
        if !self.is_valid_channel(&cid) {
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

    fn parse_history_entries(&self) -> Vec<KidsHistoryEntry> {
        let history_path = self.base_dir.join("historial_basura.md");
        let Ok(raw) = std::fs::read_to_string(&history_path) else {
            return Vec::new();
        };
        raw.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|line| {
                let mut entry = KidsHistoryEntry::default();
                for part in line.split('|') {
                    let seg = part.trim();
                    if let Some(v) = seg.strip_prefix("Fecha:") {
                        entry.date = v.trim().to_string();
                    } else if let Some(v) = seg.strip_prefix("Cuenta:") {
                        entry.account = v.trim().to_ascii_lowercase();
                    } else if let Some(v) = seg.strip_prefix("Plantilla:") {
                        entry.template = v.trim().to_string();
                    } else if let Some(v) = seg.strip_prefix("Personaje:") {
                        entry.character = v.trim().to_string();
                    } else if let Some(v) = seg.strip_prefix("Video:") {
                        entry.video = v.trim().to_string();
                    } else if let Some(v) = seg
                        .strip_prefix("VLM:")
                        .or_else(|| seg.strip_prefix("QA:"))
                    {
                        entry.vlm_score = v.trim().to_string();
                    } else if let Some(v) = seg.strip_prefix("Status:") {
                        entry.status = v.trim().to_string();
                    } else if let Some(v) = seg
                        .strip_prefix("Título:")
                        .or_else(|| seg.strip_prefix("Titulo:"))
                    {
                        entry.title = v.trim().to_string();
                    }
                }
                entry
            })
            .collect()
    }

    fn get_next_rotation_account(&self, history: &[KidsHistoryEntry]) -> String {
        let raw = self.read_oauth_raw();
        let ids: Vec<String> = self
            .known_channels(&raw)
            .into_iter()
            .map(|c| c.id)
            .collect();
        if ids.is_empty() {
            return "hades".to_string();
        }
        let Some(last) = history.last().map(|e| e.account.as_str()).filter(|s| !s.is_empty()) else {
            return ids[0].clone();
        };
        let idx = ids.iter().position(|id| id == last).unwrap_or(ids.len() - 1);
        ids[(idx + 1) % ids.len()].clone()
    }

    pub fn get_all_characters(&self) -> Vec<KidsCharacterMeta> {
        let mut out: Vec<KidsCharacterMeta> = STATIC_KIDS_CHARACTERS
            .iter()
            .map(|(id, label, group)| KidsCharacterMeta {
                id: (*id).to_string(),
                label: (*label).to_string(),
                group: (*group).to_string(),
                dynamic: false,
            })
            .collect();
        let mut seen: HashSet<String> = out.iter().map(|c| c.id.clone()).collect();
        let dyn_path = self.data_dir.join("dynamic_characters.json");
        if let Ok(raw) = std::fs::read_to_string(&dyn_path)
            && let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw)
        {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for id in keys {
                if id.is_empty() || seen.contains(id) {
                    continue;
                }
                let Some(meta) = map.get(id).and_then(|v| v.as_object()) else {
                    continue;
                };
                seen.insert(id.clone());
                let name = meta
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(id);
                let game = meta
                    .get("game")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Gaming");
                let group = meta
                    .get("channel")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("hades");
                out.push(KidsCharacterMeta {
                    id: id.clone(),
                    label: format!("{name} ({game})"),
                    group: group.to_string(),
                    dynamic: true,
                });
            }
        }
        out
    }

    pub fn cleanup_part_files(
        &self,
        min_age: Option<Duration>,
        created_after: Option<SystemTime>,
    ) -> usize {
        let Ok(entries) = std::fs::read_dir(&self.output_dir) else {
            return 0;
        };
        let now = SystemTime::now();
        let mut removed = 0usize;
        for entry in entries.flatten() {
            let p = entry.path();
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.ends_with(".mp4.part") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let Ok(mtime) = meta.modified() else {
                continue;
            };
            let is_stale = min_age.is_some_and(|age| {
                now.duration_since(mtime).is_ok_and(|elapsed| elapsed > age)
            });
            let is_recent_cancelled = created_after.is_some_and(|since| mtime >= since);
            if (is_stale || is_recent_cancelled) && std::fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    pub fn list_output_videos(&self) -> Vec<KidsVideoItem> {
        let Ok(entries) = std::fs::read_dir(&self.output_dir) else {
            return Vec::new();
        };
        let history_map: HashMap<String, KidsHistoryEntry> = self
            .parse_history_entries()
            .into_iter()
            .filter(|h| !h.video.is_empty())
            .map(|h| (h.video.clone(), h))
            .collect();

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
            let mtime_iso = meta_stat
                .as_ref()
                .and_then(|m| m.modified().ok())
                .map(|t| DateTime::<Utc>::from(t).to_rfc3339())
                .unwrap_or_default();

            let meta_path = PathBuf::from(format!("{}.meta.json", p.to_string_lossy()));
            let meta: serde_json::Value = std::fs::read_to_string(&meta_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            let hist = history_map.get(fname);

            let thumb_path = PathBuf::from(format!("{}.thumb.jpg", p.to_string_lossy()));
            let thumb_url = if thumb_path.is_file() {
                format!("/kids-shorts-videos/{fname}.thumb.jpg")
            } else {
                String::new()
            };
            let video_url = format!("/kids-shorts-videos/{fname}");

            let template = meta
                .get("template")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| hist.map(|h| h.template.as_str()).filter(|s| !s.is_empty()))
                .unwrap_or("")
                .to_string();
            let account = meta
                .get("account")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| hist.map(|h| h.account.as_str()).filter(|s| !s.is_empty()))
                .unwrap_or("hades")
                .to_ascii_lowercase();
            let character = meta
                .get("character")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| hist.map(|h| h.character.as_str()).filter(|s| !s.is_empty()))
                .unwrap_or("")
                .to_string();
            let title = meta
                .get("title")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| hist.map(|h| h.title.as_str()).filter(|s| !s.is_empty()))
                .unwrap_or(fname)
                .to_string();
            let created_at = meta
                .get("created_at")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or(mtime_iso);
            let status = meta
                .get("upload_status")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| hist.map(|h| h.status.as_str()).filter(|s| !s.is_empty()))
                .unwrap_or("rendered")
                .to_string();
            let vlm_score = match meta.get("vlm_score") {
                Some(serde_json::Value::Number(n)) => format!("{n}/10"),
                Some(serde_json::Value::String(s)) if !s.trim().is_empty() => s.clone(),
                _ => hist.map(|h| h.vlm_score.clone()).unwrap_or_default(),
            };
            let game = meta
                .get("game")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let hook_text = meta
                .get("hook_text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let reveal_text = meta
                .get("reveal_text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let description = meta
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let ai_used = meta
                .get("ai_used")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let qa_note = meta
                .get("qa_audit")
                .and_then(|v| v.get("observacion"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            videos.push(KidsVideoItem {
                filename: fname.to_string(),
                url: video_url.clone(),
                video_url,
                thumb_url,
                size_mb,
                created_at,
                title,
                account,
                template,
                character,
                game,
                duration: meta.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0),
                status: status.clone(),
                upload_status: status,
                youtube_video_id: meta
                    .get("youtube_video_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                vlm_score,
                hook_text,
                reveal_text,
                description,
                ai_used,
                qa_note,
            });
        }
        videos.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        videos
    }

    pub fn delete_video(&self, filename: &str) -> P9xResult<serde_json::Value> {
        let raw = filename.trim();
        if raw.contains('/') || raw.contains('\\') || raw.contains("..") {
            return Err(P9xError::BadRequest("Nombre de video inválido.".into()));
        }
        let safe = Path::new(raw)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| *s == raw && s.ends_with(".mp4"))
            .ok_or_else(|| P9xError::BadRequest("Nombre de video inválido.".into()))?;
        let mp4 = self.output_dir.join(safe);
        if std::fs::symlink_metadata(&mp4).is_err() {
            return Err(P9xError::NotFound("Video no encontrado.".into()));
        }
        let verified_mp4 =
            p9x_core::util::ensure_existing_path_within(&self.output_dir, &mp4)?;
        std::fs::remove_file(&verified_mp4)?;
        for suffix in [".meta.json", ".thumb.jpg"] {
            let sidecar = self.output_dir.join(format!("{safe}{suffix}"));
            if std::fs::symlink_metadata(&sidecar).is_ok()
                && let Ok(verified_sidecar) =
                    p9x_core::util::ensure_existing_path_within(&self.output_dir, &sidecar)
            {
                let _ = std::fs::remove_file(verified_sidecar);
            }
        }
        self.push_log("info", &format!("Video eliminado: {safe}"));
        self.emit_state();
        Ok(serde_json::json!({ "deleted": true, "filename": safe }))
    }

    pub fn get_oauth_summary(&self) -> Vec<serde_json::Value> {
        let raw = self.read_oauth_raw();
        let now = Utc::now();
        self.known_channels(&raw)
            .into_iter()
            .map(|ch| {
                let entry = raw.get(&ch.id).and_then(|v| v.as_object());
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
                let last_oauth_error = entry
                    .and_then(|e| e.get("last_oauth_error"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let raw_quota_until = entry
                    .and_then(|e| e.get("quota_blocked_until"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or("");
                let quota_blocked = !raw_quota_until.is_empty()
                    && DateTime::parse_from_rfc3339(raw_quota_until)
                        .is_ok_and(|dt| dt.with_timezone(&Utc) > now);
                let quota_blocked_until = if quota_blocked { raw_quota_until } else { "" };
                let last_quota_error = entry
                    .and_then(|e| e.get("last_quota_error"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let token_refreshed_at = entry
                    .and_then(|e| e.get("token_refreshed_at"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let (has_zd, zd_count, zd_updated_at) = self.inspect_zendriver_cookies(&ch.id);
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
                    "channelName": entry.and_then(|e| e.get("channel_name")).and_then(|v| v.as_str()).filter(|name| !name.is_empty()).unwrap_or(&ch.name),
                    "youtubeChannelId": entry.and_then(|e| e.get("youtube_channel_id")).and_then(|v| v.as_str()).unwrap_or(""),
                    "youtubeTitle": entry.and_then(|e| e.get("youtube_title")).and_then(|v| v.as_str()).unwrap_or(""),
                    "youtubeHandle": entry.and_then(|e| e.get("youtube_handle")).and_then(|v| v.as_str()).unwrap_or(""),
                    "subscriberCount": entry.and_then(|e| e.get("subscriber_count")).and_then(|v| v.as_u64()),
                    "verifiedAt": entry.and_then(|e| e.get("verified_at")).and_then(|v| v.as_str()).unwrap_or(""),
                    "niche": ch.niche,
                    "voice": ch.voice,
                    "accent": ch.accent,
                    "connected": connected,
                    "oauthExpired": oauth_expired,
                    "lastOAuthError": last_oauth_error,
                    "quotaBlocked": quota_blocked,
                    "quotaBlockedUntil": quota_blocked_until,
                    "lastQuotaError": last_quota_error,
                    "tokenRefreshedAt": token_refreshed_at,
                    "hasZendriverCookies": has_zd,
                    "zendriverCookieCount": zd_count,
                    "zendriverUpdatedAt": zd_updated_at,
                    "canUpload": (connected && !oauth_expired) || has_zd,
                    "mode": mode,
                    "clientIdMasked": mask_secret(cid),
                    "hasClientSecret": has_secret,
                    "hasRefreshToken": has_refresh,
                })
            })
            .collect()
    }

    /// Read-only projection of channels configured in `youtube_accounts.json` (or with Zendriver
    /// cookies) as `AccountSafe` entries for `/api/accounts` and `bootstrap.accounts`.
    /// Never exposes tokens, client secrets, or raw cookies.
    pub fn projected_youtube_accounts(&self) -> Vec<AccountSafe> {
        let raw = self.read_oauth_raw();
        let has_oauth_file = self.oauth_file.is_file();
        let summaries = self.get_oauth_summary();
        let mut out = Vec::new();
        for ch in summaries {
            let Some(cid) = ch.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let in_oauth = raw.get(cid).is_some_and(serde_json::Value::is_object);
            let has_zd = ch
                .get("hasZendriverCookies")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !in_oauth && !has_zd && !has_oauth_file {
                continue;
            }
            if !in_oauth && !has_zd {
                continue;
            }
            let yt_title = ch
                .get("youtubeTitle")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let ch_name = ch
                .get("channelName")
                .and_then(|v| v.as_str())
                .unwrap_or(cid)
                .trim();
            let display_name = if !yt_title.is_empty() {
                yt_title.to_string()
            } else if !ch_name.is_empty() {
                ch_name.to_string()
            } else {
                cid.to_string()
            };
            let handle = ch
                .get("youtubeHandle")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let connected = ch.get("connected").and_then(|v| v.as_bool()).unwrap_or(false);
            let oauth_expired = ch
                .get("oauthExpired")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let mode = ch.get("mode").and_then(|v| v.as_str()).unwrap_or("simulated");
            let auth_type = if mode == "zendriver_fallback" {
                "zendriver"
            } else {
                "oauth2"
            };
            let mut extra = HashMap::new();
            extra.insert("source".into(), serde_json::json!("kids_shorts_oauth"));
            extra.insert("readOnly".into(), serde_json::json!(true));
            extra.insert("ytChannelKey".into(), serde_json::json!(cid));
            for field in [
                "channelName",
                "youtubeChannelId",
                "youtubeTitle",
                "youtubeHandle",
                "subscriberCount",
                "verifiedAt",
                "niche",
                "voice",
                "accent",
                "connected",
                "oauthExpired",
                "lastOAuthError",
                "quotaBlocked",
                "quotaBlockedUntil",
                "lastQuotaError",
                "tokenRefreshedAt",
                "hasZendriverCookies",
                "zendriverCookieCount",
                "zendriverUpdatedAt",
                "canUpload",
                "mode",
                "clientIdMasked",
                "hasClientSecret",
                "hasRefreshToken",
            ] {
                if let Some(val) = ch.get(field) {
                    extra.insert(field.into(), val.clone());
                }
            }
            out.push(AccountSafe {
                id: format!("yt-ks-{cid}"),
                name: display_name,
                platform: "youtube".to_string(),
                auth_type: auth_type.to_string(),
                rtmp_server: String::new(),
                stream_key_masked: String::new(),
                has_stream_key: false,
                has_cookies: has_zd,
                has_streamlabs_token: false,
                verified: (connected && !oauth_expired) || has_zd,
                username: if !handle.is_empty() {
                    handle.to_string()
                } else {
                    cid.to_string()
                },
                topic_id: String::new(),
                use_vpn: None,
                extra,
            });
        }
        out
    }

    fn resolve_python_executable(&self) -> P9xResult<PathBuf> {
        resolve_python_bin(&self.base_dir)
    }

    fn resolve_production_timeout(&self) -> Duration {
        if let Some(t) = self.production_timeout {
            return t;
        }
        if let Ok(raw) = std::env::var("P9X_SHORTS_TIMEOUT_MS")
            && let Ok(ms) = raw.trim().parse::<u64>()
            && ms >= 60_000
        {
            return Duration::from_millis(ms.min(1_800_000));
        }
        Duration::from_secs(600)
    }

    fn resolve_output_video_path(&self, filename: &str) -> P9xResult<(String, PathBuf)> {
        let raw = filename.trim();
        if raw.contains('/') || raw.contains('\\') || raw.contains("..") {
            return Err(P9xError::BadRequest("Nombre de video inválido.".into()));
        }
        let safe = Path::new(raw)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| *s == raw && s.ends_with(".mp4"))
            .ok_or_else(|| P9xError::BadRequest("Nombre de video inválido.".into()))?;
        let mp4 = self.output_dir.join(safe);
        if std::fs::symlink_metadata(&mp4).is_err() {
            return Err(P9xError::NotFound(
                "Archivo MP4 no encontrado en output/.".into(),
            ));
        }
        let verified = p9x_core::util::ensure_existing_path_within(&self.output_dir, &mp4)?;
        Ok((safe.to_string(), verified))
    }

    fn parse_director_result(stdout: &str) -> Option<serde_json::Value> {
        if let Some(idx) = stdout.rfind("Resultado:") {
            let tail = stdout[idx + "Resultado:".len()..].trim();
            if !tail.is_empty() {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(tail)
                    && val.is_object()
                {
                    return Some(val);
                }
                let mut stream =
                    serde_json::Deserializer::from_str(tail).into_iter::<serde_json::Value>();
                if let Some(Ok(val)) = stream.next()
                    && val.is_object()
                {
                    return Some(val);
                }
            }
        }
        for line in stdout.lines().rev() {
            let trimmed = line.trim();
            if trimmed.starts_with('{')
                && trimmed.ends_with('}')
                && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
                && (val.get("status").is_some() || val.get("ok").is_some())
            {
                return Some(val);
            }
        }
        None
    }

    fn snapshot_output_mp4s(&self) -> HashSet<String> {
        let Ok(entries) = std::fs::read_dir(&self.output_dir) else {
            return HashSet::new();
        };
        entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".mp4") {
                    Some(name)
                } else {
                    None
                }
            })
            .collect()
    }

    async fn run_single_director_production(
        &self,
        account: &str,
        template: &str,
        character: &str,
        no_upload: bool,
    ) -> P9xResult<serde_json::Value> {
        use std::process::Stdio;
        use tokio::io::{AsyncBufReadExt, BufReader};

        let safe_acc = if self.is_valid_channel(account) {
            account.trim().to_ascii_lowercase()
        } else {
            "hades".to_string()
        };
        let scripts_dir = self.base_dir.join("scripts");
        let director_script = scripts_dir.join("ai_viral_director.py");
        if !director_script.is_file() {
            return Err(P9xError::ServiceUnavailable(
                "Motor de Shorts no disponible (falta ai_viral_director.py).".into(),
            ));
        }

        let mut args = vec![
            director_script.to_string_lossy().to_string(),
            "--account".to_string(),
            safe_acc.clone(),
        ];
        if !template.is_empty() && KIDS_SHORTS_TEMPLATES.iter().any(|t| t.id == template) {
            args.push("--template".to_string());
            args.push(template.to_string());
        }
        if !character.is_empty() && self.get_all_characters().iter().any(|c| c.id == character) {
            args.push("--character".to_string());
            args.push(character.to_string());
        }
        if no_upload {
            args.push("--no-upload".to_string());
        }

        let _heavy_permit = global_resource_budget().acquire_heavy_render().await?;
        let queue_wait_ms = _heavy_permit.queue_wait_ms;

        {
            let mut inner = self.inner.lock().unwrap();
            if inner.cancel_requested {
                return Err(P9xError::BadRequest(
                    "Producción cancelada por el usuario.".into(),
                ));
            }
            inner.current_job = Some(serde_json::json!({
                "account": safe_acc,
                "template": if template.is_empty() { "auto" } else { template },
                "character": if character.is_empty() { "auto" } else { character },
                "noUpload": no_upload,
                "startedAt": Utc::now().to_rfc3339(),
            }));
        }
        self.push_log(
            "info",
            &format!(
                "Produciendo Short para '{safe_acc}' (plantilla={}, personaje={}{})...",
                if template.is_empty() { "auto" } else { template },
                if character.is_empty() { "auto" } else { character },
                if no_upload { ", solo local" } else { "" }
            ),
        );
        self.emit_state();

        let pre_mp4s = self.snapshot_output_mp4s();
        let python_bin = self.resolve_python_executable()?;
        let started = Instant::now();
        let first_output_ms = Arc::new(AtomicU64::new(u64::MAX));

        let mut cmd = tokio::process::Command::new(&python_bin);
        cmd.args(&args)
            .current_dir(&self.base_dir)
            .env("PYTHONPATH", &scripts_dir)
            .env("PYTHONUNBUFFERED", "1")
            .env("P9X_MANAGED_PGROUP", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        apply_worker_thread_env(
            &mut cmd,
            global_resource_budget().config().worker_threads_limit,
        );
        #[cfg(unix)]
        {
            cmd.process_group(0);
        }

        let mut child = cmd.spawn().map_err(|e| {
            P9xError::ServiceUnavailable(format!("No se pudo lanzar ai_viral_director.py: {e}"))
        })?;
        let child_pid = child.id();
        let sampler = child_pid.map(ProcessGroupSampler::start);
        let mut pg_guard = ProcessTreeGuard::new(child_pid, None)
            .with_cancel_metric(
                global_resource_budget().clone(),
                WorkerStage::Render,
                "kids_shorts.produce".into(),
                started,
                queue_wait_ms,
                IsolationMode::ProcessGroup,
            )
            .with_cancel_runtime(WorkerRuntime::Python);
        if let Some(ref s) = sampler {
            pg_guard = pg_guard.with_cancel_sampler(s.state());
        }
        {
            let mut g = self.inner.lock().unwrap();
            g.active_worker_pid = child_pid;
        }

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let err_bridge = self.clone();
        let err_first = first_output_ms.clone();
        let stderr_task = tokio::spawn(async move {
            let mut tail: Vec<String> = Vec::new();
            if let Some(err_stream) = stderr {
                let mut lines = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let elapsed = started.elapsed().as_millis() as u64;
                    let _ = err_first.compare_exchange(
                        u64::MAX,
                        elapsed,
                        Ordering::SeqCst,
                        Ordering::Relaxed,
                    );
                    if !(trimmed.starts_with('{')
                        || trimmed.starts_with('}')
                        || trimmed.starts_with('"'))
                    {
                        err_bridge.push_log(infer_log_level(trimmed, "info"), trimmed);
                    }
                    tail.push(trimmed.to_string());
                    if tail.len() > 8 {
                        tail.remove(0);
                    }
                }
            }
            tail
        });

        let out_bridge = self.clone();
        let out_first = first_output_ms.clone();
        let stdout_task = tokio::spawn(async move {
            let mut full_stdout = String::new();
            let mut tail: Vec<String> = Vec::new();
            if let Some(out_stream) = stdout {
                let mut lines = BufReader::new(out_stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let elapsed = started.elapsed().as_millis() as u64;
                    let _ = out_first.compare_exchange(
                        u64::MAX,
                        elapsed,
                        Ordering::SeqCst,
                        Ordering::Relaxed,
                    );
                    full_stdout.push_str(&line);
                    full_stdout.push('\n');
                    if full_stdout.len() > 400_000 {
                        let cut = full_stdout.len().saturating_sub(200_000);
                        let safe_cut = full_stdout
                            .char_indices()
                            .find(|(i, _)| *i >= cut)
                            .map(|(i, _)| i)
                            .unwrap_or(0);
                        full_stdout.drain(..safe_cut);
                    }
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        if !(trimmed.starts_with('{')
                            || trimmed.starts_with('}')
                            || trimmed.starts_with('"'))
                        {
                            out_bridge.push_log(infer_log_level(trimmed, "info"), trimmed);
                        }
                        tail.push(trimmed.to_string());
                        if tail.len() > 8 {
                            tail.remove(0);
                        }
                    }
                }
            }
            (full_stdout, tail)
        });

        let timeout = self.resolve_production_timeout();
        let timeout_secs = timeout.as_secs().max(1);
        let status = match tokio::time::timeout(timeout, child.wait()).await {
            Ok(res) => res?,
            Err(_) => {
                let sampled = sampler.map(ProcessGroupSampler::finish).unwrap_or_default();
                pg_guard.terminate_now();
                let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
                let ttfo = first_output_ms.load(Ordering::SeqCst);
                global_resource_budget().record_metric(StageMetricRecord {
                    timestamp: Utc::now().to_rfc3339(),
                    stage: WorkerStage::Render,
                    runtime: WorkerRuntime::Python,
                    job_name: "kids_shorts.produce".into(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    queue_wait_ms,
                    time_to_first_output_ms: (ttfo != u64::MAX).then_some(ttfo),
                    external_wait_ms: 0,
                    cpu_user_ms: sampled.cpu_user_ms,
                    cpu_sys_ms: sampled.cpu_sys_ms,
                    peak_rss_kb: sampled.peak_rss_kb,
                    peak_pss_kb: sampled.peak_pss_kb,
                    temp_bytes: None,
                    media_duration_ms: None,
                    rtf: None,
                    exit_code: None,
                    outcome: StageOutcome::Timeout,
                    failure_reason: FailureReason::Timeout,
                    isolation_mode: IsolationMode::ProcessGroup,
                    reason: Some(format!("timeout_{timeout_secs}s")),
                });
                {
                    let mut g = self.inner.lock().unwrap();
                    if g.active_worker_pid == child_pid {
                        g.active_worker_pid = None;
                    }
                }
                self.push_log(
                    "error",
                    &format!("Timeout de producción ({timeout_secs}s) alcanzado; grupo de procesos detenido."),
                );
                return Err(P9xError::ServiceUnavailable(format!(
                    "Error en motor Kids Shorts (timeout {timeout_secs}s)"
                )));
            }
        };

        let sampled = sampler.map(ProcessGroupSampler::finish).unwrap_or_default();
        if let Some(pid) = child_pid {
            terminate_process_group(pid, None);
        }
        pg_guard.disarm();

        let was_cancelled = {
            let mut g = self.inner.lock().unwrap();
            if g.active_worker_pid == child_pid {
                g.active_worker_pid = None;
            }
            g.cancel_requested
        };

        let ttfo = first_output_ms.load(Ordering::SeqCst);
        let outcome = if was_cancelled {
            StageOutcome::Cancelled
        } else if status.success() {
            StageOutcome::Ok
        } else {
            StageOutcome::Failed
        };
        let failure_reason = if was_cancelled {
            FailureReason::Cancelled
        } else if status.success() {
            FailureReason::Completed
        } else {
            FailureReason::NonzeroExit
        };
        global_resource_budget().record_metric(StageMetricRecord {
            timestamp: Utc::now().to_rfc3339(),
            stage: WorkerStage::Render,
            runtime: WorkerRuntime::Python,
            job_name: "kids_shorts.produce".into(),
            duration_ms: started.elapsed().as_millis() as u64,
            queue_wait_ms,
            time_to_first_output_ms: (ttfo != u64::MAX).then_some(ttfo),
            external_wait_ms: 0,
            cpu_user_ms: sampled.cpu_user_ms,
            cpu_sys_ms: sampled.cpu_sys_ms,
            peak_rss_kb: sampled.peak_rss_kb,
            peak_pss_kb: sampled.peak_pss_kb,
            temp_bytes: None,
            media_duration_ms: None,
            rtf: None,
            exit_code: status.code(),
            outcome,
            failure_reason,
            isolation_mode: IsolationMode::ProcessGroup,
            reason: if status.success() {
                None
            } else if was_cancelled {
                Some("cancelled".into())
            } else {
                Some(format!("exit_{:?}", status.code()))
            },
        });

        let stderr_tail = stderr_task.await.unwrap_or_default();
        let (full_stdout, stdout_tail) = stdout_task.await.unwrap_or_default();

        if was_cancelled {
            return Err(P9xError::BadRequest(
                "Producción cancelada por el usuario.".into(),
            ));
        }

        let post_mp4s = self.snapshot_output_mp4s();
        let mut new_mp4s: Vec<String> = post_mp4s.difference(&pre_mp4s).cloned().collect();
        new_mp4s.sort();

        if !status.success() {
            let tail = if !stderr_tail.is_empty() {
                stderr_tail.join(" | ")
            } else {
                stdout_tail.join(" | ")
            };
            if let Some(mp4_name) = new_mp4s.first() {
                // Preserve rendered MP4 and mark uncertain/interrupted instead of discarding it.
                let err_msg = format!(
                    "Motor Kids Shorts terminó abruptamente (exit {:?}) tras generar {mp4_name}; MP4 preservado.",
                    status.code()
                );
                self.push_log("warn", &err_msg);
                return Ok(serde_json::json!({
                    "status": "uncertain",
                    "account": safe_acc,
                    "filename": mp4_name,
                    "preservedMp4": true,
                    "error": if tail.is_empty() { err_msg } else { format!("{err_msg} ({tail})") },
                }));
            }
            let detail = if tail.is_empty() {
                format!("exit {:?}", status.code())
            } else {
                tail.chars().take(260).collect()
            };
            return Err(P9xError::BadGateway(format!(
                "Error en motor Kids Shorts (exit {:?}): {detail}",
                status.code()
            )));
        }

        if let Some(parsed) = Self::parse_director_result(&full_stdout) {
            return Ok(parsed);
        }

        // Exit 0 without valid JSON payload: never emit a false success when output is ambiguous/truncated.
        let preserved = new_mp4s.first().cloned();
        let msg = if let Some(ref mp4_name) = preserved {
            format!(
                "Salida JSON ambigua o truncada de ai_viral_director.py tras generar {mp4_name}; MP4 preservado sin confirmar publicación."
            )
        } else {
            "Salida JSON ambigua o truncada de ai_viral_director.py; resultado no confirmado.".into()
        };
        self.push_log("warn", &msg);
        Ok(serde_json::json!({
            "status": "uncertain",
            "account": safe_acc,
            "filename": preserved,
            "preservedMp4": preserved.is_some(),
            "error": msg,
        }))
    }

    async fn run_production_queue(&self, payload: serde_json::Value) -> P9xResult<serde_json::Value> {
        let req_acc = payload["account"]
            .as_str()
            .unwrap_or("rotate")
            .trim()
            .to_ascii_lowercase();
        let template = payload["template"].as_str().unwrap_or("").trim().to_string();
        let character = payload["character"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        let no_upload = match payload.get("noUpload").and_then(|v| v.as_bool()) {
            Some(explicit) => explicit,
            None => !self.inner.lock().unwrap().settings.auto_upload,
        };

        let queue: Vec<String> = match req_acc.as_str() {
            "all" => KIDS_SHORTS_CHANNELS
                .iter()
                .map(|c| c.id.to_string())
                .collect(),
            "rotate" => vec![self.get_next_rotation_account(&self.parse_history_entries())],
            other => vec![other.to_string()],
        };

        let mut last_result = serde_json::json!({
            "status": "error",
            "error": "Cola de producción vacía.",
        });
        let mut produced_count = 0usize;

        for acc in &queue {
            if self.inner.lock().unwrap().cancel_requested {
                return Err(P9xError::BadRequest(
                    "Producción cancelada por el usuario.".into(),
                ));
            }
            let mut res = self
                .run_single_director_production(acc, &template, &character, no_upload)
                .await?;
            if let Some(obj) = res.as_object_mut() {
                obj.insert("finishedAt".into(), serde_json::json!(Utc::now().to_rfc3339()));
            }
            {
                let mut inner = self.inner.lock().unwrap();
                inner.last_result = Some(res.clone());
            }
            last_result = res;
            produced_count += 1;
            self.emit_state();
        }

        let final_status = last_result["status"].as_str().unwrap_or("");
        if final_status == "uncertain" {
            self.push_log(
                "warn",
                "Producción finalizada con resultado incierto; revisa el MP4 antes de republicar.",
            );
        } else {
            self.push_log(
                "ok",
                &format!(
                    "Producción finalizada ({produced_count} Short{}).",
                    if produced_count == 1 { "" } else { "s" }
                ),
            );
        }
        Ok(last_result)
    }

    pub async fn upload_video(&self, payload: serde_json::Value) -> P9xResult<serde_json::Value> {
        let filename = payload["filename"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| P9xError::BadRequest("Falta filename para subir video.".into()))?;
        let (safe_name, abs_path) = self.resolve_output_video_path(filename)?;
        let account = payload["account"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("hades");
        let safe_acc = if self.is_valid_channel(account) {
            account.to_ascii_lowercase()
        } else {
            "hades".to_string()
        };
        let title = payload["title"].as_str().unwrap_or("").trim();
        let description = payload["description"].as_str().unwrap_or("").trim();
        let pinned_comment = payload["pinnedComment"].as_str().unwrap_or("").trim();
        let privacy = payload["privacy"].as_str().unwrap_or("public");
        let tags: Vec<String> = match payload.get("tags") {
            Some(serde_json::Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                .map(ToOwned::to_owned)
                .collect(),
            Some(serde_json::Value::String(s)) => s
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(ToOwned::to_owned)
                .collect(),
            _ => Vec::new(),
        };

        let meta_path = self.output_dir.join(format!("{safe_name}.meta.json"));
        let meta_opt = meta_path.is_file().then_some(meta_path.as_path());
        let (sha, _) = PublicationLedger::sha256_file(&abs_path)?;
        let idempotency_key = format!("yt:{safe_acc}:{}", &sha[..16]);

        let result = self
            .upload_external_mp4_via_oauth_internal(
                &abs_path,
                &safe_acc,
                title,
                description,
                &tags,
                privacy,
                &idempotency_key,
                if pinned_comment.is_empty() {
                    None
                } else {
                    Some(pinned_comment)
                },
                meta_opt,
            )
            .await?;

        // Update sidecar .meta.json atomically while preserving the MP4 on disk.
        let mut cur_meta = std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(obj) = cur_meta.as_object_mut() {
            if !title.is_empty() {
                obj.insert(
                    "title".into(),
                    serde_json::json!(title.chars().take(100).collect::<String>()),
                );
            }
            if !description.is_empty() {
                obj.insert(
                    "description".into(),
                    serde_json::json!(description.chars().take(4000).collect::<String>()),
                );
            }
            let st = result["status"].as_str().unwrap_or("error");
            obj.insert("upload_status".into(), serde_json::json!(st));
            if let Some(vid) = result["video_id"].as_str().filter(|s| !s.is_empty()) {
                obj.insert("youtube_video_id".into(), serde_json::json!(vid));
            }
            obj.insert("uploaded_channel".into(), serde_json::json!(safe_acc));
            obj.insert(
                "uploaded_at".into(),
                serde_json::json!(Utc::now().to_rfc3339()),
            );
            let _ = atomic_write_json(&meta_path, &cur_meta, None);
        }

        self.emit_state();
        let status = result["status"].as_str().unwrap_or("error");
        if status != "success" && status != "simulated" {
            let err_msg = result["error"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("YouTube no completó la publicación.");
            if status == "uncertain" {
                return Err(P9xError::BadGateway(format!(
                    "Publicación en estado incierto (MP4 preservado): {err_msg}"
                )));
            }
            return Err(P9xError::BadRequest(err_msg.to_string()));
        }
        Ok(result)
    }

    pub async fn upload_pending_simulated(
        &self,
        payload: serde_json::Value,
    ) -> P9xResult<serde_json::Value> {
        let max_count = payload["maxCount"]
            .as_u64()
            .unwrap_or(6)
            .clamp(1, 12) as usize;
        let videos: Vec<KidsVideoItem> = self.list_output_videos().into_iter().take(40).collect();
        let channel_map: HashMap<String, serde_json::Value> = self
            .get_oauth_summary()
            .into_iter()
            .filter_map(|c| {
                let id = c["id"].as_str()?.to_ascii_lowercase();
                Some((id, c))
            })
            .collect();

        let all_pending: Vec<KidsVideoItem> = videos
            .into_iter()
            .filter(|v| {
                let st = v.status.to_ascii_lowercase();
                matches!(
                    st.as_str(),
                    "simulated" | "oauth_expired" | "local_only" | "quota_exceeded"
                ) || v.youtube_video_id.starts_with("simulated")
                    || v.youtube_video_id.starts_with("oauth_expired")
            })
            .collect();

        if all_pending.is_empty() {
            return Ok(serde_json::json!({
                "ok": true,
                "uploaded": 0,
                "failed": 0,
                "skipped": 0,
                "items": [],
                "message": "No hay Shorts pendientes por subir.",
            }));
        }

        let mut ready = Vec::new();
        let mut skipped_items = Vec::new();
        for v in all_pending {
            let acc = if v.account.trim().is_empty() {
                "hades".to_string()
            } else {
                v.account.to_ascii_lowercase()
            };
            if let Some(ch) = channel_map.get(&acc)
                && ch["canUpload"].as_bool() == Some(false)
            {
                let err_msg = if ch["oauthExpired"].as_bool() == Some(true) {
                    format!("Canal '{acc}' con OAuth expirado y sin cookies Zendriver.")
                } else {
                    format!("Canal '{acc}' sin OAuth ni cookies Zendriver.")
                };
                skipped_items.push(serde_json::json!({
                    "filename": v.filename,
                    "account": acc,
                    "status": "skipped_auth",
                    "error": err_msg,
                }));
            } else {
                ready.push(v);
            }
        }

        let mut items = skipped_items.clone();
        let mut uploaded = 0usize;
        let mut failed = 0usize;
        for v in ready.into_iter().take(max_count) {
            let acc = if v.account.trim().is_empty() {
                "hades".to_string()
            } else {
                v.account.clone()
            };
            match self
                .upload_video(serde_json::json!({
                    "filename": v.filename,
                    "account": acc,
                    "title": v.title,
                }))
                .await
            {
                Ok(res) => {
                    let st = res["status"].as_str().unwrap_or("error");
                    if st == "success" {
                        uploaded += 1;
                    } else {
                        failed += 1;
                    }
                    items.push(serde_json::json!({
                        "filename": v.filename,
                        "account": acc,
                        "status": st,
                        "videoId": res["video_id"].as_str().unwrap_or(""),
                        "error": res["error"].as_str().unwrap_or(""),
                    }));
                }
                Err(err) => {
                    failed += 1;
                    items.push(serde_json::json!({
                        "filename": v.filename,
                        "account": acc,
                        "status": "error",
                        "error": err.to_string(),
                    }));
                }
            }
        }

        self.emit_state();
        Ok(serde_json::json!({
            "ok": uploaded > 0 || (failed == 0 && skipped_items.is_empty()),
            "uploaded": uploaded,
            "failed": failed,
            "skipped": skipped_items.len(),
            "items": items,
        }))
    }

    pub fn publishing_available(&self) -> bool {
        self.base_dir.join("scripts/ai_viral_director.py").is_file()
    }

    pub fn start_production(&self, payload: serde_json::Value) -> P9xResult<serde_json::Value> {
        if !self.publishing_available() {
            return Err(P9xError::ServiceUnavailable("Motor de Shorts no disponible.".into()));
        }
        let account = payload["account"].as_str().unwrap_or("rotate");
        if !matches!(account, "all" | "rotate") && !self.is_valid_channel(account) {
            return Err(P9xError::BadRequest("Canal YouTube inválido.".into()));
        }
        let gate = self.worker_gate.clone().try_lock_owned()
            .map_err(|_| P9xError::Conflict("Ya hay una operación de Shorts en curso.".into()))?;
        let removed_stale = self.cleanup_part_files(Some(Duration::from_secs(15 * 60)), None);
        if removed_stale > 0 {
            self.push_log(
                "info",
                &format!("Limpieza inicial: {removed_stale} archivo(s) .mp4.part huérfanos eliminados."),
            );
        }
        let started_at = SystemTime::now();
        let job = serde_json::json!({
            "account": account, "queue": [account], "startedAt": Utc::now().to_rfc3339(),
            "template": payload["template"], "character": payload["character"],
        });
        {
            let mut inner = self.inner.lock().unwrap();
            inner.is_producing = true;
            inner.cancel_requested = false;
            inner.production_started_at = Some(started_at);
            inner.current_job = Some(job.clone());
        }
        let bridge = self.clone();
        tokio::spawn(async move {
            let _gate = gate;
            let result = bridge.run_production_queue(payload).await;
            let was_cancelled = {
                let inner = bridge.inner.lock().unwrap();
                inner.cancel_requested
            };
            let output = match result {
                Ok(value) => value,
                Err(_error) if was_cancelled => {
                    let since = started_at.checked_sub(Duration::from_secs(2));
                    let removed = bridge.cleanup_part_files(Some(Duration::from_secs(15 * 60)), since);
                    bridge.push_log(
                        "warn",
                        &format!("Producción Kids Shorts cancelada ({removed} .mp4.part limpiados)."),
                    );
                    serde_json::json!({
                        "status": "cancelled",
                        "error": "Producción cancelada por el usuario.",
                        "finishedAt": Utc::now().to_rfc3339(),
                    })
                }
                Err(error) => {
                    bridge.push_log("error", &format!("Error en producción Kids Shorts: {error}"));
                    serde_json::json!({
                        "status": "error",
                        "error": error.to_string(),
                        "finishedAt": Utc::now().to_rfc3339(),
                    })
                }
            };
            {
                let mut inner = bridge.inner.lock().unwrap();
                inner.current_job = None;
                inner.is_producing = false;
                inner.cancel_requested = false;
                inner.production_started_at = None;
                inner.last_result = Some(output);
            }
            bridge.emit_state();
        });
        self.emit_state();
        Ok(job)
    }

    pub async fn cancel_production(&self) -> P9xResult<serde_json::Value> {
        let (pid, started_at, is_producing) = {
            let mut inner = self.inner.lock().unwrap();
            if !inner.is_producing && inner.active_worker_pid.is_none() {
                return Ok(serde_json::json!({
                    "ok": true,
                    "cancelled": false,
                    "message": "No hay ninguna producción de Shorts en curso.",
                }));
            }
            inner.cancel_requested = true;
            (inner.active_worker_pid, inner.production_started_at, inner.is_producing)
        };

        if let Some(pgid) = pid {
            signal_process_group(pgid, "-TERM");
            for _ in 0..15 {
                let still_running = {
                    let inner = self.inner.lock().unwrap();
                    inner.active_worker_pid == Some(pgid)
                };
                if !still_running {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let still_running = {
                let inner = self.inner.lock().unwrap();
                inner.active_worker_pid == Some(pgid)
            };
            if still_running {
                signal_process_group(pgid, "-KILL");
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        } else if is_producing {
            // Worker not yet spawned or already finishing; wait briefly for cancel flag to apply
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        let since = started_at.and_then(|t| t.checked_sub(Duration::from_secs(2)));
        let removed_parts = self.cleanup_part_files(Some(Duration::from_secs(15 * 60)), since);
        self.push_log(
            "warn",
            &format!("Solicitud de cancelación aplicada ({removed_parts} archivo(s) .mp4.part eliminados)."),
        );
        self.emit_state();
        Ok(serde_json::json!({
            "ok": true,
            "cancelled": true,
            "removedPartFiles": removed_parts,
            "message": "Producción de Kids Shorts cancelada.",
        }))
    }

    pub async fn publish_existing(&self, action: &str, payload: serde_json::Value) -> P9xResult<serde_json::Value> {
        let _gate = self.worker_gate.try_lock()
            .map_err(|_| P9xError::Conflict("Ya hay una operación de Shorts en curso.".into()))?;
        let result = match action {
            "upload" => self.upload_video(payload).await?,
            "pending" => self.upload_pending_simulated(payload).await?,
            other => {
                return Err(P9xError::BadRequest(format!(
                    "Operación de Shorts desconocida: '{other}'."
                )));
            }
        };
        self.emit_state();
        Ok(result)
    }

    /// Attempts to upload an external MP4 directly in Rust via YouTube Data API v3
    /// resumable OAuth2 upload, backed by the durable `PublicationLedger`.
    pub async fn upload_external_mp4_via_oauth(
        &self,
        video_path: &Path,
        account: &str,
        title: &str,
        description: &str,
        tags: &[String],
        privacy: &str,
    ) -> P9xResult<serde_json::Value> {
        let (sha, _) = PublicationLedger::sha256_file(video_path)?;
        let default_key = format!("yt:{}:{}", account.trim().to_ascii_lowercase(), &sha[..16]);
        self.upload_external_mp4_via_oauth_with_key(
            video_path,
            account,
            title,
            description,
            tags,
            privacy,
            &default_key,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upload_external_mp4_via_oauth_with_key(
        &self,
        video_path: &Path,
        account: &str,
        title: &str,
        description: &str,
        tags: &[String],
        privacy: &str,
        idempotency_key: &str,
    ) -> P9xResult<serde_json::Value> {
        self.upload_external_mp4_via_oauth_internal(
            video_path,
            account,
            title,
            description,
            tags,
            privacy,
            idempotency_key,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn upload_external_mp4_via_oauth_internal(
        &self,
        video_path: &Path,
        account: &str,
        title: &str,
        description: &str,
        tags: &[String],
        privacy: &str,
        idempotency_key: &str,
        pinned_comment: Option<&str>,
        meta_file: Option<&Path>,
    ) -> P9xResult<serde_json::Value> {
        let cid = account.trim().to_ascii_lowercase();
        if !self.is_valid_channel(&cid) {
            return Err(P9xError::BadRequest("Canal YouTube inválido.".into()));
        }
        let parsed = crate::youtube_publisher::publish_video_resumable(
            &self.http,
            &self.yt_publisher_config,
            crate::youtube_publisher::YouTubePublishRequest {
                video_path,
                account_id: &cid,
                title,
                description,
                tags,
                privacy,
                idempotency_key,
                pinned_comment,
                meta_file,
                oauth_file: &self.oauth_file,
                ledger_path: self.zendriver_data_dir.join("publication_ledger.json"),
            },
        )
        .await?;

        let st = parsed["status"].as_str().unwrap_or("error");
        let vid = parsed["video_id"].as_str().unwrap_or("").trim();
        if let Some(warn) = parsed["comment_warning"].as_str().filter(|s| !s.is_empty()) {
            self.push_log(
                "warn",
                &format!("Comentario inicial no publicado en {vid} ({cid}): {warn}"),
            );
        }
        let log_lvl = if st == "success" {
            "ok"
        } else if matches!(st, "simulated" | "processing" | "uncertain") {
            "warn"
        } else {
            "error"
        };
        self.push_log(
            log_lvl,
            &format!("Subida YouTube OAuth2 ({cid}): status={st} video_id={vid}"),
        );
        Ok(parsed)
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
            g.triggered_slots_date = today.clone();
            g.triggered_slots_today.clear();
        }
        let now = Local::now();
        let hhmm = format!("{:02}:{:02}", now.hour(), now.minute());
        let jitter = g.settings.jitter_min;
        for (idx, slot) in g.settings.schedule.clone().into_iter().enumerate() {
            if !slot.enabled {
                continue;
            }
            let effective = effective_slot_time_for_date(&slot, idx, &today, jitter);
            let key = format!("{}@{}", slot.time, slot.account);
            if effective == hhmm && !g.triggered_slots_today.contains(&key) {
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
                if (field == "channel" && !self.is_valid_channel(value)) || (field == "role" && !matches!(value, "hero" | "monster")) {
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

    /// Bounded external Python boundary for Pillow sprite validation/normalization
    /// (`trending_characters.py`). Catalog JSON reads/caching stay in Rust.
    async fn run_trending_worker(&self, args: &[String], seconds: u64) -> P9xResult<serde_json::Value> {
        let scripts = self.base_dir.join("scripts");
        let script = scripts.join("trending_characters.py");
        if !script.is_file() {
            return Err(P9xError::FailedDependency("Falta el motor externo de tendencias de Shorts.".into()));
        }
        std::fs::create_dir_all(&self.data_dir)?;
        let python_bin = self.resolve_python_executable()?;
        let started = Instant::now();
        let mut cmd = tokio::process::Command::new(&python_bin);
        cmd.arg(&script)
            .args(args)
            .current_dir(&self.base_dir)
            .env("PYTHONPATH", &scripts)
            .env("PYTHONUNBUFFERED", "1")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        apply_worker_thread_env(&mut cmd, global_resource_budget().config().worker_threads_limit);
        #[cfg(unix)]
        {
            cmd.process_group(0);
        }

        let child = cmd.spawn().map_err(|_| {
            P9xError::ServiceUnavailable("No se pudo iniciar Python para el motor de tendencias.".into())
        })?;
        let child_pid = child.id();
        let sampler = child_pid.map(ProcessGroupSampler::start);
        let mut pg_guard = ProcessTreeGuard::new(child_pid, None);

        let output = match tokio::time::timeout(Duration::from_secs(seconds), child.wait_with_output()).await {
            Ok(Ok(out)) => {
                let sampled = sampler.map(ProcessGroupSampler::finish).unwrap_or_default();
                if let Some(pid) = child_pid {
                    terminate_process_group(pid, None);
                }
                pg_guard.disarm();
                global_resource_budget().record_metric(StageMetricRecord {
                    timestamp: Utc::now().to_rfc3339(),
                    stage: WorkerStage::Discovery,
                    runtime: WorkerRuntime::Python,
                    job_name: "kids_shorts.trending_characters".into(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    queue_wait_ms: 0,
                    time_to_first_output_ms: None,
                    external_wait_ms: 0,
                    cpu_user_ms: sampled.cpu_user_ms,
                    cpu_sys_ms: sampled.cpu_sys_ms,
                    peak_rss_kb: sampled.peak_rss_kb,
                    peak_pss_kb: sampled.peak_pss_kb,
                    temp_bytes: None,
                    media_duration_ms: None,
                    rtf: None,
                    exit_code: out.status.code(),
                    outcome: if out.status.success() {
                        StageOutcome::Ok
                    } else {
                        StageOutcome::Failed
                    },
                    failure_reason: if out.status.success() {
                        FailureReason::Completed
                    } else {
                        FailureReason::NonzeroExit
                    },
                    isolation_mode: IsolationMode::ProcessGroup,
                    reason: None,
                });
                out
            }
            Ok(Err(_)) => {
                let _ = sampler.map(ProcessGroupSampler::finish);
                pg_guard.terminate_now();
                return Err(P9xError::ServiceUnavailable(
                    "No se pudo iniciar Python para el motor de tendencias.".into(),
                ));
            }
            Err(_) => {
                let sampled = sampler.map(ProcessGroupSampler::finish).unwrap_or_default();
                pg_guard.terminate_now();
                global_resource_budget().record_metric(StageMetricRecord {
                    timestamp: Utc::now().to_rfc3339(),
                    stage: WorkerStage::Discovery,
                    runtime: WorkerRuntime::Python,
                    job_name: "kids_shorts.trending_characters".into(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    queue_wait_ms: 0,
                    time_to_first_output_ms: None,
                    external_wait_ms: 0,
                    cpu_user_ms: sampled.cpu_user_ms,
                    cpu_sys_ms: sampled.cpu_sys_ms,
                    peak_rss_kb: sampled.peak_rss_kb,
                    peak_pss_kb: sampled.peak_pss_kb,
                    temp_bytes: None,
                    media_duration_ms: None,
                    rtf: None,
                    exit_code: None,
                    outcome: StageOutcome::Timeout,
                    failure_reason: FailureReason::Timeout,
                    isolation_mode: IsolationMode::ProcessGroup,
                    reason: Some(format!("timeout_{seconds}s")),
                });
                return Err(P9xError::ServiceUnavailable(
                    "El motor de tendencias excedió el tiempo permitido.".into(),
                ));
            }
        };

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
        let (is_producing, current_job, last_result, settings, logs) = {
            let g = self.inner.lock().unwrap();
            (
                g.is_producing,
                g.current_job.clone(),
                g.last_result.clone(),
                g.settings.clone(),
                g.logs.iter().rev().take(40).cloned().collect::<Vec<_>>(),
            )
        };

        let history = self.parse_history_entries();
        let raw_oauth = self.read_oauth_raw();
        let mut account_stats: HashMap<String, usize> = self
            .known_channels(&raw_oauth)
            .into_iter()
            .map(|c| (c.id, 0))
            .collect();
        let mut template_stats: HashMap<String, usize> = HashMap::new();
        let today_prefix = local_date_key();
        let mut produced_today = 0usize;

        for entry in &history {
            if !entry.account.is_empty() {
                *account_stats.entry(entry.account.clone()).or_insert(0) += 1;
            }
            if !entry.template.is_empty() {
                *template_stats.entry(entry.template.clone()).or_insert(0) += 1;
            }
            if entry.date.starts_with(&today_prefix) {
                produced_today += 1;
            }
        }

        let videos = self.list_output_videos();
        let oauth_channels = self.get_oauth_summary();
        let pending_upload_count = videos
            .iter()
            .filter(|v| {
                let st = v.status.to_ascii_lowercase();
                matches!(
                    st.as_str(),
                    "simulated" | "oauth_expired" | "local_only" | "quota_exceeded"
                ) || v.youtube_video_id.starts_with("simulated")
                    || v.youtube_video_id.starts_with("oauth_expired")
            })
            .count();
        let oauth_expired_count = oauth_channels
            .iter()
            .filter(|c| c.get("oauthExpired").and_then(|v| v.as_bool()) == Some(true))
            .count();
        let quota_blocked_count = oauth_channels
            .iter()
            .filter(|c| c.get("quotaBlocked").and_then(|v| v.as_bool()) == Some(true))
            .count();

        let structured_history_count = std::fs::read_to_string(self.data_dir.join("production_history.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.as_array().map(Vec::len))
            .unwrap_or(history.len());

        let now = Local::now();
        let now_hhmm = format!("{:02}:{:02}", now.hour(), now.minute());
        let enriched_schedule: Vec<serde_json::Value> = settings
            .schedule
            .iter()
            .enumerate()
            .map(|(idx, slot)| {
                let effective = effective_slot_time_for_date(slot, idx, &today_prefix, settings.jitter_min);
                serde_json::json!({
                    "time": slot.time,
                    "account": slot.account,
                    "template": slot.template,
                    "enabled": slot.enabled,
                    "effectiveTime": effective,
                })
            })
            .collect();

        let mut enabled_slots: Vec<&serde_json::Value> = enriched_schedule
            .iter()
            .filter(|s| s.get("enabled").and_then(|v| v.as_bool()) != Some(false))
            .collect();
        enabled_slots.sort_by(|a, b| {
            let ea = a
                .get("effectiveTime")
                .or_else(|| a.get("time"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let eb = b
                .get("effectiveTime")
                .or_else(|| b.get("time"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            ea.cmp(eb)
        });
        let next_slot = enabled_slots
            .iter()
            .copied()
            .find(|s| {
                let eff = s
                    .get("effectiveTime")
                    .or_else(|| s.get("time"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                eff > now_hhmm.as_str()
            })
            .or_else(|| enabled_slots.first().copied());
        let next_slot_info = next_slot.map(|s| {
            let eff = s
                .get("effectiveTime")
                .or_else(|| s.get("time"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            serde_json::json!({
                "time": s.get("time").and_then(|v| v.as_str()).unwrap_or(""),
                "effectiveTime": eff,
                "account": s.get("account").and_then(|v| v.as_str()).unwrap_or(""),
                "tomorrow": eff <= now_hhmm.as_str(),
            })
        });

        let mut settings_json = serde_json::to_value(&settings).unwrap_or_default();
        if let Some(obj) = settings_json.as_object_mut() {
            obj.insert("schedule".into(), serde_json::Value::Array(enriched_schedule));
        }

        let recent_history: Vec<&KidsHistoryEntry> = history.iter().rev().take(20).collect();

        serde_json::json!({
            "available": self.base_dir.exists(),
            "baseDir": self.base_dir,
            "publishingAvailable": self.publishing_available(),
            "isProducing": is_producing,
            "currentJob": current_job,
            "lastResult": last_result,
            "settings": settings_json,
            "nextSlotInfo": next_slot_info,
            "antiBot": {
                "jitterMin": settings.jitter_min,
                "minGlobalGapMin": settings.min_global_gap_min,
                "thumbnailsDisabled": true,
                "delayedCommentSec": "45-135",
                "structuredHistoryCount": structured_history_count,
                "structuredHistoryMax": 600,
                "quotaBlockedCount": quota_blocked_count,
            },
            "nextRotationAccount": self.get_next_rotation_account(&history),
            "totalProduced": history.len(),
            "producedToday": produced_today,
            "pendingUploadCount": pending_upload_count,
            "oauthExpiredCount": oauth_expired_count,
            "quotaBlockedCount": quota_blocked_count,
            "accountStats": account_stats,
            "templateStats": template_stats,
            "googleApp": self.get_google_app_summary(),
            "channels": oauth_channels,
            "templates": KIDS_SHORTS_TEMPLATES,
            "characters": self.get_all_characters(),
            "trendingCharacters": self.trending_characters(),
            "videos": videos,
            "recentHistory": recent_history,
            "logs": logs,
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

    #[cfg(unix)]
    #[test]
    fn oauth_writer_creates_and_replaces_credentials_with_mode_0600() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!("p9x_oauth_{}", uuid::Uuid::new_v4()));
        let mut paths = AppPaths::new(&root);
        paths.kids_shorts_base_dir = root.join("kids");
        let bridge = KidsShortsBridge::new(&paths, EventBus::default(), None);
        let credentials = serde_json::Map::new();
        let mode = || std::fs::metadata(&bridge.oauth_file).unwrap().permissions().mode() & 0o777;

        bridge.write_oauth_raw(&credentials).unwrap();
        assert_eq!(mode(), 0o600);

        std::fs::set_permissions(&bridge.oauth_file, std::fs::Permissions::from_mode(0o644))
            .unwrap();
        let replacement = serde_json::json!({ "hades": { "oauth_expired": false } });
        bridge.write_oauth_raw(replacement.as_object().unwrap()).unwrap();
        assert_eq!(mode(), 0o600);
        assert_eq!(bridge.read_oauth_raw(), *replacement.as_object().unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }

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

    #[test]
    fn test_kids_shorts_snapshot_videos_jitter_and_projection() {
        let tmp = std::env::temp_dir().join(format!("p9x_kids_snap_{}", uuid::Uuid::new_v4()));
        let kids_base = tmp.join("kids_base");
        std::fs::create_dir_all(kids_base.join("config")).unwrap();
        std::fs::create_dir_all(kids_base.join("data")).unwrap();
        std::fs::create_dir_all(kids_base.join("output")).unwrap();

        let mut paths = AppPaths::new(&tmp);
        paths.kids_shorts_base_dir = kids_base.clone();
        let bridge = KidsShortsBridge::new(&paths, EventBus::default(), None);

        // 1. Deterministic jitter parity
        let slot = ScheduleSlot {
            time: "14:05".into(),
            account: "hades".into(),
            template: String::new(),
            enabled: true,
        };
        assert_eq!(effective_slot_time_for_date(&slot, 0, "2026-12-14", 0), "14:05");
        let eff_a = effective_slot_time_for_date(&slot, 0, "2026-12-14", 14);
        let eff_b = effective_slot_time_for_date(&slot, 0, "2026-12-14", 14);
        assert_eq!(eff_a, eff_b);
        let eff_min: u32 = eff_a.split(':').nth(1).unwrap().parse().unwrap();
        assert_ne!(eff_min % 15, 0);

        // 2. OAuth accounts including expired channel + dynamic channel + quota breaker
        let future_quota = (Utc::now() + chrono::Duration::hours(4)).to_rfc3339();
        let oauth_raw = serde_json::json!({
            "hades": {
                "channel_name": "Hades Terror",
                "client_id": "1234567890-hades.apps.googleusercontent.com",
                "client_secret": "GOCSPX-topsecret-hades",
                "refresh_token": "1//refresh-hades-secret",
                "access_token": "ya29.access-hades-secret",
                "oauth_expired": false,
                "youtube_channel_id": "UC_HADES",
                "youtube_title": "Hades VKS",
                "youtube_handle": "@hadesvks",
                "subscriber_count": 12
            },
            "angel": {
                "channel_name": "Angel Speedrun",
                "client_id": "1234567890-angel.apps.googleusercontent.com",
                "client_secret": "GOCSPX-topsecret-angel",
                "refresh_token": "1//refresh-angel-secret",
                "access_token": "",
                "oauth_expired": true,
                "last_oauth_error": "Google rechazó el token de renovación. Reconecta el canal.",
                "quota_blocked_until": future_quota,
                "last_quota_error": "HTTP 403 quotaExceeded",
                "youtube_title": "Angel VKS",
                "youtube_handle": "@angelvks"
            },
            "nova_kids": {
                "channel_name": "Nova Gamer",
                "client_id": "1234567890-nova.apps.googleusercontent.com",
                "client_secret": "GOCSPX-topsecret-nova",
                "refresh_token": "1//refresh-nova-secret",
                "oauth_expired": false,
                "youtube_title": "Nova Gamer YT",
                "youtube_handle": "@novagamer"
            }
        });
        bridge
            .write_oauth_raw(oauth_raw.as_object().unwrap())
            .unwrap();
        assert!(bridge.is_valid_channel("nova_kids"));
        bridge
            .save_zendriver_cookies("hades", "SID=abc123; SAPISID=xyz789")
            .unwrap();

        // 3. Dynamic character + history + output video + stale part file
        std::fs::write(
            kids_base.join("data/dynamic_characters.json"),
            serde_json::json!({
                "dyn_hero": { "name": "Dyn Hero", "game": "Roblox", "channel": "hades" }
            })
            .to_string(),
        )
        .unwrap();
        let today = local_date_key();
        std::fs::write(
            kids_base.join("historial_basura.md"),
            format!(
                "Fecha: {today} 10:00:00 | Cuenta: hades | Plantilla: shadow_guess | Personaje: roblox_seek | Video: short_shadow_guess_hades_1.mp4 | QA: 9/10 | Status: simulated | Título: Sombra de Seek\n"
            ),
        )
        .unwrap();
        std::fs::write(
            kids_base.join("output/short_shadow_guess_hades_1.mp4"),
            b"fake-mp4-bytes",
        )
        .unwrap();
        std::fs::write(
            kids_base.join("output/short_shadow_guess_hades_1.mp4.meta.json"),
            serde_json::json!({
                "title": "Sombra de Seek #Shorts",
                "account": "hades",
                "template": "shadow_guess",
                "character": "roblox_seek",
                "game": "Roblox Doors",
                "hook_text": "¿Quién es esta sombra?",
                "reveal_text": "¡Era Seek!",
                "description": "Comenta abajo #Shorts",
                "vlm_score": 9,
                "upload_status": "simulated",
                "youtube_video_id": "simulated_hades_short",
                "created_at": "2026-12-14T10:00:00Z"
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            kids_base.join("output/orphaned.mp4.part"),
            b"partial",
        )
        .unwrap();

        let snap = bridge.get_state_snapshot();
        assert_eq!(snap["totalProduced"], 1);
        assert_eq!(snap["producedToday"], 1);
        assert_eq!(snap["pendingUploadCount"], 1);
        assert_eq!(snap["oauthExpiredCount"], 1);
        assert_eq!(snap["quotaBlockedCount"], 1);
        assert_eq!(snap["accountStats"]["hades"], 1);
        assert_eq!(snap["templateStats"]["shadow_guess"], 1);
        assert_eq!(snap["nextRotationAccount"], "angel");
        assert!(snap["nextSlotInfo"].is_object());
        assert!(snap["antiBot"]["structuredHistoryMax"] == 600);
        assert!(snap["settings"]["schedule"][0]["effectiveTime"].is_string());

        let chars = snap["characters"].as_array().unwrap();
        assert!(chars.len() >= 26);
        assert!(chars.iter().any(|c| c["id"] == "dyn_hero" && c["dynamic"] == true));

        let vids = snap["videos"].as_array().unwrap();
        assert_eq!(vids.len(), 1);
        assert_eq!(vids[0]["url"], "/kids-shorts-videos/short_shadow_guess_hades_1.mp4");
        assert_eq!(vids[0]["videoUrl"], vids[0]["url"]);
        assert_eq!(vids[0]["status"], "simulated");
        assert_eq!(vids[0]["uploadStatus"], "simulated");
        assert_eq!(vids[0]["game"], "Roblox Doors");
        assert_eq!(vids[0]["vlmScore"], "9/10");
        assert_eq!(vids[0]["hookText"], "¿Quién es esta sombra?");
        assert_eq!(vids[0]["description"], "Comenta abajo #Shorts");
        assert_eq!(vids[0]["thumbUrl"], "");

        let channels = snap["channels"].as_array().unwrap();
        let hades = channels.iter().find(|c| c["id"] == "hades").unwrap();
        assert_eq!(hades["zendriverCookieCount"], 2);
        let angel = channels.iter().find(|c| c["id"] == "angel").unwrap();
        assert_eq!(angel["oauthExpired"], true);
        assert_eq!(angel["quotaBlocked"], true);
        assert!(angel["lastOAuthError"].as_str().unwrap().contains("Reconecta"));
        assert_eq!(angel["lastQuotaError"], "HTTP 403 quotaExceeded");
        assert!(channels.iter().any(|c| c["id"] == "nova_kids"));

        // 4. Unified AccountSafe projection (zero secrets leaked)
        let projected = bridge.projected_youtube_accounts();
        assert_eq!(projected.len(), 3);
        let proj_json = serde_json::to_string(&projected).unwrap();
        assert!(!proj_json.contains("GOCSPX-topsecret"));
        assert!(!proj_json.contains("refresh-hades-secret"));
        assert!(!proj_json.contains("ya29.access-hades-secret"));
        let p_angel = projected.iter().find(|a| a.id == "yt-ks-angel").unwrap();
        assert_eq!(p_angel.platform, "youtube");
        assert!(!p_angel.verified);
        assert_eq!(p_angel.extra["source"], "kids_shorts_oauth");
        assert_eq!(p_angel.extra["oauthExpired"], true);
        assert!(projected.iter().any(|a| a.id == "yt-ks-nova_kids"));

        // 5. Recent .mp4.part cleanup on cancel leaves .mp4 intact
        let removed = bridge.cleanup_part_files(
            None,
            Some(SystemTime::now().checked_sub(Duration::from_secs(60)).unwrap()),
        );
        assert_eq!(removed, 1);
        assert!(!kids_base.join("output/orphaned.mp4.part").exists());
        assert!(kids_base.join("output/short_shadow_guess_hades_1.mp4").exists());

        // 6. delete_video blocks traversal and symlinks escaping output_dir
        assert!(bridge.delete_video("../escape.mp4").is_err());
        assert!(bridge.delete_video("sub/escape.mp4").is_err());
        let outside = tmp.join("outside_secret.mp4");
        std::fs::write(&outside, b"keep").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, kids_base.join("output/link.mp4")).unwrap();
            assert!(bridge.delete_video("link.mp4").is_err());
            assert!(outside.exists());
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn youtube_oauth_resumable_recovers_from_timeout_processing_and_idempotent_restart() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = std::env::temp_dir().join(format!("p9x-yt-recover-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mp4 = tmp.join("short.mp4");
        let mp4_bytes = b"synthetic-youtube-short-mp4-payload-0123456789";
        std::fs::write(&mp4, mp4_bytes).unwrap();
        let creds_file = tmp.join("youtube_accounts.json");
        std::fs::write(
            &creds_file,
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
        let ledger_path = tmp.join("publication_ledger.json");

        let init_calls = Arc::new(AtomicUsize::new(0));
        let full_put_calls = Arc::new(AtomicUsize::new(0));
        let probe_calls = Arc::new(AtomicUsize::new(0));
        let status_calls = Arc::new(AtomicUsize::new(0));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");

        let ic = init_calls.clone();
        let fpc = full_put_calls.clone();
        let prc = probe_calls.clone();
        let stc = status_calls.clone();
        let base_for_srv = base_url.clone();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let ic = ic.clone();
                let fpc = fpc.clone();
                let prc = prc.clone();
                let stc = stc.clone();
                let base_for_srv = base_for_srv.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 16384];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = req.lines().next().unwrap_or("");

                    if first_line.starts_with("POST /token") {
                        let body = r#"{"access_token":"ya29.mock_access_token"}"#;
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(raw.as_bytes()).await;
                    } else if first_line.starts_with("POST /upload/youtube/v3/videos") {
                        ic.fetch_add(1, Ordering::SeqCst);
                        let loc = format!("{base_for_srv}/upload-session/sess-1");
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = sock.write_all(raw.as_bytes()).await;
                    } else if first_line.starts_with("PUT /upload-session/sess-1") {
                        if req.to_ascii_lowercase().contains("content-range: bytes */") {
                            prc.fetch_add(1, Ordering::SeqCst);
                            let body = r#"{"id":"yt_rec_42"}"#;
                            let raw = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = sock.write_all(raw.as_bytes()).await;
                        } else {
                            fpc.fetch_add(1, Ordering::SeqCst);
                            drop(sock);
                            return;
                        }
                    } else if first_line.starts_with("GET /youtube/v3/videos") {
                        let c = stc.fetch_add(1, Ordering::SeqCst);
                        let body = if c == 0 {
                            r#"{"items":[{"id":"yt_rec_42","status":{"uploadStatus":"uploading","processingStatus":"processing"}}]}"#
                        } else {
                            r#"{"items":[{"id":"yt_rec_42","status":{"uploadStatus":"processed","processingStatus":"succeeded"}}]}"#
                        };
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(raw.as_bytes()).await;
                    }
                    let _ = sock.shutdown().await;
                });
            }
        });

        let http = reqwest::Client::new();
        let cfg = crate::youtube_publisher::YouTubePublisherConfig {
            api_base: base_url.clone(),
            oauth_token_url: format!("{base_url}/token"),
            chunk_size_bytes: 8 * 1024 * 1024,
            status_poll_attempts: 1,
            status_poll_interval: Duration::from_millis(10),
            request_timeout: Duration::from_secs(5),
            retry_backoff_base: Duration::from_millis(10),
        };

        let run_pub = || async {
            crate::youtube_publisher::publish_video_resumable(
                &http,
                &cfg,
                crate::youtube_publisher::YouTubePublishRequest {
                    video_path: &mp4,
                    account_id: "hades",
                    title: "Test Short #Shorts",
                    description: "",
                    tags: &[],
                    privacy: "public",
                    idempotency_key: "yt-test-idem-1",
                    pinned_comment: None,
                    meta_file: None,
                    oauth_file: &creds_file,
                    ledger_path: ledger_path.clone(),
                },
            )
            .await
            .expect("native rust youtube publish")
        };

        // 1. First run: PUT drops connection -> `uncertain`, preserves upload_uri and MP4
        let r1 = run_pub().await;
        assert_eq!(r1["status"], "uncertain", "r1={r1}");
        assert_eq!(r1["state"], "uncertain");
        assert!(mp4.is_file());
        assert_eq!(init_calls.load(Ordering::SeqCst), 1);
        assert_eq!(full_put_calls.load(Ordering::SeqCst), 1);

        // 2. Second run: probes Content-Range without re-uploading MP4 -> receives `processing`
        let r2 = run_pub().await;
        assert_eq!(r2["status"], "processing", "r2={r2}");
        assert_eq!(r2["video_id"], "yt_rec_42");
        assert_eq!(init_calls.load(Ordering::SeqCst), 1);
        assert_eq!(full_put_calls.load(Ordering::SeqCst), 1);
        assert_eq!(probe_calls.load(Ordering::SeqCst), 1);

        // 3. Third run: polls videos.list -> `processed` -> `confirmed`
        let r3 = run_pub().await;
        assert_eq!(r3["status"], "success", "r3={r3}");
        assert_eq!(r3["state"], "confirmed");
        assert_eq!(r3["video_id"], "yt_rec_42");
        assert_eq!(full_put_calls.load(Ordering::SeqCst), 1);

        // 4. Fourth run (after simulated restart): idempotent, zero extra HTTP calls
        let status_before = status_calls.load(Ordering::SeqCst);
        let r4 = run_pub().await;
        assert_eq!(r4["status"], "success", "r4={r4}");
        assert_eq!(r4["idempotent"], true);
        assert_eq!(r4["video_id"], "yt_rec_42");
        assert_eq!(status_calls.load(Ordering::SeqCst), status_before);
        assert_eq!(full_put_calls.load(Ordering::SeqCst), 1);

        server.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn phase3_direct_python_produce_pending_publish_idempotency_and_zero_node() {
        use std::sync::atomic::AtomicUsize;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = std::env::temp_dir().join(format!("p9x_ks_phase3_par_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let root = tmp.join("root");
        let base = tmp.join("kids_base");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(base.join("scripts")).unwrap();
        std::fs::create_dir_all(base.join("config")).unwrap();
        std::fs::create_dir_all(base.join("output")).unwrap();
        std::fs::create_dir_all(base.join("data")).unwrap();

        // The fixture has no external production or publishing scripts.
        std::fs::write(
            base.join("config/youtube_accounts.json"),
            serde_json::json!({
                "hades": {
                    "channel_name": "Hades",
                    "client_id": "cid",
                    "client_secret": "sec",
                    "refresh_token": "ref",
                    "oauth_expired": false
                }
            })
            .to_string(),
        )
        .unwrap();

        std::fs::write(
            base.join("scripts/ai_viral_director.py"),
            r#"#!/usr/bin/env python3
import json, os, sys
print("[director] iniciando render...")
mp4 = os.path.join(os.getcwd(), "output", "short_phase3_hades.mp4")
with open(mp4, "wb") as f:
    f.write(b"fake-mp4-bytes-phase3")
with open(mp4 + ".meta.json", "w") as f:
    json.dump({"title": "Short Phase3", "account": "hades", "upload_status": "simulated", "youtube_video_id": "simulated_1"}, f)
print("Resultado:", json.dumps({"status": "success", "account": "hades", "filename": "short_phase3_hades.mp4"}))
print("[director] cleanup ok")
"#,
        )
        .unwrap();

        let upload_calls = Arc::new(AtomicUsize::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let uc = upload_calls.clone();
        let base_srv = base_url.clone();
        let mock_srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let uc = uc.clone();
                let base_srv = base_srv.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    let resp = if first.starts_with("POST /token") {
                        let b = r#"{"access_token":"ya29.p3"}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else if first.starts_with("POST /upload/youtube/v3/videos") {
                        uc.fetch_add(1, Ordering::SeqCst);
                        format!("HTTP/1.1 200 OK\r\nLocation: {base_srv}/up/p3\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    } else if first.starts_with("PUT /up/p3") {
                        let b = r#"{"id":"yt_p3_999"}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else if first.starts_with("GET /youtube/v3/videos") {
                        let b = r#"{"items":[{"id":"yt_p3_999","status":{"uploadStatus":"processed"}}]}"#;
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b)
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
                    };
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let mut paths = AppPaths::new(&root);
        paths.kids_shorts_base_dir = base.clone();
        let bridge = KidsShortsBridge::new(&paths, EventBus::new(16), None)
            .with_youtube_publisher_config(crate::youtube_publisher::YouTubePublisherConfig {
                api_base: base_url.clone(),
                oauth_token_url: format!("{base_url}/token"),
                chunk_size_bytes: 8 * 1024 * 1024,
                status_poll_attempts: 1,
                status_poll_interval: Duration::from_millis(10),
                request_timeout: Duration::from_secs(5),
                retry_backoff_base: Duration::from_millis(10),
            });
        assert!(bridge.publishing_available());

        // 1. Produce directly via Python without Node
        let _job = bridge
            .start_production(serde_json::json!({ "account": "hades", "noUpload": true }))
            .expect("start_production");
        for _ in 0..50 {
            if bridge.get_state_snapshot()["isProducing"] == false {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let snap = bridge.get_state_snapshot();
        assert_eq!(snap["isProducing"], false);
        assert_eq!(snap["lastResult"]["status"], "success");
        assert_eq!(snap["lastResult"]["filename"], "short_phase3_hades.mp4");

        // 2. Pending uploads simulated MP4 via native Rust OAuth2 publisher + ledger
        let pend = bridge
            .publish_existing("pending", serde_json::json!({ "maxCount": 4 }))
            .await
            .expect("pending upload");
        assert_eq!(pend["ok"], true);
        assert_eq!(pend["uploaded"], 1);
        assert_eq!(pend["failed"], 0);
        assert_eq!(pend["items"][0]["videoId"], "yt_p3_999");

        // 3. Explicit upload of the same MP4 is idempotent (0 extra HTTP upload calls)
        let dup = bridge
            .publish_existing(
                "upload",
                serde_json::json!({ "filename": "short_phase3_hades.mp4", "account": "hades" }),
            )
            .await
            .expect("idempotent upload");
        assert_eq!(dup["status"], "success");
        assert_eq!(dup["idempotent"], true);
        assert_eq!(dup["video_id"], "yt_p3_999");

        assert_eq!(upload_calls.load(Ordering::SeqCst), 1, "native OAuth upload should run once");

        mock_srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn phase3_cancel_and_timeout_kill_grandchild_processes_with_zero_orphans() {
        let tmp = std::env::temp_dir().join(format!("p9x_ks_phase3_kill_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let root = tmp.join("root");
        let base = tmp.join("kids_base");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(base.join("scripts")).unwrap();
        std::fs::create_dir_all(base.join("output")).unwrap();
        std::fs::create_dir_all(base.join("config")).unwrap();

        let grandchild_pid_file = tmp.join("grandchild.pid");
        std::fs::write(
            base.join("scripts/ai_viral_director.py"),
            format!(
                r#"#!/usr/bin/env python3
import subprocess, sys, time
p = subprocess.Popen(["sleep", "30"])
with open("{}", "w") as f:
    f.write(str(p.pid))
sys.stderr.write("grandchild spawned\n")
sys.stderr.flush()
time.sleep(30)
"#,
                grandchild_pid_file.display()
            ),
        )
        .unwrap();

        let mut paths = AppPaths::new(&root);
        paths.kids_shorts_base_dir = base.clone();
        let bridge = KidsShortsBridge::new(&paths, EventBus::new(16), None)
            .with_production_timeout(Duration::from_secs(1));

        // 1. Timeout kills both Python worker and sleep grandchild
        let _ = bridge
            .start_production(serde_json::json!({ "account": "hades", "noUpload": true }))
            .expect("start timeout test");
        for _ in 0..60 {
            if bridge.get_state_snapshot()["isProducing"] == false {
                break;
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        assert_eq!(bridge.get_state_snapshot()["lastResult"]["status"], "error");
        tokio::time::sleep(Duration::from_millis(150)).await;
        if let Ok(pid_str) = std::fs::read_to_string(&grandchild_pid_file)
            && let Ok(gpid) = pid_str.trim().parse::<u32>()
        {
            assert!(
                !p9x_core::is_pid_alive(gpid),
                "Grandchild pid {gpid} survived timeout!"
            );
        }

        // 2. Explicit cancel_production kills both Python worker and sleep grandchild
        let _ = std::fs::remove_file(&grandchild_pid_file);
        let bridge_cancel = KidsShortsBridge::new(&paths, EventBus::new(16), None)
            .with_production_timeout(Duration::from_secs(30));
        let _ = bridge_cancel
            .start_production(serde_json::json!({ "account": "hades", "noUpload": true }))
            .expect("start cancel test");
        for _ in 0..40 {
            if grandchild_pid_file.is_file() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let gpid: u32 = std::fs::read_to_string(&grandchild_pid_file)
            .expect("grandchild pid written")
            .trim()
            .parse()
            .expect("valid pid");
        let cancel_res = bridge_cancel.cancel_production().await.expect("cancel");
        assert_eq!(cancel_res["cancelled"], true);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(
            !p9x_core::is_pid_alive(gpid),
            "Grandchild pid {gpid} survived cancel_production!"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn phase3_ambiguous_json_output_preserves_mp4_as_uncertain_without_false_success() {
        let tmp = std::env::temp_dir().join(format!("p9x_ks_phase3_ambig_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let root = tmp.join("root");
        let base = tmp.join("kids_base");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(base.join("scripts")).unwrap();
        std::fs::create_dir_all(base.join("output")).unwrap();
        std::fs::create_dir_all(base.join("config")).unwrap();

        std::fs::write(
            base.join("scripts/ai_viral_director.py"),
            r#"#!/usr/bin/env python3
import os
mp4 = os.path.join(os.getcwd(), "output", "short_preserved.mp4")
with open(mp4, "wb") as f:
    f.write(b"valid-rendered-mp4")
print("Resultado: {\"status\": \"succe")
"#,
        )
        .unwrap();

        let mut paths = AppPaths::new(&root);
        paths.kids_shorts_base_dir = base.clone();
        let bridge = KidsShortsBridge::new(&paths, EventBus::new(16), None);
        let _ = bridge
            .start_production(serde_json::json!({ "account": "hades", "noUpload": true }))
            .expect("start ambiguous test");
        for _ in 0..50 {
            if bridge.get_state_snapshot()["isProducing"] == false {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let snap = bridge.get_state_snapshot();
        assert_eq!(snap["lastResult"]["status"], "uncertain");
        assert_eq!(snap["lastResult"]["preservedMp4"], true);
        assert_eq!(snap["lastResult"]["filename"], "short_preserved.mp4");
        assert!(base.join("output/short_preserved.mp4").is_file());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
