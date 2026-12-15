use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::Utc;
use p9x_core::{
    AccountStore, AlertsConfig, EventBus, P9xError, P9xResult, assert_safe_media_source_url,
    atomic_write_bytes, clean_handle, mask_secret, short_id,
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rand::Rng;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tracing::{error, warn};

pub const OVERLAY_FPS: u32 = 8;
pub const MAX_BURN_IN_SIZE_PX: u32 = 220;
pub const MAX_GIF_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_SOUND_BYTES: usize = 3 * 1024 * 1024;
const FONT_PATH: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf";
const SEARCH_UA: &str = "Projecto9x/3.0 (+https://github.com/hades)";

struct BuiltinGifSpec {
    id: &'static str,
    name: &'static str,
    filename: &'static str,
    label: &'static str,
    r_expr: &'static str,
    g_expr: &'static str,
    b_expr: &'static str,
}

const BUILTIN_GIFS: &[BuiltinGifSpec] = &[
    BuiltinGifSpec {
        id: "builtin-hype-fire",
        name: "🔥 Hype Fuego",
        filename: "builtin_hype_fire.gif",
        label: "HYPE!",
        r_expr: "if(lt(hypot(X-80,Y-80),48+12*sin(2*PI*T/1.5)),255,0)",
        g_expr: "if(lt(hypot(X-80,Y-80),48+12*sin(2*PI*T/1.5)),95+70*cos(2*PI*T/1.5),0)",
        b_expr: "if(lt(hypot(X-80,Y-80),48+12*sin(2*PI*T/1.5)),20,0)",
    },
    BuiltinGifSpec {
        id: "builtin-star-neon",
        name: "⭐ Estrella Neón",
        filename: "builtin_star_neon.gif",
        label: "TOP!",
        r_expr: "if(lt(hypot(X-80,Y-80),46+10*sin(2*PI*T/1.2)),20,0)",
        g_expr: "if(lt(hypot(X-80,Y-80),46+10*sin(2*PI*T/1.2)),215+35*sin(2*PI*T/1.2),0)",
        b_expr: "if(lt(hypot(X-80,Y-80),46+10*sin(2*PI*T/1.2)),255,0)",
    },
    BuiltinGifSpec {
        id: "builtin-heart-gamer",
        name: "💖 Corazón Live",
        filename: "builtin_heart_gamer.gif",
        label: "LOVE!",
        r_expr: "if(lt(hypot(X-80,Y-80),48+11*cos(2*PI*T/1.3)),254,0)",
        g_expr: "if(lt(hypot(X-80,Y-80),48+11*cos(2*PI*T/1.3)),44+40*sin(2*PI*T/1.3),0)",
        b_expr: "if(lt(hypot(X-80,Y-80),48+11*cos(2*PI*T/1.3)),135,0)",
    },
    BuiltinGifSpec {
        id: "builtin-wave-hola",
        name: "👋 Saludo Hola",
        filename: "builtin_wave_hola.gif",
        label: "HOLA!",
        r_expr: "if(lt(hypot(X-80,Y-80),46+10*cos(2*PI*T/1.4)),30+120*abs(sin(2*PI*T/1.4)),0)",
        g_expr: "if(lt(hypot(X-80,Y-80),46+10*cos(2*PI*T/1.4)),230,0)",
        b_expr: "if(lt(hypot(X-80,Y-80),46+10*cos(2*PI*T/1.4)),120,0)",
    },
];

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn encode_uri_component(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

/// Detect image extension from magic bytes, Content-Type header, or URL suffix.
pub fn detect_image_extension(content_type: &str, buf: Option<&[u8]>, raw_url: &str) -> &'static str {
    if let Some(b) = buf
        && b.len() >= 12
    {
        if &b[0..6] == b"GIF87a" || &b[0..6] == b"GIF89a" {
            return ".gif";
        }
        if &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
            return ".webp";
        }
        if b[0] == 0x89 && b[1] == 0x50 && b[2] == 0x4e && b[3] == 0x47 {
            return ".png";
        }
    }
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("gif") {
        return ".gif";
    }
    if ct.contains("webp") {
        return ".webp";
    }
    if ct.contains("png") {
        return ".png";
    }
    let path_part = raw_url.split(['?', '#']).next().unwrap_or("");
    let lower = path_part.to_ascii_lowercase();
    if lower.ends_with(".gif") {
        ".gif"
    } else if lower.ends_with(".webp") {
        ".webp"
    } else if lower.ends_with(".png") {
        ".png"
    } else if lower.ends_with(".apng") {
        ".apng"
    } else {
        ".gif"
    }
}

pub fn sanitize_basename(name: &str, fallback_ext: &str) -> String {
    let raw = if name.trim().is_empty() {
        "alert"
    } else {
        name.trim()
    };
    let ext_re = Regex::new(r"\.[a-zA-Z0-9]{1,8}$").expect("valid regex");
    let (stem, ext) = if let Some(m) = ext_re.find(raw) {
        let e: String = m
            .as_str()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
            .collect();
        (&raw[..m.start()], e)
    } else {
        let e: String = fallback_ext
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
            .collect();
        (raw, e)
    };
    let clean_stem: String = stem
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let collapsed_re = Regex::new(r"_+").expect("valid regex");
    let trimmed = collapsed_re
        .replace_all(&clean_stem, "_")
        .trim_matches('_')
        .chars()
        .take(48)
        .collect::<String>();
    let base = if trimmed.is_empty() {
        "asset".to_string()
    } else {
        trimmed
    };
    format!("{base}{ext}")
}

