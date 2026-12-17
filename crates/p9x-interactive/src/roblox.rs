use crate::alerts::{AlertEngine, TikTokLiveEvent};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use p9x_core::{
    EventBus, P9xError, P9xResult, assert_safe_media_source_url, atomic_write_json, clean_handle,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::warn;

pub const LIKE_MILESTONE_STEP: u64 = 100;

pub const EXPULSION_EFFECTS: &[&str] = &[
    "priority_vip",
    "meteor_dash",
    "fatality_slam",
    "statue_summon",
    "lightning",
    "yeet_explosion",
    "black_hole",
    "ufo_abduction",
    "golden_hammer",
    "freeze_shatter",
    "trapdoor_spin",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DanceMusicStyle {
    pub id: &'static str,
    pub label: &'static str,
    pub bpm: u32,
}

pub const DANCE_MUSIC_STYLES: &[DanceMusicStyle] = &[
    DanceMusicStyle {
        id: "edm",
        label: "Electrónica / Club / House",
        bpm: 128,
    },
    DanceMusicStyle {
        id: "urban",
        label: "Urbano / Hip-Hop / Phonk-Funk",
        bpm: 100,
    },
    DanceMusicStyle {
        id: "dembow",
        label: "Latino / Dembow / Reggaetón",
        bpm: 96,
    },
    DanceMusicStyle {
        id: "pop",
        label: "Pop / Show Sync",
        bpm: 118,
    },
];

#[derive(Debug, Clone, Copy)]
pub struct TrackAudioMeta {
    pub bpm: u32,
    pub phase_sec: f64,
    pub duration_sec: f64,
}

pub fn track_audio_meta(filename: &str) -> Option<TrackAudioMeta> {
    let base = Path::new(filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    match base {
        "DEMBOW_Alerta_Viral.mp3" => Some(TrackAudioMeta {
            bpm: 120,
            phase_sec: 0.0,
            duration_sec: 144.013,
        }),
        "DEMBOW_Turbo_Club.mp3" => Some(TrackAudioMeta {
            bpm: 140,
            phase_sec: 0.3,
            duration_sec: 97.672,
        }),
        "DEMBOW_Vendetta_Club.mp3" => Some(TrackAudioMeta {
            bpm: 120,
            phase_sec: 0.04,
            duration_sec: 175.177,
        }),
        "EDM_Crab_Rave_Party.mp3" => Some(TrackAudioMeta {
            bpm: 125,
            phase_sec: 0.08,
            duration_sec: 179.775,
        }),
        "EDM_Freakshow_Bounce.mp3" => Some(TrackAudioMeta {
            bpm: 128,
            phase_sec: 0.125,
            duration_sec: 167.053,
        }),
        "EDM_Monster_Shuffle.mp3" => Some(TrackAudioMeta {
            bpm: 128,
            phase_sec: 0.385,
            duration_sec: 201.273,
        }),
        "POP_Ignition_Disco.mp3" => Some(TrackAudioMeta {
            bpm: 116,
            phase_sec: 0.075,
            duration_sec: 133.538,
        }),
        "POP_Party_Started_Dance.mp3" => Some(TrackAudioMeta {
            bpm: 124,
            phase_sec: 0.4,
            duration_sec: 162.038,
        }),
        "POP_See_Me_Disco.mp3" => Some(TrackAudioMeta {
            bpm: 116,
            phase_sec: 0.035,
            duration_sec: 107.18,
        }),
        "URBAN_Fired_Up_Phonk.mp3" => Some(TrackAudioMeta {
            bpm: 120,
            phase_sec: 0.18,
            duration_sec: 95.713,
        }),
        "URBAN_Phonk_Gundi.mp3" => Some(TrackAudioMeta {
            bpm: 135,
            phase_sec: 0.04,
            duration_sec: 172.173,
        }),
        "URBAN_Rush_Club_Bounce.mp3" => Some(TrackAudioMeta {
            bpm: 128,
            phase_sec: 0.005,
            duration_sec: 162.612,
        }),
        _ => None,
    }
}

fn music_style_default_bpm(style: &str) -> u32 {
    DANCE_MUSIC_STYLES
        .iter()
        .find(|s| s.id == style)
        .map(|s| s.bpm)
        .unwrap_or(128)
}

pub fn normalize_camera_preset(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        p @ ("auto" | "focus_cycle" | "crane_sweep" | "king" | "orbit" | "stage" | "low_drop"
        | "static") => p.to_string(),
        _ => "auto".to_string(),
    }
}

pub fn normalize_music_style(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        s @ ("edm" | "urban" | "dembow" | "pop") => s.to_string(),
        _ => "edm".to_string(),
    }
}

pub fn normalize_roblox_sound_id(raw: &str) -> String {
    let clean = raw.trim();
    if clean.is_empty() {
        return String::new();
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(\d{4,18})").expect("valid regex"));
    re.captures(clean)
        .and_then(|c| c.get(1))
        .map(|m| format!("rbxassetid://{}", m.as_str()))
        .unwrap_or_default()
}

pub fn normalize_stage_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        s @ ("auto" | "concert_arena" | "neon_vip_club" | "cyber_rave_vault"
        | "cyber_street" | "subway" | "sunny_beach" | "concert_runway" | "park_lake") => {
            s.to_string()
        }
        _ => "auto".to_string(),
    }
}

pub fn normalize_chat_trigger_mode(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("command_only") {
        "command_only".to_string()
    } else {
        "smart".to_string()
    }
}

fn roblox_username_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9_]{3,20}$").expect("valid regex"))
}

fn chat_stopwords() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "hola", "holaa", "holaaa", "holis", "buenas", "buenos", "bueno", "buena", "dias",
            "noches", "tardes", "hello", "hey", "heyy", "hi", "hii", "sup", "yo", "wenas", "ola",
            "saludos", "saluda", "saludame", "como", "estas", "esta", "esto", "eso", "esa", "ese",
            "bien", "mal", "muy", "mas", "menos", "todo", "todos", "todas", "nada", "algo", "aqui",
            "alla", "aca", "donde", "cuando", "quien", "cual", "porque", "gracias", "porfa",
            "porfavor", "favor", "please", "pls", "plz", "thx", "thanks", "ty", "tysm", "adios",
            "chao", "chau", "bye", "cya", "nos", "vemos", "hasta", "luego", "pronto", "sip", "nop",
            "nope", "yes", "yeah", "yep", "nah", "claro", "obvio", "seguro", "creo", "igual",
            "okay", "okey", "okis", "vale", "dale", "va", "listo", "hecho", "espera", "wait",
            "stop", "para", "jaja", "jajaja", "jajajaja", "jeje", "jejeje", "jiji", "jojo", "haha",
            "hahaha", "lmao", "lmfao", "rofl", "omg", "wtf", "wth", "bruh", "bro", "sis", "dude",
            "man", "men", "broo", "pana", "compa", "amigo", "amigos", "amiga", "hermano",
            "hermana", "crack", "capo", "jefe", "fiera", "maquina", "rey", "reina", "wow", "woo",
            "woow", "uff", "oof", "sheesh", "nice", "cool", "good", "great", "best", "goat", "god",
            "fire", "lit", "sick", "epic", "epico", "epica", "brutal", "genial", "increible",
            "hermoso", "hermosa", "bonito", "bonita", "lindo", "linda", "guapo", "guapa", "facha",
            "fachero", "duro", "dura", "rico", "rica", "feo", "fea", "malo", "mala", "horrible",
            "basura", "trash", "mid", "bad", "worst", "noob", "pro", "bot", "w", "l", "gg", "ez",
            "rip", "lol", "xd", "xdd", "xddd", "uwu", "owo", "love", "like", "likes", "follow",
            "seguime", "sigueme", "sigues", "share", "compartir", "gift", "gifts", "regalo",
            "regalos", "donar", "dono", "dona", "send", "enviar", "manda", "mando", "quiero",
            "puedo", "puedes", "ponme", "pon", "pone", "poner", "sale", "salgo", "salir", "entra",
            "entro", "entrar", "cambia", "cambio", "cambiame", "califica", "calificame", "rate",
            "rating", "score", "puntos", "nota", "precio", "robux", "gratis", "free", "vip", "top",
            "uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve", "diez",
            "look", "mira", "miren", "oye", "oigan", "anda", "vamos", "venga", "fuego", "king",
            "queen", "music", "musica", "song", "cancion", "tema", "rolon", "rolita", "temazo",
            "baile", "baila", "bailar", "bailando", "dance", "dancing", "roblox", "skin", "skins",
            "avatar", "ropa", "outfit", "fit", "drip", "juego", "game", "mapa", "map", "play",
            "jugar", "server", "live", "directo", "stream", "chat", "user", "usuario", "nombre",
            "name", "cuenta", "perfil", "foto", "camara", "camera", "fondo", "playa", "metro",
            "parque", "concierto", "calle", "meteoro", "meteor", "fatality", "statue", "estatua",
            "priority", "prioridad", "perro", "gato", "casa", "agua", "sol", "luna", "rojo",
            "azul", "verde", "negro", "blanco", "oro", "plata", "que", "tal", "soy", "eres",
            "somos", "son", "tengo", "tiene", "tienes", "hace", "hacer", "haciendo", "ver", "veo",
            "visto", "dime", "dice", "dijo", "digo", "sabe", "sabes", "nunca", "siempre", "ahora",
            "hoy", "ayer", "manana", "despues", "antes", "solo", "sola", "otro", "otra", "otros",
            "nuevo", "nueva", "viejo", "grande", "chico", "poco", "mucho", "demasiado", "casi",
            "tan", "pero", "sino", "aunque", "real", "fake", "falso", "verdad", "mentira",
            "enserio", "serio", "neta", "literal", "same", "true", "false", "who", "what", "when",
            "where", "why", "how", "you", "your", "mine", "my", "me", "him", "her", "they",
            "them", "this", "that", "here", "there", "from", "with", "for", "and", "the", "not",
            "but", "all", "one", "two", "three",
        ]
        .into_iter()
        .collect()
    })
}

pub fn normalize_roblox_username(raw: &str) -> String {
    let cleaned = raw.trim().trim_start_matches('@');
    if roblox_username_re().is_match(cleaned) {
        cleaned.to_string()
    } else {
        String::new()
    }
}

pub fn sanitize_fallback_roblox_name(raw: &str) -> String {
    let stripped: String = raw
        .trim()
        .trim_start_matches('@')
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    static UNDERSCORES: OnceLock<Regex> = OnceLock::new();
    let re = UNDERSCORES.get_or_init(|| Regex::new(r"_+").expect("valid regex"));
    let collapsed: String = re.replace_all(&stripped, "_").chars().take(20).collect();
    if roblox_username_re().is_match(&collapsed) {
        collapsed
    } else {
        String::new()
    }
}

pub fn parse_skin_vote(text: &str) -> Option<f64> {
    let raw = text.trim();
    if raw.is_empty() || raw.len() > 16 {
        return None;
    }
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let re = NUM_RE.get_or_init(|| {
        Regex::new(r"(?i)^(10(?:\.0+)?|[1-9](?:\.[0-9])?)\s*(?:/\s*10)?$").expect("valid regex")
    });
    if let Some(cap) = re.captures(raw)
        && let Ok(val) = cap[1].parse::<f64>()
        && (1.0..=10.0).contains(&val)
    {
        return Some((val * 10.0).round() / 10.0);
    }
    match raw.to_lowercase().as_str() {
        "w" | "fire" | "🔥" | "goat" => Some(9.5),
        "l" | "mid" | "💀" => Some(4.0),
        _ => None,
    }
}

