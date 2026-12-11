//! Native Rust TikTok Account Warm-Up & Revival runner via direct stealth CDP.
//!
//! Migrated 1:1 from `tiktok/tiktok_warmup.py`:
//! - Bimodal organic watch pacing (quick_skip, medium, deep, comment_loop)
//! - Smooth cubic Bézier mouse movement, sine-bell eased wheel scroll, human typing cadence
//! - 4 organic phases (FYP immersion, randomized search & profile browse, wind-down)
//! - Optional local LLM contextual comment generation with curated niche fallback
//! - Strict CLI-callable args matching `p9x-vpnd` (`POST /warmup`) contract.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rand::Rng;
use rand::seq::SliceRandom;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{info, warn};

use crate::cdp::{CdpBrowserOptions, CdpTab, StealthBrowser};
use crate::tiktok_uploader::{
    browser_tz_locale_for_cookies, is_captcha_text, load_tiktok_cookies,
};

pub const FORYOU_URL: &str = "https://www.tiktok.com/foryou";
pub const DEFAULT_LLM_CHAT_URL: &str = "http://127.0.0.1:11434/v1/chat/completions";
pub const MAX_DURATION_SEC: u64 = 1200;

pub const CDRAMA_QUERIES: &[&str] = &[
    "novela china",
    "drama chino español",
    "minidrama",
    "series chinas suspenso",
    "drama asiatico doblado",
    "novela china parte 1",
    "miniserie china completa",
    "drama chino venganza",
    "cdrama español latino",
    "historia china completa",
];

pub const GAMING_QUERIES: &[&str] = &[
    "roblox clips",
    "gta momentos",
    "mejores jugadas gaming",
    "minecraft clips español",
    "videojuegos momentos graciosos",
    "clips gamer viral",
    "fails videojuegos",
    "jugadas epicas gaming",
];

pub const GENERAL_QUERIES: &[&str] = &[
    "historias virales",
    "giros inesperados",
    "storytime español",
    "final inesperado",
    "datos curiosos",
    "videos entretenidos",
    "curiosidades sorprendentes",
    "historias reales cortas",
];

pub const CDRAMA_COMMENTS: &[&str] = &[
    "Qué giro tan bueno 😂",
    "No me esperaba ese final para nada",
    "Necesito la parte 2 ya 😭",
    "Esa escena me dejó helado",
    "Qué buena actuación de verdad",
    "Se la devolvió sin decir ni una palabra 👏",
    "Yo también me habría quedado sin palabras ahí",
    "Ahora necesito saber cómo sigue esta historia",
    "Ese silencio dijo más que mil palabras",
    "Qué tensión en ese momento 🔥",
    "Siempre la subestiman y terminan arrepentidos",
    "Me atrapó desde el primer segundo",
    "El karma llegó más rápido de lo que pensaban",
    "La cara que pusieron al final no tiene precio 😂",
    "Qué buen drama, me enganché demasiado",
    "Esa mirada al final lo dijo absolutamente todo",
    "Por favor dime que ya salió la continuación",
    "No puedo creer lo que acabo de ver",
];

pub const GAMING_COMMENTS: &[&str] = &[
    "Qué jugada tan limpia 😂",
    "No puede ser que haya salido vivo de esa",
    "Ese timing fue increíble 🔥",
    "Jajaja el final me mató",
    "Qué reflejos la verdad 👏",
    "A mí me pasa eso y apago la consola",
    "Momento épico de verdad",
    "Nadie vio venir esa jugada",
    "Ese clutch estuvo de otro nivel",
    "Literalmente un segundo más y no la contaba",
    "Qué locura de clip 😂",
    "Mis respetos por esa reacción",
];

pub const GENERAL_COMMENTS: &[&str] = &[
    "No me esperaba ese final 😂",
    "Qué buen giro de historia",
    "Me quedé viendo hasta el último segundo",
    "Totalmente inesperado 👏",
    "Qué buen video la verdad",
    "Eso sí que no lo vi venir",
    "Necesito contexto completo de esto 😂",
    "Increíble cómo terminó todo",
    "Me alegró el día este video",
    "Demasiado bueno para ser real jajaja",
    "La paciencia que tuvo ahí es admirable",
    "Qué buena forma de contarlo",
];

/// Warm-up intensity preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum, Default)]
#[serde(rename_all = "lowercase")]
pub enum WarmupIntensity {
    Light,
    #[default]
    Normal,
    Revive,
}

impl WarmupIntensity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Normal => "normal",
            Self::Revive => "revive",
        }
    }

    pub fn profile(&self) -> IntensityProfile {
        match self {
            Self::Light => IntensityProfile {
                default_duration_sec: 210,
                fyp_min: 6,
                fyp_max: 9,
                like_prob: 0.30,
                bookmark_prob: 0.16,
                comment_prob: 0.22,
                comment_read_target: (1, 2),
                default_max_likes: 3,
                default_max_comments: 1,
                default_max_bookmarks: 1,
                default_max_searches: 1,
                default_max_follows: 0,
                search_videos_range: (1, 2),
                profiles_range: (1, 1),
                follow_prob: 0.0,
            },
            Self::Normal => IntensityProfile {
                default_duration_sec: 300,
                fyp_min: 7,
                fyp_max: 11,
                like_prob: 0.36,
                bookmark_prob: 0.22,
                comment_prob: 0.28,
                comment_read_target: (1, 3),
                default_max_likes: 4,
                default_max_comments: 1,
                default_max_bookmarks: 1,
                default_max_searches: 2,
                default_max_follows: 1,
                search_videos_range: (1, 2),
                profiles_range: (1, 2),
                follow_prob: 0.45,
            },
            Self::Revive => IntensityProfile {
                default_duration_sec: 420,
                fyp_min: 9,
                fyp_max: 14,
                like_prob: 0.42,
                bookmark_prob: 0.28,
                comment_prob: 0.33,
                comment_read_target: (2, 3),
                default_max_likes: 6,
                default_max_comments: 2,
                default_max_bookmarks: 2,
                default_max_searches: 2,
                default_max_follows: 1,
                search_videos_range: (2, 3),
                profiles_range: (1, 2),
                follow_prob: 0.55,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct IntensityProfile {
    pub default_duration_sec: u64,
    pub fyp_min: usize,
    pub fyp_max: usize,
    pub like_prob: f64,
    pub bookmark_prob: f64,
    pub comment_prob: f64,
    pub comment_read_target: (usize, usize),
    pub default_max_likes: usize,
    pub default_max_comments: usize,
    pub default_max_bookmarks: usize,
    pub default_max_searches: usize,
    pub default_max_follows: usize,
    pub search_videos_range: (usize, usize),
    pub profiles_range: (usize, usize),
    pub follow_prob: f64,
}

/// Normalize free-form niche string into one of `cdrama`, `gaming`, or `general`.
pub fn normalize_niche(raw: &str) -> &'static str {
    let key = raw.trim().to_ascii_lowercase();
    match key.as_str() {
        "" | "cdrama" => "cdrama",
        "gaming" => "gaming",
        "general" => "general",
        _ if ["drama", "novela", "serie", "cine"].iter().any(|k| key.contains(k)) => "cdrama",
        _ if ["game", "gaming", "roblox", "gta", "minecraft"]
            .iter()
            .any(|k| key.contains(k)) =>
        {
            "gaming"
        }
        _ => "general",
    }
}

pub fn niche_queries(niche: &str) -> &'static [&'static str] {
    match normalize_niche(niche) {
        "cdrama" => CDRAMA_QUERIES,
        "gaming" => GAMING_QUERIES,
        _ => GENERAL_QUERIES,
    }
}

pub fn niche_comments(niche: &str) -> &'static [&'static str] {
    match normalize_niche(niche) {
        "cdrama" => CDRAMA_COMMENTS,
        "gaming" => GAMING_COMMENTS,
        _ => GENERAL_COMMENTS,
    }
}

fn forbidden_comment_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(https?://|www\.|sígueme|sigueme|follow me|dm |inbox|link in bio|mi perfil|suscríbete|subscrib)")
            .expect("valid forbidden comment regex")
    })
}

/// Reject spammy/CTA comments.
pub fn is_forbidden_comment(text: &str) -> bool {
    forbidden_comment_re().is_match(text)
}

/// Human dwell bucket for bimodal watch pacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DwellBucket {
    QuickSkip,
    Medium,
    Deep,
    CommentLoop,
    WindDown,
}

impl DwellBucket {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::QuickSkip => "quick_skip",
            Self::Medium => "medium",
            Self::Deep => "deep",
            Self::CommentLoop => "comment_loop",
            Self::WindDown => "wind_down",
        }
    }
}

/// Sample a human-like watch duration from the bimodal organic distribution:
/// - 25% quick_skip (2.2–6.5s)
/// - 45% medium (10–28s)
/// - 20% deep / re-watch (30–65s)
/// - 10% comment_loop (12–24s)
pub fn sample_human_dwell<R: Rng + ?Sized>(rng: &mut R) -> (DwellBucket, f64) {
    let r: f64 = rng.r#gen();
    if r < 0.25 {
        (DwellBucket::QuickSkip, rng.gen_range(2.2..=6.5))
    } else if r < 0.70 {
        (DwellBucket::Medium, rng.gen_range(10.0..=28.0))
    } else if r < 0.90 {
        (DwellBucket::Deep, rng.gen_range(30.0..=65.0))
    } else {
        (DwellBucket::CommentLoop, rng.gen_range(12.0..=24.0))
    }
}

