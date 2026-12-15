//! Native Rust TikTok Account Warm-Up & Revival runner via direct stealth CDP.
//!
//! Migrated 1:1 from `tiktok/tiktok_warmup.py`:
//! - Bimodal organic watch pacing (quick_skip, medium, deep, comment_loop)
//! - Smooth cubic Bézier mouse movement, sine-bell eased wheel scroll, human typing cadence
//! - 4 organic phases (FYP immersion, randomized search & profile browse, wind-down)
//! - Optional local LLM contextual comment generation with curated niche fallback
//! - Strict CLI-callable args matching `p9x-vpnd` (`POST /warmup`) contract.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rand::Rng;
use rand::seq::SliceRandom;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::info;

use crate::cdp::{CdpBrowserOptions, CdpCookieParam, CdpTab, StealthBrowser};
use crate::tiktok_uploader::{
    browser_tz_locale_for_route, is_captcha_text, load_tiktok_cookies,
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

pub const GENERAL_QUERIES_EN: &[&str] = &[
    "plot twist stories",
    "unexpected ending",
    "interesting facts",
    "short storytime",
    "viral moments",
    "satisfying clips",
    "wild plot twist",
    "daily curiosities",
];

pub const GENERAL_COMMENTS_EN: &[&str] = &[
    "Did not see that ending coming",
    "That plot twist was wild",
    "Watched this all the way through",
    "Actually really good clip",
    "Wait I need part 2 right now",
    "That timing was unreal",
    "Honestly made my day",
    "The reaction at the end got me",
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

pub fn niche_queries_for_locale(niche: &str, locale: &str) -> &'static [&'static str] {
    if locale.to_ascii_lowercase().starts_with("en") && normalize_niche(niche) == "general" {
        return GENERAL_QUERIES_EN;
    }
    niche_queries(niche)
}

pub fn niche_comments(niche: &str) -> &'static [&'static str] {
    match normalize_niche(niche) {
        "cdrama" => CDRAMA_COMMENTS,
        "gaming" => GAMING_COMMENTS,
        _ => GENERAL_COMMENTS,
    }
}

pub fn niche_comments_for_locale(niche: &str, locale: &str) -> &'static [&'static str] {
    if locale.to_ascii_lowercase().starts_with("en") {
        return GENERAL_COMMENTS_EN;
    }
    niche_comments(niche)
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
    locale: &str,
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
    let is_en = locale.to_ascii_lowercase().starts_with("en");
    let sys_prompt = if is_en {
        "You are a real TikTok viewer writing a casual reaction in English. 3 to 9 words. No hashtags, no links, no spam, no follow requests. Return only the comment text without quotes."
    } else {
        "Eres un espectador real en TikTok escribiendo una reacción casual en español. Entre 3 y 9 palabras. Cero hashtags, cero enlaces, cero spam, sin pedir seguidores. Devuelve únicamente el texto del comentario sin comillas."
    };
    let payload = json!({
        "model": "local",
        "messages": [
            {
                "role": "system",
                "content": sys_prompt
            },
            {
                "role": "user",
                "content": format!("Niche: {niche}. Video description: {snippet}\nNatural comment:")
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

async fn select_comment(
    niche: &str,
    locale: &str,
    video_desc: &str,
    used: &mut HashSet<String>,
) -> String {
    if let Some(llm_txt) = pick_comment_from_llm(video_desc, niche, locale, used).await {
        used.insert(llm_txt.clone());
        return llm_txt;
    }
    let pool = niche_comments_for_locale(niche, locale);
    let fallback_pool = if locale.to_ascii_lowercase().starts_with("en") {
        GENERAL_COMMENTS_EN
    } else {
        GENERAL_COMMENTS
    };
    let mut candidates: Vec<&str> = pool
        .iter()
        .copied()
        .filter(|c| !used.contains(*c))
        .collect();
    if candidates.is_empty() {
        candidates = fallback_pool
            .iter()
            .copied()
            .filter(|c| !used.contains(*c))
            .collect();
    }
    if candidates.is_empty() {
        candidates = fallback_pool.to_vec();
    }
    let chosen = candidates
        .choose(&mut rand::thread_rng())
        .copied()
        .unwrap_or(fallback_pool[0])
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
    pub require_vpn: bool,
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
            require_vpn: false,
        }
    }
}

/// Structured JSON output emitted by the warm-up runner (exact `tiktok_warmup.py` contract).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmupResult {
    pub ok: bool,
    pub run_id: String,
    pub requested_route: String,
    pub effective_route: Option<String>,
    pub interactions: InteractionMetrics,
    pub code: String,
    #[serde(skip_serializing)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captcha_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic_screenshot: Option<String>,
    pub auth_expired: bool,
    pub warnings: Vec<String>,
    pub actions_log: Vec<String>,
    pub error: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct InteractionMetrics {
    found: usize,
    attempted: usize,
    confirmed: usize,
    likes_attempted: usize,
    bookmarks_attempted: usize,
    comments_attempted: usize,
    follows_attempted: usize,
}

impl InteractionMetrics {
    fn record(&mut self, action: &str, outcome: &str, confirmed: &str) -> bool {
        let success = outcome == confirmed;
        let attempted = success || outcome == "unconfirmed";
        self.found += usize::from(attempted || outcome.starts_with("already_"));
        self.attempted += usize::from(attempted);
        self.confirmed += usize::from(success);
        let counter = match action {
            "like" => &mut self.likes_attempted,
            "bookmark" => &mut self.bookmarks_attempted,
            "comment" => &mut self.comments_attempted,
            "follow" => &mut self.follows_attempted,
            _ => unreachable!(),
        };
        *counter += usize::from(attempted);
        success
    }
}

struct WarmupState {
    started_at: Instant,
    run_id: String,
    requested_route: &'static str,
    effective_route: Option<&'static str>,
    session_locale: &'static str,
    interactions: InteractionMetrics,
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
    captcha_reason: Option<String>,
    diagnostic_screenshot: Option<String>,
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
            run_id: uuid::Uuid::new_v4().simple().to_string(),
            requested_route: "direct",
            effective_route: None,
            session_locale: "es-DO",
            interactions: InteractionMetrics::default(),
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
            captcha_reason: None,
            diagnostic_screenshot: None,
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
        self.warnings.push(s);
    }

    fn into_result(self, ok: bool, code: &str, error: impl Into<String>) -> WarmupResult {
        let avg_watch_sec = if self.watch_durations.is_empty() {
            0.0
        } else {
            let sum: f64 = self.watch_durations.iter().sum();
            ((sum / self.watch_durations.len() as f64) * 10.0).round() / 10.0
        };
        info!(run_id = %self.run_id, requested_route = self.requested_route,
            effective_route = self.effective_route.unwrap_or("unverified"), code,
            elapsed_sec = self.started_at.elapsed().as_secs(),
            attempts = self.interactions.attempted, confirmations = self.interactions.confirmed,
            "Warmup finalizado");
        WarmupResult {
            ok,
            run_id: self.run_id,
            requested_route: self.requested_route.into(),
            effective_route: self.effective_route.map(str::to_string),
            interactions: self.interactions,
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
            captcha_reason: self.captcha_reason,
            diagnostic_screenshot: self.diagnostic_screenshot,
            auth_expired: self.auth_expired,
            warnings: self.warnings,
            actions_log: self.actions_log,
            error: error.into(),
        }
    }
}

const MAX_DIAG_SCREENSHOTS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CaptchaDetection {
    reason: String,
    screenshot_path: Option<PathBuf>,
}

fn default_diag_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("P9X_WARMUP_DIAG_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(root) = std::env::var("P9X_ROOT") {
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("data").join("warmup_diag");
        }
    }
    let local_data = PathBuf::from("data");
    if local_data.is_dir() {
        return local_data.join("warmup_diag");
    }
    std::env::temp_dir().join("p9x-warmup-diag")
}