pub fn parse_roblox_link_command(text: &str, trigger_mode: &str) -> String {
    let raw = text.trim();
    if raw.is_empty() {
        return String::new();
    }
    static PREFIXED_RE: OnceLock<Regex> = OnceLock::new();
    let pref = PREFIXED_RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:!(?:roblox|rbx|user|skin)|/(?:roblox|rbx)|id\s*roblox|(?:mi\s+)?(?:usuario|user|nombre|roblox)(?:\s+es)?|soy)[:\s]+@?([a-zA-Z0-9_]{3,20})\b")
            .expect("valid regex")
    });
    if let Some(cap) = pref.captures(raw) {
        let cand = normalize_roblox_username(&cap[1]);
        if !cand.is_empty() && !chat_stopwords().contains(cand.to_lowercase().as_str()) {
            return cand;
        }
        return String::new();
    }

    static AT_RE: OnceLock<Regex> = OnceLock::new();
    let at_re = AT_RE.get_or_init(|| Regex::new(r"^@([a-zA-Z0-9_]{3,20})$").expect("valid regex"));
    if let Some(cap) = at_re.captures(raw) {
        let cand = normalize_roblox_username(&cap[1]);
        if !cand.is_empty() && !chat_stopwords().contains(cand.to_lowercase().as_str()) {
            return cand;
        }
        return String::new();
    }

    if trigger_mode == "command_only" {
        return String::new();
    }

    if roblox_username_re().is_match(raw) {
        let low = raw.to_lowercase();
        let all_digits = raw.chars().all(|c| c.is_ascii_digit());
        let all_same = low
            .chars()
            .next()
            .map(|first| first.is_ascii_alphabetic() && low.chars().all(|c| c == first))
            .unwrap_or(false);
        let all_vowels = low.chars().all(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u'));
        static LAUGH_RE: OnceLock<Regex> = OnceLock::new();
        let laugh = LAUGH_RE
            .get_or_init(|| Regex::new(r"(?i)^(?:[jh]+[aei]+)+[jh]*$").expect("valid regex"));
        if chat_stopwords().contains(low.as_str())
            || all_digits
            || all_same
            || all_vowels
            || laugh.is_match(raw)
        {
            return String::new();
        }
        return raw.to_string();
    }
    String::new()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Lossless schema for `roblox_bridge_config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobloxBridgeConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub tiktok_fallback: bool,
    #[serde(default)]
    pub tiktok_target: String,
    #[serde(default)]
    pub streamlabs_socket_token: String,
    #[serde(default = "default_edm")]
    pub music_style: String,
    #[serde(default = "default_128")]
    pub dance_bpm: u32,
    #[serde(default = "default_web_dj")]
    pub audio_mode: String,
    #[serde(default)]
    pub web_music_track: String,
    #[serde(default = "default_65")]
    pub web_music_volume: u32,
    #[serde(default)]
    pub web_music_paused: bool,
    #[serde(default)]
    pub roblox_sound_id: String,
    #[serde(default = "default_65")]
    pub roblox_sound_volume: u32,
    #[serde(default)]
    pub roblox_sound_playing: bool,
    #[serde(default = "default_true")]
    pub shield_enabled: bool,
    #[serde(default = "default_true")]
    pub shield_ignore_one_coin_gifts: bool,
    #[serde(default = "default_30")]
    pub shield_cooldown_sec: u32,
    #[serde(default = "default_2")]
    pub min_shield_coins: u32,
    #[serde(default = "default_auto")]
    pub camera_preset: String,
    #[serde(default = "default_1_0")]
    pub camera_speed: f64,
    #[serde(default = "default_true")]
    pub camera_focus_enabled: bool,
    #[serde(default = "default_4")]
    pub camera_focus_sec: u32,
    #[serde(default = "default_auto")]
    pub stage_mode: String,
    #[serde(default = "default_30")]
    pub stage_rotate_sec: u32,
    #[serde(default = "default_smart")]
    pub chat_trigger_mode: String,
    #[serde(default = "default_8")]
    pub chat_skin_duration_sec: u32,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_true() -> bool {
    true
}
fn default_edm() -> String {
    "edm".to_string()
}
fn default_128() -> u32 {
    128
}
fn default_web_dj() -> String {
    "web_dj".to_string()
}
fn default_65() -> u32 {
    65
}
fn default_30() -> u32 {
    30
}
fn default_8() -> u32 {
    8
}
fn default_2() -> u32 {
    2
}
fn default_4() -> u32 {
    4
}
fn default_1_0() -> f64 {
    1.0
}
fn default_auto() -> String {
    "auto".to_string()
}
fn default_smart() -> String {
    "smart".to_string()
}

impl Default for RobloxBridgeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            tiktok_fallback: true,
            tiktok_target: String::new(),
            streamlabs_socket_token: String::new(),
            music_style: "edm".to_string(),
            dance_bpm: 128,
            audio_mode: "web_dj".to_string(),
            web_music_track: String::new(),
            web_music_volume: 65,
            web_music_paused: false,
            roblox_sound_id: String::new(),
            roblox_sound_volume: 65,
            roblox_sound_playing: false,
            shield_enabled: true,
            shield_ignore_one_coin_gifts: true,
            shield_cooldown_sec: 30,
            min_shield_coins: 2,
            camera_preset: "auto".to_string(),
            camera_speed: 1.0,
            camera_focus_enabled: true,
            camera_focus_sec: 4,
            stage_mode: "auto".to_string(),
            stage_rotate_sec: 30,
            chat_trigger_mode: "smart".to_string(),
            chat_skin_duration_sec: 8,
            extra: HashMap::new(),
        }
    }
}

impl RobloxBridgeConfig {
    pub fn sanitize(&mut self) {
        self.music_style = normalize_music_style(&self.music_style);
        self.dance_bpm = self.dance_bpm.clamp(70, 165);
        self.audio_mode = match self.audio_mode.as_str() {
            "web_dj" | "roblox_game" | "silent" => self.audio_mode.clone(),
            _ => "web_dj".to_string(),
        };
        self.web_music_track = self.web_music_track.trim().to_string();
        self.web_music_volume = self.web_music_volume.min(100);
        self.roblox_sound_id = normalize_roblox_sound_id(&self.roblox_sound_id);
        self.roblox_sound_volume = self.roblox_sound_volume.min(100);
        if self.roblox_sound_id.is_empty() {
            self.roblox_sound_playing = false;
        }
        self.shield_cooldown_sec = self.shield_cooldown_sec.clamp(5, 180);
        self.min_shield_coins = self.min_shield_coins.clamp(2, 10000);
        self.camera_preset = normalize_camera_preset(&self.camera_preset);
        self.camera_speed = ((self.camera_speed.clamp(0.4, 2.2)) * 10.0).round() / 10.0;
        self.camera_focus_sec = self.camera_focus_sec.clamp(2, 10);
        self.stage_mode = normalize_stage_mode(&self.stage_mode);
        self.stage_rotate_sec = self.stage_rotate_sec.clamp(10, 180);
        self.chat_trigger_mode = normalize_chat_trigger_mode(&self.chat_trigger_mode);
        self.chat_skin_duration_sec = self.chat_skin_duration_sec.clamp(4, 30);
    }
}

/// Lossless entry for `roblox_links.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobloxLinkEntry {
    pub tiktok_user: String,
    pub roblox_username: String,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobloxIdentity {
    pub tiktok_user: String,
    pub roblox_username: String,
    pub is_linked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobloxVerifyResult {
    pub valid: bool,
    pub username: String,
    pub user_id: u64,
    pub transient_error: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobloxDonorState {
    pub source: String,
    pub tiktok_user: String,
    pub nickname: String,
    pub roblox_username: String,
    pub is_linked: bool,
    pub avatar_url: String,
    pub has_avatar: bool,
    pub following_count: u64,
    pub follower_count: u64,
    pub gift_name: String,
    pub coins: u64,
    pub repeat_count: u64,
    pub total_coins: u64,
    pub streak_coins: u64,
    pub streak_gifts: u64,
    pub king_level: u32,
    pub shield_until: i64,
    pub shield_remaining_sec: u64,
    pub amount_text: String,
    pub effect_type: String,
    pub gift_action: String,
    pub priority_tier: u8,
    pub priority_until: i64,
    pub priority_remaining_sec: u64,
    pub donated_at: i64,
    pub last_gift_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatueOwner {
    pub tiktok_user: String,
    pub roblox_username: String,
    pub total_coins: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinRatingSummary {
    pub count: u64,
    pub avg: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarRgbaResponse {
    pub width: u32,
    pub height: u32,
    pub b64: String,
}

#[derive(Debug, Clone)]
struct ViewerMeta {
    nickname: String,
    avatar_url: String,
    following_count: u64,
    follower_count: u64,
}

#[derive(Debug, Clone)]
struct LikeLeaderboardEntry {
    tiktok_user: String,
    nickname: String,
    roblox_username: String,
    is_linked: bool,
    avatar_url: String,
    likes: u64,
    promoted_seq: u64,
    last_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ViewerActivityEntry {
    tiktok_user: String,
    nickname: String,
    roblox_username: String,
    is_linked: bool,
    avatar_url: String,
    likes: u64,
    gifts_count: u64,
    total_coins: u64,
    dethrones: u64,
    chats: u64,
    follows: u64,
    joins: u64,
    score: u64,
    first_seen_at: i64,
    last_action_type: String,
    last_at: i64,
}

#[derive(Debug, Clone)]
struct ChatQueueItem {
    tiktok_user: String,
    nickname: String,
    avatar_url: String,
    roblox_username: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PriorityQueueItem {
    source: String,
    tiktok_user: String,
    nickname: String,
    roblox_username: String,
    is_linked: bool,
    avatar_url: String,
    has_avatar: bool,
    following_count: u64,
    follower_count: u64,
    gift_name: String,
    coins: u64,
    repeat_count: u64,
    total_coins: u64,
    amount_text: String,
    effect_type: String,
    gift_action: String,
    priority_tier: u8,
    priority_sec: u64,
    queued_at: i64,
}

#[derive(Debug, Clone)]
struct CachedAvatar {
    b64: String,
    avatar_url: String,
    fetched_at: i64,
}

#[derive(Debug, Clone)]
struct CachedVerify {
    valid: bool,
    user_id: u64,
    username: String,
    at: i64,
}

#[derive(Debug, Default)]
struct SkinRatingState {
    sum: f64,
    count: u64,
    voters: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GiftDonationInput {
    pub source: String,
    pub tiktok_user: String,
    pub nickname: String,
    pub avatar_url: String,
    pub gift_name: String,
    pub coins: u64,
    pub repeat_count: u64,
    pub amount_text: String,
    pub explicit_roblox_user: String,
    pub effect_type: String,
}

struct BridgeState {
    config: RobloxBridgeConfig,
    explicit_links: HashMap<String, RobloxLinkEntry>,
    links_order: VecDeque<String>,
    viewer_meta: HashMap<String, ViewerMeta>,
    viewer_meta_order: VecDeque<String>,
    like_leaderboard: HashMap<String, LikeLeaderboardEntry>,
    viewer_activity: HashMap<String, ViewerActivityEntry>,
    current_main_donor: Option<RobloxDonorState>,
    skin_rating: SkinRatingState,
    last_chat_switch_at: i64,
    chat_queue: VecDeque<ChatQueueItem>,
    priority_queue: Vec<PriorityQueueItem>,
    priority_until: i64,
    statue_owner: Option<StatueOwner>,
    seq: u64,
    music_started_at: i64,
    like_promo_seq: u64,
    events: VecDeque<serde_json::Value>,
    total_viewers: u64,
    last_effect_idx: Option<usize>,
    avatar_cache: HashMap<String, CachedAvatar>,
    avatar_order: VecDeque<String>,
    verify_cache: HashMap<String, CachedVerify>,
    verify_order: VecDeque<String>,
    sl_state: String,
    sl_last_error: String,
    sl_task: Option<JoinHandle<()>>,
    queue_task: Option<JoinHandle<()>>,
}

/// Convert raw image bytes into 64x64 RGBA8 (exact Pillow `ImageOps.fit(im, (64,64), LANCZOS)` equivalent).
pub fn convert_image_to_rgba64(img_bytes: &[u8]) -> P9xResult<Vec<u8>> {
    let img = image::load_from_memory(img_bytes)
        .map_err(|e| P9xError::BadRequest(format!("Error decodificando avatar: {e}")))?;
    let fitted = img.resize_to_fill(64, 64, image::imageops::FilterType::Lanczos3);
    Ok(fitted.to_rgba8().into_raw())
}

/// Observable telemetry snapshot for the exclusive Roblox TikTok chat/gift listener session.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobloxChatMetricsSnapshot {
    #[serde(default)]
    pub runtime: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub room_id: String,
    #[serde(default)]
    pub events_processed: u64,
    #[serde(default)]
    pub events_dropped_duplicate: u64,
    #[serde(default)]
    pub events_dropped_stale_combo: u64,
    #[serde(default)]
    pub events_dropped_backpressure: u64,
    #[serde(default)]
    pub reconnects: u64,
    #[serde(default)]
    pub queue_depth: usize,
    #[serde(default)]
    pub queue_capacity: usize,
    #[serde(default)]
    pub avg_dispatch_latency_us: u64,
    #[serde(default)]
    pub max_dispatch_latency_us: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Default)]
struct RobloxChatSessionMeta {
    runtime: String,
    target: String,
    room_id: String,
    last_error: Option<String>,
}

/// Lock-free hot-path counters + metadata for the active Roblox chat session.
pub struct RobloxChatSessionTelemetry {
    active: AtomicBool,
    events_processed: AtomicU64,
    events_dropped_duplicate: AtomicU64,
    events_dropped_stale_combo: AtomicU64,
    events_dropped_backpressure: AtomicU64,
    reconnects: AtomicU64,
    queue_depth: AtomicUsize,
    queue_capacity: AtomicUsize,
    total_dispatch_latency_us: AtomicU64,
    max_dispatch_latency_us: AtomicU64,
    meta: Mutex<RobloxChatSessionMeta>,
}

impl Default for RobloxChatSessionTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl RobloxChatSessionTelemetry {
    pub fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            events_processed: AtomicU64::new(0),
            events_dropped_duplicate: AtomicU64::new(0),
            events_dropped_stale_combo: AtomicU64::new(0),
            events_dropped_backpressure: AtomicU64::new(0),
            reconnects: AtomicU64::new(0),
            queue_depth: AtomicUsize::new(0),
            queue_capacity: AtomicUsize::new(0),
            total_dispatch_latency_us: AtomicU64::new(0),
            max_dispatch_latency_us: AtomicU64::new(0),
            meta: Mutex::new(RobloxChatSessionMeta {
                runtime: "rust".to_string(),
                ..Default::default()
            }),
        }
    }

    pub fn begin_session(&self, runtime: &str, target: &str, room_id: &str, queue_capacity: usize) {
        self.events_processed.store(0, Ordering::Relaxed);
        self.events_dropped_duplicate.store(0, Ordering::Relaxed);
        self.events_dropped_stale_combo.store(0, Ordering::Relaxed);
        self.events_dropped_backpressure.store(0, Ordering::Relaxed);
        self.reconnects.store(0, Ordering::Relaxed);
        self.queue_depth.store(0, Ordering::Relaxed);
        self.queue_capacity.store(queue_capacity, Ordering::Relaxed);
        self.total_dispatch_latency_us.store(0, Ordering::Relaxed);
        self.max_dispatch_latency_us.store(0, Ordering::Relaxed);
        if let Ok(mut meta) = self.meta.lock() {
            meta.runtime = runtime.to_string();
            meta.target = target.to_string();
            meta.room_id = room_id.to_string();
            meta.last_error = None;
        }
        self.active.store(true, Ordering::Release);
    }

    pub fn end_session(&self, last_error: Option<String>) {
        self.active.store(false, Ordering::Release);
        self.queue_depth.store(0, Ordering::Relaxed);
        if let Ok(mut meta) = self.meta.lock()
            && let Some(err) = last_error
        {
            meta.last_error = Some(err);
        }
    }

    pub fn record_enqueued(&self) {
        self.queue_depth.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_dispatched(&self, latency_us: u64) {
        let _ = self
            .queue_depth
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                Some(cur.saturating_sub(1))
            });
        self.events_processed.fetch_add(1, Ordering::Relaxed);
        self.total_dispatch_latency_us
            .fetch_add(latency_us, Ordering::Relaxed);
        self.max_dispatch_latency_us
            .fetch_max(latency_us, Ordering::Relaxed);
    }

    pub fn record_duplicate_drop(&self) {
        self.events_dropped_duplicate.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_stale_combo_drop(&self) {
        self.events_dropped_stale_combo
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_backpressure_drop(&self) {
        self.events_dropped_backpressure
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_reconnect(&self) {
        self.reconnects.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_error(&self, err: impl Into<String>) {
        if let Ok(mut meta) = self.meta.lock() {
            meta.last_error = Some(err.into());
        }
    }

    pub fn snapshot(&self) -> RobloxChatMetricsSnapshot {
        let processed = self.events_processed.load(Ordering::Relaxed);
        let total_lat = self.total_dispatch_latency_us.load(Ordering::Relaxed);
        let (runtime, target, room_id, last_error) = self
            .meta
            .lock()
            .map(|m| {
                (
                    m.runtime.clone(),
                    m.target.clone(),
                    m.room_id.clone(),
                    m.last_error.clone(),
                )
            })
            .unwrap_or_else(|_| ("rust".to_string(), String::new(), String::new(), None));
        RobloxChatMetricsSnapshot {
            runtime,
            active: self.active.load(Ordering::Acquire),
            target,
            room_id,
            events_processed: processed,
            events_dropped_duplicate: self.events_dropped_duplicate.load(Ordering::Relaxed),
            events_dropped_stale_combo: self.events_dropped_stale_combo.load(Ordering::Relaxed),
            events_dropped_backpressure: self.events_dropped_backpressure.load(Ordering::Relaxed),
            reconnects: self.reconnects.load(Ordering::Relaxed),
            queue_depth: self.queue_depth.load(Ordering::Relaxed),
            queue_capacity: self.queue_capacity.load(Ordering::Relaxed),
            avg_dispatch_latency_us: total_lat.checked_div(processed).unwrap_or(0),
            max_dispatch_latency_us: self.max_dispatch_latency_us.load(Ordering::Relaxed),
            last_error,
        }
    }
}

struct RobloxQueuedEvent {
    event: TikTokLiveEvent,
    msg_id: Option<String>,
    enqueued_at: Instant,
}

/// Bounded-channel event dispatcher with non-blocking backpressure and clean task shutdown.
pub struct RobloxChatDispatcher {
    tx: mpsc::Sender<RobloxQueuedEvent>,
    telemetry: Arc<RobloxChatSessionTelemetry>,
    worker: JoinHandle<()>,
}

impl RobloxChatDispatcher {
    pub fn spawn(
        bridge: Arc<RobloxBridge>,
        alerts: Option<Arc<AlertEngine>>,
        telemetry: Arc<RobloxChatSessionTelemetry>,
        queue_capacity: usize,
    ) -> Self {
        let cap = queue_capacity.clamp(8, 2048);
        let (tx, mut rx) = mpsc::channel::<RobloxQueuedEvent>(cap);
        let worker_telemetry = Arc::clone(&telemetry);
        let worker = tokio::spawn(async move {
            while let Some(item) = rx.recv().await {
                if let Some(ref alert_engine) = alerts
                    && item.event.event_type == "chat"
                {
                    alert_engine.ingest_tiktok_event(item.event.clone(), item.msg_id.as_deref());
                }
                bridge.handle_tiktok_event(&item.event);
                let lat_us = item.enqueued_at.elapsed().as_micros() as u64;
                worker_telemetry.record_dispatched(lat_us);
            }
        });
        Self {
            tx,
            telemetry,
            worker,
        }
    }

    /// Non-blocking enqueue onto the bounded channel; drops and counts on saturation.
    pub fn try_dispatch(&self, event: TikTokLiveEvent, msg_id: Option<String>) -> bool {
        let queued = RobloxQueuedEvent {
            event,
            msg_id,
            enqueued_at: Instant::now(),
        };
        match self.tx.try_send(queued) {
            Ok(()) => {
                self.telemetry.record_enqueued();
                true
            }
            Err(_) => {
                self.telemetry.record_backpressure_drop();
                false
            }
        }
    }

    /// Close the channel and await clean drain/termination of the consumer task.
    pub async fn shutdown(self) {
        drop(self.tx);
        let _ = self.worker.await;
    }
}

/// Complete Roblox live bridge: lossless config/links stores, gift-to-action engine,
/// VIP/chat queues, like milestones, long-polling endpoint, avatar RGBA cache, and Streamlabs WS.
pub struct RobloxBridge {
    config_path: PathBuf,
    links_path: PathBuf,
    bus: EventBus,
    http: reqwest::Client,
    state: Mutex<BridgeState>,
    poll_notify: Notify,
    destroyed: AtomicBool,
    sl_stopped: AtomicBool,
    chat_telemetry: Arc<RobloxChatSessionTelemetry>,
}

impl RobloxBridge {
    pub fn load(config_path: PathBuf, links_path: PathBuf, bus: EventBus) -> Arc<Self> {
        let config = load_config_file(&config_path);
        let (explicit_links, links_order) = load_links_file(&links_path);
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .user_agent("Projecto9x/3.0")
            .build()
            .unwrap_or_default();

        Arc::new(Self {
            config_path,
            links_path,
            bus,
            http,
            state: Mutex::new(BridgeState {
                config,
                explicit_links,
                links_order,
                viewer_meta: HashMap::new(),
                viewer_meta_order: VecDeque::new(),
                like_leaderboard: HashMap::new(),
                viewer_activity: HashMap::new(),
                current_main_donor: None,
                skin_rating: SkinRatingState::default(),
                last_chat_switch_at: 0,
                chat_queue: VecDeque::new(),
                priority_queue: Vec::new(),
                priority_until: 0,
                statue_owner: None,
                seq: 0,
                music_started_at: now_ms(),
                like_promo_seq: 0,
                events: VecDeque::with_capacity(128),
                total_viewers: 0,
                last_effect_idx: None,
                avatar_cache: HashMap::new(),
                avatar_order: VecDeque::new(),
                verify_cache: HashMap::new(),
                verify_order: VecDeque::new(),
                sl_state: "disconnected".to_string(),
                sl_last_error: String::new(),
                sl_task: None,
                queue_task: None,
            }),
            poll_notify: Notify::new(),
            destroyed: AtomicBool::new(false),
            sl_stopped: AtomicBool::new(false),
            chat_telemetry: Arc::new(RobloxChatSessionTelemetry::new()),
        })
    }

    pub fn chat_telemetry(&self) -> Arc<RobloxChatSessionTelemetry> {
        Arc::clone(&self.chat_telemetry)
    }

    pub fn chat_metrics_snapshot(&self) -> RobloxChatMetricsSnapshot {
        self.chat_telemetry.snapshot()
    }

    /// Start background 1.2s chat/VIP queue ticker and optional Streamlabs Socket connection.
    pub fn start(self: &Arc<Self>) {
        let should_connect_sl = {
            let mut st = self.state.lock().expect("roblox state lock");
            if st.queue_task.is_none()
                && let Ok(handle) = tokio::runtime::Handle::try_current()
            {
                let bridge = Arc::clone(self);
                st.queue_task = Some(handle.spawn(async move {
                    let mut interval = tokio::time::interval(Duration::from_millis(1200));
                    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    while !bridge.destroyed.load(Ordering::Relaxed) {
                        interval.tick().await;
                        bridge.tick_chat_queue();
                    }
                }));
            }
            !st.config.streamlabs_socket_token.is_empty()
        };
        if should_connect_sl {
            self.connect_streamlabs();
        }
    }

    fn save_config_locked(&self, cfg: &RobloxBridgeConfig) {
        if let Err(err) = atomic_write_json(&self.config_path, cfg, Some(0o600)) {
            warn!("[RobloxBridge] Error guardando config: {err}");
        }
    }

    fn save_links_locked(&self, links: &HashMap<String, RobloxLinkEntry>) {
        if let Err(err) = atomic_write_json(&self.links_path, links, Some(0o600)) {
            warn!("[RobloxBridge] Error guardando links: {err}");
        }
    }

    fn emit_state(&self) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        self.poll_notify.notify_waiters();
        let snap = self.get_state_snapshot();
        self.bus.emit("roblox_state", snap);
    }

    fn push_event_locked(st: &mut BridgeState, mut payload: serde_json::Value) -> serde_json::Value {
        st.seq += 1;
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("seq".to_string(), serde_json::json!(st.seq));
            obj.insert("ts".to_string(), serde_json::json!(now_ms()));
        }
        st.events.push_back(payload.clone());
        while st.events.len() > 120 {
            st.events.pop_front();
        }
        payload
    }

    pub fn update_config(self: &Arc<Self>, updates: &serde_json::Value) -> serde_json::Value {
        let Some(obj) = updates.as_object() else {
            return self.get_public_config();
        };

        let (token_changed, has_token) = {
            let mut st = self.state.lock().expect("roblox state lock");
            if let Some(v) = obj.get("enabled").and_then(|v| v.as_bool()) {
                st.config.enabled = v;
            }
            if let Some(v) = obj.get("tiktokFallback").and_then(|v| v.as_bool()) {
                st.config.tiktok_fallback = v;
            }
            if let Some(v) = obj.get("tiktokTarget").and_then(|v| v.as_str()) {
                st.config.tiktok_target = clean_handle(v);
            }
            let mut style_changed = false;
            if let Some(v) = obj.get("musicStyle").and_then(|v| v.as_str()) {
                let next_style = normalize_music_style(v);
                if next_style != st.config.music_style {
                    st.config.music_style = next_style.clone();
                    style_changed = true;
                    if obj.get("danceBpm").is_none() {
                        st.config.dance_bpm = music_style_default_bpm(&next_style);
                    }
                }
            }
            if let Some(v) = obj.get("danceBpm").and_then(|v| v.as_f64()) {
                st.config.dance_bpm = (v.round() as u32).clamp(70, 165);
                style_changed = true;
            }
            if let Some(v) = obj.get("webMusicTrack").and_then(|v| v.as_str()) {
                let next_track = Path::new(v.trim())
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if next_track != st.config.web_music_track {
                    st.music_started_at = now_ms();
                    if obj.get("danceBpm").is_none()
                        && let Some(meta) = track_audio_meta(&next_track)
                    {
                        st.config.dance_bpm = meta.bpm;
                    }
                }
                st.config.web_music_track = next_track;
            }
            if let Some(v) = obj.get("webMusicVolume").and_then(|v| v.as_f64()) {
                st.config.web_music_volume = (v.round() as u32).min(100);
            }
            if let Some(v) = obj.get("webMusicPaused").and_then(|v| v.as_bool())
                && v != st.config.web_music_paused
            {
                st.config.web_music_paused = v;
                st.music_started_at = now_ms();
            }
            if let Some(v) = obj.get("audioMode").and_then(|v| v.as_str())
                && matches!(v, "web_dj" | "roblox_game" | "silent")
            {
                if v == "web_dj" && st.config.audio_mode != "web_dj" {
                    st.music_started_at = now_ms();
                }
                st.config.audio_mode = v.to_string();
            }
            if let Some(v) = obj.get("shieldEnabled").and_then(|v| v.as_bool()) {
                st.config.shield_enabled = v;
                if !v
                    && let Some(d) = st.current_main_donor.as_mut()
                {
                    d.shield_until = 0;
                    d.shield_remaining_sec = 0;
                }
            }
            if let Some(v) = obj.get("shieldIgnoreOneCoinGifts").and_then(|v| v.as_bool()) {
                st.config.shield_ignore_one_coin_gifts = v;
            }
            if let Some(v) = obj.get("shieldCooldownSec").and_then(|v| v.as_f64()) {
                st.config.shield_cooldown_sec = (v.round() as u32).clamp(5, 180);
            }
            if let Some(v) = obj.get("minShieldCoins").and_then(|v| v.as_f64()) {
                st.config.min_shield_coins = (v.round() as u32).clamp(2, 10000);
            }
            if let Some(v) = obj.get("cameraPreset").and_then(|v| v.as_str()) {
                st.config.camera_preset = normalize_camera_preset(v);
            }
            if let Some(v) = obj.get("cameraSpeed").and_then(|v| v.as_f64()) {
                st.config.camera_speed = ((v.clamp(0.4, 2.2)) * 10.0).round() / 10.0;
            }
            if let Some(v) = obj.get("cameraFocusEnabled").and_then(|v| v.as_bool()) {
                st.config.camera_focus_enabled = v;
            }
            if let Some(v) = obj.get("cameraFocusSec").and_then(|v| v.as_f64()) {
                st.config.camera_focus_sec = (v.round() as u32).clamp(2, 10);
            }
            let mut stage_changed = false;
            if let Some(v) = obj.get("stageMode").and_then(|v| v.as_str()) {
                let next_stage = normalize_stage_mode(v);
                if next_stage != st.config.stage_mode {
                    st.config.stage_mode = next_stage;
                    stage_changed = true;
                }
            }
            if let Some(v) = obj.get("stageRotateSec").and_then(|v| v.as_f64()) {
                st.config.stage_rotate_sec = (v.round() as u32).clamp(10, 180);
            }
            if let Some(v) = obj.get("chatTriggerMode").and_then(|v| v.as_str()) {
                st.config.chat_trigger_mode = normalize_chat_trigger_mode(v);
            }
            if let Some(v) = obj.get("robloxSoundId").and_then(|v| v.as_str()) {
                st.config.roblox_sound_id = normalize_roblox_sound_id(v);
                if st.config.roblox_sound_id.is_empty() {
                    st.config.roblox_sound_playing = false;
                }
            }
            if let Some(v) = obj.get("robloxSoundVolume").and_then(|v| v.as_f64()) {
                st.config.roblox_sound_volume = (v.round() as u32).min(100);
            }
            if let Some(v) = obj.get("robloxSoundPlaying").and_then(|v| v.as_bool()) {
                st.config.roblox_sound_playing = v && !st.config.roblox_sound_id.is_empty();
            }
            let mut token_changed = false;
            if let Some(v) = obj.get("streamlabsSocketToken").and_then(|v| v.as_str()) {
                let next_token = v.trim().to_string();
                if next_token != st.config.streamlabs_socket_token {
                    st.config.streamlabs_socket_token = next_token;
                    token_changed = true;
                }
            }

            self.save_config_locked(&st.config);
            if style_changed {
                let ms = st.config.music_style.clone();
                let bpm = st.config.dance_bpm;
                Self::push_event_locked(
                    &mut st,
                    serde_json::json!({ "type": "style", "musicStyle": ms, "danceBpm": bpm }),
                );
            }
            if stage_changed && st.config.stage_mode != "auto" {
                let sm = st.config.stage_mode.clone();
                Self::push_event_locked(
                    &mut st,
                    serde_json::json!({ "type": "stage_change", "stageId": sm }),
                );
            }
            (token_changed, !st.config.streamlabs_socket_token.is_empty())
        };

        if token_changed {
            self.disconnect_streamlabs();
            if has_token {
                self.connect_streamlabs();
            }
        }
        self.emit_state();
        self.get_public_config()
    }

    pub fn sync_music_clock_now(&self) -> i64 {
        let ts = now_ms();
        if let Ok(mut st) = self.state.lock() {
            st.music_started_at = ts;
        }
        self.emit_state();
        ts
    }

    fn build_public_config(st: &BridgeState) -> serde_json::Value {
        let music_style = normalize_music_style(&st.config.music_style);
        let track_meta = if !st.config.web_music_track.is_empty() {
            track_audio_meta(&st.config.web_music_track)
        } else {
            None
        };
        let dance_bpm = track_meta
            .map(|m| m.bpm)
            .unwrap_or_else(|| st.config.dance_bpm.clamp(70, 165));
        serde_json::json!({
            "enabled": st.config.enabled,
            "tiktokFallback": st.config.tiktok_fallback,
            "tiktokTarget": st.config.tiktok_target,
            "musicStyle": music_style,
            "danceBpm": dance_bpm,
            "musicPhaseSec": track_meta.map(|m| m.phase_sec).unwrap_or(0.0),
            "musicDurationSec": track_meta.map(|m| m.duration_sec).unwrap_or(0.0),
            "audioMode": st.config.audio_mode,
            "webMusicTrack": st.config.web_music_track,
            "webMusicVolume": st.config.web_music_volume.min(100),
            "webMusicPaused": st.config.web_music_paused,
            "musicStartedAt": st.music_started_at,
            "robloxSoundId": st.config.roblox_sound_id,
            "robloxSoundVolume": st.config.roblox_sound_volume.min(100),
            "robloxSoundPlaying": st.config.roblox_sound_playing && !st.config.roblox_sound_id.is_empty(),
            "shieldEnabled": st.config.shield_enabled,
            "shieldIgnoreOneCoinGifts": st.config.shield_ignore_one_coin_gifts,
            "shieldCooldownSec": st.config.shield_cooldown_sec.clamp(5, 180),
            "minShieldCoins": st.config.min_shield_coins.clamp(2, 10000),
            "cameraPreset": st.config.camera_preset,
            "cameraSpeed": st.config.camera_speed,
            "cameraFocusEnabled": st.config.camera_focus_enabled,
            "cameraFocusSec": st.config.camera_focus_sec,
            "stageMode": st.config.stage_mode,
            "stageRotateSec": st.config.stage_rotate_sec,
            "chatTriggerMode": st.config.chat_trigger_mode,
            "hasStreamlabsToken": !st.config.streamlabs_socket_token.is_empty(),
            "streamlabsState": st.sl_state,
            "streamlabsError": st.sl_last_error,
        })
    }

    pub fn get_public_config(&self) -> serde_json::Value {
        let st = self.state.lock().expect("roblox state lock");
        Self::build_public_config(&st)
    }

    fn resolve_identity_locked(
        st: &BridgeState,
        tiktok_user: &str,
        explicit_hint: &str,
    ) -> RobloxIdentity {
        let clean = clean_handle(tiktok_user);
        let clean = if clean.is_empty() {
            "viewer".to_string()
        } else {
            clean
        };
        let key = clean.to_lowercase();
        if let Some(linked) = st.explicit_links.get(&key)
            && !linked.roblox_username.is_empty()
        {
            return RobloxIdentity {
                tiktok_user: clean,
                roblox_username: linked.roblox_username.clone(),
                is_linked: true,
            };
        }
        let hint = normalize_roblox_username(explicit_hint);
        if !hint.is_empty() {
            return RobloxIdentity {
                tiktok_user: clean,
                roblox_username: hint,
                is_linked: true,
            };
        }
        if st.config.tiktok_fallback {
            let fb = sanitize_fallback_roblox_name(&clean);
            if !fb.is_empty() {
                return RobloxIdentity {
                    tiktok_user: clean,
                    roblox_username: fb,
                    is_linked: false,
                };
            }
        }
        RobloxIdentity {
            tiktok_user: clean,
            roblox_username: String::new(),
            is_linked: false,
        }
    }

    pub fn resolve_roblox_identity(&self, tiktok_user: &str, explicit_hint: &str) -> RobloxIdentity {
        let st = self.state.lock().expect("roblox state lock");
        Self::resolve_identity_locked(&st, tiktok_user, explicit_hint)
    }

    fn remember_meta_locked(
        st: &mut BridgeState,
        tiktok_user: &str,
        nickname: &str,
        avatar_url: &str,
        following_count: Option<u64>,
        follower_count: Option<u64>,
    ) {
        let clean = clean_handle(tiktok_user);
        if clean.is_empty() {
            return;
        }
        let key = clean.to_lowercase();
        let prev = st.viewer_meta.get(&key).cloned();
        let next = ViewerMeta {
            nickname: if !nickname.trim().is_empty() {
                nickname.trim().to_string()
            } else {
                prev.as_ref()
                    .map(|p| p.nickname.clone())
                    .unwrap_or_else(|| clean.clone())
            },
            avatar_url: if !avatar_url.trim().is_empty() {
                avatar_url.trim().to_string()
            } else {
                prev.as_ref().map(|p| p.avatar_url.clone()).unwrap_or_default()
            },
            following_count: following_count
                .filter(|&c| c > 0)
                .or_else(|| prev.as_ref().map(|p| p.following_count))
                .unwrap_or(0),
            follower_count: follower_count
                .filter(|&c| c > 0)
                .or_else(|| prev.as_ref().map(|p| p.follower_count))
                .unwrap_or(0),
        };
        if !st.viewer_meta.contains_key(&key) {
            st.viewer_meta_order.push_back(key.clone());
        }
        st.viewer_meta.insert(key, next);
        while st.viewer_meta.len() > 4000 {
            if let Some(old) = st.viewer_meta_order.pop_front() {
                st.viewer_meta.remove(&old);
            } else {
                break;
            }
        }
    }

    fn pick_expulsion_effect_locked(st: &mut BridgeState, requested: &str) -> String {
        if !requested.is_empty()
            && let Some(pos) = EXPULSION_EFFECTS.iter().position(|&e| e == requested)
        {
            st.last_effect_idx = Some(pos);
            return requested.to_string();
        }
        let next_idx = st
            .last_effect_idx
            .map(|i| (i + 1) % EXPULSION_EFFECTS.len())
            .unwrap_or(0);
        st.last_effect_idx = Some(next_idx);
        EXPULSION_EFFECTS[next_idx].to_string()
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_activity_locked(
        st: &mut BridgeState,
        tiktok_user: &str,
        nickname: &str,
        avatar_url: &str,
        explicit_roblox: &str,
        action: &str,
        likes_delta: u64,
        coins_delta: u64,
        gifts_delta: u64,
        dethrones_delta: u64,
        chats_delta: u64,
        follows_delta: u64,
        joins_delta: u64,
    ) {
        let clean = clean_handle(tiktok_user);
        if clean.is_empty() {
            return;
        }
        let key = clean.to_lowercase();
        Self::remember_meta_locked(st, &clean, nickname, avatar_url, None, None);
        let meta = st.viewer_meta.get(&key).cloned();
        let resolved = Self::resolve_identity_locked(st, &clean, explicit_roblox);
        let now = now_ms();

        let rec = st
            .viewer_activity
            .entry(key)
            .or_insert_with(|| ViewerActivityEntry {
                tiktok_user: clean.clone(),
                nickname: meta
                    .as_ref()
                    .map(|m| m.nickname.clone())
                    .unwrap_or_else(|| clean.clone()),
                roblox_username: resolved.roblox_username.clone(),
                is_linked: resolved.is_linked,
                avatar_url: meta.as_ref().map(|m| m.avatar_url.clone()).unwrap_or_default(),
                likes: 0,
                gifts_count: 0,
                total_coins: 0,
                dethrones: 0,
                chats: 0,
                follows: 0,
                joins: 0,
                score: 0,
                first_seen_at: now,
                last_action_type: action.to_string(),
                last_at: now,
            });
        rec.tiktok_user = clean;
        if let Some(m) = &meta {
            if !m.nickname.is_empty() {
                rec.nickname = m.nickname.clone();
            }
            if !m.avatar_url.is_empty() {
                rec.avatar_url = m.avatar_url.clone();
            }
        }
        rec.roblox_username = resolved.roblox_username;
        rec.is_linked = resolved.is_linked;
        rec.likes += likes_delta;
        rec.gifts_count += gifts_delta;
        rec.total_coins += coins_delta;
        rec.dethrones += dethrones_delta;
        rec.chats += chats_delta;
        rec.follows += follows_delta;
        rec.joins += joins_delta;
        rec.score = (rec.total_coins * 50)
            + (rec.dethrones * 120)
            + rec.likes
            + (rec.follows * 25)
            + (rec.chats * 2)
            + rec.joins;
        rec.last_action_type = action.to_string();
        rec.last_at = now;

        if st.viewer_activity.len() > 2000 {
            let mut entries: Vec<(String, ViewerActivityEntry)> =
                st.viewer_activity.drain().collect();
            entries.sort_by(|a, b| b.1.score.cmp(&a.1.score).then(b.1.last_at.cmp(&a.1.last_at)));
            entries.truncate(1400);
            st.viewer_activity = entries.into_iter().collect();
        }
    }

    pub fn link_viewer_account(
        &self,
        tiktok_user: &str,
        roblox_username: &str,
        nickname: &str,
        avatar_url: &str,
    ) -> Option<serde_json::Value> {
        let clean = clean_handle(tiktok_user);
        let valid_rbx = normalize_roblox_username(roblox_username);
        if clean.is_empty() || valid_rbx.is_empty() {
            return None;
        }
        let ev = {
            let mut st = self.state.lock().expect("roblox state lock");
            let key = clean.to_lowercase();
            let prev_same = st
                .explicit_links
                .get(&key)
                .map(|l| l.roblox_username.eq_ignore_ascii_case(&valid_rbx))
                .unwrap_or(false);
            Self::remember_meta_locked(&mut st, &clean, nickname, avatar_url, None, None);
            let meta = st.viewer_meta.get(&key).cloned();

            if !st.explicit_links.contains_key(&key) {
                st.links_order.push_back(key.clone());
            }
            st.explicit_links.insert(
                key.clone(),
                RobloxLinkEntry {
                    tiktok_user: clean.clone(),
                    roblox_username: valid_rbx.clone(),
                    updated_at: now_ms(),
                    extra: HashMap::new(),
                },
            );
            while st.explicit_links.len() > 2000 {
                if let Some(old) = st.links_order.pop_front() {
                    st.explicit_links.remove(&old);
                } else {
                    break;
                }
            }
            self.save_links_locked(&st.explicit_links);

            // Sync everywhere
            if let Some(lb) = st.like_leaderboard.get_mut(&key) {
                lb.roblox_username = valid_rbx.clone();
                lb.is_linked = true;
                if let Some(m) = &meta {
                    if !m.nickname.is_empty() {
                        lb.nickname = m.nickname.clone();
                    }
                    if !m.avatar_url.is_empty() {
                        lb.avatar_url = m.avatar_url.clone();
                    }
                }
            }
            if let Some(donor) = st.current_main_donor.as_mut()
                && donor.tiktok_user.eq_ignore_ascii_case(&clean)
            {
                donor.roblox_username = valid_rbx.clone();
                donor.is_linked = true;
            }
            Self::touch_activity_locked(
                &mut st, &clean, nickname, avatar_url, &valid_rbx, "link", 0, 0, 0, 0, 0, 0, 0,
            );
            let av = meta.as_ref().map(|m| m.avatar_url.clone()).unwrap_or_default();
            Self::push_event_locked(
                &mut st,
                serde_json::json!({
                    "type": "link",
                    "tiktokUser": clean,
                    "nickname": meta.as_ref().map(|m| m.nickname.as_str()).unwrap_or(&clean),
                    "robloxUsername": valid_rbx,
                    "isLinked": true,
                    "unchanged": prev_same,
                    "avatarUrl": av,
                    "hasAvatar": !av.is_empty(),
                }),
            )
        };
        self.emit_state();
        Some(ev)
    }

    pub fn record_gift_donation(&self, input: GiftDonationInput) -> Option<serde_json::Value> {
        let ev = {
            let mut st = self.state.lock().expect("roblox state lock");
            if !st.config.enabled {
                return None;
            }
            let clean = clean_handle(&input.tiktok_user);
            let clean = if clean.is_empty() {
                "donor".to_string()
            } else {
                clean
            };
            let key = clean.to_lowercase();
            Self::remember_meta_locked(
                &mut st,
                &clean,
                &input.nickname,
                &input.avatar_url,
                None,
                None,
            );
            let meta = st.viewer_meta.get(&key).cloned();
            let resolved =
                Self::resolve_identity_locked(&st, &clean, &input.explicit_roblox_user);
            let coins = input.coins.max(1);
            let repeat_count = input.repeat_count.max(1);
            let total_coins = coins.saturating_mul(repeat_count).max(1);
            let now = now_ms();

            let prev_key = st
                .current_main_donor
                .as_ref()
                .map(|d| d.tiktok_user.to_lowercase())
                .unwrap_or_default();
            let is_same_king = !prev_key.is_empty() && prev_key == key;

            let (gift_action, auto_effect, priority_tier, priority_sec) =
                classify_gift_action(&input.gift_name, total_coins);
            let effect = if !input.effect_type.is_empty() {
                Self::pick_expulsion_effect_locked(&mut st, &input.effect_type)
            } else {
                auto_effect.to_string()
            };

            let vip_active = st.current_main_donor.is_some() && now < st.priority_until;
            // Si hay un VIP con cooldown activo, donaciones de 1 moneda o tier 1 esperan en priority_queue
            if !is_same_king && vip_active && priority_tier <= 1 {
                Self::touch_activity_locked(
                    &mut st,
                    &clean,
                    &input.nickname,
                    &input.avatar_url,
                    &input.explicit_roblox_user,
                    "priority_queued",
                    0,
                    total_coins,
                    1,
                    0,
                    0,
                    0,
                    0,
                );
                let av = meta.as_ref().map(|m| m.avatar_url.clone()).unwrap_or_default();
                let entry = PriorityQueueItem {
                    source: if input.source.is_empty() {
                        "tiktok".to_string()
                    } else {
                        input.source
                    },
                    tiktok_user: clean.clone(),
                    nickname: meta
                        .as_ref()
                        .map(|m| m.nickname.clone())
                        .unwrap_or(clean),
                    roblox_username: resolved.roblox_username,
                    is_linked: resolved.is_linked,
                    has_avatar: !av.is_empty(),
                    avatar_url: av,
                    following_count: meta.as_ref().map(|m| m.following_count).unwrap_or(0),
                    follower_count: meta.as_ref().map(|m| m.follower_count).unwrap_or(0),
                    gift_name: if input.gift_name.trim().is_empty() {
                        "Priority Plus".to_string()
                    } else {
                        input.gift_name.trim().to_string()
                    },
                    coins,
                    repeat_count,
                    total_coins,
                    amount_text: if input.amount_text.is_empty() {
                        format!("{total_coins} coins")
                    } else {
                        input.amount_text
                    },
                    effect_type: effect,
                    gift_action: gift_action.to_string(),
                    priority_tier,
                    priority_sec,
                    queued_at: now,
                };
                st.priority_queue.push(entry.clone());
                st.priority_queue.sort_by(|a, b| {
                    b.priority_tier
                        .cmp(&a.priority_tier)
                        .then(b.total_coins.cmp(&a.total_coins))
                        .then(a.queued_at.cmp(&b.queued_at))
                });
                st.priority_queue.truncate(30);
                let pos = st
                    .priority_queue
                    .iter()
                    .position(|q| q.queued_at == now && q.tiktok_user == entry.tiktok_user)
                    .map(|i| i + 1)
                    .unwrap_or(1);
                let mut payload = serde_json::to_value(&entry).unwrap_or_default();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("type".to_string(), serde_json::json!("priority_queued"));
                    obj.insert("position".to_string(), serde_json::json!(pos));
                    obj.insert(
                        "priorityQueueCount".to_string(),
                        serde_json::json!(st.priority_queue.len()),
                    );
                }
                Self::push_event_locked(&mut st, payload)
            } else {
                let is_dethrone = !prev_key.is_empty() && !is_same_king;
                Self::touch_activity_locked(
                    &mut st,
                    &clean,
                    &input.nickname,
                    &input.avatar_url,
                    &input.explicit_roblox_user,
                    if is_dethrone { "dethrone" } else { "gift" },
                    0,
                    total_coins,
                    1,
                    if is_dethrone { 1 } else { 0 },
                    0,
                    0,
                    0,
                );

                let (streak_coins, streak_gifts, prev_donated_at) = if is_same_king {
                    let prev = st.current_main_donor.as_ref().unwrap();
                    (
                        prev.streak_coins.max(prev.total_coins) + total_coins,
                        prev.streak_gifts.max(1) + 1,
                        prev.donated_at,
                    )
                } else {
                    (total_coins, 1, now)
                };
                let king_level =
                    (1 + ((1.0 + (streak_coins as f64) / 15.0).log2().floor() as u32)).min(10);
                let min_shield = st.config.min_shield_coins.max(1) as u64;
                let eligible = st.config.shield_enabled
                    && total_coins >= min_shield
                    && (!st.config.shield_ignore_one_coin_gifts || total_coins > 1);
                let cfg_shield = st.config.shield_cooldown_sec;
                let eff_shield_sec: u64 = if (5..=180).contains(&cfg_shield) && cfg_shield != 30 {
                    cfg_shield as u64
                } else {
                    priority_sec
                };
                let shield_until = if eligible {
                    now + (eff_shield_sec as i64) * 1000
                } else {
                    0
                };
                st.priority_until = shield_until;
                // Actualizar reloj de turno para que la cola del chat respete el turno del donador de 1 moneda
                st.last_chat_switch_at = now;
                if gift_action == "statue" {
                    st.statue_owner = Some(StatueOwner {
                        tiktok_user: clean.clone(),
                        roblox_username: if resolved.roblox_username.is_empty() {
                            clean.clone()
                        } else {
                            resolved.roblox_username.clone()
                        },
                        total_coins,
                    });
                }

                let av = meta.as_ref().map(|m| m.avatar_url.clone()).unwrap_or_default();
                let donor = RobloxDonorState {
                    source: if input.source.is_empty() {
                        "tiktok".to_string()
                    } else {
                        input.source
                    },
                    tiktok_user: clean.clone(),
                    nickname: meta
                        .as_ref()
                        .map(|m| m.nickname.clone())
                        .unwrap_or(clean),
                    roblox_username: resolved.roblox_username,
                    is_linked: resolved.is_linked,
                    has_avatar: !av.is_empty(),
                    avatar_url: av,
                    following_count: meta.as_ref().map(|m| m.following_count).unwrap_or(0),
                    follower_count: meta.as_ref().map(|m| m.follower_count).unwrap_or(0),
                    gift_name: if input.gift_name.trim().is_empty() {
                        "Gift".to_string()
                    } else {
                        input.gift_name.trim().to_string()
                    },
                    coins,
                    repeat_count,
                    total_coins,
                    streak_coins,
                    streak_gifts,
                    king_level,
                    shield_until,
                    shield_remaining_sec: if eligible { eff_shield_sec } else { 0 },
                    amount_text: if input.amount_text.is_empty() {
                        format!("{total_coins} coins")
                    } else {
                        input.amount_text
                    },
                    effect_type: effect,
                    gift_action: gift_action.to_string(),
                    priority_tier,
                    priority_until: shield_until,
                    priority_remaining_sec: if eligible { eff_shield_sec } else { 0 },
                    donated_at: prev_donated_at,
                    last_gift_at: now,
                };
                if !is_same_king {
                    st.skin_rating = SkinRatingState::default();
                }
                let mut payload = serde_json::to_value(&donor).unwrap_or_default();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("type".to_string(), serde_json::json!("gift"));
                }
                st.current_main_donor = Some(donor);
                Self::push_event_locked(&mut st, payload)
            }
        };
        self.emit_state();
        Some(ev)
    }

    pub fn record_likes(
        &self,
        tiktok_user: &str,
        nickname: &str,
        avatar_url: &str,
        count: u64,
    ) -> Option<serde_json::Value> {
        let ev = {
            let mut st = self.state.lock().expect("roblox state lock");
            if !st.config.enabled {
                return None;
            }
            let clean = clean_handle(tiktok_user);
            if clean.is_empty() {
                return None;
            }
            let key = clean.to_lowercase();
            let delta = count.max(1);
            Self::remember_meta_locked(&mut st, &clean, nickname, avatar_url, None, None);
            let meta = st.viewer_meta.get(&key).cloned();
            let resolved = Self::resolve_identity_locked(&st, &clean, "");
            Self::touch_activity_locked(
                &mut st, &clean, nickname, avatar_url, "", "like", delta, 0, 0, 0, 0, 0, 0,
            );

            let mut crossed_milestone = 0u64;
            let total_likes = if let Some(existing) = st.like_leaderboard.get_mut(&key) {
                let prev_m = existing.likes / LIKE_MILESTONE_STEP;
                existing.likes += delta;
                existing.last_at = now_ms();
                existing.roblox_username = resolved.roblox_username.clone();
                existing.is_linked = resolved.is_linked;
                if let Some(m) = &meta {
                    if !m.nickname.is_empty() {
                        existing.nickname = m.nickname.clone();
                    }
                    if !m.avatar_url.is_empty() {
                        existing.avatar_url = m.avatar_url.clone();
                    }
                }
                let next_m = existing.likes / LIKE_MILESTONE_STEP;
                let tot = existing.likes;
                if next_m > prev_m {
                    st.like_promo_seq += 1;
                    let pseq = st.like_promo_seq;
                    if let Some(ex) = st.like_leaderboard.get_mut(&key) {
                        ex.promoted_seq = pseq;
                    }
                    crossed_milestone = next_m * LIKE_MILESTONE_STEP;
                }
                tot
            } else {
                let next_m = delta / LIKE_MILESTONE_STEP;
                let pseq = if next_m > 0 {
                    st.like_promo_seq += 1;
                    crossed_milestone = next_m * LIKE_MILESTONE_STEP;
                    st.like_promo_seq
                } else {
                    0
                };
                st.like_leaderboard.insert(
                    key.clone(),
                    LikeLeaderboardEntry {
                        tiktok_user: clean.clone(),
                        nickname: meta
                            .as_ref()
                            .map(|m| m.nickname.clone())
                            .unwrap_or_else(|| clean.clone()),
                        roblox_username: resolved.roblox_username.clone(),
                        is_linked: resolved.is_linked,
                        avatar_url: meta
                            .as_ref()
                            .map(|m| m.avatar_url.clone())
                            .unwrap_or_default(),
                        likes: delta,
                        promoted_seq: pseq,
                        last_at: now_ms(),
                    },
                );
                if st.like_leaderboard.len() > 1500 {
                    let mut entries: Vec<(String, LikeLeaderboardEntry)> =
                        st.like_leaderboard.drain().collect();
                    entries.sort_by_key(|a| std::cmp::Reverse(a.1.likes));
                    entries.truncate(1000);
                    st.like_leaderboard = entries.into_iter().collect();
                }
                delta
            };

            let av = meta.as_ref().map(|m| m.avatar_url.as_str()).unwrap_or("");
            let nick = meta
                .as_ref()
                .map(|m| m.nickname.as_str())
                .unwrap_or(&clean);
            let ev = Self::push_event_locked(
                &mut st,
                serde_json::json!({
                    "type": "like",
                    "tiktokUser": clean,
                    "nickname": nick,
                    "robloxUsername": resolved.roblox_username,
                    "isLinked": resolved.is_linked,
                    "hasAvatar": !av.is_empty(),
                    "count": delta,
                    "totalLikes": total_likes,
                }),
            );
            if crossed_milestone > 0 {
                Self::push_event_locked(
                    &mut st,
                    serde_json::json!({
                        "type": "like_milestone",
                        "tiktokUser": clean,
                        "nickname": nick,
                        "robloxUsername": resolved.roblox_username,
                        "isLinked": resolved.is_linked,
                        "hasAvatar": !av.is_empty(),
                        "milestone": crossed_milestone,
                        "totalLikes": total_likes,
                    }),
                );
            }
            ev
        };
        self.emit_state();
        Some(ev)
    }

    pub async fn verify_roblox_username(&self, raw_username: &str) -> RobloxVerifyResult {
        let candidate = normalize_roblox_username(raw_username);
        if candidate.is_empty() {
            return RobloxVerifyResult {
                valid: false,
                username: String::new(),
                user_id: 0,
                transient_error: false,
            };
        }
        let key = candidate.to_lowercase();
        let now = now_ms();
        if let Ok(st) = self.state.lock()
            && let Some(cached) = st.verify_cache.get(&key)
            && now - cached.at < 30 * 60 * 1000
        {
            return RobloxVerifyResult {
                valid: cached.valid,
                username: cached.username.clone(),
                user_id: cached.user_id,
                transient_error: false,
            };
        }

        let resp = self
            .http
            .post("https://users.roblox.com/v1/usernames/users")
            .timeout(Duration::from_millis(3500))
            .json(&serde_json::json!({
                "usernames": [candidate],
                "excludeBannedUsers": true
            }))
            .send()
            .await;

        let Ok(resp) = resp else {
            return RobloxVerifyResult {
                valid: false,
                username: String::new(),
                user_id: 0,
                transient_error: true,
            };
        };
        if !resp.status().is_success() {
            return RobloxVerifyResult {
                valid: false,
                username: String::new(),
                user_id: 0,
                transient_error: true,
            };
        }
        let Ok(json) = resp.json::<serde_json::Value>().await else {
            return RobloxVerifyResult {
                valid: false,
                username: String::new(),
                user_id: 0,
                transient_error: true,
            };
        };
        let hit = json
            .get("data")
            .and_then(|v| v.as_array())
            .and_then(|arr| {
                arr.iter().find(|u| {
                    u.get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| n.eq_ignore_ascii_case(&candidate))
                        .unwrap_or(false)
                        && u.get("id").and_then(|i| i.as_u64()).unwrap_or(0) > 0
                })
            });

        let entry = if let Some(h) = hit {
            CachedVerify {
                valid: true,
                user_id: h.get("id").and_then(|v| v.as_u64()).unwrap_or(0),
                username: h
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                at: now_ms(),
            }
        } else {
            CachedVerify {
                valid: false,
                user_id: 0,
                username: String::new(),
                at: now_ms(),
            }
        };

        if let Ok(mut st) = self.state.lock() {
            if !st.verify_cache.contains_key(&key) {
                st.verify_order.push_back(key.clone());
            }
            st.verify_cache.insert(key, entry.clone());
            while st.verify_cache.len() > 600 {
                if let Some(old) = st.verify_order.pop_front() {
                    st.verify_cache.remove(&old);
                } else {
                    break;
                }
            }
        }
        RobloxVerifyResult {
            valid: entry.valid,
            username: entry.username,
            user_id: entry.user_id,
            transient_error: false,
        }
    }

    pub fn handle_tiktok_event(self: &Arc<Self>, ev: &TikTokLiveEvent) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        let enabled = self
            .state
            .lock()
            .map(|st| st.config.enabled)
            .unwrap_or(false);
        if !enabled {
            return;
        }
        let etype = ev.event_type.to_lowercase();
        if etype == "viewers" {
            if let Ok(mut st) = self.state.lock() {
                st.total_viewers = ev.count;
            }
            return;
        }

        let user = clean_handle(if !ev.user.is_empty() {
            &ev.user
        } else {
            &ev.nickname
        });
        if user.is_empty() {
            return;
        }
        let nickname = if ev.nickname.trim().is_empty() {
            user.clone()
        } else {
            ev.nickname.trim().to_string()
        };
        let avatar_url = ev.avatar_url.trim().to_string();

        if let Ok(mut st) = self.state.lock() {
            Self::remember_meta_locked(
                &mut st,
                &user,
                &nickname,
                &avatar_url,
                if ev.following_count > 0 {
                    Some(ev.following_count)
                } else {
                    None
                },
                if ev.follower_count > 0 {
                    Some(ev.follower_count)
                } else {
                    None
                },
            );
        }

        match etype.as_str() {
            "member" | "join" => {
                if let Ok(mut st) = self.state.lock() {
                    Self::touch_activity_locked(
                        &mut st, &user, &nickname, &avatar_url, "", "join", 0, 0, 0, 0, 0, 0, 1,
                    );
                }
                self.emit_state();
            }
            "follow" => {
                if let Ok(mut st) = self.state.lock() {
                    Self::touch_activity_locked(
                        &mut st, &user, &nickname, &avatar_url, "", "follow", 0, 0, 0, 0, 0, 1, 0,
                    );
                }
                self.emit_state();
            }
            "chat" => {
                let text = ev.text.trim();
                if let Some(vote) = parse_skin_vote(text) {
                    if let Ok(mut st) = self.state.lock() {
                        let k = user.to_lowercase();
                        if st.skin_rating.voters.insert(k) {
                            st.skin_rating.sum += vote;
                            st.skin_rating.count += 1;
                        }
                        Self::touch_activity_locked(
                            &mut st, &user, &nickname, &avatar_url, "", "chat", 0, 0, 0, 0, 1, 0, 0,
                        );
                    }
                    self.emit_state();
                    return;
                }
                let trigger_mode = self
                    .state
                    .lock()
                    .map(|st| st.config.chat_trigger_mode.clone())
                    .unwrap_or_else(|_| "smart".to_string());
                let linked_name = parse_roblox_link_command(text, &trigger_mode);
                if let Ok(mut st) = self.state.lock() {
                    Self::touch_activity_locked(
                        &mut st, &user, &nickname, &avatar_url, "", "chat", 0, 0, 0, 0, 1, 0, 0,
                    );
                }
                if !linked_name.is_empty() {
                    static EXPLICIT_RE: OnceLock<Regex> = OnceLock::new();
                    let is_explicit = EXPLICIT_RE
                        .get_or_init(|| {
                            Regex::new(r"(?i)^(?:!|/|@|(?:mi\s+)?(?:usuario|user|nombre|roblox|id\s*roblox)|soy)")
                                .expect("valid regex")
                        })
                        .is_match(text);
                    if let Ok(handle) = tokio::runtime::Handle::try_current() {
                        let bridge = Arc::clone(self);
                        handle.spawn(async move {
                            let check = bridge.verify_roblox_username(&linked_name).await;
                            if bridge.destroyed.load(Ordering::Relaxed) {
                                return;
                            }
                            if !check.valid {
                                if check.transient_error && is_explicit {
                                    bridge.link_viewer_account(
                                        &user,
                                        &linked_name,
                                        &nickname,
                                        &avatar_url,
                                    );
                                    bridge.switch_main_from_chat(
                                        &user,
                                        &nickname,
                                        &avatar_url,
                                        &linked_name,
                                    );
                                }
                                return;
                            }
                            let real_name = if check.username.is_empty() {
                                linked_name
                            } else {
                                check.username
                            };
                            bridge.link_viewer_account(&user, &real_name, &nickname, &avatar_url);
                            bridge.switch_main_from_chat(&user, &nickname, &avatar_url, &real_name);
                        });
                    }
                } else {
                    self.emit_state();
                }
            }
            "like" => {
                self.record_likes(&user, &nickname, &avatar_url, ev.count.max(1));
            }
            "gift" => {
                self.record_gift_donation(GiftDonationInput {
                    source: if ev.source.is_empty() {
                        "tiktok".to_string()
                    } else {
                        ev.source.clone()
                    },
                    tiktok_user: user,
                    nickname,
                    avatar_url,
                    gift_name: if ev.gift_name.is_empty() {
                        "Gift".to_string()
                    } else {
                        ev.gift_name.clone()
                    },
                    coins: ev.coins.max(1),
                    repeat_count: ev.repeat_count.max(1),
                    ..Default::default()
                });
            }
            _ => {}
        }
    }

    pub fn switch_main_from_chat(
        &self,
        tiktok_user: &str,
        nickname: &str,
        avatar_url: &str,
        roblox_username: &str,
    ) -> Option<serde_json::Value> {
        let clean = clean_handle(tiktok_user);
        let clean = if clean.is_empty() {
            "viewer".to_string()
        } else {
            clean
        };
        let rbx = normalize_roblox_username(roblox_username);
        if rbx.is_empty() {
            return None;
        }
        let mut emit_needed = false;
        let result = {
            let mut st = self.state.lock().expect("roblox state lock");
            if !st.config.enabled {
                return None;
            }
            let now = now_ms();
            let entry = ChatQueueItem {
                tiktok_user: clean,
                nickname: nickname.to_string(),
                avatar_url: avatar_url.to_string(),
                roblox_username: rbx.clone(),
            };
            let chat_hold_ms = (st.config.chat_skin_duration_sec.clamp(4, 30) as i64) * 1000;
            if now < st.priority_until
                || (now - st.last_chat_switch_at < chat_hold_ms && st.current_main_donor.is_some())
            {
                let exists = st
                    .chat_queue
                    .iter()
                    .any(|q| q.roblox_username.eq_ignore_ascii_case(&rbx));
                if !exists && st.chat_queue.len() < 100 {
                    st.chat_queue.push_back(entry);
                    emit_needed = true;
                }
                None
            } else {
                emit_needed = true;
                Some(Self::activate_chat_switch_locked(&mut st, entry))
            }
        };
        if emit_needed {
            self.emit_state();
        }
        result
    }

    fn activate_chat_switch_locked(
        st: &mut BridgeState,
        item: ChatQueueItem,
    ) -> serde_json::Value {
        let now = now_ms();
        st.last_chat_switch_at = now;
        st.skin_rating = SkinRatingState::default();
        let meta = st.viewer_meta.get(&item.tiktok_user.to_lowercase()).cloned();
        let av = meta
            .as_ref()
            .map(|m| m.avatar_url.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or(item.avatar_url);
        let donor = RobloxDonorState {
            source: "chat".to_string(),
            tiktok_user: item.tiktok_user.clone(),
            nickname: meta
                .as_ref()
                .map(|m| m.nickname.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or(if item.nickname.is_empty() {
                    item.tiktok_user
                } else {
                    item.nickname
                }),
            roblox_username: item.roblox_username,
            is_linked: true,
            has_avatar: !av.is_empty(),
            avatar_url: av,
            following_count: meta.as_ref().map(|m| m.following_count).unwrap_or(0),
            follower_count: meta.as_ref().map(|m| m.follower_count).unwrap_or(0),
            gift_name: "Chat Queue".to_string(),
            coins: 0,
            repeat_count: 1,
            total_coins: 0,
            streak_coins: 0,
            streak_gifts: 0,
            king_level: 1,
            shield_until: 0,
            shield_remaining_sec: 0,
            amount_text: "Chat".to_string(),
            effect_type: String::new(),
            gift_action: "chat_queue".to_string(),
            priority_tier: 0,
            priority_until: 0,
            priority_remaining_sec: 0,
            donated_at: now,
            last_gift_at: now,
        };
        let mut payload = serde_json::to_value(&donor).unwrap_or_default();
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("type".to_string(), serde_json::json!("chat_switch"));
        }
        st.current_main_donor = Some(donor);
        Self::push_event_locked(st, payload)
    }

    pub fn tick_chat_queue(&self) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        let changed = {
            let mut st = self.state.lock().expect("roblox state lock");
            if !st.config.enabled {
                return;
            }
            let now = now_ms();
            if now < st.priority_until {
                return;
            }
            if !st.priority_queue.is_empty() {
                let next_vip = st.priority_queue.remove(0);
                let min_shield = st.config.min_shield_coins.max(1) as u64;
                let eligible = st.config.shield_enabled
                    && next_vip.total_coins >= min_shield
                    && (!st.config.shield_ignore_one_coin_gifts || next_vip.total_coins > 1);
                let p_sec = if eligible { next_vip.priority_sec.max(5) } else { 0 };
                st.priority_until = if p_sec > 0 {
                    now + (p_sec as i64) * 1000
                } else {
                    0
                };
                st.last_chat_switch_at = now;
                st.skin_rating = SkinRatingState::default();
                let donor = RobloxDonorState {
                    source: next_vip.source,
                    tiktok_user: next_vip.tiktok_user,
                    nickname: next_vip.nickname,
                    roblox_username: next_vip.roblox_username,
                    is_linked: next_vip.is_linked,
                    avatar_url: next_vip.avatar_url,
                    has_avatar: next_vip.has_avatar,
                    following_count: next_vip.following_count,
                    follower_count: next_vip.follower_count,
                    gift_name: next_vip.gift_name,
                    coins: next_vip.coins,
                    repeat_count: next_vip.repeat_count,
                    total_coins: next_vip.total_coins,
                    streak_coins: next_vip.total_coins,
                    streak_gifts: 1,
                    king_level: 1,
                    shield_until: st.priority_until,
                    shield_remaining_sec: p_sec,
                    amount_text: next_vip.amount_text,
                    effect_type: next_vip.effect_type,
                    gift_action: next_vip.gift_action,
                    priority_tier: next_vip.priority_tier,
                    priority_until: st.priority_until,
                    priority_remaining_sec: p_sec,
                    donated_at: now,
                    last_gift_at: now,
                };
                let mut payload = serde_json::to_value(&donor).unwrap_or_default();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("type".to_string(), serde_json::json!("gift"));
                }
                st.current_main_donor = Some(donor);
                Self::push_event_locked(&mut st, payload);
                true
            } else if !st.chat_queue.is_empty()
                && now - st.last_chat_switch_at >= (st.config.chat_skin_duration_sec.clamp(4, 30) as i64) * 1000
            {
                if let Some(next_item) = st.chat_queue.pop_front() {
                    Self::activate_chat_switch_locked(&mut st, next_item);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if changed {
            self.emit_state();
        }
    }

    pub async fn get_avatar_rgba_base64(&self, tiktok_user: &str) -> Option<AvatarRgbaResponse> {
        let clean = clean_handle(tiktok_user);
        if clean.is_empty() {
            return None;
        }
        let key = clean.to_lowercase();
        let avatar_url = {
            let st = self.state.lock().ok()?;
            let url = st.viewer_meta.get(&key)?.avatar_url.clone();
            if url.is_empty() {
                return None;
            }
            if let Some(cached) = st.avatar_cache.get(&key)
                && cached.avatar_url == url
                && now_ms() - cached.fetched_at < 30 * 60 * 1000
            {
                return Some(AvatarRgbaResponse {
                    width: 64,
                    height: 64,
                    b64: cached.b64.clone(),
                });
            }
            url
        };

        let safe_url = assert_safe_media_source_url(&avatar_url).ok()?;
        let resp = self
            .http
            .get(safe_url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
            return None;
        }
        let rgba = tokio::task::spawn_blocking(move || convert_image_to_rgba64(&bytes))
            .await
            .ok()?
            .ok()?;
        let b64 = BASE64.encode(&rgba);
        if let Ok(mut st) = self.state.lock() {
            if !st.avatar_cache.contains_key(&key) {
                st.avatar_order.push_back(key.clone());
            }
            st.avatar_cache.insert(
                key,
                CachedAvatar {
                    b64: b64.clone(),
                    avatar_url,
                    fetched_at: now_ms(),
                },
            );
            while st.avatar_cache.len() > 200 {
                if let Some(old) = st.avatar_order.pop_front() {
                    st.avatar_cache.remove(&old);
                } else {
                    break;
                }
            }
        }
        Some(AvatarRgbaResponse {
            width: 64,
            height: 64,
            b64,
        })
    }

    pub fn clear_current_shield(&self) -> serde_json::Value {
        let changed = {
            let mut st = self.state.lock().expect("roblox state lock");
            st.priority_until = 0;
            if let Some(d) = st.current_main_donor.as_mut() {
                d.shield_until = 0;
                d.shield_remaining_sec = 0;
                d.priority_until = 0;
                d.priority_remaining_sec = 0;
                true
            } else {
                false
            }
        };
        if changed {
            self.emit_state();
        }
        self.get_state_snapshot()
    }

    pub fn trigger_stage_change(&self, stage_id: &str) -> serde_json::Value {
        let ev = {
            let mut st = self.state.lock().expect("roblox state lock");
            let clean = stage_id.trim().to_ascii_lowercase();
            let target = if matches!(
                clean.as_str(),
                "auto" | "cyber_street" | "subway" | "sunny_beach" | "concert_runway" | "park_lake"
            ) {
                clean
            } else {
                "next".to_string()
            };
            if target != "next" {
                st.config.stage_mode = target.clone();
                self.save_config_locked(&st.config);
            }
            Self::push_event_locked(
                &mut st,
                serde_json::json!({ "type": "stage_change", "stageId": target }),
            )
        };
        self.emit_state();
        ev
    }

    pub fn trigger_camera_focus(&self, slot: &str, duration_sec: Option<u32>) -> serde_json::Value {
        let ev = {
            let mut st = self.state.lock().expect("roblox state lock");
            let clean_slot = match slot {
                "MainDonor" | "GoldenStatue" | "StageWide" | "LikeRank1" | "LikeRank2" => slot,
                _ => "MainDonor",
            };
            let dur = duration_sec
                .unwrap_or(st.config.camera_focus_sec)
                .clamp(2, 10);
            Self::push_event_locked(
                &mut st,
                serde_json::json!({
                    "type": "camera_focus",
                    "slot": clean_slot,
                    "durationSec": dur,
                }),
            )
        };
        self.emit_state();
        ev
    }

    pub fn reset_leaderboard(&self) {
        {
            let mut st = self.state.lock().expect("roblox state lock");
            st.like_leaderboard.clear();
            st.viewer_activity.clear();
            st.like_promo_seq = 0;
            st.current_main_donor = None;
            st.skin_rating = SkinRatingState::default();
            st.last_chat_switch_at = 0;
            st.chat_queue.clear();
            st.priority_queue.clear();
            st.priority_until = 0;
            st.statue_owner = None;
            Self::push_event_locked(&mut st, serde_json::json!({ "type": "reset" }));
        }
        self.emit_state();
    }

    fn live_main_donor(st: &BridgeState) -> Option<RobloxDonorState> {
        let mut d = st.current_main_donor.clone()?;
        let now = now_ms();
        let rem = if d.shield_until > now {
            ((d.shield_until - now) as f64 / 1000.0).ceil() as u64
        } else {
            0
        };
        d.shield_remaining_sec = rem;
        d.priority_remaining_sec = rem;
        Some(d)
    }

    fn skin_rating_summary(st: &BridgeState) -> SkinRatingSummary {
        let c = st.skin_rating.count;
        SkinRatingSummary {
            count: c,
            avg: if c > 0 {
                Some(((st.skin_rating.sum / c as f64) * 10.0).round() / 10.0)
            } else {
                None
            },
        }
    }

    fn top_likes(st: &BridgeState, limit: usize) -> Vec<serde_json::Value> {
        let mut items: Vec<&LikeLeaderboardEntry> = st.like_leaderboard.values().collect();
        items.sort_by(|a, b| {
            let aq = if a.likes >= LIKE_MILESTONE_STEP { 1 } else { 0 };
            let bq = if b.likes >= LIKE_MILESTONE_STEP { 1 } else { 0 };
            bq.cmp(&aq)
                .then_with(|| {
                    if aq == 1 {
                        b.promoted_seq.cmp(&a.promoted_seq)
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then(b.likes.cmp(&a.likes))
                .then(b.last_at.cmp(&a.last_at))
        });
        items
            .into_iter()
            .take(limit)
            .enumerate()
            .map(|(idx, item)| {
                serde_json::json!({
                    "rank": idx + 1,
                    "tiktokUser": item.tiktok_user,
                    "nickname": item.nickname,
                    "robloxUsername": item.roblox_username,
                    "isLinked": item.is_linked,
                    "avatarUrl": item.avatar_url,
                    "hasAvatar": !item.avatar_url.is_empty(),
                    "likes": item.likes,
                })
            })
            .collect()
    }

    pub fn get_poll_payload(&self, since_seq: u64) -> serde_json::Value {
        let st = self.state.lock().expect("roblox state lock");
        let pub_cfg = Self::build_public_config(&st);
        let now = now_ms();
        let prio_rem = if st.priority_until > now {
            ((st.priority_until - now) as f64 / 1000.0).ceil() as u64
        } else {
            0
        };
        let events: Vec<serde_json::Value> = st
            .events
            .iter()
            .filter(|e| e.get("seq").and_then(|v| v.as_u64()).unwrap_or(0) > since_seq)
            .cloned()
            .collect();

        serde_json::json!({
            "ok": true,
            "seq": st.seq,
            "serverTime": now,
            "totalViewers": st.total_viewers,
            "musicStyle": pub_cfg["musicStyle"],
            "danceBpm": pub_cfg["danceBpm"],
            "musicPhaseSec": pub_cfg["musicPhaseSec"],
            "musicDurationSec": pub_cfg["musicDurationSec"],
            "audioMode": pub_cfg["audioMode"],
            "webMusicTrack": pub_cfg["webMusicTrack"],
            "webMusicVolume": pub_cfg["webMusicVolume"],
            "webMusicPaused": pub_cfg["webMusicPaused"],
            "musicStartedAt": pub_cfg["musicStartedAt"],
            "robloxSoundId": pub_cfg["robloxSoundId"],
            "robloxSoundVolume": pub_cfg["robloxSoundVolume"],
            "robloxSoundPlaying": pub_cfg["robloxSoundPlaying"],
            "shieldEnabled": pub_cfg["shieldEnabled"],
            "shieldIgnoreOneCoinGifts": pub_cfg["shieldIgnoreOneCoinGifts"],
            "shieldCooldownSec": pub_cfg["shieldCooldownSec"],
            "minShieldCoins": pub_cfg["minShieldCoins"],
            "cameraPreset": pub_cfg["cameraPreset"],
            "cameraSpeed": pub_cfg["cameraSpeed"],
            "cameraFocusEnabled": pub_cfg["cameraFocusEnabled"],
            "cameraFocusSec": pub_cfg["cameraFocusSec"],
            "stageMode": pub_cfg["stageMode"],
            "stageRotateSec": pub_cfg["stageRotateSec"],
            "chatTriggerMode": pub_cfg["chatTriggerMode"],
            "silentTrackerCount": st.viewer_activity.len(),
            "mainDonor": Self::live_main_donor(&st),
            "skinRating": Self::skin_rating_summary(&st),
            "statueOwner": st.statue_owner,
            "chatQueueCount": st.chat_queue.len(),
            "priorityQueueCount": st.priority_queue.len(),
            "priorityRemainingSec": prio_rem,
            "topLikes": [],
            "events": events,
        })
    }

    pub async fn wait_for_poll_change(&self, since_seq: u64, wait_ms: u64) -> serde_json::Value {
        let clamped_ms = wait_ms.min(5000);
        let current_seq = self.state.lock().map(|st| st.seq).unwrap_or(0);
        if current_seq > since_seq || clamped_ms == 0 || self.destroyed.load(Ordering::Relaxed) {
            return self.get_poll_payload(since_seq);
        }
        let _ = tokio::time::timeout(
            Duration::from_millis(clamped_ms),
            self.poll_notify.notified(),
        )
        .await;
        self.get_poll_payload(since_seq)
    }

    pub fn get_state_snapshot(&self) -> serde_json::Value {
        let st = self.state.lock().expect("roblox state lock");
        let now = now_ms();
        let prio_rem = if st.priority_until > now {
            ((st.priority_until - now) as f64 / 1000.0).ceil() as u64
        } else {
            0
        };
        let chat_preview: Vec<serde_json::Value> = st
            .chat_queue
            .iter()
            .take(8)
            .map(|q| {
                serde_json::json!({
                    "tiktokUser": q.tiktok_user,
                    "robloxUsername": q.roblox_username,
                })
            })
            .collect();
        let prio_preview: Vec<serde_json::Value> = st
            .priority_queue
            .iter()
            .take(8)
            .map(|q| {
                serde_json::json!({
                    "tiktokUser": q.tiktok_user,
                    "robloxUsername": q.roblox_username,
                    "giftName": q.gift_name,
                    "totalCoins": q.total_coins,
                })
            })
            .collect();
        let mut recent_links: Vec<&RobloxLinkEntry> = st.explicit_links.values().collect();
        recent_links.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        recent_links.truncate(12);
        let mut top_act: Vec<&ViewerActivityEntry> = st.viewer_activity.values().collect();
        top_act.sort_by(|a, b| b.score.cmp(&a.score).then(b.last_at.cmp(&a.last_at)));
        top_act.truncate(12);

        serde_json::json!({
            "config": Self::build_public_config(&st),
            "seq": st.seq,
            "totalViewers": st.total_viewers,
            "mainDonor": Self::live_main_donor(&st),
            "skinRating": Self::skin_rating_summary(&st),
            "statueOwner": st.statue_owner,
            "chatQueueCount": st.chat_queue.len(),
            "chatQueuePreview": chat_preview,
            "priorityQueueCount": st.priority_queue.len(),
            "priorityQueuePreview": prio_preview,
            "priorityRemainingSec": prio_rem,
            "topLikes": Self::top_likes(&st, 5),
            "linksCount": st.explicit_links.len(),
            "recentLinks": recent_links,
            "activityCount": st.viewer_activity.len(),
            "topActivity": top_act,
            "musicStyles": DANCE_MUSIC_STYLES,
            "effects": EXPULSION_EFFECTS,
        })
    }

    pub fn connect_streamlabs(self: &Arc<Self>) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        let token = {
            let mut st = self.state.lock().expect("roblox state lock");
            let tok = st.config.streamlabs_socket_token.trim().to_string();
            if tok.is_empty() {
                return;
            }
            if let Some(prev) = st.sl_task.take() {
                prev.abort();
            }
            st.sl_state = "connecting".to_string();
            st.sl_last_error.clear();
            tok
        };
        self.sl_stopped.store(false, Ordering::Relaxed);
        self.emit_state();

        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let bridge = Arc::clone(self);
        let task = handle.spawn(async move {
            bridge.streamlabs_loop(token).await;
        });
        if let Ok(mut st) = self.state.lock() {
            st.sl_task = Some(task);
        }
    }

    async fn streamlabs_loop(self: Arc<Self>, token: String) {
        let encoded = percent_encoding::utf8_percent_encode(
            &token,
            percent_encoding::NON_ALPHANUMERIC,
        )
        .to_string();
        let url = format!(
            "wss://sockets.streamlabs.com/socket.io/?EIO=3&transport=websocket&token={encoded}"
        );

        while !self.destroyed.load(Ordering::Relaxed) && !self.sl_stopped.load(Ordering::Relaxed) {
            match tokio_tungstenite::connect_async(&url).await {
                Ok((ws_stream, _)) => {
                    if let Ok(mut st) = self.state.lock() {
                        st.sl_state = "connected".to_string();
                        st.sl_last_error.clear();
                    }
                    self.emit_state();

                    let (mut write, mut read) = ws_stream.split();
                    let mut ping_interval = tokio::time::interval(Duration::from_secs(20));
                    ping_interval.tick().await;

                    loop {
                        if self.destroyed.load(Ordering::Relaxed)
                            || self.sl_stopped.load(Ordering::Relaxed)
                        {
                            let _ = write.close().await;
                            return;
                        }
                        tokio::select! {
                            _ = ping_interval.tick() => {
                                if write.send(WsMessage::Text("2".into())).await.is_err() {
                                    break;
                                }
                            }
                            msg = read.next() => {
                                match msg {
                                    Some(Ok(WsMessage::Text(txt))) => {
                                        if let Some(rest) = txt.strip_prefix('0')
                                            && let Ok(hs) = serde_json::from_str::<serde_json::Value>(rest)
                                            && let Some(ms) = hs.get("pingInterval").and_then(|v| v.as_u64())
                                        {
                                            let clamped = ms.clamp(5000, 30000);
                                            ping_interval = tokio::time::interval(Duration::from_millis(clamped));
                                            ping_interval.tick().await;
                                        } else if let Some(rest) = txt.strip_prefix("42")
                                            && let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(rest)
                                            && arr.first().and_then(|v| v.as_str()) == Some("event")
                                            && let Some(payload) = arr.get(1)
                                        {
                                            self.handle_streamlabs_payload(payload);
                                        }
                                    }
                                    Some(Ok(WsMessage::Close(_))) | None => break,
                                    Some(Err(e)) => {
                                        if let Ok(mut st) = self.state.lock() {
                                            st.sl_state = "error".to_string();
                                            st.sl_last_error = e.to_string();
                                        }
                                        self.emit_state();
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                Err(err) => {
                    if let Ok(mut st) = self.state.lock() {
                        st.sl_state = "error".to_string();
                        st.sl_last_error = err.to_string();
                    }
                    self.emit_state();
                }
            }

            if self.destroyed.load(Ordering::Relaxed) || self.sl_stopped.load(Ordering::Relaxed) {
                break;
            }
            if let Ok(mut st) = self.state.lock() {
                st.sl_state = "connecting".to_string();
            }
            self.emit_state();
            tokio::time::sleep(Duration::from_secs(6)).await;
        }
    }

    pub fn handle_streamlabs_payload(&self, payload: &serde_json::Value) {
        let ptype = payload
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ptype != "donation" && ptype != "superchat" {
            return;
        }
        let msgs: Vec<&serde_json::Value> = match payload.get("message") {
            Some(serde_json::Value::Array(arr)) => arr.iter().collect(),
            Some(obj) if !obj.is_null() => vec![obj],
            _ => Vec::new(),
        };
        for m in msgs {
            let donor = m
                .get("from")
                .or_else(|| m.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("Donor")
                .trim()
                .to_string();
            let note = m.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
            let explicit = parse_roblox_link_command(note, "smart");
            let amount_num = m
                .get("amount")
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                })
                .unwrap_or(1.0);
            let coins = ((amount_num * 100.0).round() as u64).max(1);
            let amount_text = m
                .get("formatted_amount")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| format!("${amount_num}"));
            self.record_gift_donation(GiftDonationInput {
                source: "streamlabs".to_string(),
                tiktok_user: donor.clone(),
                nickname: donor,
                gift_name: if ptype == "superchat" {
                    "SuperChat".to_string()
                } else {
                    "Tip Streamlabs".to_string()
                },
                coins,
                repeat_count: 1,
                amount_text,
                explicit_roblox_user: explicit,
                ..Default::default()
            });
        }
    }

    pub fn disconnect_streamlabs(&self) {
        self.sl_stopped.store(true, Ordering::Relaxed);
        if let Ok(mut st) = self.state.lock() {
            if let Some(t) = st.sl_task.take() {
                t.abort();
            }
            st.sl_state = "disconnected".to_string();
            st.sl_last_error.clear();
        }
        self.emit_state();
    }

    pub fn destroy(&self) {
        self.destroyed.store(true, Ordering::Relaxed);
        self.sl_stopped.store(true, Ordering::Relaxed);
        if let Ok(mut st) = self.state.lock() {
            if let Some(t) = st.queue_task.take() {
                t.abort();
            }
            if let Some(t) = st.sl_task.take() {
                t.abort();
            }
        }
        self.poll_notify.notify_waiters();
    }
}

fn classify_gift_action(gift_name: &str, total_coins: u64) -> (&'static str, &'static str, u8, u64) {
    let low = gift_name.to_ascii_lowercase();
    static STATUE_RE: OnceLock<Regex> = OnceLock::new();
    static FATALITY_RE: OnceLock<Regex> = OnceLock::new();
    static METEOR_RE: OnceLock<Regex> = OnceLock::new();

    let is_statue = STATUE_RE
        .get_or_init(|| Regex::new(r"corgi|statue|estatua|lion|leon|universe|whale").unwrap())
        .is_match(&low);
    let is_fatality = FATALITY_RE
        .get_or_init(|| Regex::new(r"hand\s*heart|fatality|galaxy|corazones|heart\s*hands").unwrap())
        .is_match(&low);
    let is_meteor = METEOR_RE
        .get_or_init(|| Regex::new(r"doughnut|donut|dona|meteor|meteoro").unwrap())
        .is_match(&low);

    if is_statue || total_coins >= 299 {
        ("statue", "statue_summon", 4, 45)
    } else if is_fatality || total_coins >= 100 {
        ("fatality", "fatality_slam", 3, 35)
    } else if is_meteor || total_coins >= 30 {
        ("meteor", "meteor_dash", 2, 25)
    } else if total_coins >= 10 {
        ("priority_plus", "priority_vip", 1, 20)
    } else if total_coins >= 2 {
        ("priority_plus", "priority_vip", 1, 15)
    } else {
        // Donación de 1 moneda: entra al instante (quita al de chat/1 moneda), SIN cooldown
        ("priority_plus", "priority_vip", 0, 0)
    }
}

fn load_config_file(path: &Path) -> RobloxBridgeConfig {
    if let Ok(text) = fs::read_to_string(path)
        && let Ok(mut cfg) = serde_json::from_str::<RobloxBridgeConfig>(&text)
    {
        cfg.sanitize();
        return cfg;
    }
    RobloxBridgeConfig::default()
}

fn load_links_file(path: &Path) -> (HashMap<String, RobloxLinkEntry>, VecDeque<String>) {
    let mut map = HashMap::new();
    let mut order = VecDeque::new();
    if let Ok(text) = fs::read_to_string(path)
        && let Ok(raw) = serde_json::from_str::<HashMap<String, RobloxLinkEntry>>(&text)
    {
        for (k, mut v) in raw {
            let uname = normalize_roblox_username(&v.roblox_username);
            if !k.is_empty() && !uname.is_empty() {
                v.roblox_username = uname;
                let low = k.to_lowercase();
                order.push_back(low.clone());
                map.insert(low, v);
            }
        }
    }
    (map, order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_real_roblox_production_files_losslessly() {
        let root = PathBuf::from("/home/hades/Proyectos/Projecto-9x");
        let cfg_path = root.join("roblox_bridge_config.json");
        let links_path = root.join("roblox_links.json");
        if !cfg_path.exists() || !links_path.exists() {
            return;
        }
        let source: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&cfg_path).unwrap()).unwrap();
        let bus = EventBus::new(32);
        let bridge = RobloxBridge::load(cfg_path, links_path, bus);
        let public = bridge.get_public_config();
        for key in ["enabled", "tiktokTarget", "musicStyle"] {
            if let Some(value) = source.get(key) {
                assert_eq!(&public[key], value, "production field {key}");
            }
        }
    }

    #[test]
    fn test_parsers_and_stopwords() {
        assert_eq!(parse_roblox_link_command("!roblox Hades_Vs", "smart"), "Hades_Vs");
        assert_eq!(parse_roblox_link_command("@CoolPlayer99", "command_only"), "CoolPlayer99");
        assert_eq!(parse_roblox_link_command("CoolPlayer99", "command_only"), "");
        assert_eq!(parse_roblox_link_command("CoolPlayer99", "smart"), "CoolPlayer99");
        assert_eq!(parse_roblox_link_command("jajaja", "smart"), "");
        assert_eq!(parse_roblox_link_command("hola", "smart"), "");
        assert_eq!(parse_roblox_link_command("12345", "smart"), "");

        assert_eq!(parse_skin_vote("9.5/10"), Some(9.5));
        assert_eq!(parse_skin_vote("W"), Some(9.5));
        assert_eq!(parse_skin_vote("mid"), Some(4.0));
        assert_eq!(parse_skin_vote("hello"), None);

        assert_eq!(normalize_roblox_sound_id("1843404009"), "rbxassetid://1843404009");
        assert_eq!(normalize_roblox_sound_id("rbxassetid://1843404009"), "rbxassetid://1843404009");
    }

    #[test]
    fn test_gift_tiers_priority_queue_and_like_milestones() {
        let tmp = std::env::temp_dir().join(format!("p9x_rbx_test_{}", p9x_core::short_id("r")));
        let _ = fs::create_dir_all(&tmp);
        let bridge = RobloxBridge::load(
            tmp.join("cfg.json"),
            tmp.join("links.json"),
            EventBus::new(32),
        );

        // Tier 1 gift sets main donor with VIP timer
        let ev1 = bridge
            .record_gift_donation(GiftDonationInput {
                tiktok_user: "alice".into(),
                gift_name: "Rose".into(),
                coins: 5,
                repeat_count: 1,
                ..Default::default()
            })
            .expect("ev1");
        assert_eq!(ev1["type"], "gift");
        assert_eq!(ev1["giftAction"], "priority_plus");

        // Second Tier 1 user while VIP active goes to priorityQueue
        let ev2 = bridge
            .record_gift_donation(GiftDonationInput {
                tiktok_user: "bob".into(),
                gift_name: "Rose".into(),
                coins: 5,
                repeat_count: 1,
                ..Default::default()
            })
            .expect("ev2");
        assert_eq!(ev2["type"], "priority_queued");

        // Tier 4 Statue breaks shield immediately
        let ev3 = bridge
            .record_gift_donation(GiftDonationInput {
                tiktok_user: "carol".into(),
                gift_name: "Corgi".into(),
                coins: 299,
                repeat_count: 1,
                ..Default::default()
            })
            .expect("ev3");
        assert_eq!(ev3["type"], "gift");
        assert_eq!(ev3["giftAction"], "statue");
        assert_eq!(
            bridge.get_state_snapshot()["statueOwner"]["tiktokUser"],
            "carol"
        );

        // Like milestone at 100
        bridge.record_likes("dave", "Dave", "", 105);
        let poll = bridge.get_poll_payload(0);
        let events = poll["events"].as_array().unwrap();
        assert!(events.iter().any(|e| e["type"] == "like_milestone" && e["milestone"] == 100));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_chat_queue_and_one_coin_vs_valuable_cooldown() {
        let tmp = std::env::temp_dir().join(format!("p9x_rbx_test_{}", p9x_core::short_id("q")));
        let _ = fs::create_dir_all(&tmp);
        let bridge = RobloxBridge::load(
            tmp.join("cfg.json"),
            tmp.join("links.json"),
            EventBus::new(32),
        );

        // 1. Chat user A enters immediately, user B queues
        let a = bridge.switch_main_from_chat("userA", "UserA", "", "Builderman");
        assert!(a.is_some());
        let b = bridge.switch_main_from_chat("userB", "UserB", "", "Shedletsky");
        assert!(b.is_none());
        assert_eq!(bridge.get_state_snapshot()["chatQueueCount"], 1);

        // 2. 1-coin donor C replaces A immediately with NO cooldown (0s)
        let c = bridge
            .record_gift_donation(GiftDonationInput {
                tiktok_user: "donorC".into(),
                gift_name: "Rose".into(),
                coins: 1,
                repeat_count: 1,
                ..Default::default()
            })
            .expect("donorC");
        assert_eq!(c["type"], "gift");
        assert_eq!(c["shieldRemainingSec"], 0);
        assert_eq!(c["priorityRemainingSec"], 0);

        // 3. Another 1-coin donor D replaces C immediately (no shield blocked them)
        let d = bridge
            .record_gift_donation(GiftDonationInput {
                tiktok_user: "donorD".into(),
                gift_name: "Rose".into(),
                coins: 1,
                repeat_count: 1,
                ..Default::default()
            })
            .expect("donorD");
        assert_eq!(d["type"], "gift");
        assert_eq!(d["tiktokUser"], "donorD");
        assert_eq!(d["shieldRemainingSec"], 0);

        // 4. Valuable (>1 coin) donor E replaces D immediately and gets 15s cooldown
        let e = bridge
            .record_gift_donation(GiftDonationInput {
                tiktok_user: "donorE".into(),
                gift_name: "Finger Heart".into(),
                coins: 5,
                repeat_count: 1,
                ..Default::default()
            })
            .expect("donorE");
        assert_eq!(e["type"], "gift");
        assert_eq!(e["shieldRemainingSec"], 15);
        assert_eq!(e["priorityRemainingSec"], 15);

        // 5. Chat user F queues cleanly without losing user B
        let f = bridge.switch_main_from_chat("userF", "UserF", "", "Flamingo");
        assert!(f.is_none());
        assert_eq!(bridge.get_state_snapshot()["chatQueueCount"], 2);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn roblox_chat_dispatcher_applies_bounded_backpressure_and_shuts_down_cleanly() {
        let tmp = std::env::temp_dir().join(format!(
            "p9x-roblox-bp-{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&tmp);
        let bridge = RobloxBridge::load(
            tmp.join("config.json"),
            tmp.join("links.json"),
            EventBus::new(32),
        );
        let telemetry = bridge.chat_telemetry();
        telemetry.begin_session("rust", "burst_room", "998877", 8);
        let dispatcher = RobloxChatDispatcher::spawn(
            Arc::clone(&bridge),
            None,
            Arc::clone(&telemetry),
            8,
        );

        // Synchronous burst of 120 events into an 8-slot bounded channel triggers observable backpressure.
        let mut accepted = 0u64;
        let mut dropped = 0u64;
        for i in 0..120u64 {
            let ev = TikTokLiveEvent {
                stream_id: "roblox".into(),
                target: "burst_room".into(),
                event_type: if i % 5 == 0 { "gift".into() } else { "like".into() },
                user: format!("viewer_{}", i % 7),
                nickname: format!("Viewer {}", i % 7),
                avatar_url: String::new(),
                following_count: 0,
                follower_count: 0,
                count: 3,
                text: String::new(),
                gift_id: "5655".into(),
                gift_name: "Rose".into(),
                coins: 1,
                repeat_count: 1,
                source: "tiktok_webcast".into(),
            };
            if dispatcher.try_dispatch(ev, Some(format!("m-{i}"))) {
                accepted += 1;
            } else {
                dropped += 1;
            }
        }

        dispatcher.shutdown().await;
        telemetry.end_session(None);

        let snap = telemetry.snapshot();
        assert_eq!(snap.runtime, "rust");
        assert!(!snap.active);
        assert_eq!(snap.queue_capacity, 8);
        assert_eq!(snap.queue_depth, 0, "shutdown must drain queue cleanly");
        assert_eq!(snap.events_processed, accepted);
        assert_eq!(snap.events_dropped_backpressure, dropped);
        assert_eq!(snap.events_processed + snap.events_dropped_backpressure, 120);
        assert!(snap.events_processed > 0);
        assert!(
            snap.events_dropped_backpressure > 0,
            "burst of 120 into 8-slot channel must exercise backpressure"
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