/// Compute a smoothstep cubic Bézier trajectory between `(x0, y0)` and `(target_x, target_y)`.
pub fn compute_bezier_path<R: Rng + ?Sized>(
    rng: &mut R,
    x0: f64,
    y0: f64,
    target_x: f64,
    target_y: f64,
) -> Vec<(f64, f64)> {
    let x3 = target_x.clamp(12.0, 1350.0);
    let y3 = target_y.clamp(12.0, 888.0);
    let dist = (x3 - x0).hypot(y3 - y0);
    let steps = ((dist / 35.0) as usize + rng.gen_range(4..=8)).clamp(6, 22);

    let spread = (dist * 0.28).clamp(25.0, 140.0);
    let x1 = x0 + (x3 - x0) * rng.gen_range(0.22..=0.42) + rng.gen_range(-spread..=spread);
    let y1 = y0 + (y3 - y0) * rng.gen_range(0.22..=0.42) + rng.gen_range(-spread..=spread);
    let x2 = x0 + (x3 - x0) * rng.gen_range(0.58..=0.78) + rng.gen_range(-spread..=spread);
    let y2 = y0 + (y3 - y0) * rng.gen_range(0.58..=0.78) + rng.gen_range(-spread..=spread);

    let mut pts = Vec::with_capacity(steps);
    for i in 1..=steps {
        let u = i as f64 / steps as f64;
        let t = u * u * (3.0 - 2.0 * u);
        let mt = 1.0 - t;
        let mut bx = mt.powi(3) * x0
            + 3.0 * mt.powi(2) * t * x1
            + 3.0 * mt * t.powi(2) * x2
            + t.powi(3) * x3;
        let mut by = mt.powi(3) * y0
            + 3.0 * mt.powi(2) * t * y1
            + 3.0 * mt * t.powi(2) * y2
            + t.powi(3) * y3;
        if i < steps {
            bx += rng.gen_range(-1.8..=1.8);
            by += rng.gen_range(-1.8..=1.8);
        }
        pts.push((bx.clamp(8.0, 1356.0), by.clamp(8.0, 892.0)));
    }
    pts
}

/// Compute eased multi-step wheel scroll deltas with a sine-bell velocity profile.
pub fn compute_wheel_deltas<R: Rng + ?Sized>(
    rng: &mut R,
    total_delta_y: f64,
    steps: usize,
) -> Vec<f64> {
    let n = steps.max(1);
    let weights: Vec<f64> = (0..n)
        .map(|i| (std::f64::consts::PI * (i as f64 + 0.5) / n as f64).sin())
        .collect();
    let w_sum: f64 = weights.iter().sum::<f64>().max(1e-6);
    weights
        .into_iter()
        .map(|w| total_delta_y * (w / w_sum) * rng.gen_range(0.88..=1.12))
        .collect()
}

/// Stateful cursor tracker for organic Bézier mouse motion over CDP.
pub struct MouseTracker {
    pub x: f64,
    pub y: f64,
}

impl Default for MouseTracker {
    fn default() -> Self {
        let mut rng = rand::thread_rng();
        Self {
            x: rng.gen_range(420.0..=860.0),
            y: rng.gen_range(280.0..=560.0),
        }
    }
}

impl MouseTracker {
    pub async fn move_smooth(&mut self, tab: &CdpTab, target_x: f64, target_y: f64) {
        let pts = {
            let mut rng = rand::thread_rng();
            compute_bezier_path(&mut rng, self.x, self.y, target_x, target_y)
        };
        for (bx, by) in &pts {
            if tab
                .dispatch_mouse_event(json!({
                    "type": "mouseMoved",
                    "x": bx,
                    "y": by,
                }))
                .await
                .is_err()
            {
                break;
            }
            let ms = rand::thread_rng().gen_range(12..=32);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        if let Some(&(lx, ly)) = pts.last() {
            self.x = lx;
            self.y = ly;
        }
    }

    pub async fn jitter(&mut self, tab: &CdpTab) {
        let (tx, ty) = {
            let mut rng = rand::thread_rng();
            (
                (self.x + rng.gen_range(-140.0..=140.0)).clamp(120.0, 1240.0),
                (self.y + rng.gen_range(-110.0..=110.0)).clamp(120.0, 780.0),
            )
        };
        self.move_smooth(tab, tx, ty).await;
    }

    pub async fn click_at(&mut self, tab: &CdpTab, x: f64, y: f64) {
        let (jx, jy, pre_ms, hold_ms) = {
            let mut rng = rand::thread_rng();
            (
                x + rng.gen_range(-3.0..=3.0),
                y + rng.gen_range(-3.0..=3.0),
                rng.gen_range(40..=130),
                rng.gen_range(45..=115),
            )
        };
        self.move_smooth(tab, jx, jy).await;
        tokio::time::sleep(Duration::from_millis(pre_ms)).await;
        let _ = tab
            .dispatch_mouse_event(json!({
                "type": "mousePressed",
                "x": self.x,
                "y": self.y,
                "button": "left",
                "clickCount": 1,
            }))
            .await;
        tokio::time::sleep(Duration::from_millis(hold_ms)).await;
        let _ = tab
            .dispatch_mouse_event(json!({
                "type": "mouseReleased",
                "x": self.x,
                "y": self.y,
                "button": "left",
                "clickCount": 1,
            }))
            .await;
    }
}

async fn eased_wheel_scroll(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    total_delta_y: f64,
    steps: Option<usize>,
    xy: Option<(f64, f64)>,
) {
    let (sx, sy, deltas) = {
        let mut rng = rand::thread_rng();
        let n_steps = steps.unwrap_or_else(|| rng.gen_range(4..=7));
        let (sx, sy) = xy.unwrap_or_else(|| {
            (
                rng.gen_range(460.0..=860.0),
                rng.gen_range(300.0..=600.0),
            )
        });
        let deltas = compute_wheel_deltas(&mut rng, total_delta_y, n_steps);
        (sx, sy, deltas)
    };
    mouse.x = sx;
    mouse.y = sy;

    for dy in deltas {
        let (jx, jy, pause_ms) = {
            let mut rng = rand::thread_rng();
            (
                sx + rng.gen_range(-4.0..=4.0),
                sy + rng.gen_range(-4.0..=4.0),
                rng.gen_range(40..=110),
            )
        };
        if tab
            .dispatch_mouse_event(json!({
                "type": "mouseWheel",
                "x": jx,
                "y": jy,
                "deltaX": 0.0,
                "deltaY": dy,
            }))
            .await
            .is_err()
        {
            let _ = tab
                .evaluate(&format!(
                    "window.scrollBy({{ top: {}, behavior: 'smooth' }})",
                    dy as i64
                ))
                .await;
        }
        tokio::time::sleep(Duration::from_millis(pause_ms)).await;
    }
}

async fn human_type_text(tab: &CdpTab, text: &str, allow_typo: bool) {
    let chars: Vec<char> = text.chars().collect();
    let typo_idx: Option<usize> = {
        let mut rng = rand::thread_rng();
        if allow_typo && chars.len() >= 6 && rng.r#gen::<f64>() < 0.25 {
            Some(rng.gen_range(2..chars.len().saturating_sub(2).max(3)))
        } else {
            None
        }
    };
    const NEARBY: &[u8] = b"asdfghjklqwertyuiopzxcvbnm";

    for (idx, ch) in chars.iter().enumerate() {
        if typo_idx == Some(idx) && ch.is_alphabetic() {
            let (wrong, d1, d2) = {
                let mut rng = rand::thread_rng();
                let w = NEARBY[rng.gen_range(0..NEARBY.len())] as char;
                (w, rng.gen_range(140..=280), rng.gen_range(90..=200))
            };
            let _ = tab.insert_text(&wrong.to_string()).await;
            tokio::time::sleep(Duration::from_millis(d1)).await;
            let _ = tab.press_key("Backspace", "Backspace", Some(8)).await;
            tokio::time::sleep(Duration::from_millis(d2)).await;
        }

        let s = ch.to_string();
        if tab.insert_text(&s).await.is_err() {
            let _ = tab.dispatch_key_event("char", &s, "", None, Some(&s)).await;
        }

        let delay_ms = {
            let mut rng = rand::thread_rng();
            let mut d = rng.gen_range(55..=180);
            if matches!(ch, ' ' | ',' | '.' | '!' | '?') {
                d += rng.gen_range(60..=190);
            } else if rng.r#gen::<f64>() < 0.08 {
                d += rng.gen_range(120..=280);
            }
            d
        };
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    }
}

async fn pick_comment_from_llm(
    video_desc: &str,
    niche: &str,
    used: &HashSet<String>,
) -> Option<String> {
    if std::env::var("P9X_WARMUP_LLM").ok().as_deref() == Some("0") {
        return None;
    }
    let snippet: String = video_desc
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(240)
        .collect();
    if snippet.len() < 10 {
        return None;
    }
    let llm_url =
        std::env::var("P9X_LLM_URL").unwrap_or_else(|_| DEFAULT_LLM_CHAT_URL.to_string());
    let payload = json!({
        "model": "local",
        "messages": [
            {
                "role": "system",
                "content": "Eres un espectador real en TikTok escribiendo una reacción casual en español. Entre 3 y 9 palabras. Cero hashtags, cero enlaces, cero spam, sin pedir seguidores. Devuelve únicamente el texto del comentario sin comillas."
            },
            {
                "role": "user",
                "content": format!("Nicho: {niche}. Descripción del video: {snippet}\nComentario natural:")
            }
        ],
        "temperature": 0.88,
        "max_tokens": 36
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let resp = client.post(&llm_url).json(&payload).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data: Value = resp.json().await.ok()?;
    let raw = data
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)?
        .lines()
        .next()?
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '«' | '»'));

    static HASH_RE: OnceLock<Regex> = OnceLock::new();
    let cleaned = HASH_RE
        .get_or_init(|| Regex::new(r"#\S+").unwrap())
        .replace_all(raw, "")
        .trim()
        .to_string();

    let word_count = cleaned.split_whitespace().count();
    if !(3..=11).contains(&word_count) || cleaned.len() > 85 {
        return None;
    }
    if is_forbidden_comment(&cleaned) {
        return None;
    }
    let low = cleaned.to_ascii_lowercase();
    if used.iter().any(|u| u.to_ascii_lowercase() == low) {
        return None;
    }
    Some(cleaned)
}