fn rotate_diag_screenshots(dir: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut pngs: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("png") {
                return None;
            }
            let mtime = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime, p))
        })
        .collect();
    if pngs.len() < max_files {
        return;
    }
    pngs.sort_by_key(|(mtime, _)| *mtime);
    let remove_count = pngs.len().saturating_sub(max_files.saturating_sub(1));
    for (_, path) in pngs.into_iter().take(remove_count) {
        let _ = std::fs::remove_file(path);
    }
}

async fn save_captcha_screenshot(
    tab: &CdpTab,
    diag_dir: &Path,
    run_id: &str,
    stage: &str,
) -> Option<PathBuf> {
    if std::fs::create_dir_all(diag_dir).is_err() {
        return None;
    }
    rotate_diag_screenshots(diag_dir, MAX_DIAG_SCREENSHOTS);
    let run_prefix: String = run_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(12)
        .collect();
    let stage_clean: String = stage
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .take(24)
        .collect();
    let ts = chrono::Utc::now().timestamp_millis();
    let filename = format!("captcha-{run_prefix}-{stage_clean}-{ts}.png");
    let path = diag_dir.join(filename);
    tab.save_screenshot(&path, false).await.ok()
}

async fn detect_captcha_with_diag(
    tab: &CdpTab,
    diag_dir: Option<&Path>,
    run_id: &str,
    stage: &str,
) -> Option<CaptchaDetection> {
    let probe = tab
        .evaluate(
            r#"(() => {
                const isVis = (el) => {
                    if (!el) return false;
                    const st = getComputedStyle(el);
                    if (st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) <= 0.05) {
                        return false;
                    }
                    const r = el.getBoundingClientRect();
                    return r.width >= 4 && r.height >= 4;
                };
                const directSels = [
                    'iframe[src*="captcha"]',
                    'iframe[src*="secsdk"]',
                    'iframe[src*="verifycenter"]',
                    'iframe[src*="ttwid"][src*="verify"]',
                    '[id*="captcha-verify"]',
                    '.captcha_verify_container',
                    '.secsdk-captcha-wrapper',
                    '[data-e2e="captcha-verify-container"]',
                    '#tiktok-verify-ele'
                ];
                for (const s of directSels) {
                    const els = document.querySelectorAll(s);
                    for (const el of els) {
                        if (isVis(el)) {
                            return { directSelector: s, modals: [], fullscreenText: '' };
                        }
                    }
                }
                const modalSels = [
                    '[role="dialog"]',
                    '[aria-modal="true"]',
                    '[id*="captcha"]',
                    '[class*="captcha"]',
                    '[class*="verify"]',
                    '[class*="Modal"]',
                    '[class*="modal"]',
                    '[class*="overlay"]',
                    '[class*="Overlay"]'
                ];
                const seen = new Set();
                const modals = [];
                for (const s of modalSels) {
                    for (const el of document.querySelectorAll(s)) {
                        if (seen.has(el) || !isVis(el)) continue;
                        seen.add(el);
                        const text = (el.innerText || '').trim().slice(0, 800);
                        if (text) modals.push({ selector: s, text });
                    }
                }
                let fullscreenText = '';
                if (document.querySelectorAll('video').length === 0 && document.body) {
                    const bodyText = (document.body.innerText || '').trim();
                    if (bodyText.length > 0 && bodyText.length <= 400) {
                        fullscreenText = bodyText;
                    }
                }
                return { directSelector: null, modals, fullscreenText };
            })()"#,
        )
        .await
        .ok()?;

    let reason = if let Some(sel) = probe
        .get("directSelector")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        Some(format!("selector:{sel}"))
    } else if let Some(modals) = probe.get("modals").and_then(Value::as_array) {
        modals.iter().find_map(|m| {
            let text = m.get("text").and_then(Value::as_str)?;
            if is_captcha_text(text) {
                let sel = m.get("selector").and_then(Value::as_str).unwrap_or("modal");
                let snippet: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(64).collect();
                Some(format!("modal:{sel}:{snippet}"))
            } else {
                None
            }
        })
    } else {
        None
    }
    .or_else(|| {
        let fs = probe.get("fullscreenText").and_then(Value::as_str).unwrap_or_default();
        if !fs.is_empty() && is_captcha_text(fs) {
            let snippet: String = fs.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(64).collect();
            Some(format!("fullscreen:{snippet}"))
        } else {
            None
        }
    })?;

    let dir = diag_dir.map(Path::to_path_buf).unwrap_or_else(default_diag_dir);
    let screenshot_path = save_captcha_screenshot(tab, &dir, run_id, stage).await;
    Some(CaptchaDetection {
        reason,
        screenshot_path,
    })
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