/// Format an alert caption template with `{user}` / `{text}` placeholders and compact line wrapping.
pub fn format_alert_caption(template: &str, user: &str, text: &str, max_len: usize) -> String {
    let safe_user: String = if user.trim().is_empty() {
        "viewer".to_string()
    } else {
        user.replace(['\r', '\n', '\0'], " ")
            .trim()
            .chars()
            .take(28)
            .collect()
    };
    let safe_text: String = text
        .replace(['\r', '\n', '\0'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(56)
        .collect();
    let tpl = if template.is_empty() {
        "@{user}: {text}"
    } else {
        template
    };
    let re_user = Regex::new(r"(?i)\{user\}").expect("valid regex");
    let re_text = Regex::new(r"(?i)\{text\}").expect("valid regex");
    let rendered = re_user.replace_all(tpl, safe_user.as_str());
    let rendered = re_text.replace_all(&rendered, safe_text.as_str());
    let rendered = rendered.trim();

    let clipped: String = if rendered.chars().count() > max_len && max_len > 1 {
        let mut s: String = rendered.chars().take(max_len - 1).collect();
        s.push('…');
        s
    } else {
        rendered.to_string()
    };

    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for w in clipped.split(' ') {
        if line.is_empty() {
            line.push_str(w);
        } else if line.chars().count() + 1 + w.chars().count() <= 28 {
            line.push(' ');
            line.push_str(w);
        } else {
            lines.push(line);
            line = w.to_string();
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines.into_iter().take(3).collect::<Vec<_>>().join("\n")
}

/// Extract avatar URL from a raw TikTok Webcast JSON event payload.
pub fn extract_user_avatar_url(data: &serde_json::Value) -> String {
    let u = data.get("user").unwrap_or(&serde_json::Value::Null);
    let candidates = [
        data.get("profilePictureUrl").and_then(|v| v.as_str()),
        u.get("profilePictureUrl").and_then(|v| v.as_str()),
        u.pointer("/avatarThumb/urlList/0").and_then(|v| v.as_str()),
        u.pointer("/avatarMedium/urlList/0")
            .and_then(|v| v.as_str()),
        u.pointer("/avatarLarge/urlList/0").and_then(|v| v.as_str()),
        u.pointer("/avatarThumb/url/0").and_then(|v| v.as_str()),
        u.pointer("/avatarLarge/url/0").and_then(|v| v.as_str()),
    ];
    for c in candidates.into_iter().flatten() {
        let trimmed = c.trim();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return trimmed.to_string();
        }
    }
    String::new()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertGif {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub size_bytes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertRule {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_match_type")]
    pub match_type: String,
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub gif_id: String,
    #[serde(default = "default_pool_fixed")]
    pub pool_mode: String,
    #[serde(default = "default_text_template")]
    pub text_template: String,
    #[serde(default)]
    pub duration_sec: Option<u32>,
    #[serde(default)]
    pub cooldown_sec: Option<u32>,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_true() -> bool {
    true
}
fn default_match_type() -> String {
    "contains".to_string()
}
fn default_pool_fixed() -> String {
    "fixed".to_string()
}
fn default_text_template() -> String {
    "@{user}: {text}".to_string()
}
fn default_priority() -> i32 {
    10
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertGifRef {
    pub id: String,
    pub name: String,
    pub filename: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveAlert {
    pub alert_id: String,
    pub stream_id: String,
    pub source: String,
    pub user: String,
    pub nickname: String,
    pub text: String,
    pub caption_text: String,
    pub single_line_caption: String,
    pub rule_name: String,
    pub gif: AlertGifRef,
    pub position: String,
    pub size_px: u32,
    pub duration_sec: u32,
    pub show_text: bool,
    pub sound_enabled: bool,
    pub sound_url: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertChatItem {
    pub stream_id: String,
    pub user: String,
    pub nickname: String,
    #[serde(default)]
    pub avatar_url: String,
    pub text: String,
    pub time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TikTokLiveEvent {
    pub stream_id: String,
    #[serde(default)]
    pub target: String,
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default)]
    pub following_count: u64,
    #[serde(default)]
    pub follower_count: u64,
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub gift_id: String,
    #[serde(default)]
    pub gift_name: String,
    #[serde(default)]
    pub coins: u64,
    #[serde(default)]
    pub repeat_count: u64,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertListenerInfo {
    pub key: String,
    pub target: String,
    pub room_id: String,
    pub state: String,
    pub last_error: String,
    pub message_count: u64,
    pub connected_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertStatusSnapshot {
    pub listeners: Vec<AlertListenerInfo>,
    pub active: HashMap<String, ActiveAlert>,
    pub queued_counts: HashMap<String, usize>,
    pub recent_chats: Vec<AlertChatItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPublicConfig {
    pub enabled: bool,
    pub position: String,
    pub size_px: u32,
    pub duration_sec: u32,
    pub show_text: bool,
    pub sound_enabled: bool,
    pub default_sound_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundAsset {
    pub filename: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineGifResult {
    pub id: String,
    pub title: String,
    pub url: String,
    pub preview_url: String,
    pub width: u32,
    pub height: u32,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertTriggerOutcome {
    pub triggered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alert: Option<ActiveAlert>,
}

#[derive(Debug, Clone)]
pub struct RgbaFrameBundle {
    pub frames: Vec<Arc<Vec<u8>>>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

#[derive(Debug, Clone)]
pub struct IncomingChatMessage {
    pub source: String,
    pub user: String,
    pub nickname: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct BurnInSpec {
    pub stream_id: String,
    pub size_px: u32,
    pub fps: u32,
    pub position: String,
    pub show_text: bool,
}

/// Feeder state for burning alert RGBA frames + drawtext captions into an FFmpeg stream.
pub struct AlertFeeder {
    pub stream_id: String,
    pub size_px: u32,
    pub fps: u32,
    text_file_path: PathBuf,
    active_bundle: RwLock<Option<RgbaFrameBundle>>,
    stopped: AtomicBool,
}

impl AlertFeeder {
    pub fn new(stream_id: String, size_px: u32, text_file_path: PathBuf) -> Arc<Self> {
        let sz = ((size_px.clamp(120, 320)) / 2) * 2;
        let _ = atomic_write_bytes(&text_file_path, b"", None);
        Arc::new(Self {
            stream_id,
            size_px: sz,
            fps: OVERLAY_FPS,
            text_file_path,
            active_bundle: RwLock::new(None),
            stopped: AtomicBool::new(false),
        })
    }

    pub fn set_alert(&self, bundle: RgbaFrameBundle, caption_text: &str) {
        if self.stopped.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut g) = self.active_bundle.write() {
            *g = if bundle.frames.is_empty() {
                None
            } else {
                Some(bundle)
            };
        }
        let _ = atomic_write_bytes(&self.text_file_path, caption_text.as_bytes(), None);
    }

    pub fn clear_alert(&self) {
        if let Ok(mut g) = self.active_bundle.write() {
            *g = None;
        }
        let _ = atomic_write_bytes(&self.text_file_path, b"", None);
    }

    /// Spawn a background RGBA frame producer sending `size_px * size_px * 4` frames at `fps` Hz.
    pub fn spawn_frame_channel(self: &Arc<Self>) -> (mpsc::Receiver<Arc<Vec<u8>>>, JoinHandle<()>) {
        let (tx, rx) = mpsc::channel::<Arc<Vec<u8>>>(4);
        let feeder = Arc::clone(self);
        let handle = tokio::spawn(async move {
            let transparent = Arc::new(vec![0u8; (feeder.size_px * feeder.size_px * 4) as usize]);
            let mut interval = tokio::time::interval(Duration::from_millis(
                (1000 / feeder.fps.max(1)) as u64,
            ));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut frame_idx: usize = 0;

            while !feeder.stopped.load(Ordering::Relaxed) {
                interval.tick().await;
                let frame = {
                    let guard = feeder.active_bundle.read().ok();
                    if let Some(Some(bundle)) = guard.as_deref() {
                        if !bundle.frames.is_empty() {
                            let f = Arc::clone(&bundle.frames[frame_idx % bundle.frames.len()]);
                            frame_idx = (frame_idx + 1) % bundle.frames.len();
                            f
                        } else {
                            frame_idx = 0;
                            Arc::clone(&transparent)
                        }
                    } else {
                        frame_idx = 0;
                        Arc::clone(&transparent)
                    }
                };
                if tx.try_send(frame).is_err() && tx.is_closed() {
                    break;
                }
            }
        });
        (rx, handle)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.clear_alert();
    }
}

#[derive(Debug, Clone)]
struct ListenerEntry {
    key: String,
    target: String,
    room_id: String,
    state: String,
    last_error: String,
    message_count: u64,
    connected_at: Option<String>,
    is_dance_party: bool,
    run_alert_rules: bool,
    combo_tracker: HashMap<String, u64>,
}

struct AlertEngineState {
    queues: HashMap<String, VecDeque<ActiveAlert>>,
    active_alerts: HashMap<String, ActiveAlert>,
    active_timers: HashMap<String, JoinHandle<()>>,
    global_cooldown_at: HashMap<String, i64>,
    user_cooldown_at: HashMap<String, i64>,
    last_gif_by_target: HashMap<String, String>,
    round_robin_idx: HashMap<String, usize>,
    rgba_mem_cache: HashMap<String, RgbaFrameBundle>,
    rgba_cache_order: VecDeque<String>,
    stream_feeders: HashMap<String, Arc<AlertFeeder>>,
    listeners: HashMap<String, ListenerEntry>,
    recent_msg_ids: HashSet<String>,
    recent_msg_order: VecDeque<String>,
    recent_chat_feed: VecDeque<AlertChatItem>,
}

impl AlertEngineState {
    fn new() -> Self {
        Self {
            queues: HashMap::new(),
            active_alerts: HashMap::new(),
            active_timers: HashMap::new(),
            global_cooldown_at: HashMap::new(),
            user_cooldown_at: HashMap::new(),
            last_gif_by_target: HashMap::new(),
            round_robin_idx: HashMap::new(),
            rgba_mem_cache: HashMap::new(),
            rgba_cache_order: VecDeque::new(),
            stream_feeders: HashMap::new(),
            listeners: HashMap::new(),
            recent_msg_ids: HashSet::new(),
            recent_msg_order: VecDeque::new(),
            recent_chat_feed: VecDeque::new(),
        }
    }
}

/// Evaluate whether a chat message matches an `AlertRule`.
pub fn match_rule(rule: &AlertRule, text: &str) -> bool {
    if !rule.enabled {
        return false;
    }
    let raw = text.trim();
    let lower = raw.to_lowercase();
    let pat = rule.pattern.trim();
    let pat_lower = pat.to_lowercase();
    if pat_lower.is_empty() {
        return false;
    }

    match rule.match_type.as_str() {
        "exact" => lower == pat_lower,
        "startsWith" => lower.starts_with(&pat_lower),
        "command" => {
            if !(lower.starts_with('!') || lower.starts_with('/')) {
                return false;
            }
            let cmd = pat_lower.trim_start_matches(['!', '/']);
            let clean = lower.trim_start_matches(['!', '/']);
            clean == cmd || clean.starts_with(&format!("{cmd} "))
        }
        "regex" => Regex::new(&format!("(?i){pat}"))
            .map(|re| re.is_match(raw))
            .unwrap_or(false),
        _ => lower.contains(&pat_lower),
    }
}

/// Real-time alert queue, GIF/sound media store, rule matcher, FFmpeg burn-in feeder,
/// and TikTok Live event hub.
pub struct AlertEngine {
    store: Arc<AccountStore>,
    bus: EventBus,
    gifs_dir: PathBuf,
    cache_dir: PathBuf,
    sounds_dir: PathBuf,
    http: reqwest::Client,
    state: Mutex<AlertEngineState>,
    destroyed: AtomicBool,
    live_event_tx: broadcast::Sender<TikTokLiveEvent>,
    chat_tx: broadcast::Sender<AlertChatItem>,
}

impl AlertEngine {
    pub fn new(store: Arc<AccountStore>, bus: EventBus) -> Arc<Self> {
        let paths = store.paths();
        let _ = fs::create_dir_all(&paths.alerts_gifs_dir);
        let _ = fs::create_dir_all(&paths.alerts_cache_dir);
        let _ = fs::create_dir_all(&paths.alerts_sounds_dir);

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(SEARCH_UA)
            .build()
            .unwrap_or_default();

        let (live_event_tx, _) = broadcast::channel(512);
        let (chat_tx, _) = broadcast::channel(256);

        Arc::new(Self {
            gifs_dir: paths.alerts_gifs_dir.clone(),
            cache_dir: paths.alerts_cache_dir.clone(),
            sounds_dir: paths.alerts_sounds_dir.clone(),
            store,
            bus,
            http,
            state: Mutex::new(AlertEngineState::new()),
            destroyed: AtomicBool::new(false),
            live_event_tx,
            chat_tx,
        })
    }

    pub fn subscribe_live_events(&self) -> broadcast::Receiver<TikTokLiveEvent> {
        self.live_event_tx.subscribe()
    }

    pub fn subscribe_chat_messages(&self) -> broadcast::Receiver<AlertChatItem> {
        self.chat_tx.subscribe()
    }

    /// Initialize built-in GIFs and default rules if `alertsConfig.gifs` is empty.
    pub async fn initialize_builtins(&self) -> P9xResult<()> {
        let cfg = self.store.snapshot().alerts_config;
        let first_seed = cfg.gifs.is_empty();
        let mut gifs = parse_gifs(&cfg.gifs);
        let mut rules = parse_rules(&cfg.rules);
        let mut changed = false;

        for spec in BUILTIN_GIFS {
            let file_path = self.gifs_dir.join(spec.filename);
            if !file_path.exists()
                && let Err(err) = self.generate_builtin_gif(&file_path, spec).await
            {
                error!(
                    "[Alerts] No se pudo generar GIF base {}: {}",
                    spec.filename, err
                );
                continue;
            }
            if first_seed && !gifs.iter().any(|g| g.id == spec.id) && file_path.exists() {
                let size_bytes = fs::metadata(&file_path)
                    .map(|m| m.len() as usize)
                    .unwrap_or(0);
                gifs.push(AlertGif {
                    id: spec.id.to_string(),
                    name: spec.name.to_string(),
                    filename: spec.filename.to_string(),
                    url: format!("/alerts-assets/gifs/{}", spec.filename),
                    enabled: true,
                    builtin: true,
                    size_bytes,
                    source_url: None,
                    created_at: Utc::now().to_rfc3339(),
                    extra: HashMap::new(),
                });
                changed = true;
            }
        }

        if first_seed && rules.is_empty() && gifs.len() >= 2 {
            rules = vec![
                AlertRule {
                    id: "rule-hola".to_string(),
                    name: "Saludo (!hola / hola)".to_string(),
                    enabled: true,
                    match_type: "contains".to_string(),
                    pattern: "hola".to_string(),
                    gif_id: "builtin-wave-hola".to_string(),
                    pool_mode: "fixed".to_string(),
                    text_template: "👋 @{user}: {text}".to_string(),
                    duration_sec: None,
                    cooldown_sec: None,
                    priority: 20,
                    extra: HashMap::new(),
                },
                AlertRule {
                    id: "rule-hype".to_string(),
                    name: "Fuego / Hype / GG".to_string(),
                    enabled: true,
                    match_type: "regex".to_string(),
                    pattern: "(hype|fuego|gg|go+|vamoo+s)".to_string(),
                    gif_id: "builtin-hype-fire".to_string(),
                    pool_mode: "fixed".to_string(),
                    text_template: "🔥 @{user}: {text}".to_string(),
                    duration_sec: None,
                    cooldown_sec: None,
                    priority: 15,
                    extra: HashMap::new(),
                },
            ];
            changed = true;
        }

        if changed {
            let gif_vals = serialize_vec(&gifs);
            let rule_vals = serialize_vec(&rules);
            self.store.update_config(|app_cfg| {
                app_cfg.alerts_config.gifs = gif_vals;
                app_cfg.alerts_config.rules = rule_vals;
                Ok(())
            })?;
        }
        Ok(())
    }

    async fn generate_builtin_gif(&self, dest_path: &Path, spec: &BuiltinGifSpec) -> P9xResult<()> {
        let font_arg = if Path::new(FONT_PATH).exists() {
            format!(
                ",drawtext=fontfile={FONT_PATH}:text='{}':fontcolor=white:fontsize=30:borderw=3:bordercolor=black:x=(w-text_w)/2:y=(h-text_h)/2",
                spec.label
            )
        } else {
            String::new()
        };
        let vf = format!(
            "geq=r='{}':g='{}':b='{}':a='if(lt(hypot(X-80,Y-80),56+12*sin(2*PI*T/1.5)),255,0)'{},split[s0][s1];[s0]palettegen=reserve_transparent=1:stats_mode=single[p];[s1][p]paletteuse=alpha_threshold=128",
            spec.r_expr, spec.g_expr, spec.b_expr, font_arg
        );
        let tmp_path = dest_path.with_extension("tmp.gif");
        let output = tokio::time::timeout(
            Duration::from_secs(15),
            Command::new("ffmpeg")
                .kill_on_drop(true)
                .stdin(std::process::Stdio::null())
                .args([
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black@0.0:s=160x160:r=12:d=1.5,format=rgba",
                    "-vf",
                    &vf,
                ])
                .arg(&tmp_path)
                .output(),
        )
        .await
        .map_err(|_| P9xError::Internal("Timeout generando GIF builtin".into()))?
        .map_err(|e| P9xError::Internal(format!("ffmpeg builtin gif: {e}")))?;

        if !output.status.success() {
            let _ = fs::remove_file(&tmp_path);
            return Err(P9xError::Internal(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        fs::rename(&tmp_path, dest_path)?;
        Ok(())
    }

    pub fn get_config_safe(&self) -> serde_json::Value {
        let cfg = self.store.snapshot().alerts_config;
        let mut val = serde_json::to_value(&cfg).unwrap_or_else(|_| serde_json::json!({}));
        if let Some(obj) = val.as_object_mut() {
            obj.insert(
                "hasEulerSignApiKey".to_string(),
                serde_json::Value::Bool(!cfg.euler_sign_api_key.trim().is_empty()),
            );
            obj.insert(
                "eulerSignApiKey".to_string(),
                serde_json::Value::String(mask_secret(&cfg.euler_sign_api_key)),
            );
        }
        val
    }

    pub fn get_overlay_public_config(&self) -> OverlayPublicConfig {
        let cfg = self.store.snapshot().alerts_config;
        OverlayPublicConfig {
            enabled: cfg.enabled,
            position: cfg.position,
            size_px: cfg.size_px,
            duration_sec: cfg.duration_sec,
            show_text: cfg.show_text,
            sound_enabled: cfg.sound_enabled,
            default_sound_url: cfg.default_sound_url,
        }
    }

    pub fn list_sounds(&self) -> Vec<SoundAsset> {
        let Ok(entries) = fs::read_dir(&self.sounds_dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            let low = fname.to_ascii_lowercase();
            if low.ends_with(".mp3")
                || low.ends_with(".wav")
                || low.ends_with(".ogg")
                || low.ends_with(".m4a")
                || low.ends_with(".webm")
            {
                let url = format!("/alerts-assets/sounds/{}", encode_uri_component(&fname));
                out.push(SoundAsset {
                    filename: fname,
                    url,
                });
            }
        }
        out.sort_by(|a, b| a.filename.cmp(&b.filename));
        out
    }

    pub fn get_status_snapshot(&self) -> AlertStatusSnapshot {
        let guard = self.state.lock().expect("alert state lock");
        let listeners = guard
            .listeners
            .values()
            .map(|e| AlertListenerInfo {
                key: e.key.clone(),
                target: e.target.clone(),
                room_id: e.room_id.clone(),
                state: e.state.clone(),
                last_error: e.last_error.clone(),
                message_count: e.message_count,
                connected_at: e.connected_at.clone(),
            })
            .collect();
        let active = guard.active_alerts.clone();
        let queued_counts = guard
            .queues
            .iter()
            .map(|(k, q)| (k.clone(), q.len()))
            .collect();
        let recent_chats: Vec<AlertChatItem> = guard
            .recent_chat_feed
            .iter()
            .rev()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();

        AlertStatusSnapshot {
            listeners,
            active,
            queued_counts,
            recent_chats,
        }
    }

    fn emit_status(&self) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(val) = serde_json::to_value(self.get_status_snapshot()) {
            self.bus.emit("alerts_status", val);
        }
    }

    fn emit_config(&self) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        self.bus.emit("alerts_config", self.get_config_safe());
        if let Ok(overlay_val) = serde_json::to_value(self.get_overlay_public_config()) {
            self.bus.emit_both("alerts_overlay_config", overlay_val);
        }
    }

    pub fn update_config(&self, updates: &serde_json::Value) -> P9xResult<serde_json::Value> {
        let prev_size = self.store.snapshot().alerts_config.size_px;
        let saved_size = self.store.update_config(|app_cfg| {
            apply_alerts_config_patch(&mut app_cfg.alerts_config, updates);
            Ok(app_cfg.alerts_config.size_px)
        })?;
        if saved_size != prev_size
            && let Ok(mut st) = self.state.lock()
        {
            st.rgba_mem_cache.clear();
            st.rgba_cache_order.clear();
        }
        self.emit_config();
        Ok(self.get_config_safe())
    }

    async fn save_gif_buffer(
        &self,
        name: &str,
        base_filename: &str,
        ext: &str,
        buf: &[u8],
        source_url: Option<String>,
    ) -> P9xResult<AlertGif> {
        if buf.len() < 16 {
            return Err(P9xError::BadRequest(
                "El archivo de imagen es inválido.".into(),
            ));
        }
        if buf.len() > MAX_GIF_BYTES {
            return Err(P9xError::BadRequest(
                "El archivo excede el máximo permitido (8 MB).".into(),
            ));
        }
        let clean_ext = match ext.to_ascii_lowercase().as_str() {
            ".gif" | ".webp" | ".png" | ".apng" => ext.to_ascii_lowercase(),
            _ => ".gif".to_string(),
        };
        let sanitized = sanitize_basename(base_filename, &clean_ext);
        let stem = sanitized
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(&sanitized);
        let safe_file = format!("{}_{}{}", short_id("g"), stem, clean_ext);
        let dest_path = self.gifs_dir.join(&safe_file);
        fs::write(&dest_path, buf)?;

        let id = short_id("gif");
        let cfg = self.store.snapshot().alerts_config;
        let display_name: String = if name.trim().is_empty() {
            "GIF Animado".to_string()
        } else {
            name.trim().chars().take(60).collect()
        };
        let gif_entry = AlertGif {
            id,
            name: display_name,
            filename: safe_file.clone(),
            url: format!("/alerts-assets/gifs/{}", encode_uri_component(&safe_file)),
            enabled: true,
            builtin: false,
            size_bytes: buf.len(),
            source_url,
            created_at: Utc::now().to_rfc3339(),
            extra: HashMap::new(),
        };

        if let Err(err) = self
            .ensure_rgba_frames(&gif_entry, cfg.size_px.max(120))
            .await
        {
            let _ = fs::remove_file(&dest_path);
            return Err(P9xError::BadRequest(format!(
                "No se pudo decodificar el GIF/imagen: {err}"
            )));
        }

        let entry_val = serde_json::to_value(&gif_entry)?;
        self.store.update_config(|app_cfg| {
            app_cfg.alerts_config.gifs.push(entry_val);
            Ok(())
        })?;
        self.emit_config();
        Ok(gif_entry)
    }

    pub async fn add_gif(
        &self,
        name: Option<&str>,
        filename: Option<&str>,
        data_base64: &str,
    ) -> P9xResult<AlertGif> {
        let stripped = strip_data_uri_prefix(data_base64);
        if stripped.is_empty() {
            return Err(P9xError::BadRequest("Archivo de imagen/GIF vacío.".into()));
        }
        let buf = BASE64
            .decode(stripped)
            .map_err(|_| P9xError::BadRequest("Base64 inválido.".into()))?;
        let fname = filename.unwrap_or("upload");
        let ext = detect_image_extension("", Some(&buf), fname);
        self.save_gif_buffer(name.unwrap_or(fname), fname, ext, &buf, None)
            .await
    }

    pub async fn import_gif_from_url(
        &self,
        raw_url: &str,
        name: Option<&str>,
    ) -> P9xResult<AlertGif> {
        let mut current_url = assert_safe_media_source_url(raw_url)?.to_string();
        let mut resp_opt = None;

        for _ in 0..4 {
            let resp = self
                .http
                .get(&current_url)
                .header(
                    "Accept",
                    "image/gif,image/webp,image/png,image/*,*/*",
                )
                .send()
                .await
                .map_err(|e| P9xError::ServiceUnavailable(format!("Error descargando GIF: {e}")))?;

            if resp.status().is_redirection() {
                let loc = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| {
                        P9xError::BadRequest("Redirección sin destino válido.".into())
                    })?;
                let base = url::Url::parse(&current_url)
                    .map_err(|_| P9xError::BadRequest("URL inválida.".into()))?;
                let next = base
                    .join(loc)
                    .map_err(|_| P9xError::BadRequest("Redirección inválida.".into()))?;
                current_url = assert_safe_media_source_url(next.as_str())?.to_string();
                continue;
            }
            resp_opt = Some(resp);
            break;
        }

        let resp = resp_opt.ok_or_else(|| {
            P9xError::BadRequest("Demasiadas redirecciones descargando GIF.".into())
        })?;
        if !resp.status().is_success() {
            return Err(P9xError::BadRequest(format!(
                "No se pudo descargar el GIF (HTTP {}).",
                resp.status()
            )));
        }
        if let Some(cl) = resp.content_length()
            && cl as usize > MAX_GIF_BYTES
        {
            return Err(P9xError::BadRequest(
                "El GIF remoto supera los 8 MB permitidos.".into(),
            ));
        }
        let content_type = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        if content_type.to_ascii_lowercase().contains("text/html") {
            return Err(P9xError::BadRequest(
                "La URL apunta a una página HTML, no directamente a un archivo .gif/.webp.".into(),
            ));
        }

        let bytes = resp.bytes().await?;
        if bytes.len() > MAX_GIF_BYTES {
            return Err(P9xError::BadRequest(
                "El GIF remoto supera los 8 MB permitidos.".into(),
            ));
        }

        let ext = detect_image_extension(&content_type, Some(&bytes), &current_url);
        let raw_tail = current_url.rsplit('/').next().unwrap_or("online_gif");
        let url_tail = raw_tail
            .split(['?', '#'])
            .next()
            .unwrap_or("online_gif")
            .to_string();
        let default_name = url_tail
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(&url_tail)
            .to_string();
        let display_name = name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(if default_name.is_empty() {
                "GIF Online"
            } else {
                &default_name
            });
        self.save_gif_buffer(
            display_name,
            &url_tail,
            ext,
            &bytes,
            Some(current_url),
        )
        .await
    }

    pub async fn search_online_gifs(
        &self,
        query: &str,
        source: &str,
        limit: usize,
    ) -> P9xResult<Vec<OnlineGifResult>> {
        let clean_q: String = query.trim().chars().take(80).collect();
        let max_items = limit.clamp(4, 30);
        let provider = match source {
            "7tv" | "ffz" | "nekos" | "wikimedia" => source,
            _ => "all",
        };

        match provider {
            "7tv" => Ok(self
                .fetch_7tv(&clean_q, max_items)
                .await
                .unwrap_or_default()
                .into_iter()
                .take(max_items)
                .collect()),
            "ffz" => Ok(self
                .fetch_ffz(&clean_q, max_items)
                .await
                .unwrap_or_default()
                .into_iter()
                .take(max_items)
                .collect()),
            "nekos" => Ok(self
                .fetch_nekos(&clean_q, max_items)
                .await
                .unwrap_or_default()
                .into_iter()
                .take(max_items)
                .collect()),
            "wikimedia" => Ok(self
                .fetch_wikimedia(&clean_q, max_items)
                .await
                .unwrap_or_default()
                .into_iter()
                .take(max_items)
                .collect()),
            _ => {
                let per_source = (max_items.div_ceil(2)).max(6);
                let (r1, r2, r3) = tokio::join!(
                    self.fetch_7tv(&clean_q, per_source),
                    self.fetch_ffz(&clean_q, per_source),
                    self.fetch_nekos(&clean_q, per_source.min(8)),
                );
                let lists = [
                    r1.unwrap_or_default(),
                    r2.unwrap_or_default(),
                    r3.unwrap_or_default(),
                ];
                let mut merged = Vec::new();
                let mut seen = HashSet::new();
                let mut idx = 0usize;
                while merged.len() < max_items {
                    let mut pushed = false;
                    for list in &lists {
                        if let Some(item) = list.get(idx) {
                            if seen.insert(item.url.clone()) {
                                merged.push(item.clone());
                                if merged.len() >= max_items {
                                    break;
                                }
                            }
                            pushed = true;
                        }
                    }
                    if !pushed {
                        break;
                    }
                    idx += 1;
                }
                Ok(merged)
            }
        }
    }

    async fn fetch_7tv(&self, query: &str, count: usize) -> P9xResult<Vec<OnlineGifResult>> {
        let gql = "query SearchEmotes($query: String!, $limit: Int) { emotes(query: $query, limit: $limit, filter: { animated: true }) { items { id name host { url files { name width height format } } } } }";
        let resp = self
            .http
            .post("https://7tv.io/v3/gql")
            .timeout(Duration::from_secs(7))
            .json(&serde_json::json!({
                "query": gql,
                "variables": { "query": query, "limit": count }
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let json: serde_json::Value = resp.json().await?;
        let items = json
            .pointer("/data/emotes/items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::new();
        for em in items {
            let base = em
                .pointer("/host/url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let base = if let Some(rest) = base.strip_prefix("//") {
                format!("https://{rest}")
            } else {
                base.to_string()
            };
            let files = em
                .pointer("/host/files")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let chosen = files
                .iter()
                .find(|f| f.get("name").and_then(|v| v.as_str()) == Some("4x.gif"))
                .or_else(|| {
                    files
                        .iter()
                        .find(|f| f.get("name").and_then(|v| v.as_str()) == Some("3x.gif"))
                })
                .or_else(|| {
                    files
                        .iter()
                        .find(|f| f.get("format").and_then(|v| v.as_str()) == Some("GIF"))
                })
                .or_else(|| {
                    files
                        .iter()
                        .find(|f| f.get("name").and_then(|v| v.as_str()) == Some("4x.webp"))
                })
                .or_else(|| {
                    files
                        .iter()
                        .find(|f| f.get("format").and_then(|v| v.as_str()) == Some("WEBP"))
                });
            let Some(chosen) = chosen else { continue };
            if base.is_empty() {
                continue;
            }
            let preview = files
                .iter()
                .find(|f| f.get("name").and_then(|v| v.as_str()) == Some("2x.gif"))
                .or_else(|| {
                    files
                        .iter()
                        .find(|f| f.get("name").and_then(|v| v.as_str()) == Some("2x.webp"))
                })
                .unwrap_or(chosen);
            let cname = chosen.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let pname = preview
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(cname);
            out.push(OnlineGifResult {
                id: format!(
                    "7tv-{}",
                    em.get("id").and_then(|v| v.as_str()).unwrap_or("x")
                ),
                title: em
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Emote 7TV")
                    .to_string(),
                url: format!("{base}/{cname}"),
                preview_url: format!("{base}/{pname}"),
                width: chosen.get("width").and_then(|v| v.as_u64()).unwrap_or(128) as u32,
                height: chosen.get("height").and_then(|v| v.as_u64()).unwrap_or(128) as u32,
                source: "7TV".to_string(),
            });
        }
        Ok(out)
    }

    async fn fetch_ffz(&self, query: &str, count: usize) -> P9xResult<Vec<OnlineGifResult>> {
        let q = if query.is_empty() { "dance" } else { query };
        let url = format!(
            "https://api.frankerfacez.com/v1/emotes?q={}&animated=true&per_page={count}",
            encode_uri_component(q)
        );
        let resp = self
            .http
            .get(&url)
            .timeout(Duration::from_secs(7))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let json: serde_json::Value = resp.json().await?;
        let norm_url = |u: &str| {
            if let Some(rest) = u.strip_prefix("//") {
                format!("https://{rest}")
            } else {
                u.to_string()
            }
        };
        let mut out = Vec::new();
        for em in json
            .get("emoticons")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
        {
            let anim = em.get("animated").unwrap_or(&serde_json::Value::Null);
            let raw_u = anim
                .get("4")
                .or_else(|| anim.get("2"))
                .or_else(|| anim.get("1"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if raw_u.is_empty() {
                continue;
            }
            let main_u = norm_url(raw_u);
            let prev_u = anim
                .get("2")
                .or_else(|| anim.get("1"))
                .and_then(|v| v.as_str())
                .map(norm_url)
                .unwrap_or_else(|| main_u.clone());
            out.push(OnlineGifResult {
                id: format!(
                    "ffz-{}",
                    em.get("id").and_then(|v| v.as_u64()).unwrap_or(0)
                ),
                title: em
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("FFZ Emote")
                    .to_string(),
                url: main_u,
                preview_url: prev_u,
                width: (em.get("width").and_then(|v| v.as_u64()).unwrap_or(32) * 4) as u32,
                height: (em.get("height").and_then(|v| v.as_u64()).unwrap_or(32) * 4) as u32,
                source: "FFZ".to_string(),
            });
        }
        Ok(out)
    }

    async fn fetch_nekos(&self, query: &str, count: usize) -> P9xResult<Vec<OnlineGifResult>> {
        let endpoint = if !query.is_empty() {
            format!(
                "https://nekos.best/api/v2/search?query={}&type=2&amount={}",
                encode_uri_component(query),
                count.min(15)
            )
        } else {
            format!("https://nekos.best/api/v2/wave?amount={}", count.min(10))
        };
        let resp = self
            .http
            .get(&endpoint)
            .timeout(Duration::from_secs(7))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let json: serde_json::Value = resp.json().await?;
        let mut out = Vec::new();
        for (idx, it) in json
            .get("results")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            let Some(u) = it.get("url").and_then(|v| v.as_str()) else {
                continue;
            };
            let tail = u
                .split('?')
                .next()
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("gif");
            out.push(OnlineGifResult {
                id: format!("nekos-{idx}-{tail}"),
                title: it
                    .get("anime_name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(if query.is_empty() { "Anime GIF" } else { query })
                    .to_string(),
                url: u.to_string(),
                preview_url: u.to_string(),
                width: it
                    .pointer("/dimensions/width")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(320) as u32,
                height: it
                    .pointer("/dimensions/height")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(200) as u32,
                source: "AnimeGIF".to_string(),
            });
        }
        Ok(out)
    }

    async fn fetch_wikimedia(&self, query: &str, count: usize) -> P9xResult<Vec<OnlineGifResult>> {
        let term = format!(
            "{} filemime:image/gif",
            if query.is_empty() { "fire" } else { query }
        );
        let api_url = format!(
            "https://commons.wikimedia.org/w/api.php?action=query&generator=search&gsrnamespace=6&gsrsearch={}&gsrlimit={count}&prop=imageinfo&iiprop=url|mime|size&format=json",
            encode_uri_component(&term)
        );
        let resp = self
            .http
            .get(&api_url)
            .timeout(Duration::from_secs(7))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let json: serde_json::Value = resp.json().await?;
        let mut out = Vec::new();
        if let Some(pages) = json.pointer("/query/pages").and_then(|v| v.as_object()) {
            for p in pages.values() {
                let Some(info) = p.pointer("/imageinfo/0") else {
                    continue;
                };
                if info.get("mime").and_then(|v| v.as_str()) != Some("image/gif") {
                    continue;
                }
                let size = info.get("size").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if size > MAX_GIF_BYTES {
                    continue;
                }
                let Some(raw_u) = info.get("url").and_then(|v| v.as_str()) else {
                    continue;
                };
                let clean_u = raw_u.split('?').next().unwrap_or(raw_u).to_string();
                let title = p
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Wikimedia GIF")
                    .trim_start_matches("File:")
                    .trim_end_matches(".gif")
                    .chars()
                    .take(50)
                    .collect();
                out.push(OnlineGifResult {
                    id: format!(
                        "wm-{}",
                        p.get("pageid").and_then(|v| v.as_u64()).unwrap_or(0)
                    ),
                    title,
                    url: clean_u.clone(),
                    preview_url: clean_u,
                    width: info.get("width").and_then(|v| v.as_u64()).unwrap_or(240) as u32,
                    height: info.get("height").and_then(|v| v.as_u64()).unwrap_or(240) as u32,
                    source: "Wikimedia".to_string(),
                });
            }
        }
        Ok(out)
    }

    pub fn update_gif(&self, id: &str, name: Option<&str>, enabled: Option<bool>) -> P9xResult<AlertGif> {
        let updated = self.store.update_config(|app_cfg| {
            let mut gifs = parse_gifs(&app_cfg.alerts_config.gifs);
            let target = gifs
                .iter_mut()
                .find(|g| g.id == id)
                .ok_or_else(|| P9xError::NotFound("GIF no encontrado.".into()))?;
            if let Some(n) = name {
                let trimmed: String = n.trim().chars().take(60).collect();
                if !trimmed.is_empty() {
                    target.name = trimmed;
                }
            }
            if let Some(en) = enabled {
                target.enabled = en;
            }
            let clone = target.clone();
            app_cfg.alerts_config.gifs = serialize_vec(&gifs);
            Ok(clone)
        })?;
        self.emit_config();
        Ok(updated)
    }

    pub fn delete_gif(&self, id: &str) -> P9xResult<serde_json::Value> {
        let removed = self.store.update_config(|app_cfg| {
            let mut gifs = parse_gifs(&app_cfg.alerts_config.gifs);
            let idx = gifs
                .iter()
                .position(|g| g.id == id)
                .ok_or_else(|| P9xError::NotFound("GIF no encontrado.".into()))?;
            let removed = gifs.remove(idx);
            app_cfg.alerts_config.gifs = serialize_vec(&gifs);
            Ok(removed)
        })?;

        let _ = fs::remove_file(self.gifs_dir.join(&removed.filename));
        if let Ok(entries) = fs::read_dir(&self.cache_dir) {
            let prefix = format!("{id}_");
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with(&prefix) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        if let Ok(mut st) = self.state.lock() {
            let prefix = format!("{id}:");
            st.rgba_mem_cache.retain(|k, _| !k.starts_with(&prefix));
            st.rgba_cache_order.retain(|k| !k.starts_with(&prefix));
        }
        self.emit_config();
        Ok(serde_json::json!({ "deleted": true, "id": id }))
    }

    pub fn add_sound(&self, filename: &str, data_base64: &str) -> P9xResult<SoundAsset> {
        let stripped = strip_data_uri_prefix(data_base64);
        if stripped.is_empty() {
            return Err(P9xError::BadRequest("Archivo de audio vacío.".into()));
        }
        let buf = BASE64
            .decode(stripped)
            .map_err(|_| P9xError::BadRequest("Base64 inválido.".into()))?;
        if buf.len() > MAX_SOUND_BYTES {
            return Err(P9xError::BadRequest("El audio excede 3 MB.".into()));
        }
        let safe_file = format!("{}_{}", short_id("s"), sanitize_basename(filename, ".mp3"));
        let low = safe_file.to_ascii_lowercase();
        if !(low.ends_with(".mp3")
            || low.ends_with(".wav")
            || low.ends_with(".ogg")
            || low.ends_with(".m4a")
            || low.ends_with(".webm"))
        {
            return Err(P9xError::BadRequest(
                "Formato de audio no válido (.mp3, .wav, .ogg).".into(),
            ));
        }
        fs::write(self.sounds_dir.join(&safe_file), &buf)?;
        let url = format!("/alerts-assets/sounds/{}", encode_uri_component(&safe_file));
        self.store.update_config(|app_cfg| {
            app_cfg.alerts_config.default_sound_url = url.clone();
            Ok(())
        })?;
        self.emit_config();
        Ok(SoundAsset {
            filename: safe_file,
            url,
        })
    }

    pub fn delete_sound(&self, filename: &str) -> P9xResult<serde_json::Value> {
        let raw = filename.trim();
        let safe = Path::new(raw)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let low = safe.to_ascii_lowercase();
        let valid_ext = low.ends_with(".mp3")
            || low.ends_with(".wav")
            || low.ends_with(".ogg")
            || low.ends_with(".m4a")
            || low.ends_with(".webm");
        if safe.is_empty() || safe != raw || safe.contains("..") || !valid_ext {
            return Err(P9xError::BadRequest(
                "Nombre de archivo de audio inválido.".into(),
            ));
        }
        let target_path = self.sounds_dir.join(safe);
        if !target_path.exists() {
            return Err(P9xError::NotFound("Archivo de audio no encontrado.".into()));
        }
        fs::remove_file(&target_path)?;

        let encoded_url = format!("/alerts-assets/sounds/{}", encode_uri_component(safe));
        let plain_url = format!("/alerts-assets/sounds/{safe}");
        self.store.update_config(|app_cfg| {
            if app_cfg.alerts_config.default_sound_url == encoded_url
                || app_cfg.alerts_config.default_sound_url == plain_url
            {
                app_cfg.alerts_config.default_sound_url.clear();
            }
            Ok(())
        })?;
        self.emit_config();
        Ok(serde_json::json!({ "deleted": true, "filename": safe }))
    }

    pub fn upsert_rule(
        &self,
        payload: &serde_json::Value,
        rule_id: Option<&str>,
    ) -> P9xResult<AlertRule> {
        let match_type = match payload
            .get("matchType")
            .and_then(|v| v.as_str())
            .unwrap_or("contains")
        {
            m @ ("contains" | "exact" | "startsWith" | "command" | "regex") => m.to_string(),
            _ => "contains".to_string(),
        };
        let pattern = payload
            .get("pattern")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if pattern.is_empty() {
            return Err(P9xError::BadRequest(
                "El patrón / palabra clave no puede estar vacío.".into(),
            ));
        }
        if match_type == "regex" {
            if pattern.len() > 120 {
                return Err(P9xError::BadRequest(
                    "Expresión regular demasiado larga (máx 120 caracteres).".into(),
                ));
            }
            Regex::new(&format!("(?i){pattern}"))
                .map_err(|e| P9xError::BadRequest(format!("Regex inválido: {e}")))?;
        }

        let id = rule_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| short_id("rule"));
        let name: String = payload
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&pattern)
            .trim()
            .chars()
            .take(60)
            .collect();
        let enabled = payload
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let gif_id = payload
            .get("gifId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let pool_mode = if payload.get("poolMode").and_then(|v| v.as_str()) == Some("random") {
            "random".to_string()
        } else {
            "fixed".to_string()
        };
        let text_template: String = payload
            .get("textTemplate")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("@{user}: {text}")
            .trim()
            .chars()
            .take(100)
            .collect();
        let duration_sec = payload
            .get("durationSec")
            .and_then(|v| v.as_u64())
            .map(|d| (d as u32).clamp(2, 20));
        let cooldown_sec = payload
            .get("cooldownSec")
            .and_then(|v| v.as_u64())
            .map(|c| (c as u32).clamp(0, 120));
        let priority = payload
            .get("priority")
            .and_then(|v| v.as_i64())
            .map(|p| p as i32)
            .unwrap_or(10);

        let entry = AlertRule {
            id: id.clone(),
            name,
            enabled,
            match_type,
            pattern,
            gif_id,
            pool_mode,
            text_template,
            duration_sec,
            cooldown_sec,
            priority,
            extra: HashMap::new(),
        };

        self.store.update_config(|app_cfg| {
            let mut rules = parse_rules(&app_cfg.alerts_config.rules);
            if let Some(pos) = rules.iter().position(|r| r.id == id) {
                rules[pos] = entry.clone();
            } else {
                rules.insert(0, entry.clone());
            }
            app_cfg.alerts_config.rules = serialize_vec(&rules);
            Ok(())
        })?;
        self.emit_config();
        Ok(entry)
    }

    pub fn delete_rule(&self, id: &str) -> P9xResult<serde_json::Value> {
        self.store.update_config(|app_cfg| {
            let mut rules = parse_rules(&app_cfg.alerts_config.rules);
            let before = rules.len();
            rules.retain(|r| r.id != id);
            if rules.len() == before {
                return Err(P9xError::NotFound("Regla no encontrada.".into()));
            }
            app_cfg.alerts_config.rules = serialize_vec(&rules);
            Ok(())
        })?;
        self.emit_config();
        Ok(serde_json::json!({ "deleted": true, "id": id }))
    }

    pub async fn ensure_rgba_frames(
        &self,
        gif: &AlertGif,
        size_px: u32,
    ) -> P9xResult<RgbaFrameBundle> {
        let sz = (size_px.clamp(120, 320) / 2) * 2;
        let mem_key = format!("{}:{sz}", gif.id);
        if let Ok(st) = self.state.lock()
            && let Some(bundle) = st.rgba_mem_cache.get(&mem_key)
        {
            return Ok(bundle.clone());
        }

        let base_name = Path::new(&gif.filename)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&gif.filename);
        let src_path = self.gifs_dir.join(base_name);
        if !src_path.exists() {
            return Err(P9xError::NotFound(format!(
                "Archivo fuente no encontrado: {}",
                gif.filename
            )));
        }

        let cache_path = self.cache_dir.join(format!("{}_{sz}.rgba", gif.id));
        let frame_bytes = (sz * sz * 4) as usize;

        let needs_decode = fs::metadata(&cache_path)
            .map(|m| (m.len() as usize) < frame_bytes)
            .unwrap_or(true);
        if needs_decode {
            let tmp_path = cache_path.with_extension("rgba.tmp");
            let vf = format!(
                "fps={OVERLAY_FPS},scale={sz}:{sz}:force_original_aspect_ratio=decrease:flags=lanczos,pad={sz}:{sz}:(ow-iw)/2:(oh-ih)/2:color=0x00000000,format=rgba"
            );
            let ff_out = tokio::time::timeout(
                Duration::from_secs(15),
                Command::new("ffmpeg")
                    .kill_on_drop(true)
                    .stdin(std::process::Stdio::null())
                    .args([
                        "-y",
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-t",
                        "10",
                        "-i",
                    ])
                    .arg(&src_path)
                    .args(["-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgba"])
                    .arg(&tmp_path)
                    .output(),
            )
            .await;

            let ff_ok = matches!(ff_out, Ok(Ok(ref o)) if o.status.success());
            if !ff_ok {
                let _ = fs::remove_file(&tmp_path);
                // Pure-Rust fallback using `image` crate (handles static/animated PNG/WebP/GIF)
                let src_clone = src_path.clone();
                let tmp_clone = tmp_path.clone();
                tokio::task::spawn_blocking(move || -> P9xResult<()> {
                    let img = image::open(&src_clone)
                        .map_err(|e| P9xError::BadRequest(format!("Error decodificando imagen: {e}")))?;
                    let resized = img.resize(sz, sz, image::imageops::FilterType::Lanczos3);
                    let mut canvas = image::RgbaImage::new(sz, sz);
                    let ox = (sz.saturating_sub(resized.width())) / 2;
                    let oy = (sz.saturating_sub(resized.height())) / 2;
                    image::imageops::overlay(&mut canvas, &resized.to_rgba8(), ox as i64, oy as i64);
                    fs::write(&tmp_clone, canvas.as_raw())?;
                    Ok(())
                })
                .await
                .map_err(|e| P9xError::Internal(format!("join image decode: {e}")))??;
            }
            fs::rename(&tmp_path, &cache_path)?;
        }

        let raw = fs::read(&cache_path)?;
        let frame_count = (raw.len() / frame_bytes).max(1);
        let mut frames = Vec::with_capacity(frame_count);
        for i in 0..frame_count {
            let start = i * frame_bytes;
            let end = (start + frame_bytes).min(raw.len());
            if end - start == frame_bytes {
                frames.push(Arc::new(raw[start..end].to_vec()));
            }
        }
        let bundle = RgbaFrameBundle {
            frames,
            width: sz,
            height: sz,
            fps: OVERLAY_FPS,
        };

        if let Ok(mut st) = self.state.lock() {
            if st.rgba_mem_cache.len() >= 12
                && let Some(oldest) = st.rgba_cache_order.pop_front()
            {
                st.rgba_mem_cache.remove(&oldest);
            }
            st.rgba_mem_cache.insert(mem_key.clone(), bundle.clone());
            st.rgba_cache_order.push_back(mem_key);
        }
        Ok(bundle)
    }

    fn pick_from_pool(
        st: &mut AlertEngineState,
        target_key: &str,
        gifs: &[AlertGif],
        mode: &str,
    ) -> Option<AlertGif> {
        let active: Vec<&AlertGif> = gifs.iter().filter(|g| g.enabled).collect();
        let pool: Vec<&AlertGif> = if active.is_empty() {
            gifs.iter().collect()
        } else {
            active
        };
        if pool.is_empty() {
            return None;
        }
        if pool.len() == 1 {
            return Some(pool[0].clone());
        }

        if mode == "round_robin" {
            let entry = st
                .round_robin_idx
                .entry(target_key.to_string())
                .or_insert(0);
            let idx = *entry % pool.len();
            *entry = idx + 1;
            let chosen = pool[idx].clone();
            st.last_gif_by_target
                .insert(target_key.to_string(), chosen.id.clone());
            return Some(chosen);
        }

        let mut rng = rand::thread_rng();
        if mode == "random" {
            let chosen = pool[rng.gen_range(0..pool.len())].clone();
            st.last_gif_by_target
                .insert(target_key.to_string(), chosen.id.clone());
            return Some(chosen);
        }

        // Default: shuffle_no_repeat
        let last_id = st.last_gif_by_target.get(target_key).cloned();
        let candidates: Vec<&AlertGif> = match &last_id {
            Some(lid) => pool.iter().copied().filter(|g| &g.id != lid).collect(),
            None => pool.clone(),
        };
        let chosen = if candidates.is_empty() {
            pool[0].clone()
        } else {
            candidates[rng.gen_range(0..candidates.len())].clone()
        };
        st.last_gif_by_target
            .insert(target_key.to_string(), chosen.id.clone());
        Some(chosen)
    }

    fn select_match_and_gif(
        st: &mut AlertEngineState,
        cfg: &AlertsConfig,
        target_key: &str,
        text: &str,
        explicit_gif_id: Option<&str>,
    ) -> Option<(Option<AlertRule>, AlertGif)> {
        let gifs = parse_gifs(&cfg.gifs);
        if gifs.is_empty() {
            return None;
        }
        if let Some(eid) = explicit_gif_id.filter(|s| !s.is_empty())
            && let Some(exact) = gifs.iter().find(|g| g.id == eid)
        {
            return Some((None, exact.clone()));
        }

        let mut sorted_rules: Vec<AlertRule> = parse_rules(&cfg.rules)
            .into_iter()
            .filter(|r| r.enabled)
            .collect();
        sorted_rules.sort_by_key(|a| std::cmp::Reverse(a.priority));

        for rule in sorted_rules {
            if match_rule(&rule, text) {
                let mut gif = None;
                if rule.pool_mode != "random" && !rule.gif_id.is_empty() {
                    gif = gifs
                        .iter()
                        .find(|g| g.id == rule.gif_id && g.enabled)
                        .or_else(|| gifs.iter().find(|g| g.id == rule.gif_id))
                        .cloned();
                }
                if gif.is_none() {
                    gif = Self::pick_from_pool(st, target_key, &gifs, &cfg.pool_mode);
                }
                return gif.map(|g| (Some(rule), g));
            }
        }

        if !cfg.fallback_on_no_match {
            return None;
        }
        Self::pick_from_pool(st, target_key, &gifs, &cfg.pool_mode).map(|g| (None, g))
    }

    pub fn handle_chat_message(
        self: &Arc<Self>,
        target_key: &str,
        msg: IncomingChatMessage,
        bypass_cooldown: bool,
        explicit_gif_id: Option<&str>,
    ) -> AlertTriggerOutcome {
        let cfg = self.store.snapshot().alerts_config;
        if !bypass_cooldown && !cfg.enabled {
            return AlertTriggerOutcome {
                triggered: false,
                reason: Some("disabled".into()),
                alert: None,
            };
        }
        let text = msg.text.trim().to_string();
        let user = if msg.user.trim().is_empty() {
            "viewer".to_string()
        } else {
            msg.user.trim().to_string()
        };
        if text.is_empty() && !bypass_cooldown {
            return AlertTriggerOutcome {
                triggered: false,
                reason: Some("empty".into()),
                alert: None,
            };
        }

        let (alert_obj, should_pump) = {
            let mut st = self.state.lock().expect("alert state lock");
            let Some((rule_opt, gif)) =
                Self::select_match_and_gif(&mut st, &cfg, target_key, &text, explicit_gif_id)
            else {
                return AlertTriggerOutcome {
                    triggered: false,
                    reason: Some("no_match_or_no_gif".into()),
                    alert: None,
                };
            };

            let now = now_ms();
            let global_cd_sec = rule_opt
                .as_ref()
                .and_then(|r| r.cooldown_sec)
                .unwrap_or(cfg.cooldown_sec);

            if !bypass_cooldown {
                let last_global = st.global_cooldown_at.get(target_key).copied().unwrap_or(0);
                if global_cd_sec > 0 && now - last_global < (global_cd_sec as i64) * 1000 {
                    return AlertTriggerOutcome {
                        triggered: false,
                        reason: Some("global_cooldown".into()),
                        alert: None,
                    };
                }
                let user_key = format!("{target_key}:{}", user.to_lowercase());
                let last_user = st.user_cooldown_at.get(&user_key).copied().unwrap_or(0);
                let per_user_sec = cfg.per_user_cooldown_sec;
                if per_user_sec > 0 && now - last_user < (per_user_sec as i64) * 1000 {
                    return AlertTriggerOutcome {
                        triggered: false,
                        reason: Some("user_cooldown".into()),
                        alert: None,
                    };
                }
                st.global_cooldown_at.insert(target_key.to_string(), now);
                st.user_cooldown_at.insert(user_key, now);
                if st.user_cooldown_at.len() > 500 {
                    let stale_cutoff = now - ((per_user_sec as i64) * 2000).max(60_000);
                    st.user_cooldown_at.retain(|_, ts| *ts >= stale_cutoff);
                }
            }

            let duration_sec = rule_opt
                .as_ref()
                .and_then(|r| r.duration_sec)
                .unwrap_or(cfg.duration_sec.max(1));
            let template = rule_opt
                .as_ref()
                .map(|r| r.text_template.as_str())
                .unwrap_or("@{user}: {text}");
            let nickname = if msg.nickname.trim().is_empty() {
                user.clone()
            } else {
                msg.nickname.trim().to_string()
            };
            let caption_raw = format_alert_caption(template, &nickname, &text, 78);

            let alert_obj = ActiveAlert {
                alert_id: short_id("al"),
                stream_id: target_key.to_string(),
                source: if msg.source.is_empty() {
                    "tiktok".to_string()
                } else {
                    msg.source
                },
                user,
                nickname,
                text,
                caption_text: if cfg.show_text {
                    caption_raw.clone()
                } else {
                    String::new()
                },
                single_line_caption: if cfg.show_text {
                    caption_raw.replace('\n', " ")
                } else {
                    String::new()
                },
                rule_name: rule_opt
                    .map(|r| r.name)
                    .unwrap_or_else(|| "Pool Aleatorio".to_string()),
                gif: AlertGifRef {
                    id: gif.id,
                    name: gif.name,
                    filename: gif.filename,
                    url: gif.url,
                },
                position: if cfg.position.is_empty() {
                    "top_center".to_string()
                } else {
                    cfg.position.clone()
                },
                size_px: if cfg.size_px == 0 { 200 } else { cfg.size_px },
                duration_sec,
                show_text: cfg.show_text,
                sound_enabled: cfg.sound_enabled,
                sound_url: if cfg.sound_enabled {
                    cfg.default_sound_url.clone()
                } else {
                    String::new()
                },
                created_at: now,
                started_at: None,
                expires_at: None,
            };

            let max_q = cfg.max_queue_size.max(1);
            let queue = st.queues.entry(target_key.to_string()).or_default();
            if queue.len() >= max_q {
                queue.pop_front();
            }
            queue.push_back(alert_obj.clone());

            let should_pump = !st.active_alerts.contains_key(target_key);
            (alert_obj, should_pump)
        };

        if should_pump {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                let engine = Arc::clone(self);
                let tk = target_key.to_string();
                handle.spawn(async move {
                    engine.pump_next_alert(tk).await;
                });
            }
        } else {
            self.emit_status();
        }

        AlertTriggerOutcome {
            triggered: true,
            reason: None,
            alert: Some(alert_obj),
        }
    }

    fn pump_next_alert(
        self: Arc<Self>,
        target_key: String,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        Box::pin(async move {
        let next_opt = {
            let mut st = self.state.lock().expect("alert state lock");
            let popped = st.queues.get_mut(&target_key).and_then(|q| q.pop_front());
            match popped {
                None => {
                    st.active_alerts.remove(&target_key);
                    let feeder = st.stream_feeders.get(&target_key).cloned();
                    drop(st);
                    if let Some(f) = feeder {
                        f.clear_alert();
                    }
                    self.bus.emit_both(
                        "alert_clear",
                        serde_json::json!({ "streamId": target_key }),
                    );
                    self.emit_status();
                    return;
                }
                Some(mut alert) => {
                    let started = now_ms();
                    alert.started_at = Some(started);
                    alert.expires_at = Some(started + (alert.duration_sec as i64) * 1000);
                    st.active_alerts.insert(target_key.clone(), alert.clone());
                    let feeder = st.stream_feeders.get(&target_key).cloned();
                    Some((alert, feeder))
                }
            }
        };

        let Some((alert, feeder_opt)) = next_opt else {
            return;
        };

        if let Some(feeder) = feeder_opt {
            let gif = AlertGif {
                id: alert.gif.id.clone(),
                name: alert.gif.name.clone(),
                filename: alert.gif.filename.clone(),
                url: alert.gif.url.clone(),
                enabled: true,
                builtin: false,
                size_bytes: 0,
                source_url: None,
                created_at: String::new(),
                extra: HashMap::new(),
            };
            match self.ensure_rgba_frames(&gif, feeder.size_px).await {
                Ok(bundle) => {
                    let still_current = !self.destroyed.load(Ordering::Relaxed)
                        && self
                            .state
                            .lock()
                            .ok()
                            .and_then(|st| {
                                st.active_alerts
                                    .get(&target_key)
                                    .map(|a| a.alert_id == alert.alert_id)
                            })
                            .unwrap_or(false);
                    if !still_current {
                        return;
                    }
                    feeder.set_alert(bundle, &alert.caption_text);
                }
                Err(err) => {
                    warn!(
                        "[Alerts] Error cargando RGBA para {}: {}",
                        alert.gif.name, err
                    );
                }
            }
        }

        let still_current = !self.destroyed.load(Ordering::Relaxed)
            && self
                .state
                .lock()
                .ok()
                .and_then(|st| {
                    st.active_alerts
                        .get(&target_key)
                        .map(|a| a.alert_id == alert.alert_id)
                })
                .unwrap_or(false);
        if !still_current {
            return;
        }

        if let Ok(val) = serde_json::to_value(&alert) {
            self.bus.emit_both("alert_trigger", val);
        }
        self.emit_status();

        let duration_ms = (alert.duration_sec.max(1) as u64) * 1000;
        let engine_clone = Arc::clone(&self);
        let tk_clone = target_key.clone();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(duration_ms)).await;
            if let Ok(mut st) = engine_clone.state.lock() {
                st.active_timers.remove(&tk_clone);
            }
            engine_clone.pump_next_alert(tk_clone).await;
        });

        if let Ok(mut st) = self.state.lock()
            && let Some(old) = st.active_timers.insert(target_key, timer)
        {
            old.abort();
        }
        })
    }

    fn clear_single_target_locked(st: &mut AlertEngineState, target_key: &str) {
        if let Some(t) = st.active_timers.remove(target_key) {
            t.abort();
        }
        st.queues.remove(target_key);
        st.active_alerts.remove(target_key);
        st.global_cooldown_at.remove(target_key);
        st.last_gif_by_target.remove(target_key);
        st.round_robin_idx.remove(target_key);
        let prefix = format!("{target_key}:");
        st.user_cooldown_at.retain(|k, _| !k.starts_with(&prefix));
        if let Some(f) = st.stream_feeders.get(target_key) {
            f.clear_alert();
        }
    }

    pub fn clear_target_alerts(&self, target_key: &str) {
        let cleared_keys: Vec<String> = {
            let mut st = self.state.lock().expect("alert state lock");
            if target_key == "all" {
                let mut keys: HashSet<String> = HashSet::new();
                keys.insert("preview".to_string());
                keys.extend(st.active_timers.keys().cloned());
                keys.extend(st.queues.keys().cloned());
                keys.extend(st.active_alerts.keys().cloned());
                keys.extend(st.stream_feeders.keys().cloned());
                let list: Vec<String> = keys.into_iter().collect();
                for k in &list {
                    Self::clear_single_target_locked(&mut st, k);
                }
                list
            } else {
                Self::clear_single_target_locked(&mut st, target_key);
                vec![target_key.to_string()]
            }
        };

        for k in cleared_keys {
            self.bus
                .emit_both("alert_clear", serde_json::json!({ "streamId": k }));
        }
        self.emit_status();
    }

    pub fn trigger_test_alert(
        self: &Arc<Self>,
        stream_id: &str,
        user: &str,
        text: &str,
        gif_id: Option<&str>,
    ) -> AlertTriggerOutcome {
        let make_msg = || IncomingChatMessage {
            source: "manual".to_string(),
            user: user.to_string(),
            nickname: user.to_string(),
            text: text.to_string(),
        };
        if stream_id == "all" {
            let first = self.handle_chat_message("preview", make_msg(), true, gif_id);
            let feeder_keys: Vec<String> = self
                .state
                .lock()
                .map(|st| st.stream_feeders.keys().cloned().collect())
                .unwrap_or_default();
            for active_stream_id in feeder_keys {
                self.handle_chat_message(&active_stream_id, make_msg(), true, gif_id);
            }
            return first;
        }
        let target = if stream_id.trim().is_empty() {
            "preview"
        } else {
            stream_id
        };
        self.handle_chat_message(target, make_msg(), true, gif_id)
    }

    pub fn get_burn_in_spec(
        &self,
        stream_id: &str,
        is_dance_party: bool,
        per_stream_enabled: Option<bool>,
    ) -> Option<BurnInSpec> {
        if is_dance_party {
            return None;
        }
        let cfg = self.store.snapshot().alerts_config;
        let enabled = cfg.enabled && per_stream_enabled.unwrap_or(true);
        if !enabled || !cfg.burn_in {
            return None;
        }
        let burn_size = cfg.size_px.clamp(120, MAX_BURN_IN_SIZE_PX);
        Some(BurnInSpec {
            stream_id: stream_id.to_string(),
            size_px: burn_size,
            fps: OVERLAY_FPS,
            position: if cfg.position.is_empty() {
                "top_center".to_string()
            } else {
                cfg.position
            },
            show_text: cfg.show_text,
        })
    }

    pub fn create_stream_feeder(
        &self,
        stream_id: &str,
        size_px: u32,
        text_file_path: PathBuf,
    ) -> Arc<AlertFeeder> {
        let feeder = AlertFeeder::new(stream_id.to_string(), size_px, text_file_path);
        if let Ok(mut st) = self.state.lock()
            && let Some(prev) = st.stream_feeders.insert(stream_id.to_string(), Arc::clone(&feeder))
        {
            prev.stop();
        }
        feeder
    }

    pub fn register_listener(
        &self,
        key: &str,
        target: &str,
        room_id: &str,
        is_dance_party: bool,
        run_alert_rules: bool,
    ) -> P9xResult<AlertListenerInfo> {
        let clean_target = clean_handle(target);
        let clean_room = room_id.trim().to_string();
        if clean_target.is_empty() && clean_room.is_empty() {
            return Err(P9xError::BadRequest(
                "Debes indicar un @usuario de TikTok Live o un roomId.".into(),
            ));
        }
        let display_target = if !clean_target.is_empty() {
            clean_target
        } else {
            format!("room:{clean_room}")
        };
        let entry = ListenerEntry {
            key: key.to_string(),
            target: display_target.clone(),
            room_id: clean_room.clone(),
            state: "connecting".to_string(),
            last_error: String::new(),
            message_count: 0,
            connected_at: None,
            is_dance_party,
            run_alert_rules,
            combo_tracker: HashMap::new(),
        };
        {
            let mut st = self.state.lock().expect("alert state lock");
            st.listeners.insert(key.to_string(), entry);
        }
        self.emit_status();
        Ok(AlertListenerInfo {
            key: key.to_string(),
            target: display_target,
            room_id: clean_room,
            state: "connecting".to_string(),
            last_error: String::new(),
            message_count: 0,
            connected_at: None,
        })
    }

    pub fn update_listener_state(
        &self,
        key: &str,
        state: &str,
        room_id: Option<&str>,
        last_error: Option<&str>,
    ) {
        if let Ok(mut st) = self.state.lock()
            && let Some(entry) = st.listeners.get_mut(key)
        {
            entry.state = state.to_string();
            if let Some(rid) = room_id
                && !rid.is_empty()
            {
                entry.room_id = rid.to_string();
            }
            if let Some(err) = last_error {
                entry.last_error = err.to_string();
            }
            if state == "connected" {
                entry.last_error.clear();
                entry.connected_at = Some(Utc::now().to_rfc3339());
            }
        }
        self.emit_status();
    }

    pub fn disconnect_chat(&self, key: &str) -> bool {
        let removed = {
            let mut st = self.state.lock().expect("alert state lock");
            st.listeners.remove(key).is_some()
        };
        if removed {
            self.emit_status();
        }
        removed
    }

    /// Deduplicate TikTok combo gift repeats, returning the incremental delta to emit.
    #[allow(clippy::too_many_arguments)]
    pub fn dedupe_gift_combo(
        &self,
        key: &str,
        user: &str,
        gift_id: &str,
        group_id: &str,
        repeat_count: u64,
        is_combo: bool,
        repeat_end: bool,
    ) -> u64 {
        let rc = repeat_count.max(1);
        let raw_group = group_id.trim();
        let has_group = !raw_group.is_empty() && raw_group != "0";
        if !(is_combo || rc > 1 || has_group) {
            return rc;
        }
        let scope = if has_group { raw_group } else { "streak" };
        let combo_key = format!("{user}:{gift_id}:{scope}");
        let Ok(mut st) = self.state.lock() else {
            return rc;
        };
        let Some(entry) = st.listeners.get_mut(key) else {
            return rc;
        };
        let prev = entry.combo_tracker.get(&combo_key).copied().unwrap_or(0);
        let delta = if rc >= prev { rc - prev } else { rc };
        if repeat_end || !is_combo {
            entry.combo_tracker.remove(&combo_key);
        } else {
            entry.combo_tracker.insert(combo_key, rc);
            if entry.combo_tracker.len() > 400
                && let Some(first_key) = entry.combo_tracker.keys().next().cloned()
            {
                entry.combo_tracker.remove(&first_key);
            }
        }
        delta
    }

    /// Ingest a normalized TikTok Live event (from `p9x-tiktok::webcast` or test harness),
    /// broadcasting to internal subscribers (`LiveTtsCoHost`, `RobloxBridge`) and triggering
    /// alert rules for chat messages when enabled.
    pub fn ingest_tiktok_event(self: &Arc<Self>, ev: TikTokLiveEvent, msg_id: Option<&str>) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        if ev.event_type == "chat" {
            let text = ev.text.trim().to_string();
            if text.is_empty() {
                return;
            }
            let (run_rules, chat_item) = {
                let mut st = self.state.lock().expect("alert state lock");
                if let Some(mid) = msg_id {
                    if st.recent_msg_ids.contains(mid) {
                        return;
                    }
                    st.recent_msg_ids.insert(mid.to_string());
                    st.recent_msg_order.push_back(mid.to_string());
                    if st.recent_msg_order.len() > 300
                        && let Some(old) = st.recent_msg_order.pop_front()
                    {
                        st.recent_msg_ids.remove(&old);
                    }
                }
                let mut run_rules = true;
                if let Some(entry) = st.listeners.get_mut(&ev.stream_id) {
                    entry.message_count += 1;
                    run_rules = entry.run_alert_rules && !entry.is_dance_party;
                }
                let item = AlertChatItem {
                    stream_id: ev.stream_id.clone(),
                    user: ev.user.clone(),
                    nickname: if ev.nickname.is_empty() {
                        ev.user.clone()
                    } else {
                        ev.nickname.clone()
                    },
                    avatar_url: ev.avatar_url.clone(),
                    text: text.clone(),
                    time: Utc::now().format("%H:%M:%S").to_string(),
                };
                st.recent_chat_feed.push_back(item.clone());
                if st.recent_chat_feed.len() > 30 {
                    st.recent_chat_feed.pop_front();
                }
                (run_rules, item)
            };

            if let Ok(val) = serde_json::to_value(&chat_item) {
                self.bus.emit("alerts_chat", val);
            }
            let _ = self.chat_tx.send(chat_item);
            let _ = self.live_event_tx.send(ev.clone());
            if run_rules {
                self.handle_chat_message(
                    &ev.stream_id,
                    IncomingChatMessage {
                        source: "tiktok".to_string(),
                        user: ev.user,
                        nickname: ev.nickname,
                        text,
                    },
                    false,
                    None,
                );
            }
            return;
        }

        let _ = self.live_event_tx.send(ev);
    }

    pub fn destroy(&self) {
        self.destroyed.store(true, Ordering::Relaxed);
        if let Ok(mut st) = self.state.lock() {
            for (_, t) in st.active_timers.drain() {
                t.abort();
            }
            for (_, f) in st.stream_feeders.drain() {
                f.stop();
            }
            st.listeners.clear();
            st.queues.clear();
            st.active_alerts.clear();
            st.global_cooldown_at.clear();
            st.user_cooldown_at.clear();
            st.last_gif_by_target.clear();
            st.round_robin_idx.clear();
            st.recent_msg_ids.clear();
            st.recent_msg_order.clear();
            st.recent_chat_feed.clear();
            st.rgba_mem_cache.clear();
            st.rgba_cache_order.clear();
        }
    }
}

fn strip_data_uri_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("data:")
        && let Some((_, b64)) = rest.split_once(";base64,")
    {
        return b64.trim();
    }
    trimmed
}

fn parse_gifs(raw: &[serde_json::Value]) -> Vec<AlertGif> {
    raw.iter()
        .filter_map(|v| serde_json::from_value::<AlertGif>(v.clone()).ok())
        .collect()
}

fn parse_rules(raw: &[serde_json::Value]) -> Vec<AlertRule> {
    raw.iter()
        .filter_map(|v| serde_json::from_value::<AlertRule>(v.clone()).ok())
        .collect()
}

fn serialize_vec<T: Serialize>(items: &[T]) -> Vec<serde_json::Value> {
    items
        .iter()
        .filter_map(|i| serde_json::to_value(i).ok())
        .collect()
}

fn apply_alerts_config_patch(cfg: &mut AlertsConfig, updates: &serde_json::Value) {
    let Some(obj) = updates.as_object() else {
        return;
    };
    if let Some(v) = obj.get("enabled").and_then(|v| v.as_bool()) {
        cfg.enabled = v;
    }
    if let Some(v) = obj.get("burnIn").and_then(|v| v.as_bool()) {
        cfg.burn_in = v;
    }
    if let Some(v) = obj.get("position").and_then(|v| v.as_str()) {
        cfg.position = v.trim().to_string();
    }
    if let Some(v) = obj.get("sizePx").and_then(|v| v.as_u64()) {
        cfg.size_px = (v as u32).clamp(120, 320);
    }
    if let Some(v) = obj.get("durationSec").and_then(|v| v.as_u64()) {
        cfg.duration_sec = (v as u32).clamp(2, 20);
    }
    if let Some(v) = obj.get("cooldownSec").and_then(|v| v.as_u64()) {
        cfg.cooldown_sec = (v as u32).clamp(0, 120);
    }
    if let Some(v) = obj.get("perUserCooldownSec").and_then(|v| v.as_u64()) {
        cfg.per_user_cooldown_sec = (v as u32).clamp(0, 300);
    }
    if let Some(v) = obj.get("maxQueueSize").and_then(|v| v.as_u64()) {
        cfg.max_queue_size = (v as usize).clamp(1, 50);
    }
    if let Some(v) = obj.get("poolMode").and_then(|v| v.as_str())
        && matches!(v, "shuffle_no_repeat" | "round_robin" | "random")
    {
        cfg.pool_mode = v.to_string();
    }
    if let Some(v) = obj.get("fallbackOnNoMatch").and_then(|v| v.as_bool()) {
        cfg.fallback_on_no_match = v;
    }
    if let Some(v) = obj.get("showText").and_then(|v| v.as_bool()) {
        cfg.show_text = v;
    }
    if let Some(v) = obj.get("soundEnabled").and_then(|v| v.as_bool()) {
        cfg.sound_enabled = v;
    }
    if let Some(v) = obj.get("defaultSoundUrl").and_then(|v| v.as_str()) {
        cfg.default_sound_url = v.trim().to_string();
    }
    if let Some(v) = obj.get("eulerSignApiKey").and_then(|v| v.as_str())
        && !v.contains("****")
    {
        cfg.euler_sign_api_key = v.trim().to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p9x_core::AppPaths;

    fn make_temp_engine() -> (Arc<AlertEngine>, tempfile_dir::TempDir) {
        let dir = tempfile_dir::TempDir::new("p9x_alerts_test");
        let paths = AppPaths::new(&dir.path);
        let store = Arc::new(AccountStore::load(paths).expect("load store"));
        // Seed 2 GIFs and 2 rules without spawning ffmpeg
        store
            .update_config(|cfg| {
                cfg.alerts_config.enabled = true;
                cfg.alerts_config.cooldown_sec = 10;
                cfg.alerts_config.per_user_cooldown_sec = 20;
                cfg.alerts_config.max_queue_size = 3;
                cfg.alerts_config.gifs = vec![
                    serde_json::json!({
                        "id": "gif-fire",
                        "name": "Fire",
                        "filename": "fire.gif",
                        "url": "/alerts-assets/gifs/fire.gif",
                        "enabled": true
                    }),
                    serde_json::json!({
                        "id": "gif-wave",
                        "name": "Wave",
                        "filename": "wave.gif",
                        "url": "/alerts-assets/gifs/wave.gif",
                        "enabled": true
                    }),
                ];
                cfg.alerts_config.rules = vec![
                    serde_json::json!({
                        "id": "r-low",
                        "name": "Low Priority",
                        "enabled": true,
                        "matchType": "contains",
                        "pattern": "hola",
                        "gifId": "gif-wave",
                        "poolMode": "fixed",
                        "priority": 10
                    }),
                    serde_json::json!({
                        "id": "r-high",
                        "name": "High Priority",
                        "enabled": true,
                        "matchType": "regex",
                        "pattern": "(hola|fuego)",
                        "gifId": "gif-fire",
                        "poolMode": "fixed",
                        "priority": 50
                    }),
                ];
                Ok(())
            })
            .expect("seed config");
        let bus = EventBus::new(64);
        (AlertEngine::new(store, bus), dir)
    }

    mod tempfile_dir {
        use std::path::PathBuf;
        pub struct TempDir {
            pub path: PathBuf,
        }
        impl TempDir {
            pub fn new(prefix: &str) -> Self {
                let p = std::env::temp_dir().join(format!(
                    "{}_{}_{}",
                    prefix,
                    std::process::id(),
                    p9x_core::short_id("t")
                ));
                std::fs::create_dir_all(&p).unwrap();
                Self { path: p }
            }
        }
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.path);
            }
        }
    }

    #[test]
    fn test_match_rule_types_and_caption_formatting() {
        let cmd_rule = AlertRule {
            id: "r1".into(),
            name: "Cmd".into(),
            enabled: true,
            match_type: "command".into(),
            pattern: "!gg".into(),
            gif_id: "".into(),
            pool_mode: "fixed".into(),
            text_template: "@{user}: {text}".into(),
            duration_sec: None,
            cooldown_sec: None,
            priority: 10,
            extra: HashMap::new(),
        };
        assert!(match_rule(&cmd_rule, "!gg nice"));
        assert!(match_rule(&cmd_rule, "/GG"));
        assert!(!match_rule(&cmd_rule, "gg nice"));

        let caption = format_alert_caption("🔥 @{user}: {text}", "hades_live", "hola mundo super largo para probar wrap", 78);
        assert!(caption.contains("@hades_live"));
        assert!(caption.lines().count() <= 3);
    }

    #[tokio::test]
    async fn test_alert_priority_cooldowns_and_queue_eviction() {
        let (engine, _dir) = make_temp_engine();

        // Priority 50 rule should win over priority 10 rule for "hola"
        let out1 = engine.handle_chat_message(
            "live-1",
            IncomingChatMessage {
                source: "tiktok".into(),
                user: "alice".into(),
                nickname: "Alice".into(),
                text: "hola amigos".into(),
            },
            false,
            None,
        );
        assert!(out1.triggered);
        assert_eq!(out1.alert.as_ref().unwrap().rule_name, "High Priority");
        assert_eq!(out1.alert.as_ref().unwrap().gif.id, "gif-fire");

        // Second message within global cooldown (10s) must be rejected
        let out2 = engine.handle_chat_message(
            "live-1",
            IncomingChatMessage {
                source: "tiktok".into(),
                user: "bob".into(),
                nickname: "Bob".into(),
                text: "hola".into(),
            },
            false,
            None,
        );
        assert!(!out2.triggered);
        assert_eq!(out2.reason.as_deref(), Some("global_cooldown"));

        // Bypass cooldown fills queue up to maxQueueSize = 3
        for i in 0..5 {
            let r = engine.trigger_test_alert("preview", &format!("u{i}"), "test", None);
            assert!(r.triggered);
        }
        let snap = engine.get_status_snapshot();
        assert!(snap.queued_counts.get("preview").copied().unwrap_or(0) <= 3);

        engine.destroy();
    }

    #[test]
    fn test_gift_combo_deduplication() {
        let (engine, _dir) = make_temp_engine();
        engine
            .register_listener("live-1", "hadess888", "123", false, true)
            .expect("register");
        assert_eq!(
            engine.dedupe_gift_combo("live-1", "alice", "5655", "g1", 1, true, false),
            1
        );
        assert_eq!(
            engine.dedupe_gift_combo("live-1", "alice", "5655", "g1", 3, true, false),
            2
        );
        assert_eq!(
            engine.dedupe_gift_combo("live-1", "alice", "5655", "g1", 3, true, false),
            0
        );
        assert_eq!(
            engine.dedupe_gift_combo("live-1", "alice", "5655", "g1", 5, true, true),
            2
        );
        // After repeat_end, streak resets
        assert_eq!(
            engine.dedupe_gift_combo("live-1", "alice", "5655", "g1", 1, true, false),
            1
        );
    }
}