async fn select_comment(niche: &str, video_desc: &str, used: &mut HashSet<String>) -> String {
    if let Some(llm_txt) = pick_comment_from_llm(video_desc, niche, used).await {
        used.insert(llm_txt.clone());
        return llm_txt;
    }
    let pool = niche_comments(niche);
    let mut candidates: Vec<&str> = pool
        .iter()
        .copied()
        .filter(|c| !used.contains(*c))
        .collect();
    if candidates.is_empty() {
        candidates = GENERAL_COMMENTS
            .iter()
            .copied()
            .filter(|c| !used.contains(*c))
            .collect();
    }
    if candidates.is_empty() {
        candidates = GENERAL_COMMENTS.to_vec();
    }
    let chosen = candidates
        .choose(&mut rand::thread_rng())
        .copied()
        .unwrap_or("Qué buen video la verdad")
        .to_string();
    used.insert(chosen.clone());
    chosen
}

/// CLI arguments strictly matching `tiktok/tiktok_warmup.py` and `p9x-vpnd` (`POST /warmup`).
#[derive(Debug, Clone, Parser)]
#[command(name = "tiktok-warmup", about = "TikTok Account Warm-Up & Revival Macro (Direct CDP Stealth)")]
pub struct WarmupCliArgs {
    #[arg(long)]
    pub cookies: PathBuf,
    #[arg(long)]
    pub handle: String,
    #[arg(long, default_value = "cdrama")]
    pub niche: String,
    #[arg(long, value_enum, default_value_t = WarmupIntensity::Normal)]
    pub intensity: WarmupIntensity,
    #[arg(long = "duration-sec")]
    pub duration_sec: Option<u64>,
    #[arg(long = "max-likes")]
    pub max_likes: Option<usize>,
    #[arg(long = "max-comments")]
    pub max_comments: Option<usize>,
    #[arg(long = "max-bookmarks")]
    pub max_bookmarks: Option<usize>,
    #[arg(long = "max-searches")]
    pub max_searches: Option<usize>,
    #[arg(long = "max-follows")]
    pub max_follows: Option<usize>,
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}

/// Resolved warm-up session configuration.
#[derive(Debug, Clone)]
pub struct WarmupConfig {
    pub cookies_path: PathBuf,
    pub handle: String,
    pub niche: &'static str,
    pub intensity: WarmupIntensity,
    pub duration_sec: u64,
    pub max_likes: usize,
    pub max_comments: usize,
    pub max_bookmarks: usize,
    pub max_searches: usize,
    pub max_follows: usize,
    pub dry_run: bool,
}

impl From<WarmupCliArgs> for WarmupConfig {
    fn from(args: WarmupCliArgs) -> Self {
        let prof = args.intensity.profile();
        let duration_sec = args
            .duration_sec
            .unwrap_or(prof.default_duration_sec)
            .clamp(15, MAX_DURATION_SEC);
        Self {
            cookies_path: args.cookies,
            handle: args.handle.trim().trim_start_matches('@').to_string(),
            niche: normalize_niche(&args.niche),
            intensity: args.intensity,
            duration_sec,
            max_likes: args.max_likes.unwrap_or(prof.default_max_likes),
            max_comments: args.max_comments.unwrap_or(prof.default_max_comments),
            max_bookmarks: args.max_bookmarks.unwrap_or(prof.default_max_bookmarks),
            max_searches: args.max_searches.unwrap_or(prof.default_max_searches),
            max_follows: args.max_follows.unwrap_or(prof.default_max_follows),
            dry_run: args.dry_run,
        }
    }
}

/// Structured JSON output emitted by the warm-up runner (exact `tiktok_warmup.py` contract).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmupResult {
    pub ok: bool,
    pub code: String,
    pub handle: String,
    pub intensity: String,
    pub duration_sec: u64,
    pub videos_watched: usize,
    pub likes_given: usize,
    pub bookmarks_given: usize,
    pub comments_posted: usize,
    pub comments_read: usize,
    pub follows_given: usize,
    pub searches_done: usize,
    pub profiles_visited: usize,
    pub avg_watch_sec: f64,
    pub phases_completed: Vec<String>,
    pub captcha_hit: bool,
    pub auth_expired: bool,
    pub warnings: Vec<String>,
    pub actions_log: Vec<String>,
    pub error: String,
}

struct WarmupState {
    started_at: Instant,
    handle: String,
    intensity: WarmupIntensity,
    videos_watched: usize,
    likes_given: usize,
    bookmarks_given: usize,
    comments_posted: usize,
    comments_read: usize,
    follows_given: usize,
    searches_done: usize,
    profiles_visited: usize,
    captcha_hit: bool,
    auth_expired: bool,
    watch_durations: Vec<f64>,
    phases_completed: Vec<String>,
    warnings: Vec<String>,
    actions_log: Vec<String>,
    used_comments: HashSet<String>,
    candidate_profile_hrefs: Vec<String>,
}

impl WarmupState {
    fn new(handle: String, intensity: WarmupIntensity) -> Self {
        Self {
            started_at: Instant::now(),
            handle,
            intensity,
            videos_watched: 0,
            likes_given: 0,
            bookmarks_given: 0,
            comments_posted: 0,
            comments_read: 0,
            follows_given: 0,
            searches_done: 0,
            profiles_visited: 0,
            captcha_hit: false,
            auth_expired: false,
            watch_durations: Vec::new(),
            phases_completed: Vec::new(),
            warnings: Vec::new(),
            actions_log: Vec::new(),
            used_comments: HashSet::new(),
            candidate_profile_hrefs: Vec::new(),
        }
    }

    fn warn(&mut self, msg: impl AsRef<str>) {
        let s: String = msg.as_ref().chars().take(180).collect();
        warn!(handle = %self.handle, "{s}");
        self.warnings.push(s);
    }

    fn into_result(self, ok: bool, code: &str, error: impl Into<String>) -> WarmupResult {
        let avg_watch_sec = if self.watch_durations.is_empty() {
            0.0
        } else {
            let sum: f64 = self.watch_durations.iter().sum();
            ((sum / self.watch_durations.len() as f64) * 10.0).round() / 10.0
        };
        WarmupResult {
            ok,
            code: code.to_string(),
            handle: self.handle,
            intensity: self.intensity.as_str().to_string(),
            duration_sec: self.started_at.elapsed().as_secs(),
            videos_watched: self.videos_watched,
            likes_given: self.likes_given,
            bookmarks_given: self.bookmarks_given,
            comments_posted: self.comments_posted,
            comments_read: self.comments_read,
            follows_given: self.follows_given,
            searches_done: self.searches_done,
            profiles_visited: self.profiles_visited,
            avg_watch_sec,
            phases_completed: self.phases_completed,
            captcha_hit: self.captcha_hit,
            auth_expired: self.auth_expired,
            warnings: self.warnings,
            actions_log: self.actions_log,
            error: error.into(),
        }
    }
}

async fn detect_captcha(tab: &CdpTab) -> bool {
    let found = tab
        .evaluate_bool(
            r#"(() => {
                const sels = [
                    'iframe[src*="captcha"]',
                    '[id*="captcha-verify"]',
                    '.captcha_verify_container',
                    '.secsdk-captcha-wrapper',
                    '[data-e2e="captcha-verify-container"]',
                    '#tiktok-verify-ele'
                ];
                for (const s of sels) {
                    const el = document.querySelector(s);
                    if (el && el.offsetParent !== null) return true;
                }
                return false;
            })()"#,
        )
        .await;
    if found {
        return true;
    }
    let body = tab
        .evaluate_string("document.body ? document.body.innerText.slice(0, 2500) : ''")
        .await;
    !body.is_empty() && is_captcha_text(&body)
}

async fn is_login_wall(tab: &CdpTab) -> bool {
    let url = tab.current_url().await.to_ascii_lowercase();
    if url.contains("/login") || url.contains("passport.tiktok") {
        return true;
    }
    let res = tab
        .evaluate(
            r#"(() => {
                const loggedInSels = [
                    '[data-e2e="profile-icon"]',
                    '[data-e2e="nav-profile"]',
                    '[data-e2e="upload-icon"]',
                    'a[href*="/tiktokstudio"]',
                    '[data-e2e="inbox-icon"]'
                ];
                let hasLoggedUi = false;
                for (const s of loggedInSels) {
                    const el = document.querySelector(s);
                    if (el && el.offsetParent !== null) { hasLoggedUi = true; break; }
                }
                const headings = Array.from(document.querySelectorAll('h1, h2, [data-e2e="login-title"]'));
                const hasLoginTitle = headings.some((h) => {
                    if (h.offsetParent === null) return false;
                    const t = (h.textContent || '').toLowerCase();
                    return t.includes('log in to tiktok') || t.includes('inicia sesión en tiktok') || t.includes('iniciar sesión en tiktok');
                });
                const topLoginBtn = document.querySelector('#header-login-button, [data-e2e="top-login-button"]');
                const hasTopLogin = Boolean(topLoginBtn && topLoginBtn.offsetParent !== null);
                return { hasLoggedUi, hasLoginTitle, hasTopLogin };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);
    if res.get("hasLoggedUi").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    res.get("hasLoginTitle").and_then(Value::as_bool) == Some(true)
        || res.get("hasTopLogin").and_then(Value::as_bool) == Some(true)
}