async fn ensure_video_playing(tab: &CdpTab, mouse: &mut MouseTracker) -> bool {
    let state = tab
        .evaluate(
            r#"(async () => {
                const vh = window.innerHeight || 900;
                const center = vh / 2;
                const vids = Array.from(document.querySelectorAll('video'));
                let best = null;
                let bestDist = Infinity;
                for (const v of vids) {
                    const r = v.getBoundingClientRect();
                    if (r.height < 120 || r.width < 120 || r.bottom <= 0 || r.top >= vh) continue;
                    const d = Math.abs((r.top + r.bottom) / 2 - center);
                    if (d < bestDist) { bestDist = d; best = { v, r }; }
                }
                if (!best) return { found: false, playing: false, needsClick: false };
                const v = best.v;
                if (!v.paused && !v.ended && v.readyState >= 2) {
                    return { found: true, playing: true, needsClick: false };
                }
                if (v.paused) {
                    try {
                        await v.play();
                    } catch (_) {
                        // Autoplay policy rejection handled below via fallback click.
                    }
                    await new Promise((res) => setTimeout(res, 120));
                }
                const playing = !v.paused && !v.ended && v.readyState >= 2;
                return {
                    found: true,
                    playing,
                    needsClick: Boolean(v.paused),
                    x: best.r.left + best.r.width / 2,
                    y: best.r.top + best.r.height / 2
                };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if state.get("playing").and_then(Value::as_bool) == Some(true) {
        return true;
    }

    if state.get("found").and_then(Value::as_bool) == Some(true)
        && state.get("needsClick").and_then(Value::as_bool) == Some(true)
        && let (Some(x), Some(y)) = (
            state.get("x").and_then(Value::as_f64),
            state.get("y").and_then(Value::as_f64),
        )
    {
        mouse.click_at(tab, x, y).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        return tab
            .evaluate_bool(
                r#"(() => {
                    const vh = window.innerHeight || 900;
                    return [...document.querySelectorAll('video')].some(v => {
                        const r = v.getBoundingClientRect();
                        return !v.paused && !v.ended && v.readyState >= 2 && r.height >= 120 && r.bottom > 0 && r.top < vh;
                    });
                })()"#,
            )
            .await;
    }
    false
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

async fn confirm_button(tab: &CdpTab, action: &str) -> bool {
    let expression = format!(r#"(() => {{
        const b=window.__p9xWarmupTarget;
        delete window.__p9xWarmupTarget;
        if (!b || !b.isConnected) return false;
        const title=(b.getAttribute('aria-label')||'').toLowerCase();
        if ({action:?} === 'follow') {{
            return /^(following|siguiendo|friends|amigos)$/i.test((b.innerText||'').trim());
        }}
        if (b.getAttribute('aria-pressed')==='true') return true;
        return {action:?} === 'like'
            ? /unlike|quitar me gusta/.test(title)
            : /remove from|quitar de/.test(title);
    }})()"#);
    tab.evaluate_bool(&expression).await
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
                window.__p9xWarmupTarget = btn;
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
                return if confirm_button(tab, "like").await { "liked" } else { "unconfirmed" };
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
                window.__p9xWarmupTarget = btn;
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
                return if confirm_button(tab, "bookmark").await { "bookmarked" } else { "unconfirmed" };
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

        let count = format!(
            "Array.from(document.querySelectorAll('[data-e2e=comment-level-1], [data-e2e=comment-level-2]')).filter(n => n.getClientRects().length && n.textContent.trim() === {}).length",
            json!(comment_text)
        );
        let before = tab.evaluate(&count).await.ok().and_then(|v| v.as_u64());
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
        let confirmed = match (before, tab.evaluate(&count).await.ok().and_then(|v| v.as_u64())) {
            (Some(before), Some(after)) => after > before,
            _ => false,
        };
        if opened {
            close_comments_drawer(tab, mouse).await;
        }
        return if confirmed { "posted" } else { "unconfirmed" };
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
                        window.__p9xWarmupTarget = btn;
                return { status: 'ready', x: r.left + r.width / 2, y: r.top + r.height / 2 };
                    }
                }
                return { status: 'not_found' };
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    if info.get("status").and_then(Value::as_str) == Some("already_following") {
        return "already_following";
    }
    if info.get("status").and_then(Value::as_str) == Some("ready")
        && let (Some(x), Some(y)) = (
            info.get("x").and_then(Value::as_f64),
            info.get("y").and_then(Value::as_f64),
        )
    {
        mouse.click_at(tab, x, y).await;
        let ms = rand::thread_rng().gen_range(600..=1200);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        return if confirm_button(tab, "follow").await { "followed" } else { "unconfirmed" };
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

async fn active_video_current_time(tab: &CdpTab) -> Option<f64> {
    tab.evaluate(
        r#"(() => {
            const vh = window.innerHeight || 900;
            const center = vh / 2;
            let best = null;
            let bestDist = Infinity;
            for (const v of document.querySelectorAll('video')) {
                const r = v.getBoundingClientRect();
                if (r.height < 120 || r.width < 120 || r.bottom <= 0 || r.top >= vh) continue;
                if (v.readyState < 2) continue;
                const d = Math.abs((r.top + r.bottom) / 2 - center);
                if (d < bestDist) { bestDist = d; best = v; }
            }
            return best ? best.currentTime : null;
        })()"#,
    )
    .await
    .ok()
    .and_then(|v| v.as_f64())
}

async fn sleep_watching(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    dwell_sec: f64,
    deadline: Instant,
) -> f64 {
    let _ = ensure_video_playing(tab, mouse).await;
    let mut before = active_video_current_time(tab).await;
    let mut checked_play = before.is_some();
    let actual_start = Instant::now();
    let target_end = (actual_start + Duration::from_secs_f64(dwell_sec.max(1.0))).min(deadline);
    let mut did_jitter = false;

    loop {
        let now = Instant::now();
        if now + Duration::from_millis(120) >= target_end {
            break;
        }
        let rem = target_end.saturating_duration_since(now);
        let chunk_s = rand::thread_rng().gen_range(2.2..=5.2);
        tokio::time::sleep(rem.min(Duration::from_secs_f64(chunk_s))).await;

        let elapsed = actual_start.elapsed().as_secs_f64();
        if (!checked_play || before.is_none()) && elapsed >= 1.5 {
            let _ = ensure_video_playing(tab, mouse).await;
            checked_play = true;
            if before.is_none() {
                before = active_video_current_time(tab).await;
            }
        }
        if !did_jitter && elapsed >= 4.5 && rand::thread_rng().r#gen::<f64>() < 0.50 {
            mouse.jitter(tab).await;
            did_jitter = true;
        }
    }
    let after = active_video_current_time(tab).await;
    match (before, after) {
        (Some(before), Some(after)) if after > before => (after - before).min(actual_start.elapsed().as_secs_f64()),
        _ => 0.0,
    }
}

async fn guard_abort(
    tab: &CdpTab,
    state: &mut WarmupState,
    stage: &str,
) -> Option<(&'static str, String)> {
    guard_abort_with_diag(tab, state, stage, None).await
}

async fn guard_abort_with_diag(
    tab: &CdpTab,
    state: &mut WarmupState,
    stage: &str,
    diag_dir: Option<&Path>,
) -> Option<(&'static str, String)> {
    let page = match tab.evaluate("location.protocol").await {
        Ok(page) => page,
        Err(_) => return Some(("browser_error", "Se perdió la conexión con Chromium.".into())),
    };
    if page == "chrome-error:" {
        return Some(("network_error", "Chromium informó un error de red.".into()));
    }
    if let Some(det) = detect_captcha_with_diag(tab, diag_dir, &state.run_id, stage).await {
        state.captcha_hit = true;
        state.captcha_reason = Some(det.reason.clone());
        state.actions_log.push(format!("captcha_detected:{stage}:{}", det.reason));
        if let Some(ref shot) = det.screenshot_path {
            let shot_str = shot.display().to_string();
            state.diagnostic_screenshot = Some(shot_str.clone());
            state.actions_log.push(format!("captcha_screenshot:{shot_str}"));
        }
        return Some((
            "captcha_required",
            format!(
                "CAPTCHA detectado en {stage} ({}). Abortando limpiamente sin evadir.",
                det.reason
            ),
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
    let requested = if cfg.require_vpn { "vpn" } else { "direct" };
    match tokio::time::timeout(hard_cap, run_warmup_inner(cfg)).await {
        Ok(res) => res,
        Err(_) => {
            let mut st = WarmupState::new(handle_fallback, intensity_fallback);
            st.warn("session_hard_timeout");
            st.requested_route = requested;
            st.into_result(false, "timeout", "Warmup agotó el tiempo máximo.")
        }
    }
}

fn route_matches(require_vpn: bool, device: &str) -> bool {
    !device.is_empty() && device != "lo" && ((device == "tun-p9x") == require_vpn)
}

async fn verify_egress(require_vpn: bool) -> Option<()> {
    let endpoint = "api.ipify.org";
    let addr = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((endpoint, 443)))
        .await.ok()?.ok()?.find(|addr| addr.is_ipv4())?;
    let output = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("ip").args(["-j", "-4", "route", "get", &addr.ip().to_string()]).output(),
    ).await.ok()?.ok()?;
    if !output.status.success() {
        return None;
    }
    let route: Value = serde_json::from_slice(&output.stdout).ok()?;
    if !route_matches(require_vpn, route[0]["dev"].as_str()?) {
        return None;
    }
    let egress = reqwest::Client::builder().no_proxy().resolve(endpoint, addr)
        .timeout(Duration::from_secs(8)).build().ok()?
        .get("https://api.ipify.org").send().await.ok()?.error_for_status().ok()?
        .text().await.ok()?;
    egress.trim().parse::<std::net::Ipv4Addr>().ok()?;
    Some(())
}

fn format_browser_launch_error(err: &p9x_core::P9xError) -> (&'static str, String) {
    let raw = err.to_string();
    let detail: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(280)
        .collect();
    match err {
        p9x_core::P9xError::Conflict(_) => (
            "profile_locked",
            format!("Perfil de Warmup en uso/bloqueado: {detail}"),
        ),
        _ => (
            "browser_error",
            format!("Chromium no pudo abrir el perfil de Warmup: {detail}"),
        ),
    }
}

async fn click_link_by_href_in_dom(
    tab: &CdpTab,
    mouse: &mut MouseTracker,
    href_substr: &str,
) -> bool {
    let needle = json!(href_substr);
    let expr = format!(
        r#"(() => {{
            const needle = {needle};
            const vh = window.innerHeight || 900;
            const vw = window.innerWidth || 1366;
            for (const a of document.querySelectorAll('a[href]')) {{
                const href = a.href || a.getAttribute('href') || '';
                if (!href.includes(needle)) continue;
                const r = a.getBoundingClientRect();
                if (r.width < 12 || r.height < 12) continue;
                if (r.bottom <= 0 || r.top >= vh || r.right <= 0 || r.left >= vw) {{
                    a.scrollIntoView({{ block: 'center', behavior: 'instant' }});
                }}
                const r2 = a.getBoundingClientRect();
                if (r2.width >= 12 && r2.height >= 12 && r2.bottom > 0 && r2.top < vh) {{
                    return {{ found: true, x: r2.left + r2.width / 2, y: r2.top + r2.height / 2 }};
                }}
            }}
            return {{ found: false }};
        }})()"#
    );
    let pos = tab.evaluate(&expr).await.unwrap_or(Value::Null);
    if pos.get("found").and_then(Value::as_bool) == Some(true)
        && let (Some(x), Some(y)) = (
            pos.get("x").and_then(Value::as_f64),
            pos.get("y").and_then(Value::as_f64),
        )
    {
        mouse.click_at(tab, x, y).await;
        return true;
    }
    false
}