async fn dismiss_benign_overlays(tab: &CdpTab) {
    let dismissed = tab
        .evaluate_string(
            r#"(() => {
                const isVis = (el) => {
                    if (!el) return false;
                    const r = el.getBoundingClientRect();
                    if (r.width < 2 || r.height < 2) return false;
                    const st = getComputedStyle(el);
                    return st.display !== 'none' && st.visibility !== 'hidden' && Number(st.opacity) > 0.05;
                };
                const okTexts = new Set([
                    'got it', 'entendido', 'not now', 'ahora no', 'maybe later', 'quizás más tarde',
                    'accept all', 'aceptar todas', 'allow all', 'aceptar todo', 'accept', 'aceptar',
                    'skip', 'omitir', 'decline optional cookies', 'rechazar opcionales',
                    'continue as guest', 'cerrar', 'close', 'no, thanks', 'no, gracias'
                ]);
                const containers = document.querySelectorAll(
                    'div[role="dialog"], [class*="cookie"], [class*="Cookie"], [class*="banner"], ' +
                    '[class*="popover"], [class*="Modal"], [class*="KeyboardShortcut"], [data-e2e="modal-close-inner-button"]'
                );
                for (const c of containers) {
                    if (!isVis(c)) continue;
                    const txt = (c.innerText || '').toLowerCase();
                    if (txt.includes('captcha') || txt.includes('verify') || txt.includes('verifica')) continue;
                    if (c.getAttribute('data-e2e') === 'modal-close-inner-button') {
                        c.click();
                        return 'close_btn';
                    }
                    for (const b of c.querySelectorAll('button, [role="button"]')) {
                        if (!isVis(b)) continue;
                        const t = (b.innerText || '').trim().toLowerCase();
                        const aria = (b.getAttribute('aria-label') || '').trim().toLowerCase();
                        if (okTexts.has(t) || aria === 'close' || aria === 'cerrar') {
                            b.click();
                            return 'btn';
                        }
                    }
                }
                return '';
            })()"#,
        )
        .await;
    if !dismissed.is_empty() {
        let ms = rand::thread_rng().gen_range(250..=500);
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
}