#[cfg(test)]
pub(crate) fn warmup_browser_options(cookies: Vec<CdpCookieParam>) -> CdpBrowserOptions {
    let (tz, locale) = crate::tiktok_uploader::browser_tz_locale_for_cookies(&cookies);
    warmup_browser_options_with_locale(cookies, tz, locale)
}

pub(crate) fn warmup_browser_options_with_locale(
    cookies: Vec<CdpCookieParam>,
    tz: &str,
    locale: &str,
) -> CdpBrowserOptions {
    CdpBrowserOptions {
        cookies,
        timezone_id: Some(tz.to_string()),
        locale: Some(locale.to_string()),
        width: 1366,
        height: 900,
        ..Default::default()
    }
}

async fn run_warmup_inner(cfg: WarmupConfig) -> WarmupResult {
    let mut state = WarmupState::new(cfg.handle.clone(), cfg.intensity);
    let prof = cfg.intensity.profile();
    state.requested_route = if cfg.require_vpn { "vpn" } else { "direct" };
    if verify_egress(cfg.require_vpn).await.is_none() {
        return state.into_result(false, "egress_unavailable", "No se pudo verificar la salida solicitada para Warmup.");
    }
    state.effective_route = Some(state.requested_route);

    let loaded = match load_tiktok_cookies(&cfg.cookies_path) {
        Ok(c) => c,
        Err(_) => {
            return state.into_result(false, "cookies_error", "No se pudo cargar la sesión de Warmup.");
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

    let profile = match cfg.cookies_path.canonicalize().ok().and_then(|path| {
        let file = path.file_name()?.to_str()?;
        Some(path.with_file_name(format!(".p9x-warmup-{file}.profile")))
    }) {
        Some(profile) => profile,
        None => return state.into_result(false, "cookies_error", "No se encontró el archivo de sesión."),
    };
    let budget = Duration::from_secs(cfg.duration_sec.clamp(15, MAX_DURATION_SEC));
    let soft_deadline = state.started_at + budget;
    let hard_deadline = soft_deadline + Duration::from_secs(45);
    let mut mouse = MouseTracker::default();

    let (tz, locale, geo_warn) = browser_tz_locale_for_route(&loaded.cookies, cfg.require_vpn, None);
    state.session_locale = locale;
    if let Some(w) = geo_warn {
        state.warn(w);
    }

    let browser = match StealthBrowser::launch_persistent(
        warmup_browser_options_with_locale(loaded.cookies, tz, locale),
        profile,
    )
    .await
    {
        Ok(b) => b,
        Err(err) => {
            let (code, msg) = format_browser_launch_error(&err);
            state.actions_log.push(format!("exception:BrowserLaunch:{code}"));
            return state.into_result(false, code, msg);
        }
    };

    let tab = browser.tab();
    if tab.navigate(FORYOU_URL).await.is_err() {
        let _ = browser.close().await;
        return state.into_result(false, "network_error", "No se pudo abrir el feed de Warmup.");
    }
    let init_wait = rand::thread_rng().gen_range(3000..=4500);
    tokio::time::sleep(Duration::from_millis(init_wait)).await;
    dismiss_benign_overlays(tab).await;

    if let Some((code, msg)) = guard_abort(tab, &mut state, "init").await {
        let _ = browser.close().await;
        return state.into_result(false, code, msg);
    }

    state.actions_log.push("session_ready".into());

    if cfg.dry_run {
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
    if state.videos_watched == 0 && state.interactions.confirmed == 0 {
        state.into_result(false, "no_effect_confirmed", "Warmup no confirmó reproducción ni interacciones.")
    } else {
        state.into_result(true, "ok", "")
    }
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
    if let Some(abort) = guard_abort(tab, state, "feed").await {
        return Some(abort);
    }
    if !tab.current_url().await.to_ascii_lowercase().contains("/foryou") {
        let clicked_spa = click_link_by_href_in_dom(tab, mouse, "/foryou").await;
        if !clicked_spa && tab.navigate(FORYOU_URL).await.is_err() {
            return Some(("network_error", "No se pudo navegar al feed.".into()));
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
        if watched_sec >= 0.5 {
            state.videos_watched += 1;
            state.watch_durations.push(watched_sec);
        }
        state.actions_log.push(format!(
            "{tag}_watch:{}:bucket={}:sec={watched_sec}",
            idx + 1,
            bucket.as_str()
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
            && state.interactions.likes_attempted < cfg.max_likes
            && rand::thread_rng().r#gen::<f64>() < prof.like_prob
            && Instant::now() + Duration::from_secs(6) < hard_deadline
        {
            let outcome = try_like_current_video(tab, mouse).await;
            state.interactions.record("like", outcome, "liked");
            match outcome {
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
            && state.interactions.bookmarks_attempted < cfg.max_bookmarks
            && rand::thread_rng().r#gen::<f64>() < prof.bookmark_prob
            && Instant::now() + Duration::from_secs(6) < hard_deadline
            && state.interactions.record("bookmark", try_bookmark_current_video(tab, mouse).await, "bookmarked")
        {
            state.bookmarks_given += 1;
            state.actions_log.push(format!("{tag}_bookmark:{}", idx + 1));
        }

        // Contextual low-volume comment (>= 15s)
        if tag == "fyp_immersion"
            && watched_sec >= 15.0
            && state.interactions.comments_attempted < cfg.max_comments
            && rand::thread_rng().r#gen::<f64>() < prof.comment_prob
            && Instant::now() + Duration::from_secs(16) < hard_deadline
        {
            let comment_txt =
                select_comment(cfg.niche, state.session_locale, &desc, &mut state.used_comments)
                    .await;
            if state.interactions.record("comment", try_comment_current_video(tab, mouse, &comment_txt).await, "posted") {
                state.comments_posted += 1;

                state
                    .actions_log
                    .push(format!("{tag}_comment:{}", idx + 1));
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
    if let Some(abort) = guard_abort(tab, state, "search_start").await {
        return Some(abort);
    }
    let effective_deadline = phase_deadline.min(hard_deadline);
    if cfg.max_searches == 0 || Instant::now() + Duration::from_secs(20) >= effective_deadline {
        return None;
    }

    let queries: Vec<&str> = {
        let mut q = niche_queries_for_locale(cfg.niche, state.session_locale).to_vec();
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
        if tab.evaluate_bool("location.pathname.startsWith('/search') && document.readyState !== 'loading'").await {
            state.searches_done += 1;
        }
        state.actions_log.push(format!("search:{mode}"));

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
            state.warn("search_no_videos");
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
            let vid_path = v_url
                .split("tiktok.com")
                .nth(1)
                .unwrap_or(v_url.as_str());
            let clicked_spa = click_link_by_href_in_dom(tab, mouse, vid_path).await;
            if !clicked_spa && tab.navigate(&v_url).await.is_err() {
                state.warn("search_vid_nav_err");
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
            if watched_sec >= 0.5 {
                state.videos_watched += 1;
                state.watch_durations.push(watched_sec);
            }
            state.actions_log.push(format!("search_video_watch:sec={watched_sec}"));

            if watched_sec >= 14.0
                && rand::thread_rng().r#gen::<f64>() < 0.35
                && Instant::now() + Duration::from_secs(10) < hard_deadline
                && read_comments_organically(tab, mouse, effective_deadline).await
            {
                state.comments_read += 1;
                state.actions_log.push("search_video_comments_read".into());
            }

            if watched_sec >= 8.0
                && state.interactions.likes_attempted < cfg.max_likes
                && rand::thread_rng().r#gen::<f64>() < prof.like_prob
                && Instant::now() + Duration::from_secs(6) < hard_deadline
                && state.interactions.record("like", try_like_current_video(tab, mouse).await, "liked")
            {
                state.likes_given += 1;
                state.actions_log.push("search_video_like".into());
            }

            if watched_sec >= 12.0
                && state.interactions.bookmarks_attempted < cfg.max_bookmarks
                && rand::thread_rng().r#gen::<f64>() < prof.bookmark_prob
                && Instant::now() + Duration::from_secs(6) < hard_deadline
                && state.interactions.record("bookmark", try_bookmark_current_video(tab, mouse).await, "bookmarked")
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
    if let Some(abort) = guard_abort(tab, state, "profile_start").await {
        return Some(abort);
    }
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
        let prof_path = prof_url
            .split("tiktok.com")
            .nth(1)
            .unwrap_or(prof_url.as_str());
        let clicked_spa = click_link_by_href_in_dom(tab, mouse, prof_path).await;
        if !clicked_spa && tab.navigate(&prof_url).await.is_err() {
            state.warn("profile_nav_err");
            continue;
        }
        let ms = rand::thread_rng().gen_range(2200..=3400);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        dismiss_benign_overlays(tab).await;

        if let Some(abort) = guard_abort(tab, state, "profile_browse").await {
            return Some(abort);
        }

        if !tab.evaluate_bool("location.pathname.startsWith('/@') && document.readyState !== 'loading'").await {
            continue;
        }
        state.profiles_visited += 1;
        state.actions_log.push("profile_visit".into());

        let grid_secs = rand::thread_rng().gen_range(4.0..=8.0);
        let grid_end = (Instant::now() + Duration::from_secs_f64(grid_secs))
            .min(effective_deadline.checked_sub(Duration::from_secs(8)).unwrap_or(effective_deadline));
        while Instant::now() < grid_end {
            let dy = rand::thread_rng().gen_range(240.0..=480.0);
            eased_wheel_scroll(tab, mouse, dy, None, None).await;
            let ms = rand::thread_rng().gen_range(1400..=2800);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }

        if state.interactions.follows_attempted < cfg.max_follows
            && prof.follow_prob > 0.0
            && rand::thread_rng().r#gen::<f64>() < prof.follow_prob
            && Instant::now() + Duration::from_secs(10) < hard_deadline
            && state.interactions.record("follow", try_follow_profile(tab, mouse).await, "followed")
        {
            state.follows_given += 1;
            state
                .actions_log
                .push("profile_follow".into());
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
                let vid_path = vid_url
                    .split("tiktok.com")
                    .nth(1)
                    .unwrap_or(vid_url.as_str());
                let clicked_spa = click_link_by_href_in_dom(tab, mouse, vid_path).await;
                if !clicked_spa && tab.navigate(&vid_url).await.is_err() {
                    state.warn("profile_vid_err");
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
                    if w_sec >= 0.5 {
                        state.videos_watched += 1;
                        state.watch_durations.push(w_sec);
                    }
                    state
                        .actions_log
                        .push(format!("profile_video_watch:sec={w_sec}"));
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

#[cfg(test)]
mod reliability_tests {
    use super::*;

    #[test]
    fn route_selection_rejects_silent_fallback() {
        assert!(route_matches(true, "tun-p9x"));
        assert!(route_matches(false, "wlp1s0"));
        assert!(!route_matches(true, "wlp1s0"));
        assert!(!route_matches(false, "tun-p9x"));
        assert!(!route_matches(true, ""));
    }

    #[test]
    fn unconfirmed_interaction_counts_against_budget_without_claiming_success() {
        let mut counts = InteractionMetrics::default();
        assert!(!counts.record("like", "not_found", "liked"));
        assert!(!counts.record("like", "already_liked", "liked"));
        assert!(!counts.record("like", "unconfirmed", "liked"));
        assert!(counts.record("like", "liked", "liked"));
        assert_eq!((counts.found, counts.attempted, counts.confirmed), (3, 2, 1));
        assert_eq!(counts.likes_attempted, 2);
    }

    #[tokio::test]
    async fn confirmation_reads_the_actual_clicked_element() {
        let browser = StealthBrowser::launch(CdpBrowserOptions::default()).await.unwrap();
        let tab = browser.tab();
        tab.evaluate("document.body.innerHTML='<button aria-pressed=false>Like</button>'; window.__p9xWarmupTarget=document.querySelector('button')").await.unwrap();
        assert!(!confirm_button(tab, "like").await);
        tab.evaluate("const b=document.querySelector('button'); b.onclick=()=>b.setAttribute('aria-pressed','true'); b.click(); window.__p9xWarmupTarget=b").await.unwrap();
        assert!(confirm_button(tab, "like").await);
        browser.close().await.unwrap();
    }

    #[tokio::test]
    async fn synthetic_challenge_sets_account_block_without_interaction() {
        let diag_dir = std::env::temp_dir().join(format!("p9x-diag-test-{}", uuid::Uuid::new_v4()));
        let browser = StealthBrowser::launch(CdpBrowserOptions::default()).await.unwrap();
        browser.tab().navigate("data:text/html,%3Cdiv%20class%3D%22captcha_verify_container%22%20style%3D%22width%3A400px%3Bheight%3A200px%22%3EVerify%3C%2Fdiv%3E").await.unwrap();
        let mut state = WarmupState::new("fixture".into(), WarmupIntensity::Light);
        let aborted = guard_abort_with_diag(browser.tab(), &mut state, "fixture", Some(&diag_dir))
            .await
            .unwrap();
        assert_eq!(aborted.0, "captcha_required");
        assert!(aborted.1.contains("selector:.captcha_verify_container"), "msg={}", aborted.1);
        assert!(state.captcha_hit);
        assert_eq!(state.captcha_reason.as_deref(), Some("selector:.captcha_verify_container"));
        assert!(state.diagnostic_screenshot.as_deref().is_some_and(|p| Path::new(p).is_file()));
        assert_eq!(state.interactions.attempted, 0);
        browser.close().await.unwrap();
        let _ = std::fs::remove_dir_all(&diag_dir);
    }

    #[tokio::test]
    async fn detect_captcha_ignores_feed_captions_and_hidden_modals_but_captures_visible_modal() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let diag_dir = std::env::temp_dir().join(format!("p9x-diag-modal-{}", uuid::Uuid::new_v4()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let html = r#"<!doctype html><html><body>
            <video width="320" height="480"></video>
            <article data-e2e="recommend-list-item-container">
                <p>Caption del feed: drag the slider to fit the puzzle and verify to continue!</p>
            </article>
            <div id="hidden-modal" role="dialog" style="display:none;width:400px;height:200px">
                Verify to continue
            </div>
            <div id="real-modal" role="dialog" style="display:none;width:400px;height:200px">
                Drag the slider to fit the puzzle
            </div>
        </body></html>"#;
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let body = html.to_string();
                tokio::spawn(async move {
                    let mut buf = [0; 1024];
                    let _ = stream.read(&mut buf).await;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let browser = StealthBrowser::launch(CdpBrowserOptions::default()).await.unwrap();
        browser.tab().navigate(&url).await.unwrap();

        // Feed caption + hidden modal must NOT trigger captcha.
        let none_det = detect_captcha_with_diag(browser.tab(), Some(&diag_dir), "run123", "fyp").await;
        assert!(none_det.is_none(), "unexpected false positive: {none_det:?}");
        assert!(!diag_dir.exists());

        // Revealing a real visible challenge modal MUST trigger with reason + PNG screenshot.
        browser
            .tab()
            .evaluate("document.getElementById('real-modal').style.display = 'block'")
            .await
            .unwrap();
        let det = detect_captcha_with_diag(browser.tab(), Some(&diag_dir), "run123", "fyp")
            .await
            .expect("expected visible modal captcha detection");
        assert!(det.reason.starts_with("modal:[role=\"dialog\"]:"), "reason={}", det.reason);
        let shot = det.screenshot_path.expect("expected screenshot path");
        assert!(shot.is_file());
        assert!(std::fs::metadata(&shot).unwrap().len() > 100);

        browser.close().await.unwrap();
        server.abort();
        let _ = server.await;
        let _ = std::fs::remove_dir_all(&diag_dir);
    }

    #[tokio::test]
    async fn sleep_watching_advances_current_time_without_toggling_pause() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let html = r#"<!doctype html><html><body style="margin:0">
            <canvas id="c" width="320" height="480" style="display:none"></canvas>
            <video id="v" muted playsinline style="width:320px;height:480px;display:block;margin:60px auto;background:#000"></video>
            <script>
                window.__videoClicks = 0;
                const c = document.getElementById('c');
                const ctx = c.getContext('2d');
                let frame = 0;
                setInterval(() => {
                    ctx.fillStyle = frame++ % 2 ? '#222' : '#444';
                    ctx.fillRect(0, 0, 320, 480);
                }, 60);
                const v = document.getElementById('v');
                v.srcObject = c.captureStream(15);
                v.addEventListener('click', () => {
                    window.__videoClicks += 1;
                    if (v.paused) v.play().catch(() => {});
                    else v.pause();
                });
            </script>
        </body></html>"#;
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let body = html.to_string();
                tokio::spawn(async move {
                    let mut buf = [0; 1024];
                    let _ = stream.read(&mut buf).await;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let browser = StealthBrowser::launch(CdpBrowserOptions::default()).await.unwrap();
        browser.tab().navigate(&url).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;

        let mut mouse = MouseTracker::default();
        let deadline = Instant::now() + Duration::from_secs(6);
        let watched = sleep_watching(browser.tab(), &mut mouse, 1.4, deadline).await;
        let clicks = browser.tab().evaluate("window.__videoClicks").await.unwrap();
        let paused = browser.tab().evaluate_bool("document.getElementById('v').paused").await;

        assert!(watched > 0.3, "expected positive watch delta, got {watched}");
        assert_eq!(clicks, json!(0), "ensure_video_playing must not click when v.play() succeeds");
        assert!(!paused, "video must remain playing");

        browser.close().await.unwrap();
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn launch_persistent_error_propagates_real_cause() {
        let (c_code, c_msg) = format_browser_launch_error(&p9x_core::P9xError::Conflict("profile lock busy".into()));
        assert_eq!(c_code, "profile_locked");
        assert!(c_msg.contains("profile lock busy"), "c_msg={c_msg}");

        let (b_code, b_msg) = format_browser_launch_error(&p9x_core::P9xError::ServiceUnavailable("Timed out waiting 18s for Chromium DevTools URL".into()));
        assert_eq!(b_code, "browser_error");
        assert!(b_msg.contains("Timed out waiting 18s"), "b_msg={b_msg}");

        // Controlled real launch_persistent lock conflict
        let root = std::env::temp_dir().join(format!("p9x-launch-err-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let prof = root.join("prof");
        let first = StealthBrowser::launch_persistent(CdpBrowserOptions::default(), prof.clone())
            .await
            .expect("first launch");
        let err = StealthBrowser::launch_persistent(CdpBrowserOptions::default(), prof)
            .await
            .err()
            .expect("second launch must fail with lock conflict");
        let (code, msg) = format_browser_launch_error(&err);
        assert_eq!(code, "profile_locked");
        assert!(!msg.is_empty());
        first.close().await.unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn warmup_browser_options_derives_tz_and_locale_from_cookies() {
        let make_cookie = |code: &str| {
            vec![CdpCookieParam {
                name: "store-country-code".to_string(),
                value: code.to_string(),
                domain: ".tiktok.com".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: false,
                same_site: Some("Lax".to_string()),
                expires: None,
            }]
        };
        if std::env::var("P9X_DIRECT_MODE").ok().as_deref() == Some("1") {
            let opts = warmup_browser_options(make_cookie("us"));
            assert_eq!(opts.timezone_id.as_deref(), Some("America/Santo_Domingo"));
            assert_eq!(opts.locale.as_deref(), Some("es-DO"));
            return;
        }
        for (code, exp_tz, exp_loc) in [
            ("us", "America/Los_Angeles", "en-US"),
            ("gb", "Europe/London", "en-GB"),
            ("fr", "Europe/Paris", "fr-FR"),
            ("de", "Europe/Berlin", "de-DE"),
            ("es", "Europe/Madrid", "es-ES"),
            ("mx", "America/Mexico_City", "es-MX"),
            ("do", "America/Santo_Domingo", "es-DO"),
        ] {
            let opts = warmup_browser_options(make_cookie(code));
            assert_eq!(opts.timezone_id.as_deref(), Some(exp_tz));
            assert_eq!(opts.locale.as_deref(), Some(exp_loc));
        }
        let fallback = warmup_browser_options(Vec::new());
        assert_eq!(fallback.timezone_id.as_deref(), Some("America/Los_Angeles"));
        assert_eq!(fallback.locale.as_deref(), Some("en-US"));

        // VPN geo mismatch aligns TZ/locale to VPN exit country and emits warning
        let (tz, loc, warn) = browser_tz_locale_for_route(&make_cookie("fr"), true, Some("us"));
        assert_eq!(tz, "America/Los_Angeles");
        assert_eq!(loc, "en-US");
        assert!(warn.as_deref().is_some_and(|w| w.contains("geo_mismatch:cookie=fr:vpn=us")));
        assert_eq!(niche_queries_for_locale("general", loc), GENERAL_QUERIES_EN);
        assert_eq!(niche_comments_for_locale("general", loc), GENERAL_COMMENTS_EN);
    }

    #[tokio::test]
    async fn benign_verify_iframe_does_not_trigger_captcha_false_positive() {
        let diag_dir =
            std::env::temp_dir().join(format!("p9x-diag-benign-{}", uuid::Uuid::new_v4()));
        let browser = StealthBrowser::launch(CdpBrowserOptions::default())
            .await
            .unwrap();
        let tab = browser.tab();
        tab.navigate("data:text/html,%3Ciframe%20src%3D%22https%3A%2F%2Fexample.com%2Femail-verify%22%20style%3D%22width%3A300px%3Bheight%3A200px%22%3E%3C%2Fiframe%3E")
            .await
            .unwrap();
        let det = detect_captcha_with_diag(tab, Some(&diag_dir), "benignrun", "init").await;
        assert!(det.is_none(), "unexpected false positive: {det:?}");

        tab.navigate("data:text/html,%3Ciframe%20src%3D%22https%3A%2F%2Fverify.tiktok.com%2Fsecsdk%2Fchallenge%22%20style%3D%22width%3A300px%3Bheight%3A200px%22%3E%3C%2Fiframe%3E")
            .await
            .unwrap();
        let det2 = detect_captcha_with_diag(tab, Some(&diag_dir), "secsdkrun", "init").await;
        assert!(det2.is_some(), "expected secsdk iframe to trigger detection");

        browser.close().await.unwrap();
        let _ = std::fs::remove_dir_all(&diag_dir);
    }
}