async fn ensure_video_playing(tab: &CdpTab, mouse: &mut MouseTracker) {
    let state = tab
        .evaluate(
            r#"(() => {
                const vh = window.innerHeight || 900;
                const center = vh / 2;
                const vids = Array.from(document.querySelectorAll('video'));
                let best = null;
                let bestDist = Infinity;
                for (const v of vids) {
                    const r = v.getBoundingClientRect();
                    if (r.height < 120 || r.width < 120) continue;
                    const d = Math.abs((r.top + r.bottom) / 2 - center);
                    if (d < bestDist) { bestDist = d; best = { v, r }; }
                }
                if (!best) return { found: false };
                const v = best.v;
                if (v.paused) {
                    try { const p = v.play(); if (p && typeof p.catch === 'function') p.catch(() => {}); } catch (_) {}
                }
                return {
                    found: true,
                    paused: Boolean(v.paused),
                    x: best.r.left + best.r.width / 2,
                    y: best.r.top + best.r.height / 2
                };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if state.get("found").and_then(Value::as_bool) == Some(true)
        && state.get("paused").and_then(Value::as_bool) == Some(true)
        && let (Some(x), Some(y)) = (
            state.get("x").and_then(Value::as_f64),
            state.get("y").and_then(Value::as_f64),
        )
    {
        mouse.click_at(tab, x, y).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

async fn advance_next_video(tab: &CdpTab, mouse: &mut MouseTracker) -> &'static str {
    let use_arrow = rand::thread_rng().r#gen::<f64>() < 0.55;
    if use_arrow {
        let _ = tab.press_key("ArrowDown", "ArrowDown", Some(40)).await;
        "arrow_down"
    } else {
        let (dy, steps) = {
            let mut rng = rand::thread_rng();
            (rng.gen_range(620.0..=820.0), rng.gen_range(4..=6))
        };
        eased_wheel_scroll(tab, mouse, dy, Some(steps), None).await;
        "eased_wheel"
    }
}

async fn get_active_video_meta(tab: &CdpTab) -> (String, String) {
    let val = tab
        .evaluate(
            r#"(() => {
                const vh = window.innerHeight || 900;
                const center = vh / 2;
                const items = Array.from(document.querySelectorAll(
                    'article, [data-e2e="recommend-list-item-container"], div[class*="DivItemContainer"], div[class*="DivContentContainer"]'
                ));
                let best = null;
                let bestDist = Infinity;
                for (const el of items) {
                    const r = el.getBoundingClientRect();
                    if (r.height < 200 || r.width < 200) continue;
                    const d = Math.abs((r.top + r.bottom) / 2 - center);
                    if (d < bestDist) { bestDist = d; best = el; }
                }
                const root = best || document;
                const descEl = root.querySelector('[data-e2e="video-desc"], [data-e2e="browse-video-desc"], [data-e2e="new-desc-span"]');
                const authorEl = root.querySelector('a[href^="/@"]');
                const desc = descEl ? (descEl.innerText || '').trim().slice(0, 260) : '';
                const href = authorEl ? (authorEl.getAttribute('href') || '') : '';
                const m = href.match(/^\/@([^/?#]+)/);
                return { desc, author: m ? m[1] : '' };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);
    let desc = val
        .get("desc")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let author = val
        .get("author")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (desc, author)
}

async fn try_like_current_video(tab: &CdpTab, mouse: &mut MouseTracker) -> &'static str {
    let info = tab
        .evaluate(
            r#"(() => {
                const vh = window.innerHeight || 900;
                const center = vh / 2;
                const isVis = (el) => {
                    if (!el) return false;
                    const r = el.getBoundingClientRect();
                    return r.width >= 10 && r.height >= 10 && r.bottom > 0 && r.top < vh;
                };
                const candidates = [];
                for (const s of ['[data-e2e="like-icon"]', '[data-e2e="browse-like-icon"]', 'button[aria-label*="Like" i]', 'button[aria-label*="Me gusta" i]']) {
                    for (const el of document.querySelectorAll(s)) {
                        const btn = el.closest('button') || el;
                        if (!isVis(btn)) continue;
                        const r = btn.getBoundingClientRect();
                        candidates.push({ btn, dist: Math.abs((r.top + r.bottom) / 2 - center), r });
                    }
                }
                if (!candidates.length) return { status: 'not_found' };
                candidates.sort((a, b) => a.dist - b.dist);
                const { btn, r } = candidates[0];
                const ariaPressed = (btn.getAttribute('aria-pressed') || '').toLowerCase();
                const ariaLabel = (btn.getAttribute('aria-label') || '').toLowerCase();
                if (ariaPressed === 'true' || ariaLabel.includes('unlike') || ariaLabel.includes('quitar me gusta')) {
                    return { status: 'already_liked' };
                }
                const svg = btn.querySelector('svg');
                if (svg) {
                    const fill = (svg.getAttribute('fill') || getComputedStyle(svg).color || '').toLowerCase();
                    if (fill.includes('fe2c55') || fill.includes('254, 44, 85') || fill.includes('ff3b5c')) {
                        return { status: 'already_liked' };
                    }
                }
                return { status: 'ready', x: r.left + r.width / 2, y: r.top + r.height / 2 };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    match info.get("status").and_then(Value::as_str) {
        Some("ready") => {
            if let (Some(x), Some(y)) = (
                info.get("x").and_then(Value::as_f64),
                info.get("y").and_then(Value::as_f64),
            ) {
                mouse.click_at(tab, x, y).await;
                let ms = rand::thread_rng().gen_range(350..=750);
                tokio::time::sleep(Duration::from_millis(ms)).await;
                return "liked";
            }
            "not_found"
        }
        Some("already_liked") => "already_liked",
        _ => "not_found",
    }
}

async fn try_bookmark_current_video(tab: &CdpTab, mouse: &mut MouseTracker) -> &'static str {
    let info = tab
        .evaluate(
            r#"(() => {
                const vh = window.innerHeight || 900;
                const center = vh / 2;
                const isVis = (el) => {
                    if (!el) return false;
                    const r = el.getBoundingClientRect();
                    return r.width >= 10 && r.height >= 10 && r.bottom > 0 && r.top < vh;
                };
                const candidates = [];
                for (const s of ['[data-e2e="undefined-icon"]', '[data-e2e="collect-icon"]', '[data-e2e="bookmark-icon"]', 'button[aria-label*="Favorites" i]', 'button[aria-label*="Favoritos" i]', 'button[aria-label*="Bookmark" i]', 'button[aria-label*="Guardar" i]']) {
                    for (const el of document.querySelectorAll(s)) {
                        const btn = el.closest('button') || el;
                        if (!isVis(btn)) continue;
                        const aria = (btn.getAttribute('aria-label') || '').toLowerCase();
                        if (s === '[data-e2e="undefined-icon"]' && !(aria.includes('favorit') || aria.includes('bookmark') || aria.includes('guardar'))) continue;
                        const r = btn.getBoundingClientRect();
                        candidates.push({ btn, dist: Math.abs((r.top + r.bottom) / 2 - center), r });
                    }
                }
                if (!candidates.length) return { status: 'not_found' };
                candidates.sort((a, b) => a.dist - b.dist);
                const { btn, r } = candidates[0];
                const ariaPressed = (btn.getAttribute('aria-pressed') || '').toLowerCase();
                const ariaLabel = (btn.getAttribute('aria-label') || '').toLowerCase();
                if (ariaPressed === 'true' || ariaLabel.includes('remove from') || ariaLabel.includes('quitar de')) {
                    return { status: 'already_bookmarked' };
                }
                return { status: 'ready', x: r.left + r.width / 2, y: r.top + r.height / 2 };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    match info.get("status").and_then(Value::as_str) {
        Some("ready") => {
            if let (Some(x), Some(y)) = (
                info.get("x").and_then(Value::as_f64),
                info.get("y").and_then(Value::as_f64),
            ) {
                mouse.click_at(tab, x, y).await;
                let ms = rand::thread_rng().gen_range(400..=850);
                tokio::time::sleep(Duration::from_millis(ms)).await;
                return "bookmarked";
            }
            "not_found"
        }
        Some("already_bookmarked") => "already_bookmarked",
        _ => "not_found",
    }
}

async fn open_comments_drawer(tab: &CdpTab, mouse: &mut MouseTracker) -> (bool, bool) {
    let already = tab
        .evaluate_bool(
            r#"(() => {
                const el = document.querySelector('[data-e2e="comment-input"], [data-e2e="comment-level-1"], div[class*="DivCommentListContainer"]');
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width >= 60 && r.height >= 20;
            })()"#,
        )
        .await;
    if already {
        return (true, false);
    }

    let pos = tab
        .evaluate(
            r#"(() => {
                const vh = window.innerHeight || 900;
                const center = vh / 2;
                const isVis = (el) => {
                    if (!el) return false;
                    const r = el.getBoundingClientRect();
                    return r.width >= 10 && r.height >= 10 && r.bottom > 0 && r.top < vh;
                };
                const candidates = [];
                for (const s of ['[data-e2e="comment-icon"]', '[data-e2e="browse-comment-icon"]', 'button[aria-label*="comment" i]', 'button[aria-label*="comentario" i]']) {
                    for (const el of document.querySelectorAll(s)) {
                        const btn = el.closest('button') || el;
                        if (!isVis(btn)) continue;
                        const r = btn.getBoundingClientRect();
                        candidates.push({ dist: Math.abs((r.top + r.bottom) / 2 - center), r });
                    }
                }
                if (!candidates.length) return { found: false };
                candidates.sort((a, b) => a.dist - b.dist);
                const r = candidates[0].r;
                return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if pos.get("found").and_then(Value::as_bool) != Some(true) {
        return (false, false);
    }
    if let (Some(x), Some(y)) = (
        pos.get("x").and_then(Value::as_f64),
        pos.get("y").and_then(Value::as_f64),
    ) {
        mouse.click_at(tab, x, y).await;
        let ms = rand::thread_rng().gen_range(1300..=2300);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        return (true, true);
    }
    (false, false)
}

async fn close_comments_drawer(tab: &CdpTab, mouse: &mut MouseTracker) {
    let pos = tab
        .evaluate(
            r#"(() => {
                for (const s of ['[data-e2e="browse-close"]', 'button[aria-label*="Close" i]', 'button[aria-label*="Cerrar" i]']) {
                    const el = document.querySelector(s);
                    if (!el) continue;
                    const r = el.getBoundingClientRect();
                    if (r.width >= 10 && r.height >= 10) {
                        return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
                    }
                }
                return { found: false };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if pos.get("found").and_then(Value::as_bool) == Some(true)
        && let (Some(x), Some(y)) = (
            pos.get("x").and_then(Value::as_f64),
            pos.get("y").and_then(Value::as_f64),
        )
    {
        mouse.click_at(tab, x, y).await;
    } else {
        let _ = tab.press_key("Escape", "Escape", Some(27)).await;
    }
    let ms = rand::thread_rng().gen_range(400..=800);
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

async fn read_comments_organically(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    deadline: Instant,
) -> bool {
    if Instant::now() + Duration::from_secs(8) >= deadline {
        return false;
    }
    let (visible, opened) = open_comments_drawer(tab, mouse).await;
    if !visible {
        return false;
    }

    let panel_xy = tab
        .evaluate(
            r#"(() => {
                const el = document.querySelector('div[class*="DivCommentListContainer"], [data-e2e="comment-list"], [data-e2e="comment-level-1"]');
                if (!el) return { x: 1050, y: 450 };
                const r = el.getBoundingClientRect();
                return { x: r.left + r.width / 2, y: Math.min(720, r.top + r.height / 2) };
            })()"#,
        )
        .await
        .unwrap_or_else(|_| json!({ "x": 1050.0, "y": 450.0 }));
    let px = panel_xy.get("x").and_then(Value::as_f64).unwrap_or(1050.0);
    let py = panel_xy.get("y").and_then(Value::as_f64).unwrap_or(450.0);

    let read_secs = rand::thread_rng().gen_range(6.0..=14.0);
    let read_end = (Instant::now() + Duration::from_secs_f64(read_secs))
        .min(deadline.checked_sub(Duration::from_secs(2)).unwrap_or(deadline));
    while Instant::now() < read_end {
        let (dy, steps, wait_s) = {
            let mut rng = rand::thread_rng();
            (
                rng.gen_range(180.0..=380.0),
                rng.gen_range(3..=5),
                rng.gen_range(1.8..=3.8),
            )
        };
        eased_wheel_scroll(tab, mouse, dy, Some(steps), Some((px, py))).await;
        let rem = read_end.saturating_duration_since(Instant::now());
        if rem <= Duration::from_millis(200) {
            break;
        }
        tokio::time::sleep(rem.min(Duration::from_secs_f64(wait_s))).await;
    }

    if opened {
        close_comments_drawer(tab, mouse).await;
    }
    true
}

async fn try_comment_current_video(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    comment_text: &str,
) -> &'static str {
    let (visible, opened) = open_comments_drawer(tab, mouse).await;
    if !visible {
        return "skipped";
    }

    let input_pos = tab
        .evaluate(
            r#"(() => {
                const vh = window.innerHeight || 900;
                const isVis = (el) => {
                    if (!el) return false;
                    const r = el.getBoundingClientRect();
                    return r.width >= 40 && r.height >= 16 && r.bottom > 0 && r.top < vh;
                };
                for (const s of ['[data-e2e="comment-input"] [contenteditable="true"]', '[data-e2e="comment-input"] div[role="textbox"]', '[data-e2e="comment-input"]', 'div[contenteditable="true"][aria-label*="comment" i]', 'div[contenteditable="true"][aria-label*="comentario" i]']) {
                    const el = document.querySelector(s);
                    if (isVis(el)) {
                        const r = el.getBoundingClientRect();
                        return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
                    }
                }
                return { found: false };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if input_pos.get("found").and_then(Value::as_bool) != Some(true) {
        if opened {
            close_comments_drawer(tab, mouse).await;
        }
        return "skipped";
    }

    if let (Some(x), Some(y)) = (
        input_pos.get("x").and_then(Value::as_f64),
        input_pos.get("y").and_then(Value::as_f64),
    ) {
        mouse.click_at(tab, x, y).await;
        let ms = rand::thread_rng().gen_range(400..=850);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        human_type_text(tab, comment_text, false).await;
        let ms2 = rand::thread_rng().gen_range(500..=1100);
        tokio::time::sleep(Duration::from_millis(ms2)).await;

        let post_btn = tab
            .evaluate(
                r#"(() => {
                    const el = document.querySelector('[data-e2e="comment-post"]');
                    if (!el) return { found: false };
                    const r = el.getBoundingClientRect();
                    if (r.width < 10 || r.height < 10) return { found: false };
                    if (el.getAttribute('aria-disabled') === 'true' || el.disabled) return { found: false };
                    return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
                })()"#,
            )
            .await
            .unwrap_or(Value::Null);

        if post_btn.get("found").and_then(Value::as_bool) == Some(true)
            && let (Some(px), Some(py)) = (
                post_btn.get("x").and_then(Value::as_f64),
                post_btn.get("y").and_then(Value::as_f64),
            )
        {
            mouse.click_at(tab, px, py).await;
        } else {
            let _ = tab.press_key("Enter", "Enter", Some(13)).await;
        }

        let ms3 = rand::thread_rng().gen_range(1300..=2300);
        tokio::time::sleep(Duration::from_millis(ms3)).await;
        if opened {
            close_comments_drawer(tab, mouse).await;
        }
        return "posted";
    }

    if opened {
        close_comments_drawer(tab, mouse).await;
    }
    "skipped"
}

async fn try_follow_profile(tab: &CdpTab, mouse: &mut MouseTracker) -> &'static str {
    let info = tab
        .evaluate(
            r#"(() => {
                const isVis = (el) => {
                    if (!el) return false;
                    const r = el.getBoundingClientRect();
                    return r.width >= 30 && r.height >= 16 && r.top >= 0 && r.top < 700;
                };
                for (const s of ['[data-e2e="follow-button"]', 'button[data-e2e="follow-button"]', 'button[aria-label*="Follow" i]', 'button[aria-label*="Seguir" i]']) {
                    const btn = document.querySelector(s);
                    if (!isVis(btn)) continue;
                    const txt = (btn.innerText || '').trim().toLowerCase();
                    if (txt.includes('following') || txt.includes('siguiendo') || txt.includes('friends') || txt.includes('amigos')) {
                        return { status: 'already_following' };
                    }
                    if (txt === 'follow' || txt === 'seguir' || txt.includes('follow back')) {
                        const r = btn.getBoundingClientRect();
                        return { status: 'ready', x: r.left + r.width / 2, y: r.top + r.height / 2 };
                    }
                }
                return { status: 'not_found' };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if info.get("status").and_then(Value::as_str) == Some("ready")
        && let (Some(x), Some(y)) = (
            info.get("x").and_then(Value::as_f64),
            info.get("y").and_then(Value::as_f64),
        )
    {
        mouse.click_at(tab, x, y).await;
        let ms = rand::thread_rng().gen_range(600..=1200);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        return "followed";
    }
    "not_found"
}

async fn submit_search_query(tab: &CdpTab, mouse: &mut MouseTracker, query: &str) -> &'static str {
    let inp = tab
        .evaluate(
            r#"(() => {
                for (const s of ['input[data-e2e="search-user-input"]', 'input[type="search"]', 'input[placeholder*="Search" i]', 'input[placeholder*="Buscar" i]']) {
                    const el = document.querySelector(s);
                    if (!el) continue;
                    const r = el.getBoundingClientRect();
                    if (r.width >= 80 && r.height >= 18 && r.top >= 0 && r.top < 200) {
                        return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
                    }
                }
                return { found: false };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if inp.get("found").and_then(Value::as_bool) == Some(true)
        && let (Some(x), Some(y)) = (
            inp.get("x").and_then(Value::as_f64),
            inp.get("y").and_then(Value::as_f64),
        )
    {
        mouse.click_at(tab, x, y).await;
        let ms = rand::thread_rng().gen_range(300..=600);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        let _ = tab
            .evaluate("document.execCommand('selectAll', false, null); document.execCommand('delete', false, null);")
            .await;
        let ms2 = rand::thread_rng().gen_range(150..=350);
        tokio::time::sleep(Duration::from_millis(ms2)).await;
        human_type_text(tab, query, true).await;
        let ms3 = rand::thread_rng().gen_range(400..=850);
        tokio::time::sleep(Duration::from_millis(ms3)).await;
        let _ = tab.press_key("Enter", "Enter", Some(13)).await;
        let ms4 = rand::thread_rng().gen_range(2600..=4200);
        tokio::time::sleep(Duration::from_millis(ms4)).await;
        if tab.current_url().await.to_ascii_lowercase().contains("/search") {
            return "search_bar";
        }
    }

    let encoded = utf8_percent_encode(query, NON_ALPHANUMERIC).to_string();
    let search_url = format!("https://www.tiktok.com/search/video?q={encoded}");
    let _ = tab.navigate(&search_url).await;
    let ms = rand::thread_rng().gen_range(2500..=4000);
    tokio::time::sleep(Duration::from_millis(ms)).await;
    "search_url"
}

async fn sleep_watching(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    dwell_sec: f64,
    deadline: Instant,
) -> f64 {
    let actual_start = Instant::now();
    let target_end = (actual_start + Duration::from_secs_f64(dwell_sec.max(1.0))).min(deadline);
    let mut did_jitter = false;
    let mut checked_play = false;

    loop {
        let now = Instant::now();
        if now + Duration::from_millis(120) >= target_end {
            break;
        }
        let rem = target_end.saturating_duration_since(now);
        let chunk_s = rand::thread_rng().gen_range(2.2..=5.2);
        tokio::time::sleep(rem.min(Duration::from_secs_f64(chunk_s))).await;

        let elapsed = actual_start.elapsed().as_secs_f64();
        if !checked_play && elapsed >= 2.0 {
            ensure_video_playing(tab, mouse).await;
            checked_play = true;
        }
        if !did_jitter && elapsed >= 4.5 && rand::thread_rng().r#gen::<f64>() < 0.50 {
            mouse.jitter(tab).await;
            did_jitter = true;
        }
    }
    (actual_start.elapsed().as_secs_f64() * 10.0).round() / 10.0
}

async fn guard_abort(
    tab: &CdpTab,
    state: &mut WarmupState,
    stage: &str,
) -> Option<(&'static str, String)> {
    if detect_captcha(tab).await {
        state.captcha_hit = true;
        state.actions_log.push(format!("captcha_detected:{stage}"));
        return Some((
            "captcha_required",
            format!("CAPTCHA detectado en {stage}. Abortando limpiamente sin evadir."),
        ));
    }
    if is_login_wall(tab).await {
        state.auth_expired = true;
        state
            .actions_log
            .push(format!("login_wall_detected:{stage}"));
        return Some((
            "auth_expired",
            format!("Sesión expirada o login wall detectado en {stage}."),
        ));
    }
    None
}

/// Run a complete organic TikTok account warm-up session via direct stealth CDP.
pub async fn run_warmup(cfg: WarmupConfig) -> WarmupResult {
    let hard_cap = Duration::from_secs(cfg.duration_sec + 55);
    let handle_fallback = cfg.handle.clone();
    let intensity_fallback = cfg.intensity;
    match tokio::time::timeout(hard_cap, run_warmup_inner(cfg)).await {
        Ok(res) => res,
        Err(_) => {
            let mut st = WarmupState::new(handle_fallback, intensity_fallback);
            st.warn("session_hard_timeout");
            st.into_result(true, "timeout", "")
        }
    }
}

async fn run_warmup_inner(cfg: WarmupConfig) -> WarmupResult {
    let mut state = WarmupState::new(cfg.handle.clone(), cfg.intensity);
    let prof = cfg.intensity.profile();

    let loaded = match load_tiktok_cookies(&cfg.cookies_path) {
        Ok(c) => c,
        Err(e) => {
            return state.into_result(false, "cookies_error", format!("Error cargando cookies: {e}"));
        }
    };
    if !loaded.has_auth {
        state.auth_expired = true;
        state.actions_log.push("auth_cookies_missing".into());
        return state.into_result(
            false,
            "auth_expired",
            "Las cookies no contienen tokens de sesión de TikTok (sessionid/sid_tt).",
        );
    }

    let (tz, locale) = browser_tz_locale_for_cookies(&loaded.cookies);
    let budget = Duration::from_secs(cfg.duration_sec.clamp(15, MAX_DURATION_SEC));
    let soft_deadline = state.started_at + budget;
    let hard_deadline = soft_deadline + Duration::from_secs(45);
    let mut mouse = MouseTracker::default();

    info!(
        handle = %cfg.handle,
        niche = cfg.niche,
        intensity = cfg.intensity.as_str(),
        budget_sec = cfg.duration_sec,
        dry_run = cfg.dry_run,
        "Starting TikTok warm-up session (Rust CDP)"
    );

    let browser = match StealthBrowser::launch(CdpBrowserOptions {
        cookies: loaded.cookies,
        timezone_id: Some(tz.to_string()),
        locale: Some(locale.to_string()),
        width: 1366,
        height: 900,
        ..Default::default()
    })
    .await
    {
        Ok(b) => b,
        Err(e) => {
            state.actions_log.push("exception:BrowserLaunch".into());
            return state.into_result(false, "runtime_error", e.to_string());
        }
    };

    let tab = browser.tab();
    if let Err(e) = tab.navigate(FORYOU_URL).await {
        let _ = browser.close().await;
        return state.into_result(false, "runtime_error", e.to_string());
    }
    let init_wait = rand::thread_rng().gen_range(3000..=4500);
    tokio::time::sleep(Duration::from_millis(init_wait)).await;
    dismiss_benign_overlays(tab).await;

    if let Some((code, msg)) = guard_abort(tab, &mut state, "init").await {
        let _ = browser.close().await;
        return state.into_result(false, code, msg);
    }

    let init_url = tab.current_url().await;
    state.actions_log.push(format!("session_ready:url={init_url}"));

    if cfg.dry_run {
        let (_desc, author) = get_active_video_meta(tab).await;
        let (fyp_planned, planned_queries) = {
            let mut rng = rand::thread_rng();
            let fyp = rng.gen_range(prof.fyp_min..=prof.fyp_max);
            let mut q = niche_queries(cfg.niche).to_vec();
            q.shuffle(&mut rng);
            q.truncate(cfg.max_searches.min(q.len()));
            (fyp, q)
        };
        state.actions_log.push(format!(
            "dry_run_plan:budget={}s,fyp_videos={},max_likes={},max_bookmarks={},max_comments={},max_follows={},searches={:?},first_author=@{}",
            cfg.duration_sec,
            fyp_planned,
            cfg.max_likes,
            cfg.max_bookmarks,
            cfg.max_comments,
            cfg.max_follows,
            planned_queries,
            if author.is_empty() { "unknown" } else { &author }
        ));
        state.phases_completed.push("dry_run_verified".into());
        let _ = browser.close().await;
        return state.into_result(true, "dry_run", "");
    }

    // Distribute phase budgets
    let (fyp_ratio, search_ratio, profile_ratio, reverse_middle) = {
        let mut rng = rand::thread_rng();
        (
            rng.gen_range(0.50..=0.60),
            if cfg.max_searches > 0 {
                rng.gen_range(0.20..=0.28)
            } else {
                0.0
            },
            rng.gen_range(0.10..=0.16),
            rng.r#gen::<f64>() < 0.45,
        )
    };
    let budget_f = cfg.duration_sec as f64;
    let fyp_budget = Duration::from_secs_f64(budget_f * fyp_ratio);
    let search_budget = Duration::from_secs_f64(budget_f * search_ratio);
    let profile_budget = Duration::from_secs_f64(budget_f * profile_ratio);
    let wind_down_budget = Duration::from_secs_f64(
        (budget_f * (1.0 - fyp_ratio - search_ratio - profile_ratio)).max(18.0),
    );

    // Phase 1: FYP Immersion
    let fyp_deadline = (Instant::now() + fyp_budget)
        .min(soft_deadline.checked_sub(Duration::from_secs(25)).unwrap_or(soft_deadline));
    if let Some((code, msg)) = run_phase_fyp(
        tab,
        &mut mouse,
        &cfg,
        prof,
        &mut state,
        fyp_deadline,
        hard_deadline,
        prof.fyp_min,
        prof.fyp_max,
        "fyp_immersion",
    )
    .await
    {
        let _ = browser.close().await;
        return state.into_result(false, code, msg);
    }

    // Phase 2: Search & Profile Browse (randomized order)
    let mut middle = ["organic_search", "profile_browse"];
    if reverse_middle {
        middle.reverse();
    }
    for phase_name in middle {
        if Instant::now() + Duration::from_secs(18) >= soft_deadline {
            break;
        }
        if phase_name == "organic_search" && search_budget > Duration::ZERO {
            let dl = (Instant::now() + search_budget)
                .min(soft_deadline.checked_sub(Duration::from_secs(12)).unwrap_or(soft_deadline));
            if let Some((code, msg)) =
                run_phase_search(tab, &mut mouse, &cfg, prof, &mut state, dl, hard_deadline).await
            {
                let _ = browser.close().await;
                return state.into_result(false, code, msg);
            }
        } else if phase_name == "profile_browse" {
            let dl = (Instant::now() + profile_budget)
                .min(soft_deadline.checked_sub(Duration::from_secs(10)).unwrap_or(soft_deadline));
            if let Some((code, msg)) =
                run_phase_profile(tab, &mut mouse, &cfg, prof, &mut state, dl, hard_deadline).await
            {
                let _ = browser.close().await;
                return state.into_result(false, code, msg);
            }
        }
    }

    // Phase 3: Wind-down on FYP
    if Instant::now() + Duration::from_secs(12) < soft_deadline {
        let dl = (Instant::now() + wind_down_budget)
            .min(hard_deadline.checked_sub(Duration::from_secs(4)).unwrap_or(hard_deadline));
        if let Some((code, msg)) = run_phase_fyp(
            tab,
            &mut mouse,
            &cfg,
            prof,
            &mut state,
            dl,
            hard_deadline,
            1,
            2,
            "wind_down",
        )
        .await
        {
            let _ = browser.close().await;
            return state.into_result(false, code, msg);
        }
    }

    let _ = browser.close().await;
    state.into_result(true, "ok", "")
}

#[allow(clippy::too_many_arguments)]
async fn run_phase_fyp(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    cfg: &WarmupConfig,
    prof: IntensityProfile,
    state: &mut WarmupState,
    phase_deadline: Instant,
    hard_deadline: Instant,
    target_min: usize,
    target_max: usize,
    tag: &str,
) -> Option<(&'static str, String)> {
    if !tab.current_url().await.to_ascii_lowercase().contains("/foryou") {
        if let Err(e) = tab.navigate(FORYOU_URL).await {
            state.warn(format!("{tag}_nav_err:{e}"));
            return None;
        }
        let ms = rand::thread_rng().gen_range(2500..=4000);
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    let (fyp_target, comment_reads_target) = {
        let mut rng = rand::thread_rng();
        let fyp = rng.gen_range(target_min..=target_max.max(target_min));
        let cr = if tag == "fyp_immersion" {
            rng.gen_range(prof.comment_read_target.0..=prof.comment_read_target.1)
        } else {
            0
        };
        (fyp, cr)
    };

    let mut consecutive_likes = 0usize;
    let effective_deadline = phase_deadline.min(hard_deadline);

    for idx in 0..fyp_target {
        if Instant::now() + Duration::from_secs(3) >= effective_deadline {
            break;
        }
        if let Some(abort) = guard_abort(tab, state, &format!("{tag}_{}", idx + 1)).await {
            return Some(abort);
        }
        dismiss_benign_overlays(tab).await;

        let (desc, author) = get_active_video_meta(tab).await;
        if !author.is_empty() && !author.eq_ignore_ascii_case(&cfg.handle) {
            let href = format!("https://www.tiktok.com/@{author}");
            if !state.candidate_profile_hrefs.contains(&href) {
                state.candidate_profile_hrefs.push(href);
            }
        }

        let (bucket, planned_dwell) = if tag == "wind_down" {
            (DwellBucket::WindDown, rand::thread_rng().gen_range(8.0..=20.0))
        } else {
            sample_human_dwell(&mut rand::thread_rng())
        };

        let watched_sec = sleep_watching(tab, mouse, planned_dwell, effective_deadline).await;
        state.videos_watched += 1;
        state.watch_durations.push(watched_sec);
        state.actions_log.push(format!(
            "{tag}_watch:{}:bucket={}:sec={watched_sec}:author=@{}",
            idx + 1,
            bucket.as_str(),
            if author.is_empty() { "unknown" } else { &author }
        ));

        // Organic comment reading (without posting)
        let want_read = tag == "fyp_immersion"
            && state.comments_read < comment_reads_target
            && (bucket == DwellBucket::CommentLoop
                || (watched_sec >= 12.0 && rand::thread_rng().r#gen::<f64>() < 0.30))
            && Instant::now() + Duration::from_secs(10) < effective_deadline;
        if want_read && read_comments_organically(tab, mouse, effective_deadline).await {
            state.comments_read += 1;
            state.actions_log.push(format!("{tag}_comments_read:{}", idx + 1));
        }

        // Selective like: never <6s, never >2 consecutive
        let mut liked_this = false;
        if watched_sec >= 6.0
            && consecutive_likes < 2
            && state.likes_given < cfg.max_likes
            && rand::thread_rng().r#gen::<f64>() < prof.like_prob
            && Instant::now() + Duration::from_secs(6) < hard_deadline
        {
            match try_like_current_video(tab, mouse).await {
                "liked" => {
                    state.likes_given += 1;
                    consecutive_likes += 1;
                    liked_this = true;
                    state.actions_log.push(format!("{tag}_like:{}", idx + 1));
                }
                "already_liked" => {
                    state
                        .actions_log
                        .push(format!("{tag}_like_already:{}", idx + 1));
                }
                _ => {}
            }
        }
        if !liked_this {
            consecutive_likes = 0;
        }

        // Selective bookmark (>= 10s)
        if tag == "fyp_immersion"
            && watched_sec >= 10.0
            && state.bookmarks_given < cfg.max_bookmarks
            && rand::thread_rng().r#gen::<f64>() < prof.bookmark_prob
            && Instant::now() + Duration::from_secs(6) < hard_deadline
            && try_bookmark_current_video(tab, mouse).await == "bookmarked"
        {
            state.bookmarks_given += 1;
            state.actions_log.push(format!("{tag}_bookmark:{}", idx + 1));
        }

        // Contextual low-volume comment (>= 15s)
        if tag == "fyp_immersion"
            && watched_sec >= 15.0
            && state.comments_posted < cfg.max_comments
            && rand::thread_rng().r#gen::<f64>() < prof.comment_prob
            && Instant::now() + Duration::from_secs(16) < hard_deadline
        {
            let comment_txt = select_comment(cfg.niche, &desc, &mut state.used_comments).await;
            if try_comment_current_video(tab, mouse, &comment_txt).await == "posted" {
                state.comments_posted += 1;
                let preview: String = comment_txt.chars().take(40).collect();
                state
                    .actions_log
                    .push(format!("{tag}_comment:{}:{preview}", idx + 1));
            } else {
                state
                    .actions_log
                    .push(format!("{tag}_comment_skipped:{}", idx + 1));
            }
        }

        // Advance to next video
        if idx + 1 < fyp_target && Instant::now() + Duration::from_secs(3) < effective_deadline {
            let nav_mode = advance_next_video(tab, mouse).await;
            state.actions_log.push(format!("{tag}_next:{nav_mode}"));
            let ms = rand::thread_rng().gen_range(1000..=2300);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
    }

    if !state.phases_completed.iter().any(|p| p == tag) {
        state.phases_completed.push(tag.to_string());
    }
    None
}

async fn run_phase_search(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    cfg: &WarmupConfig,
    prof: IntensityProfile,
    state: &mut WarmupState,
    phase_deadline: Instant,
    hard_deadline: Instant,
) -> Option<(&'static str, String)> {
    let effective_deadline = phase_deadline.min(hard_deadline);
    if cfg.max_searches == 0 || Instant::now() + Duration::from_secs(20) >= effective_deadline {
        return None;
    }

    let queries: Vec<&str> = {
        let mut q = niche_queries(cfg.niche).to_vec();
        q.shuffle(&mut rand::thread_rng());
        q.truncate(cfg.max_searches);
        q
    };

    for (q_idx, query) in queries.into_iter().enumerate() {
        if Instant::now() + Duration::from_secs(18) >= effective_deadline {
            break;
        }
        let mode = submit_search_query(tab, mouse, query).await;
        dismiss_benign_overlays(tab).await;
        if let Some(abort) = guard_abort(tab, state, &format!("search_{}", q_idx + 1)).await {
            return Some(abort);
        }
        state.searches_done += 1;
        state.actions_log.push(format!("search:{mode}:{query}"));

        let scroll_iters = rand::thread_rng().gen_range(1..=3);
        for _ in 0..scroll_iters {
            let dy = rand::thread_rng().gen_range(280.0..=560.0);
            eased_wheel_scroll(tab, mouse, dy, None, None).await;
            let ms = rand::thread_rng().gen_range(1100..=2500);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }

        let links_val = tab
            .evaluate(
                r#"(() => {
                    const out = [];
                    const seen = new Set();
                    for (const a of document.querySelectorAll('[data-e2e="search_video-item"] a[href*="/video/"], a[href*="/video/"]')) {
                        const href = a.href || a.getAttribute('href') || '';
                        if (!href.includes('/video/')) continue;
                        const clean = href.split('?')[0];
                        if (!seen.has(clean)) { seen.add(clean); out.push(clean); }
                        if (out.length >= 8) break;
                    }
                    return out;
                })()"#,
            )
            .await
            .unwrap_or(Value::Null);

        let mut video_links: Vec<String> = links_val
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        if video_links.is_empty() {
            state.warn(format!("search_no_videos:{query}"));
            continue;
        }

        let vids_to_watch = {
            let mut rng = rand::thread_rng();
            video_links.shuffle(&mut rng);
            if q_idx > 0 {
                1
            } else {
                rng.gen_range(prof.search_videos_range.0..=prof.search_videos_range.1)
            }
        };

        for v_url in video_links.into_iter().take(vids_to_watch) {
            if Instant::now() + Duration::from_secs(14) >= effective_deadline {
                break;
            }
            if let Err(e) = tab.navigate(&v_url).await {
                state.warn(format!("search_vid_nav_err:{e}"));
                continue;
            }
            let ms = rand::thread_rng().gen_range(2000..=3300);
            tokio::time::sleep(Duration::from_millis(ms)).await;
            dismiss_benign_overlays(tab).await;

            if let Some(abort) = guard_abort(tab, state, "search_video").await {
                return Some(abort);
            }

            if let Some(after) = v_url.split("/@").nth(1) {
                let auth = after.split(&['/', '?', '#'][..]).next().unwrap_or_default();
                if !auth.is_empty() && !auth.eq_ignore_ascii_case(&cfg.handle) {
                    let href = format!("https://www.tiktok.com/@{auth}");
                    if !state.candidate_profile_hrefs.contains(&href) {
                        state.candidate_profile_hrefs.push(href);
                    }
                }
            }

            let dwell = rand::thread_rng().gen_range(18.0..=50.0);
            let dl = effective_deadline
                .checked_sub(Duration::from_secs(4))
                .unwrap_or(effective_deadline);
            let watched_sec = sleep_watching(tab, mouse, dwell, dl).await;
            state.videos_watched += 1;
            state.watch_durations.push(watched_sec);
            state
                .actions_log
                .push(format!("search_video_watch:sec={watched_sec}"));

            if watched_sec >= 14.0
                && rand::thread_rng().r#gen::<f64>() < 0.35
                && Instant::now() + Duration::from_secs(10) < hard_deadline
                && read_comments_organically(tab, mouse, effective_deadline).await
            {
                state.comments_read += 1;
                state.actions_log.push("search_video_comments_read".into());
            }

            if watched_sec >= 8.0
                && state.likes_given < cfg.max_likes
                && rand::thread_rng().r#gen::<f64>() < prof.like_prob
                && Instant::now() + Duration::from_secs(6) < hard_deadline
                && try_like_current_video(tab, mouse).await == "liked"
            {
                state.likes_given += 1;
                state.actions_log.push("search_video_like".into());
            }

            if watched_sec >= 12.0
                && state.bookmarks_given < cfg.max_bookmarks
                && rand::thread_rng().r#gen::<f64>() < prof.bookmark_prob
                && Instant::now() + Duration::from_secs(6) < hard_deadline
                && try_bookmark_current_video(tab, mouse).await == "bookmarked"
            {
                state.bookmarks_given += 1;
                state.actions_log.push("search_video_bookmark".into());
            }
        }
    }

    if !state.phases_completed.iter().any(|p| p == "organic_search") {
        state.phases_completed.push("organic_search".into());
    }
    None
}

async fn run_phase_profile(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    cfg: &WarmupConfig,
    prof: IntensityProfile,
    state: &mut WarmupState,
    phase_deadline: Instant,
    hard_deadline: Instant,
) -> Option<(&'static str, String)> {
    let effective_deadline = phase_deadline.min(hard_deadline);
    if state.candidate_profile_hrefs.is_empty()
        || Instant::now() + Duration::from_secs(16) >= effective_deadline
    {
        return None;
    }

    let chosen_profiles: Vec<String> = {
        let mut rng = rand::thread_rng();
        let target = rng
            .gen_range(prof.profiles_range.0..=prof.profiles_range.1)
            .min(state.candidate_profile_hrefs.len());
        let mut pool = state.candidate_profile_hrefs.clone();
        pool.shuffle(&mut rng);
        pool.truncate(target);
        pool
    };

    for prof_url in chosen_profiles {
        if Instant::now() + Duration::from_secs(14) >= effective_deadline {
            break;
        }
        if let Err(e) = tab.navigate(&prof_url).await {
            state.warn(format!("profile_nav_err:{e}"));
            continue;
        }
        let ms = rand::thread_rng().gen_range(2200..=3400);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        dismiss_benign_overlays(tab).await;

        if let Some(abort) = guard_abort(tab, state, "profile_browse").await {
            return Some(abort);
        }

        state.profiles_visited += 1;
        let handle_slug = prof_url.rsplit('/').next().unwrap_or("profile");
        state.actions_log.push(format!("profile_visit:{handle_slug}"));

        let grid_secs = rand::thread_rng().gen_range(4.0..=8.0);
        let grid_end = (Instant::now() + Duration::from_secs_f64(grid_secs))
            .min(effective_deadline.checked_sub(Duration::from_secs(8)).unwrap_or(effective_deadline));
        while Instant::now() < grid_end {
            let dy = rand::thread_rng().gen_range(240.0..=480.0);
            eased_wheel_scroll(tab, mouse, dy, None, None).await;
            let ms = rand::thread_rng().gen_range(1400..=2800);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }

        if state.follows_given < cfg.max_follows
            && prof.follow_prob > 0.0
            && rand::thread_rng().r#gen::<f64>() < prof.follow_prob
            && Instant::now() + Duration::from_secs(10) < hard_deadline
            && try_follow_profile(tab, mouse).await == "followed"
        {
            state.follows_given += 1;
            state
                .actions_log
                .push(format!("profile_follow:{handle_slug}"));
        }

        if Instant::now() + Duration::from_secs(12) < effective_deadline {
            let vids_val = tab
                .evaluate(
                    r#"(() => {
                        const out = [];
                        for (const a of document.querySelectorAll('[data-e2e="user-post-item"] a[href*="/video/"], a[href*="/video/"]')) {
                            const h = a.href || a.getAttribute('href') || '';
                            if (h.includes('/video/')) out.push(h.split('?')[0]);
                            if (out.length >= 4) break;
                        }
                        return out;
                    })()"#,
                )
                .await
                .unwrap_or(Value::Null);

            let picked = vids_val
                .as_array()
                .and_then(|arr| arr.choose(&mut rand::thread_rng()))
                .and_then(Value::as_str)
                .map(str::to_string);

            if let Some(vid_url) = picked {
                if let Err(e) = tab.navigate(&vid_url).await {
                    state.warn(format!("profile_vid_err:{e}"));
                } else {
                    let ms = rand::thread_rng().gen_range(1800..=2800);
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    if let Some(abort) = guard_abort(tab, state, "profile_video").await {
                        return Some(abort);
                    }
                    let dwell = rand::thread_rng().gen_range(10.0..=24.0);
                    let dl = effective_deadline
                        .checked_sub(Duration::from_secs(3))
                        .unwrap_or(effective_deadline);
                    let w_sec = sleep_watching(tab, mouse, dwell, dl).await;
                    state.videos_watched += 1;
                    state.watch_durations.push(w_sec);
                    state
                        .actions_log
                        .push(format!("profile_video_watch:{handle_slug}:sec={w_sec}"));
                }
            }
        }
    }

    if !state.phases_completed.iter().any(|p| p == "profile_browse") {
        state.phases_completed.push("profile_browse".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn test_niche_normalization_and_comment_filter() {
        assert_eq!(normalize_niche("novelas chinas"), "cdrama");
        assert_eq!(normalize_niche("Roblox Clips"), "gaming");
        assert_eq!(normalize_niche("cocina"), "general");

        assert!(is_forbidden_comment("Sígeme en mi perfil https://x.com"));
        assert!(!is_forbidden_comment("Qué giro tan bueno 😂"));
    }

    #[test]
    fn test_human_dwell_bezier_and_wheel_pacing() {
        let mut rng = StdRng::seed_from_u64(42);
        for _ in 0..50 {
            let (bucket, sec) = sample_human_dwell(&mut rng);
            match bucket {
                DwellBucket::QuickSkip => assert!((2.2..=6.5).contains(&sec)),
                DwellBucket::Medium => assert!((10.0..=28.0).contains(&sec)),
                DwellBucket::Deep => assert!((30.0..=65.0).contains(&sec)),
                DwellBucket::CommentLoop => assert!((12.0..=24.0).contains(&sec)),
                DwellBucket::WindDown => unreachable!(),
            }
        }

        let path = compute_bezier_path(&mut rng, 200.0, 200.0, 900.0, 600.0);
        assert!((6..=22).contains(&path.len()));
        for &(x, y) in &path {
            assert!((8.0..=1356.0).contains(&x));
            assert!((8.0..=892.0).contains(&y));
        }

        let deltas = compute_wheel_deltas(&mut rng, 500.0, 5);
        assert_eq!(deltas.len(), 5);
        let sum: f64 = deltas.iter().sum();
        assert!((400.0..=600.0).contains(&sum));
    }

    #[test]
    fn test_warmup_cli_args_p9x_vpnd_contract() {
        let args = WarmupCliArgs::try_parse_from([
            "tiktok-warmup",
            "--cookies",
            "/home/hades/Proyectos/Projecto-9x/tiktok/accounts/acc1/cookies.json",
            "--handle",
            "@mi_cuenta",
            "--niche",
            "cdrama",
            "--intensity",
            "revive",
            "--duration-sec",
            "420",
            "--max-likes",
            "6",
            "--max-comments",
            "2",
            "--max-bookmarks",
            "2",
            "--max-searches",
            "2",
            "--max-follows",
            "1",
            "--dry-run",
        ])
        .expect("parse vpnd warmup args");
        let cfg = WarmupConfig::from(args);
        assert_eq!(cfg.handle, "mi_cuenta");
        assert_eq!(cfg.niche, "cdrama");
        assert_eq!(cfg.intensity, WarmupIntensity::Revive);
        assert_eq!(cfg.duration_sec, 420);
        assert_eq!(cfg.max_likes, 6);
        assert!(cfg.dry_run);

        // Verify clamping when duration_sec exceeds MAX_DURATION_SEC
        let args_clamp = WarmupCliArgs::try_parse_from([
            "tiktok-warmup",
            "--cookies",
            "/tmp/c.json",
            "--handle",
            "acc",
            "--duration-sec",
            "9999",
        ])
        .unwrap();
        let cfg_clamp = WarmupConfig::from(args_clamp);
        assert_eq!(cfg_clamp.duration_sec, MAX_DURATION_SEC);
    }
}
