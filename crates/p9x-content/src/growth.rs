//! Growth Studio — TikTok 1K+ Follower Growth Engine, 9:16 Vertical Clip Factory (`yt-dlp` + FFmpeg),
//! AI Viral Pack Generator (`LlmClient`), Bot-Tell Scrubber, Funnel Sync, Storage Management,
//! and Lossless State Persistence.
//!
//! Port of `growth_studio.js`.

use crate::cdrama::CdramaEngine;
use crate::clip_dub_sfx::{ClipDubSfxOptions, process_clip};
use crate::story::{pick_story, render_story_video};
use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local, Timelike, Utc};
use p9x_core::{
    AccountStore, AppPaths, ChatMessage, EventBus, GrowthFunnel, GrowthTarget, LlmClient, P9xError,
    P9xResult, TtsClient, assert_safe_media_source_url, atomic_write_json, clean_handle,
    local_date_key, short_id,
};
use rand::Rng;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use tokio::process::Command;

pub const MAX_PUBLISH_HISTORY: usize = 120;
pub const MAX_ACTIVITY_LOGS: usize = 60;
pub const FONT_PATH: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf";
pub const VAAPI_DEVICE: &str = "/dev/dri/renderD128";

static RE_YT_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9_-]{11}$").expect("yt id regex"));
static RE_THINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<think>.*?</think>").expect("think regex"));
static RE_FYP_BAIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:s[ií]gue(?:me|nos|lo)?\s+(?:a\s+@[\w.-]+\s+)?para\s+(?:llegar\s+a\s+1k|activar\s+live|desbloquear\s+live|la\s+parte\s*2)[^.!?\n]*[.!?]?|llegar\s+a\s+1k\s+y\s+activar\s+live[^.!?\n]*[.!?]?|parte\s*2\s+en\s+(?:live|vivo)[^.!?\n]*[.!?]?|follow\s+(?:to\s+)?unlock\s+live[^.!?\n]*[.!?]?|suscr[ií]bete\s+y\s+activa\s+la\s+campanita[^.!?\n]*[.!?]?|suscr[ií]bete\s+para\s+m[aá]s[^.!?\n]*[.!?]?)")
        .expect("fyp bait regex")
});
static RE_SPANGLISH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(el\s+car|se\s+ca[ií]o|te\s+inscrib[ií]s|the\s+game|what\s+happened|subscribe\s+now|click\s+here|watch\s+until)\b")
        .expect("spanglish regex")
});
static RE_FORBIDDEN_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^#(?:shorts|youtubeshorts|ai|ia|remotion|hybrid_remotion|ffmpeg_fast|piloto|pilotoautomatico|autopilot|bot|tension|suspensescore|tensiontag)$")
        .expect("forbidden tag regex")
});
static RE_BOT_TELLS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i)tensi[oó]n(?:\s+(?:cr[ií]tica|m[aá]xima|extrema|alta|al))?\s*[:=]?\s*\d{0,3}\s*%?",
        r"(?i)#?(?:suspense|suspenso)(?:[\s_-]*(?:score|level|nivel))(?:\s*[:=]\s*\d{1,3}\s*%?)?",
        r"(?i)momento\s+[eé]pico\s*#\s*\d*",
        r"(?i)punto\s+de\s+quiebre",
        r"(?i)momento\s+decisivo",
        r"(?i)\bantes\s*:\s*[^.!?\n]*[.!?]?",
        r"(?i)contin[uú]a\s+en\s+la\s+parte(?:\s+\d+)?[.!?]?",
        r"(?i)historia\s+completa\s+en\s+el\s+perfil[.!?]?",
        r"(?i)#?(?:hybrid_)?remotion\b",
        r"(?i)#?ffmpeg_fast\b",
        r"(?i)generad[oa]\s+(?:con|por)\s+(?:ia|ai)",
        r"(?i)inteligencia\s+artificial",
        r"(?i)#?piloto(?:\s+autom[aá]tico)?\b",
        r"(?i)#?autopilot\b",
        r"\b\d{1,3}\s*%",
        r"%",
    ]
    .iter()
    .map(|p| Regex::new(p).expect("bot tell regex"))
    .collect()
});
static RE_PART_FRAC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(parte|part|pt\.?|ep\.?|cap\.?)\s*(\d+)\s*/\s*\d+")
        .expect("part frac regex")
});
static RE_YT_SHORTS_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)#(?:youtubeshorts|shorts)\b").expect("yt shorts tag"));

pub fn niche_default_topics(niche: &str) -> &'static [&'static str] {
    match niche.trim().to_lowercase().as_str() {
        "gaming" => &[
            "gta 5 insane stunts fails compilation",
            "minecraft hardcore clutch moments",
            "roblox doors scary gameplay moments",
            "free fire highlights epicos",
        ],
        "humor" => &[
            "instant karma funny fails compilation",
            "unexpected plot twist comedy moments",
            "comedia viral momentos graciosos",
        ],
        "curiosidades" => &[
            "curiosidades sorprendentes ciencia espacio",
            "datos curiosos historia que no sabias",
            "secretos ocultos videojuegos",
        ],
        "deportes" => &[
            "goles imposibles futbol compilacion",
            "jugadas epicas deportes momentos",
            "atajadas imposibles futbol",
        ],
        "tecnologia" => &[
            "gadgets futuristas tecnologia increible",
            "inteligencia artificial experimentos sorprendentes",
        ],
        "misterio" => &[
            "misterios sin resolver datos reales",
            "historias reales inexplicables misterio",
            "lugares prohibidos secretos",
        ],
        "motivacion" => &[
            "frases disciplina mentalidad ganadora",
            "historias superacion exito",
        ],
        "musica" => &[
            "drops musicales epicos en vivo",
            "musicos callejeros talento increible",
        ],
        _ => &[
            "momentos epicos increibles compilacion",
            "top momentos inesperados virales",
            "videos satisfactorios increibles",
        ],
    }
}

pub fn strip_non_bmp_for_drawtext(text: &str) -> String {
    text.chars()
        .filter(|&c| (c as u32) <= 0xFFFF && c != '\u{FE0E}' && c != '\u{FE0F}' && c != '\u{200D}')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn extract_youtube_video_id(raw_url: &str) -> String {
    let s = raw_url.trim();
    if s.is_empty() {
        return String::new();
    }
    if let Ok(u) = url::Url::parse(s) {
        let host = u.host_str().unwrap_or("").to_lowercase();
        if host == "youtu.be" {
            let id = u.path().trim_start_matches('/').split('/').next().unwrap_or("");
            if RE_YT_ID.is_match(id) {
                return id.to_string();
            }
        }
        for (k, v) in u.query_pairs() {
            if k == "v" && RE_YT_ID.is_match(&v) {
                return v.to_string();
            }
        }
        let segs: Vec<&str> = u.path().split('/').filter(|x| !x.is_empty()).collect();
        if segs.len() >= 2
            && matches!(segs[0], "shorts" | "live" | "embed")
            && RE_YT_ID.is_match(segs[1])
        {
            return segs[1].to_string();
        }
    }
    s.to_string()
}

pub fn is_within_active_hours(start_hour: u32, end_hour: u32, hour: u32) -> bool {
    let s = start_hour.min(23);
    let e = end_hour.min(23);
    let h = hour.min(23);
    if s <= e {
        h >= s && h <= e
    } else {
        h >= s || h <= e
    }
}

pub fn scrub_bot_tells(raw_text: &str) -> String {
    let mut out = raw_text.to_string();
    for re in RE_BOT_TELLS.iter() {
        out = re.replace_all(&out, " ").to_string();
    }
    out = RE_PART_FRAC
        .replace_all(&out, |caps: &regex::Captures| {
            let lbl = &caps[1];
            let num = &caps[2];
            let norm = if lbl.eq_ignore_ascii_case("parte") {
                "Parte"
            } else {
                lbl
            };
            format!("{norm} {num}")
        })
        .to_string();
    out.replace("()", " ")
        .replace("[]", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| " -—–•|:·,;.".contains(c))
        .trim()
        .to_string()
}

fn push_sanitized_tag(raw: &str, seen: &mut HashSet<String>, out: &mut Vec<String>) {
    let body: String = raw
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let cleaned = format!("#{body}");
    if cleaned.len() < 3 || cleaned.len() > 28 {
        return;
    }
    if RE_FORBIDDEN_TAG.is_match(&cleaned) {
        return;
    }
    let key = cleaned.to_lowercase();
    if seen.insert(key) {
        out.push(cleaned);
    }
}

pub fn sanitize_tiktok_hashtags(
    raw_tags: &[String],
    fallback_tags: &[String],
    max_count: usize,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in raw_tags {
        push_sanitized_tag(t, &mut seen, &mut out);
    }
    if out.is_empty() {
        for t in fallback_tags {
            push_sanitized_tag(t, &mut seen, &mut out);
        }
    }
    out.truncate(max_count);
    out
}

pub fn sanitize_tiktok_caption_text(raw_text: &str, handle: &str) -> String {
    let mut out = raw_text.replace(['\r', '\n'], " ").trim().to_string();
    if out.is_empty() {
        return String::new();
    }
    let ch = clean_handle(handle);
    if !ch.is_empty() {
        let mention = format!("@{ch}");
        out = out.replace(&mention, "");
    }
    out = RE_FYP_BAIT.replace_all(&out, "").to_string();
    out = RE_YT_SHORTS_TAG.replace_all(&out, "").to_string();
    scrub_bot_tells(&out)
}

pub fn looks_corrupted_or_spanglish(text: &str, ai_language: &str) -> bool {
    let s = text.trim();
    if s.is_empty() {
        return true;
    }
    if ai_language.eq_ignore_ascii_case("es") {
        if RE_SPANGLISH.is_match(s) {
            return true;
        }
        let words: Vec<String> = s.split_whitespace().map(|w| w.to_lowercase()).collect();
        let en_stop = [
            "the", "when", "this", "that", "you", "would", "what", "follow", "watch", "before",
        ];
        let en_hits = words
            .iter()
            .filter(|w| en_stop.contains(&w.as_str()))
            .count();
        if words.len() >= 5 && en_hits >= 3 {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TikTokClipPack {
    pub hook_text: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub ai_used: bool,
}

pub fn build_fallback_tiktok_pack(
    source_title: &str,
    niche: &str,
    target_handle: &str,
    ai_language: &str,
) -> TikTokClipPack {
    let is_en = ai_language.eq_ignore_ascii_case("en");
    let title_clean = sanitize_tiktok_caption_text(
        &source_title.replace(['#', '*', '_', '`', '|', '\r', '\n'], " "),
        target_handle,
    );
    let raw_hook = if !title_clean.is_empty() {
        title_clean
            .split_whitespace()
            .take(6)
            .collect::<Vec<_>>()
            .join(" ")
            .to_uppercase()
    } else if is_en {
        "WAIT FOR THAT ENDING".to_string()
    } else {
        "ESPERA A VER ESE FINAL".to_string()
    };
    let hook_text = if raw_hook.chars().count() > 44 {
        format!("{}...", raw_hook.chars().take(41).collect::<String>().trim())
    } else {
        raw_hook
    };

    let tags: Vec<String> = match niche.trim().to_lowercase().as_str() {
        "gaming" => vec!["#gaming", "#clips", "#parati", "#gamer", "#fyp"],
        "humor" => vec!["#humor", "#comedia", "#parati", "#risa", "#fyp"],
        "curiosidades" => vec!["#curiosidades", "#sabiasque", "#parati", "#datos", "#fyp"],
        "deportes" => vec!["#deportes", "#futbol", "#parati", "#goles", "#fyp"],
        "tecnologia" => vec!["#tecnologia", "#tech", "#parati", "#gadgets", "#fyp"],
        "misterio" => vec!["#misterio", "#datos", "#parati", "#historias", "#fyp"],
        "motivacion" => vec!["#motivacion", "#disciplina", "#parati", "#mentalidad", "#fyp"],
        "musica" => vec!["#musica", "#temazo", "#parati", "#ritmo", "#fyp"],
        _ => vec!["#entretenimiento", "#clips", "#parati", "#momentos", "#fyp"],
    }
    .into_iter()
    .map(ToString::to_string)
    .collect();

    let caption = if is_en {
        format!("{title_clean} — Did you expect that ending?").trim().to_string()
    } else {
        format!("{title_clean} — ¿Te esperabas ese final?").trim().to_string()
    };

    TikTokClipPack {
        hook_text,
        caption,
        hashtags: tags,
        ai_used: false,
    }
}

pub async fn generate_tiktok_clip_pack_ai(
    llm: &LlmClient,
    source_title: &str,
    niche: &str,
    target_handle: &str,
    ai_language: &str,
) -> TikTokClipPack {
    let fallback = build_fallback_tiktok_pack(source_title, niche, target_handle, ai_language);
    let prompt = format!(
        "Eres estratega viral de TikTok (nicho: {niche}, idioma: {ai_language}).\n\
         Título original: \"{source_title}\"\n\
         Responde SOLO JSON válido: {{\"hookText\": \"max 40 chars MAYÚSCULAS\", \"caption\": \"1 frase atrapante + pregunta natural sin pedir seguidores ni porcentajes\", \"hashtags\": [\"#tag1\", \"#tag2\", \"#tag3\", \"#tag4\"]}}"
    );

    let Ok(raw) = llm
        .chat(
            vec![
                ChatMessage::system("Responde únicamente JSON válido."),
                ChatMessage::user(prompt),
            ],
            None,
            0.6,
            260,
        )
        .await
    else {
        return fallback;
    };

    let cleaned = RE_THINK.replace_all(&raw, "").trim().to_string();
    let (Some(s), Some(e)) = (cleaned.find('{'), cleaned.rfind('}')) else {
        return fallback;
    };
    if e <= s {
        return fallback;
    }
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&cleaned[s..=e]) else {
        return fallback;
    };

    let hook_raw = parsed
        .get("hookText")
        .or_else(|| parsed.get("hook"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cap_raw = parsed
        .get("caption")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let tags_raw: Vec<String> = parsed
        .get("hashtags")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();

    let hook = sanitize_tiktok_caption_text(hook_raw, target_handle).to_uppercase();
    let cap = sanitize_tiktok_caption_text(cap_raw, target_handle);
    let final_hook = if hook.len() >= 6 && !looks_corrupted_or_spanglish(&hook, ai_language) {
        hook.chars().take(46).collect()
    } else {
        fallback.hook_text
    };
    let final_cap = if cap.len() >= 10 && !looks_corrupted_or_spanglish(&cap, ai_language) {
        cap.chars().take(180).collect()
    } else {
        fallback.caption
    };
    let final_tags = sanitize_tiktok_hashtags(&tags_raw, &fallback.hashtags, 5);

    TikTokClipPack {
        hook_text: final_hook,
        caption: final_cap,
        hashtags: final_tags,
        ai_used: true,
    }
}

pub fn format_funnel_banner_text(target: &GrowthTarget, template: &str) -> String {
    let remaining = target.goal_followers.saturating_sub(target.current_followers);
    let tpl = if template.trim().is_empty() {
        "🔥 Sigue a @{handle} — {current}/{goal} seguidores (faltan {remaining})"
    } else {
        template
    };
    tpl.replace("{handle}", &target.handle)
        .replace("{current}", &target.current_followers.to_string())
        .replace("{goal}", &target.goal_followers.to_string())
        .replace("{remaining}", &remaining.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GrowthClip {
    pub id: String,
    pub filename: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub source_mode: String,
    #[serde(default)]
    pub content_mode: String,
    #[serde(default)]
    pub source_video_id: String,
    #[serde(default)]
    pub source_title: String,
    #[serde(default)]
    pub series_title: String,
    #[serde(default)]
    pub series_id: String,
    #[serde(default)]
    pub part: Option<usize>,
    #[serde(default)]
    pub topic_used: String,
    #[serde(default)]
    pub auto_generated: bool,
    #[serde(default)]
    pub target_id: String,
    #[serde(default)]
    pub target_handle: String,
    #[serde(default)]
    pub hook_text: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
    #[serde(default)]
    pub post_text: String,
    #[serde(default)]
    pub duration_sec: f64,
    #[serde(default, rename = "sizeMB")]
    pub size_mb: f64,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub suspense_score: Option<u32>,
    #[serde(default)]
    pub moment_type: Option<String>,
    #[serde(default)]
    pub story_beat: Option<String>,
    #[serde(default)]
    pub render_engine: Option<String>,
    #[serde(default)]
    pub remotion_used: Option<bool>,
    #[serde(default)]
    pub posted: bool,
    #[serde(default)]
    pub upload_status: String,
    #[serde(default)]
    pub upload_error: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl GrowthClip {
    fn is_cdrama(&self) -> bool {
        !self.series_id.is_empty() || self.part.is_some()
            || matches!(self.source_mode.as_str(), "cdrama_narrated" | "epic_moments")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishHistoryEntry {
    pub id: String,
    #[serde(default)]
    pub clip_id: String,
    #[serde(default)]
    pub target_id: String,
    #[serde(default)]
    pub target_handle: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub source_video_id: String,
    #[serde(default)]
    pub visibility: String,
    #[serde(default)]
    pub followers_at_post: Option<u64>,
    #[serde(default)]
    pub published_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthActivityLog {
    pub id: String,
    pub ts: String,
    pub level: String,
    pub target_handle: String,
    pub message: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipRenderRequest {
    pub source_url: String,
    #[serde(default)]
    pub source_title: String,
    #[serde(default)]
    pub target_id: String,
    #[serde(default)]
    pub target_handle: String,
    #[serde(default = "default_niche_gaming")]
    pub niche: String,
    #[serde(default)]
    pub start_sec: f64,
    #[serde(default = "default_dur_sec")]
    pub duration_sec: f64,
    #[serde(default = "default_clip_quality")]
    pub quality: String,
    #[serde(default = "default_clip_mode")]
    pub mode: String,
    #[serde(default)]
    pub hook_text: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
    #[serde(default = "default_true_val")]
    pub progress_bar: bool,
    #[serde(default = "default_true_val")]
    pub anti_duplicate: bool,
    #[serde(default = "default_true_val")]
    pub loudnorm: bool,
    #[serde(default)]
    pub auto_dub: bool,
    #[serde(default)]
    pub dub_voice: String,
}

fn default_niche_gaming() -> String {
    "gaming".to_string()
}
fn default_dur_sec() -> f64 {
    25.0
}
fn default_clip_quality() -> String {
    "1080p30".to_string()
}
fn default_clip_mode() -> String {
    "vertical_blur".to_string()
}
fn default_true_val() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipRenderJob {
    pub id: String,
    pub status: String,
    pub stage: String,
    pub progress: u32,
    pub error: Option<String>,
    pub clip: Option<GrowthClip>,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStatus {
    pub clips_count: usize,
    pub clips_mb: f64,
    pub cdrama_cache_mb: f64,
    pub total_mb: f64,
}

/// Build clean TikTok upload caption & playlist name from a `GrowthClip`.
pub fn build_clean_tiktok_upload_payload(clip: &GrowthClip, handle: &str) -> (String, String) {
    let raw_post = clip.post_text.trim();
    let mut final_post = if !raw_post.is_empty() {
        raw_post
            .lines()
            .map(|ln| {
                if ln.trim().is_empty() {
                    String::new()
                } else {
                    sanitize_tiktok_caption_text(ln, handle)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string()
    } else {
        String::new()
    };

    if final_post.is_empty() {
        let cap = sanitize_tiktok_caption_text(&clip.caption, handle);
        let tags = sanitize_tiktok_hashtags(&clip.hashtags, &[], 5);
        let parts: Vec<String> = [cap, tags.join(" ")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        final_post = parts.join("\n\n");
    }

    let playlist_name: String = sanitize_tiktok_caption_text(&clip.series_title, handle)
        .chars()
        .take(60)
        .collect();
    (final_post, playlist_name)
}

/// Compute next autopilot run ISO timestamp respecting active hours, daily cap, and interval.
#[allow(clippy::too_many_arguments)]
pub fn compute_next_run_at(
    enabled: bool,
    min_interval_min: u32,
    jitter_min: u32,
    videos_per_day: u32,
    uploads_today: u32,
    uploads_today_date: &str,
    active_hours_start: u32,
    active_hours_end: u32,
    last_run_iso: Option<&str>,
    apply_jitter: bool,
) -> Option<String> {
    if !enabled {
        return None;
    }
    let now_local = Local::now();
    let today_key = local_date_key();
    let eff_uploads = if uploads_today_date == today_key {
        uploads_today
    } else {
        0
    };
    let base_min = min_interval_min.max(15) as i64;
    let jitter_offset = if apply_jitter && jitter_min > 0 {
        let j = jitter_min.min(60) as i64;
        rand::thread_rng().gen_range(-j..=j)
    } else {
        0
    };
    let interval_min = (base_min + jitter_offset).max(15);

    let mut cand = if eff_uploads >= videos_per_day.max(1) {
        let tomorrow = (now_local + ChronoDuration::days(1))
            .date_naive()
            .and_hms_opt(active_hours_start.min(23), 5, 0)
            .unwrap();
        tomorrow.and_local_timezone(Local).single().unwrap_or(now_local + ChronoDuration::days(1))
    } else if let Some(last_iso) = last_run_iso
        && let Ok(dt) = DateTime::parse_from_rfc3339(last_iso)
    {
        let next = dt.with_timezone(&Local) + ChronoDuration::minutes(interval_min);
        if next > now_local { next } else { now_local }
    } else {
        now_local
    };

    if !is_within_active_hours(active_hours_start, active_hours_end, cand.hour()) {
        let next_day = if active_hours_start <= active_hours_end && cand.hour() > active_hours_end {
            cand + ChronoDuration::days(1)
        } else {
            cand
        };
        if let Some(naive) = next_day
            .date_naive()
            .and_hms_opt(active_hours_start.min(23), 5, 0)
            && let Some(loc) = naive.and_local_timezone(Local).single()
        {
            cand = loc;
        }
    }
    let _ = cand.weekday(); // keep Datelike used cleanly
    Some(cand.with_timezone(&Utc).to_rfc3339())
}

pub fn compute_growth_analytics(
    target: &GrowthTarget,
    publish_history: &[PublishHistoryEntry],
) -> serde_json::Value {
    let cur = target.current_followers;
    let start = target
        .extra
        .get("startFollowers")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let goal = target.goal_followers.max(100);
    let remaining = goal.saturating_sub(cur);

    let week_cutoff = Utc::now() - ChronoDuration::days(7);
    let target_posts: Vec<&PublishHistoryEntry> = publish_history
        .iter()
        .filter(|p| {
            p.target_id == target.id
                || (!target.handle.is_empty() && p.target_handle == target.handle)
        })
        .collect();
    let uploads_last_7d = target_posts
        .iter()
        .filter(|p| {
            DateTime::parse_from_rfc3339(&p.published_at)
                .map(|dt| dt.with_timezone(&Utc) >= week_cutoff)
                .unwrap_or(false)
        })
        .count();

    let mut topic_counts: HashMap<String, usize> = HashMap::new();
    for p in &target_posts {
        let t = p.topic.trim();
        if !t.is_empty() {
            *topic_counts.entry(t.to_string()).or_insert(0) += 1;
        }
    }
    let mut top_topics: Vec<(String, usize)> = topic_counts.into_iter().collect();
    top_topics.sort_by_key(|a| std::cmp::Reverse(a.1));
    let top_topics_json: Vec<serde_json::Value> = top_topics
        .into_iter()
        .take(4)
        .map(|(topic, count)| serde_json::json!({ "topic": topic, "count": count }))
        .collect();

    serde_json::json!({
        "gainedTotal": cur as i64 - start as i64,
        "remaining": remaining,
        "uploadsLast7d": uploads_last_7d,
        "totalRecordedUploads": target_posts.len(),
        "topTopics": top_topics_json,
    })
}

/// Build the FFmpeg filter_complex string for vertical 9:16 clip rendering (blur background or center crop,
/// optional anti-duplicate micro-transform, hook banner drawtext, and progress bar).
#[allow(clippy::too_many_arguments)]
pub fn build_vertical_clip_filtergraph(
    mode: &str,
    width: u32,
    height: u32,
    duration_sec: f64,
    hook_text: &str,
    progress_bar: bool,
    anti_duplicate: bool,
    ass_path: Option<&Path>,
) -> String {
    let mut chain = Vec::new();
    let eq_filter = if anti_duplicate {
        "eq=brightness=0.015:contrast=1.04:saturation=1.06"
    } else {
        "eq=contrast=1.02:saturation=1.03"
    };

    if mode == "center_crop" {
        chain.push(format!(
            "[0:v]scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},setsar=1,{eq_filter}[base]"
        ));
    } else {
        // Default: vertical_blur (blurred 9:16 backdrop + crisp centered foreground)
        chain.push(format!(
            "[0:v]split=2[bg_in][fg_in];\
             [bg_in]scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},boxblur=24:4,eq=brightness=-0.12[bg];\
             [fg_in]scale={width}:-2:force_original_aspect_ratio=decrease,{eq_filter}[fg];\
             [bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1[base]"
        ));
    }

    let mut cur_label = "base".to_string();
    let clean_hook = escape_drawtext_text(hook_text);
    if !clean_hook.is_empty() {
        let fs = if width <= 720 { 38 } else { 54 };
        let y_pos = if width <= 720 { 130 } else { 190 };
        chain.push(format!(
            "[{cur_label}]drawtext=fontfile='{FONT_PATH}':expansion=none:text='{clean_hook}':fontsize={fs}:fontcolor=white:borderw=4:bordercolor=black:x=(w-text_w)/2:y={y_pos}[hooked]"
        ));
        cur_label = "hooked".to_string();
    }

    if progress_bar && duration_sec > 1.0 {
        let bar_h = if width <= 720 { 8 } else { 12 };
        let bar_y = height.saturating_sub(if width <= 720 { 110 } else { 165 });
        chain.push(format!(
            "[{cur_label}]drawbox=x=0:y={bar_y}:w='iw*min(1,t/{duration_sec:.2})':h={bar_h}:color=0x00F0FF@0.92:t=fill[pbar]"
        ));
        cur_label = "pbar".to_string();
    }

    if let Some(ass) = ass_path {
        let esc = ass
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace(':', "\\:");
        chain.push(format!("[{cur_label}]ass='{esc}'[vout]"));
    } else {
        chain.push(format!("[{cur_label}]null[vout]"));
    }

    chain.join(";")
}

/// Escapes user text for FFmpeg `drawtext` inside single quotes with `expansion=none`,
/// neutralizing filtergraph delimiters (`\`, `/`, `:`, `;`, `,`, `[`, `]`, `%`, quotes, control chars).
pub fn escape_drawtext_text(raw: &str) -> String {
    let cleaned: String = strip_non_bmp_for_drawtext(raw)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut out = String::with_capacity(cleaned.len() + 16);
    for ch in cleaned.trim().chars() {
        match ch {
            '\'' | '"' => {}
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            ':' => out.push_str("\\:"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '%' => out.push_str("%%"),
            other => out.push(other),
        }
    }
    out
}

/// Optional async trait for video clip discovery (wired by `p9x-server` to `p9x-stream`).
pub trait ClipSearchProvider: Send + Sync {
    fn search_clips<'a>(
        &'a self,
        query: &'a str,
        short_only: bool,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = P9xResult<Vec<serde_json::Value>>> + Send + 'a>>;
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GrowthUploadOptions {
    pub target_id: String,
    pub visibility: String,
    pub dry_run: bool,
    pub allow_comments: Option<bool>,
    pub allow_duet: Option<bool>,
    pub allow_stitch: Option<bool>,
}

/// Acknowledgements must explicitly confirm a publication to change clip state.
pub fn publication_confirmed(result: &serde_json::Value) -> bool {
    result["ok"].as_bool() == Some(true)
        && result["posted"].as_bool() == Some(true)
        && result["dry_run"].as_bool() != Some(true)
}

/// Optional async trait for TikTok uploading (wired by `p9x-server` to `p9x-stealth`).
pub trait TikTokUploadProvider: Send + Sync {
    fn upload_clip<'a>(
        &'a self,
        account_id: &'a str,
        video_path: &'a Path,
        caption: &'a str,
        options: &'a GrowthUploadOptions,
    ) -> Pin<Box<dyn Future<Output = P9xResult<serde_json::Value>> + Send + 'a>>;
}

#[derive(Debug)]
struct InnerGrowth {
    clips: Vec<GrowthClip>,
    publish_history: Vec<PublishHistoryEntry>,
    activity_logs: Vec<GrowthActivityLog>,
    active_jobs: HashMap<String, ClipRenderJob>,
    global_paused: bool,
}

#[derive(Clone)]
pub struct GrowthStudio {
    pub paths: AppPaths,
    pub store: Arc<AccountStore>,
    pub bus: EventBus,
    pub llm: LlmClient,
    pub tts: TtsClient,
    pub cdrama: CdramaEngine,
    pub clips_dir: PathBuf,
    clips_index_path: PathBuf,
    publish_history_path: PathBuf,
    activity_log_path: PathBuf,
    global_state_path: PathBuf,
    search_provider: Option<Arc<dyn ClipSearchProvider>>,
    upload_provider: Option<Arc<dyn TikTokUploadProvider>>,
    inner: Arc<Mutex<InnerGrowth>>,
    publication_lock: Arc<tokio::sync::Mutex<()>>,
}

impl GrowthStudio {
    pub fn new(
        paths: AppPaths,
        store: Arc<AccountStore>,
        bus: EventBus,
        llm: LlmClient,
        tts: TtsClient,
        search_provider: Option<Arc<dyn ClipSearchProvider>>,
        upload_provider: Option<Arc<dyn TikTokUploadProvider>>,
    ) -> Self {
        let clips_dir = paths.root.join("growth_clips");
        let _ = std::fs::create_dir_all(&clips_dir);
        let clips_index_path = clips_dir.join("clips_index.json");
        let publish_history_path = clips_dir.join("publish_history.json");
        let activity_log_path = clips_dir.join("activity_log.json");
        let global_state_path = clips_dir.join("global_state.json");

        let clips: Vec<GrowthClip> = std::fs::read_to_string(&clips_index_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let publish_history: Vec<PublishHistoryEntry> =
            std::fs::read_to_string(&publish_history_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
        let activity_logs: Vec<GrowthActivityLog> = std::fs::read_to_string(&activity_log_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let global_paused = std::fs::read_to_string(&global_state_path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.get("globalPaused").and_then(|b| b.as_bool()))
            .unwrap_or(false);

        let cdrama = CdramaEngine::new(paths.clone(), llm.clone());

        Self {
            paths,
            store,
            bus,
            llm,
            tts,
            cdrama,
            clips_dir,
            clips_index_path,
            publish_history_path,
            activity_log_path,
            global_state_path,
            search_provider,
            upload_provider,
            publication_lock: Arc::default(),
            inner: Arc::new(Mutex::new(InnerGrowth {
                clips,
                publish_history,
                activity_logs,
                active_jobs: HashMap::new(),
                global_paused,
            })),
        }
    }

    pub fn is_global_paused(&self) -> bool {
        self.inner.lock().unwrap().global_paused
    }

    pub fn set_global_paused(&self, paused: bool) -> P9xResult<bool> {
        {
            let mut g = self.inner.lock().unwrap();
            g.global_paused = paused;
        }
        atomic_write_json(
            &self.global_state_path,
            &serde_json::json!({
                "globalPaused": paused,
                "updatedAt": Utc::now().to_rfc3339(),
            }),
            None,
        )?;
        self.log_activity(
            if paused { "warn" } else { "info" },
            "sistema",
            if paused {
                "Piloto automático global PAUSADO."
            } else {
                "Piloto automático global REANUDADO."
            },
        );
        self.emit_state();
        Ok(paused)
    }

    pub fn log_activity(&self, level: &str, target_handle: &str, message: &str) {
        let entry = GrowthActivityLog {
            id: short_id("log"),
            ts: Utc::now().to_rfc3339(),
            level: level.to_string(),
            target_handle: clean_handle(target_handle),
            message: message.to_string(),
            extra: HashMap::new(),
        };
        {
            let mut g = self.inner.lock().unwrap();
            g.activity_logs.insert(0, entry.clone());
            if g.activity_logs.len() > MAX_ACTIVITY_LOGS {
                g.activity_logs.truncate(MAX_ACTIVITY_LOGS);
            }
            let _ = atomic_write_json(&self.activity_log_path, &g.activity_logs, None);
        }
        if let Ok(v) = serde_json::to_value(&entry) {
            self.bus.emit("growth_activity", v);
        }
    }

    pub fn record_published_item(
        &self,
        clip: &GrowthClip,
        visibility: &str,
        followers_at_post: Option<u64>,
    ) {
        let mut g = self.inner.lock().unwrap();
        g.publish_history.insert(
            0,
            PublishHistoryEntry {
                id: short_id("pub"),
                clip_id: clip.id.clone(),
                target_id: clip.target_id.clone(),
                target_handle: clip.target_handle.clone(),
                topic: clip.topic_used.clone(),
                source_video_id: clip.source_video_id.clone(),
                visibility: visibility.to_string(),
                followers_at_post,
                published_at: Utc::now().to_rfc3339(),
                extra: HashMap::new(),
            },
        );
        if g.publish_history.len() > MAX_PUBLISH_HISTORY {
            g.publish_history.truncate(MAX_PUBLISH_HISTORY);
        }
        let _ = atomic_write_json(&self.publish_history_path, &g.publish_history, None);
    }

    pub fn register_rendered_clip(&self, clip: GrowthClip) -> P9xResult<GrowthClip> {
        if Path::new(&clip.filename).file_name().and_then(|value| value.to_str()) != Some(&clip.filename)
            || !std::fs::metadata(self.clips_dir.join(&clip.filename)).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
        {
            return Err(P9xError::BadGateway("El motor no produjo un clip válido.".into()));
        }
        let mut state = self.inner.lock().unwrap();
        let mut clips = state.clips.clone();
        clips.insert(0, clip.clone());
        atomic_write_json(&self.clips_index_path, &clips, None)?;
        state.clips = clips;
        drop(state);
        self.emit_state();
        Ok(clip)
    }

    pub fn list_clips(&self) -> Vec<GrowthClip> {
        self.inner.lock().unwrap().clips.clone()
    }

    pub fn mark_clip_posted(&self, clip_id: &str) -> P9xResult<GrowthClip> {
        self.update_clip(clip_id, |clip| {
            if clip.is_cdrama() {
                return Err(P9xError::Conflict("La parte C-Drama requiere confirmación de TikTok.".into()));
            }
            clip.posted = true;
            clip.upload_status = "posted".into();
            Ok(())
        })
    }

    fn update_clip(&self, id: &str, update: impl FnOnce(&mut GrowthClip) -> P9xResult<()>) -> P9xResult<GrowthClip> {
        let mut state = self.inner.lock().unwrap();
        let mut clips = state.clips.clone();
        let clip = clips.iter_mut().find(|clip| clip.id == id)
            .ok_or_else(|| P9xError::NotFound("Clip no encontrado.".into()))?;
        update(clip)?;
        let updated = clip.clone();
        atomic_write_json(&self.clips_index_path, &clips, None)?;
        state.clips = clips;
        drop(state);
        self.emit_state();
        Ok(updated)
    }

    pub fn delete_clip(&self, clip_id: &str) -> P9xResult<bool> {
        let filename = {
            let mut g = self.inner.lock().unwrap();
            let pos = g
                .clips
                .iter()
                .position(|x| x.id == clip_id)
                .ok_or_else(|| P9xError::NotFound("Clip no encontrado.".into()))?;
            if matches!(g.clips[pos].upload_status.as_str(), "uploading" | "confirmed_pending_queue") {
                return Err(P9xError::Conflict("La publicación tiene una confirmación pendiente.".into()));
            }
            let rem = g.clips.remove(pos);
            let _ = atomic_write_json(&self.clips_index_path, &g.clips, None);
            rem.filename
        };
        if !filename.is_empty() {
            let candidate = self.clips_dir.join(&filename);
            if let Ok(verified) =
                p9x_core::util::ensure_existing_path_within(&self.clips_dir, &candidate)
            {
                let _ = std::fs::remove_file(verified);
            }
        }
        self.emit_state();
        Ok(true)
    }

    pub fn build_funnel_promo_messages(&self, override_funnel: Option<&GrowthFunnel>) -> Vec<String> {
        let cfg = self.store.snapshot();
        let funnel = override_funnel.unwrap_or(&cfg.growth_funnel);
        if !funnel.enabled {
            return Vec::new();
        }
        cfg.growth_targets
            .iter()
            .filter(|t| {
                t.extra
                    .get("promoteInLive")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
            })
            .map(|t| format_funnel_banner_text(t, &funnel.template))
            .collect()
    }

    pub fn get_storage_status(&self) -> StorageStatus {
        let dir_stats = |dir: &Path| -> (usize, f64) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return (0, 0.0);
            };
            let mut count = 0_usize;
            let mut bytes = 0_u64;
            for e in rd.flatten() {
                if let Ok(m) = e.metadata()
                    && m.is_file()
                    && e.path().extension().and_then(|s| s.to_str()) == Some("mp4")
                {
                    count += 1;
                    bytes += m.len();
                }
            }
            (count, ((bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0)
        };
        let (clips_count, clips_mb) = dir_stats(&self.clips_dir);
        let (_, cdrama_cache_mb) = dir_stats(&self.cdrama.series_cache_dir);
        StorageStatus {
            clips_count,
            clips_mb,
            cdrama_cache_mb,
            total_mb: ((clips_mb + cdrama_cache_mb) * 100.0).round() / 100.0,
        }
    }

    pub fn cleanup_storage(&self, older_than_days: u64) -> P9xResult<serde_json::Value> {
        let cutoff = std::time::SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(older_than_days * 86_400))
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        let mut deleted = 0_usize;
        if let Ok(rd) = std::fs::read_dir(&self.clips_dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("mp4")
                    && let Ok(m) = e.metadata()
                    && let Ok(mtime) = m.modified()
                    && mtime < cutoff
                    && std::fs::remove_file(&p).is_ok()
                {
                    deleted += 1;
                }
            }
        }
        self.emit_state();
        Ok(serde_json::json!({ "ok": true, "deletedFiles": deleted, "storage": self.get_storage_status() }))
    }

    pub async fn search_clips(
        &self,
        query: &str,
        short_only: bool,
        limit: usize,
    ) -> P9xResult<Vec<serde_json::Value>> {
        if let Some(ref sp) = self.search_provider {
            return sp.search_clips(query, short_only, limit).await;
        }
        Err(P9xError::ServiceUnavailable(
            "Proveedor de búsqueda de clips no conectado.".into(),
        ))
    }

    pub fn clip_for_upload(&self, id: &str) -> P9xResult<(GrowthClip, PathBuf)> {
        let clip = self.inner.lock().unwrap().clips.iter().find(|c| c.id == id)
            .cloned().ok_or_else(|| P9xError::NotFound("Clip no encontrado.".into()))?;
        let root = self.clips_dir.canonicalize()?;
        let path = root.join(&clip.filename).canonicalize()
            .map_err(|_| P9xError::NotFound("Archivo MP4 no encontrado en disco.".into()))?;
        if !path.starts_with(&root) || !std::fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
            || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp4")) {
            return Err(P9xError::BadRequest("Ruta de clip inválida.".into()));
        }
        Ok((clip, path))
    }

    pub async fn upload_clip_to_tiktok(
        &self,
        clip_id: &str,
        options: &GrowthUploadOptions,
    ) -> P9xResult<serde_json::Value> {
        let _guard = self.publication_lock.try_lock()
            .map_err(|_| P9xError::Conflict("Ya hay una publicación de clips en curso.".into()))?;
        let clip = self.list_clips().into_iter().find(|clip| clip.id == clip_id)
            .ok_or_else(|| P9xError::NotFound("Clip no encontrado.".into()))?;
        let identity = match (clip.series_id.as_str(), clip.part) {
            (id, Some(part)) if !id.is_empty() && part > 0 => Some((id, part)),
            _ if clip.is_cdrama() && !options.dry_run => return Err(P9xError::Conflict(
                "Clip C-Drama heredado sin serie y parte verificadas.".into()
            )),
            _ => None,
        };
        if !options.dry_run && let Some((series, part)) = identity
            && clip.upload_status == "confirmed_pending_queue"
        {
            self.complete_cdrama_publication(clip_id, series, part)?;
            return Ok(serde_json::json!({"ok": true, "posted": true, "reconciled": true}));
        }
        if clip.posted && !options.dry_run {
            return Err(P9xError::Conflict("El clip ya figura como publicado.".into()));
        }

        let (_, video_path) = self.clip_for_upload(clip_id)?;
        let target_id = if options.target_id.is_empty() { &clip.target_id } else { &options.target_id };
        let config = self.store.snapshot();
        let target = config.growth_targets.iter().find(|t| &t.id == target_id)
            .ok_or_else(|| P9xError::FailedDependency("Selecciona una campaña TikTok con cuenta asociada.".into()))?;
        let up = self.upload_provider.as_ref().ok_or_else(|| P9xError::ServiceUnavailable(
            "Proveedor de subida TikTok no conectado.".into()
        ))?;
        let episode = identity.filter(|_| !options.dry_run);
        if let Some((series, part)) = episode {
            if self.cdrama.publication_part_uploaded(series, part, &target.handle)? {
                return Err(P9xError::Conflict("La parte C-Drama ya se publicó.".into()));
            }
            let clips = self.list_clips();
            let edition = |other: &&GrowthClip| other.series_id == series && other.part == Some(part);
            if clips.iter().filter(edition).any(|clip| clip.posted) {
                return Err(P9xError::Conflict("La parte C-Drama ya se publicó.".into()));
            }
            if clips.iter().filter(edition).any(|other|
                matches!(other.upload_status.as_str(), "uploading" | "confirmed_pending_queue"))
            {
                return Err(P9xError::Conflict("La parte tiene una publicación pendiente de verificar en TikTok.".into()));
            }
            self.update_clip(clip_id, |clip| {
                clip.upload_status = "uploading".into();
                Ok(())
            })?;
        }
        let (caption, _) = build_clean_tiktok_upload_payload(&clip, &target.handle);
        let result = up.upload_clip(&target.account_id, &video_path, &caption, options).await?;
        if let Some((series, part)) = episode {
            if publication_confirmed(&result) {
                self.update_clip(clip_id, |clip| {
                    clip.upload_status = "confirmed_pending_queue".into();
                    Ok(())
                })?;
                self.complete_cdrama_publication(clip_id, series, part)?;
            } else if result["ok"] == false && result["posted"] != true {
                self.update_clip(clip_id, |clip| {
                    clip.upload_status = "error".into();
                    Ok(())
                })?;
            }
        } else if !options.dry_run && publication_confirmed(&result) {
            self.mark_clip_posted(clip_id)?;
        }
        Ok(result)
    }

    fn complete_cdrama_publication(&self, id: &str, series: &str, part: usize) -> P9xResult<()> {
        self.cdrama.record_published_part(series, part)?;
        self.update_clip(id, |clip| {
            clip.posted = true;
            clip.upload_status = "posted".into();
            Ok(())
        })?;
        Ok(())
    }

    /// Download via `yt-dlp`, optionally dub+SFX, and encode vertical 9:16 MP4 via FFmpeg.
    fn create_render_job(&self) -> P9xResult<ClipRenderJob> {
        let mut state = self.inner.lock().unwrap();
        if state.active_jobs.values().any(|job| job.status == "running") {
            return Err(P9xError::Conflict("Ya hay un render de Growth en curso.".into()));
        }
        if state.active_jobs.len() >= 24 && let Some(oldest) = state.active_jobs.values().min_by_key(|job| &job.started_at).map(|job| job.id.clone()) {
            state.active_jobs.remove(&oldest);
        }
        let job = ClipRenderJob {
            id: short_id("job"),
            status: "running".into(),
            stage: "downloading".into(),
            progress: 10,
            error: None,
            clip: None,
            started_at: Utc::now().to_rfc3339(),
        };
        state.active_jobs.insert(job.id.clone(), job.clone());
        drop(state);
        self.bus.emit("growth_clip_job", serde_json::json!(job));
        Ok(job)
    }

    pub fn queue_clip_render(&self, req: ClipRenderRequest) -> P9xResult<ClipRenderJob> {
        let url = assert_safe_media_source_url(&req.source_url)?;
        if !matches!(url.host_str(), Some("www.youtube.com" | "youtube.com" | "youtu.be" | "www.dailymotion.com" | "dailymotion.com" | "dai.ly"))
            || url.port().is_some() || !url.username().is_empty() || url.password().is_some()
        {
            return Err(P9xError::BadRequest("Usa una URL de YouTube o Dailymotion.".into()));
        }
        let job = self.create_render_job()?;
        let studio = self.clone();
        let run = job.clone();
        tokio::spawn(async move {
            let _ = studio.run_render_job(req, run).await;
        });
        Ok(job)
    }

    pub async fn render_clip_sync(&self, req: ClipRenderRequest) -> P9xResult<GrowthClip> {
        assert_safe_media_source_url(&req.source_url)?;
        self.run_render_job(req, self.create_render_job()?).await
    }

    async fn run_render_job(&self, req: ClipRenderRequest, mut job: ClipRenderJob) -> P9xResult<GrowthClip> {
        let clip_id = short_id("clip");
        let out_mp4 = self.clips_dir.join(format!("{clip_id}.mp4"));
        let tmpdir = std::env::temp_dir().join(format!("p9x_clip_{}", uuid::Uuid::new_v4()));
        let result = self.render_clip_file(req, clip_id, &out_mp4, &tmpdir).await;
        let _ = std::fs::remove_dir_all(tmpdir);
        match &result {
            Ok(clip) => {
                job.status = "ready".into();
                job.stage = "done".into();
                job.progress = 100;
                job.clip = Some(clip.clone());
            }
            Err(err) => {
                let _ = std::fs::remove_file(out_mp4);
                job.status = "error".into();
                job.stage = "failed".into();
                job.error = Some(err.to_string());
            }
        }
        self.inner.lock().unwrap().active_jobs.insert(job.id.clone(), job.clone());
        self.bus.emit("growth_clip_job", serde_json::json!(job));
        self.emit_state();
        result
    }

    async fn render_clip_file(
        &self,
        req: ClipRenderRequest,
        clip_id: String,
        out_mp4: &Path,
        tmpdir: &Path,
    ) -> P9xResult<GrowthClip> {
        let out_filename = format!("{clip_id}.mp4");
        std::fs::create_dir(tmpdir)?;
        let raw_dl = tmpdir.join("source.mp4");

        let mut downloader = Command::new("yt-dlp");
        downloader
            .kill_on_drop(true)
            .args([
                "--ignore-config",
                "-f",
                "bestvideo[height<=1080][ext=mp4]+bestaudio[ext=m4a]/best[height<=1080][ext=mp4]/best",
                "--merge-output-format",
                "mp4",
                "--no-playlist",
                "-o",
                &raw_dl.to_string_lossy(),
                &req.source_url,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let dl_status = tokio::time::timeout(std::time::Duration::from_secs(300), downloader.status()).await
            .map_err(|_| P9xError::ServiceUnavailable("La descarga del video excedió el tiempo permitido.".into()))?
            .map_err(|_| P9xError::ServiceUnavailable("No se pudo iniciar yt-dlp.".into()))?;

        if !dl_status.success() || !raw_dl.exists() {
            return Err(P9xError::BadGateway("yt-dlp no pudo descargar el video origen.".into()));
        }

        let (w, h) = if req.quality == "720p30" {
            (720_u32, 1280_u32)
        } else {
            (1080_u32, 1920_u32)
        };
        let dur = req.duration_sec.clamp(8.0, 120.0);

        // Optional dub + SFX pass
        let mut custom_audio: Option<PathBuf> = None;
        let mut custom_ass: Option<PathBuf> = None;
        if req.auto_dub {
            let dub_wav = tmpdir.join("dubbed.wav");
            let dub_ass = tmpdir.join("dubbed.ass");
            let dub_opts = ClipDubSfxOptions {
                voice: req.dub_voice.clone(),
                auto_dub: true,
                enable_sfx: true,
                enable_subtitles: true,
                width: w,
                height: h,
                has_orig_audio: true,
                start_sec: req.start_sec,
                duration_sec: dur,
            };
            if let Ok(res) = process_clip(
                &raw_dl,
                &dub_wav,
                &dub_ass,
                &self.paths.data_dir.join("sfx"),
                &self.llm,
                &self.tts,
                Vec::new(),
                "unknown",
                0.0,
                &dub_opts,
            )
            .await
            {
                if dub_wav.exists() {
                    custom_audio = Some(dub_wav);
                }
                if res.subtitled && dub_ass.exists() {
                    custom_ass = Some(dub_ass);
                }
            }
        }

        let fc = build_vertical_clip_filtergraph(
            &req.mode,
            w,
            h,
            dur,
            &req.hook_text,
            req.progress_bar,
            req.anti_duplicate,
            custom_ass.as_deref(),
        );

        let mut args = vec![
            "-y".to_string(),
            "-v".to_string(),
            "error".to_string(),
            "-ss".to_string(),
            format!("{:.3}", req.start_sec.max(0.0)),
            "-t".to_string(),
            format!("{dur:.3}"),
            "-i".to_string(),
            raw_dl.to_string_lossy().to_string(),
        ];
        if let Some(ref ca) = custom_audio {
            args.extend(["-i".to_string(), ca.to_string_lossy().to_string()]);
        }

        let use_vaapi = Path::new(VAAPI_DEVICE).exists();
        if use_vaapi {
            args.extend([
                "-vaapi_device".to_string(),
                VAAPI_DEVICE.to_string(),
                "-filter_complex".to_string(),
                format!("{fc};[vout]format=nv12,hwupload[vup]"),
                "-map".to_string(),
                "[vup]".to_string(),
                "-c:v".to_string(),
                "h264_vaapi".to_string(),
                "-b:v".to_string(),
                "4200k".to_string(),
            ]);
        } else {
            args.extend([
                "-filter_complex".to_string(),
                fc,
                "-map".to_string(),
                "[vout]".to_string(),
                "-c:v".to_string(),
                "libx264".to_string(),
                "-preset".to_string(),
                "veryfast".to_string(),
                "-crf".to_string(),
                "20".to_string(),
                "-pix_fmt".to_string(),
                "yuv420p".to_string(),
            ]);
        }

        if custom_audio.is_some() {
            args.extend(["-map".to_string(), "1:a:0".to_string()]);
        } else {
            args.extend(["-map".to_string(), "0:a:0?".to_string()]);
            if req.loudnorm {
                args.extend([
                    "-af".to_string(),
                    "loudnorm=I=-14:TP=-1.5:LRA=11".to_string(),
                ]);
            }
        }

        args.extend([
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "160k".to_string(),
            "-movflags".to_string(),
            "+faststart".to_string(),
            "-map_metadata".to_string(),
            "-1".to_string(),
            out_mp4.to_string_lossy().to_string(),
        ]);

        let mut encoder = Command::new("ffmpeg");
        encoder.kill_on_drop(true).args(&args)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let ff_status = tokio::time::timeout(std::time::Duration::from_secs(300), encoder.status()).await
            .map_err(|_| P9xError::ServiceUnavailable("FFmpeg excedió el tiempo permitido.".into()))?
            .map_err(|_| P9xError::ServiceUnavailable("No se pudo iniciar FFmpeg.".into()))?;
        if !ff_status.success() {
            return Err(P9xError::BadGateway("FFmpeg falló renderizando clip 9:16.".into()));
        }

        let size_mb = std::fs::metadata(out_mp4)
            .map(|m| ((m.len() as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0)
            .unwrap_or(0.0);
        let tags = sanitize_tiktok_hashtags(&req.hashtags, &["#viral".into(), "#fyp".into()], 5);
        let post_text = format!("{}\n\n{}", req.caption.trim(), tags.join(" ")).trim().to_string();

        let clip = GrowthClip {
            id: clip_id,
            filename: out_filename.clone(),
            url: format!("/clips-assets/{out_filename}"),
            source_url: req.source_url.clone(),
            source_mode: "youtube_clip".into(),
            content_mode: "clip".into(),
            source_video_id: extract_youtube_video_id(&req.source_url),
            source_title: req.source_title,
            target_id: req.target_id,
            target_handle: clean_handle(&req.target_handle),
            hook_text: req.hook_text,
            caption: req.caption,
            hashtags: tags,
            post_text,
            duration_sec: dur,
            size_mb,
            mode: req.mode,
            quality: req.quality,
            created_at: Utc::now().to_rfc3339(),
            ..GrowthClip::default()
        };

        self.register_rendered_clip(clip)
    }

    /// Generate a TikTok Gaming Story clip using `crate::story`.
    pub async fn produce_story_clip(
        &self,
        preferred_game: &str,
        target_handle: &str,
    ) -> P9xResult<GrowthClip> {
        let history_path = self.paths.data_dir.join("tiktok_stories_history.json");
        let story = pick_story(&history_path, &self.llm, preferred_game).await;
        let clip_id = short_id("story");
        let filename = format!("{clip_id}.mp4");
        let out_mp4 = self.clips_dir.join(&filename);
        let res = render_story_video(&self.paths, &self.tts, &story, &out_mp4).await?;
        let size_mb = std::fs::metadata(&out_mp4)
            .map(|m| ((m.len() as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0)
            .unwrap_or(0.0);

        let clip = GrowthClip {
            id: clip_id,
            filename: filename.clone(),
            url: format!("/clips-assets/{filename}"),
            source_mode: "tiktok_story".into(),
            content_mode: "story".into(),
            source_title: res.title.clone(),
            target_handle: clean_handle(target_handle),
            hook_text: story.title,
            caption: res.caption.clone(),
            hashtags: res.hashtags.clone(),
            post_text: format!("{}\n\n{}", res.caption, res.hashtags.join(" ")),
            duration_sec: res.duration,
            size_mb,
            mode: "tiktok_story".into(),
            quality: "1080p30".into(),
            auto_generated: true,
            created_at: Utc::now().to_rfc3339(),
            ..GrowthClip::default()
        };
        self.register_rendered_clip(clip)
    }

    fn clip_library(&self, indexed: &[GrowthClip], series: &[crate::cdrama::CdramaSeries]) -> serde_json::Value {
        let files: std::collections::BTreeMap<_, _> = std::fs::read_dir(&self.clips_dir).into_iter().flatten()
            .flatten().filter_map(|entry| {
                let filename = entry.file_name().into_string().ok()?;
                let metadata = entry.metadata().ok()?;
                (entry.file_type().ok()?.is_file() && metadata.len() > 0
                    && Path::new(&filename).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp4")))
                    .then_some((filename, metadata.len()))
            }).collect();
        let names: HashSet<_> = indexed.iter().map(|clip| clip.filename.as_str()).collect();
        let mut clips: Vec<_> = indexed.iter().map(|clip| {
            let mut item = serde_json::json!(clip);
            item["fileStatus"] = serde_json::json!(if files.contains_key(&clip.filename) { "present" } else { "missing" });
            item["queueStatus"] = serde_json::json!(if clip.is_cdrama() {
                if let (id, Some(part)) = (clip.series_id.as_str(), clip.part) {
                    series.iter().find(|series| series.id == id)
                        .and_then(|series| series.parts.iter().find(|item| item.part == part))
                        .map_or("unavailable", |part| if part.uploaded { "published" } else { "pending" })
                } else { "unlinked" }
            } else { "" });
            item
        }).collect();
        clips.extend(files.into_iter().filter(|(filename, _)| !names.contains(filename.as_str()))
            .map(|(filename, bytes)| serde_json::json!({
                "id": format!("unindexed:{filename}"), "filename": filename, "sourceTitle": filename,
                "fileStatus": "unindexed", "sizeMB": (bytes as f64 / 10485.76).round() / 100.0,
            })));
        serde_json::json!(clips)
    }

    pub fn get_state_snapshot(&self) -> serde_json::Value {
        let cfg = self.store.snapshot();
        let g = self.inner.lock().unwrap();
        let targets: Vec<serde_json::Value> = cfg
            .growth_targets
            .iter()
            .map(|t| {
                let mut val = serde_json::to_value(t).unwrap_or_default();
                if let Some(obj) = val.as_object_mut() {
                    obj.insert(
                        "analytics".into(),
                        compute_growth_analytics(t, &g.publish_history),
                    );
                }
                val
            })
            .collect();

        let series = self.cdrama.list_series();
        serde_json::json!({
            "globalPaused": g.global_paused,
            "targets": targets,
            "funnel": cfg.growth_funnel,
            "clips": self.clip_library(&g.clips, &series),
            "activeJobs": g.active_jobs.values().collect::<Vec<_>>(),
            "activityLogs": g.activity_logs,
            "publishHistory": g.publish_history.iter().take(40).collect::<Vec<_>>(),
            "storage": self.get_storage_status(),
            "cdramaSeries": series,
        })
    }

    pub fn emit_state(&self) {
        self.bus.emit("growth_state", self.get_state_snapshot());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_library_preserves_legacy_index_and_classifies_files() {
        let root = std::env::temp_dir().join(short_id("p9x-clip-library"));
        let paths = AppPaths::new(&root);
        let studio = GrowthStudio::new(
            paths.clone(), Arc::new(AccountStore::load(paths).unwrap()),
            EventBus::new(8), LlmClient::default(), TtsClient::default(), None, None,
        );
        let index = r#"[{"id":"old","filename":"indexed.mp4","sourceMode":"cdrama_narrated"},{"id":"lost","filename":"missing.mp4"}]"#;
        std::fs::write(&studio.clips_index_path, index).unwrap();
        for file in ["indexed.mp4", "unindexed.mp4"] {
            std::fs::write(studio.clips_dir.join(file), b"fixture").unwrap();
        }
        std::fs::write(studio.clips_dir.join("empty.mp4"), b"").unwrap();
        let indexed = serde_json::from_str::<Vec<GrowthClip>>(index).unwrap();
        let clips = studio.clip_library(&indexed, &[]);
        assert_eq!(clips.as_array().unwrap().len(), 3);
        assert_eq!(clips[0]["fileStatus"], "present");
        assert_eq!(clips[0]["queueStatus"], "unlinked");
        assert_eq!(clips[1]["fileStatus"], "missing");
        assert_eq!(clips[2]["fileStatus"], "unindexed");
        assert_eq!(std::fs::read_to_string(&studio.clips_index_path).unwrap(), index);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn confirmed_cdrama_upload_recovers_without_remote_retry_or_moving_other_part() {
        let root = std::env::temp_dir().join(short_id("p9x-cdrama-confirmed"));
        let paths = AppPaths::new(&root);
        let data = paths.cdrama_series_queue_json.parent().unwrap();
        std::fs::create_dir_all(data).unwrap();
        std::fs::write(&paths.cdrama_series_queue_json, r#"{
            "series":[{"id":"series","status":"active","total_parts":3,"next_part":3,"uploaded_parts":0,
                "parts":[{"part":1,"start_sec":0,"end_sec":1},{"part":2,"start_sec":1,"end_sec":2},
                {"part":3,"start_sec":2,"end_sec":3}]}]
        }"#).unwrap();
        let clips = root.join("growth_clips");
        std::fs::create_dir_all(&clips).unwrap();
        std::fs::write(clips.join("clips_index.json"), r#"[
            {"id":"clip","filename":"clip.mp4","seriesId":"series","part":1,
            "uploadStatus":"confirmed_pending_queue"}
        ]"#).unwrap();
        let studio = GrowthStudio::new(
            paths.clone(), Arc::new(AccountStore::load(paths.clone()).unwrap()),
            EventBus::new(8), LlmClient::default(), TtsClient::default(), None, None,
        );
        let result = studio.upload_clip_to_tiktok("clip", &GrowthUploadOptions::default()).await.unwrap();
        assert_eq!(result["reconciled"], true);
        assert!(studio.list_clips()[0].posted);
        let series = &studio.cdrama.list_series()[0];
        assert_eq!((series.uploaded_parts, series.next_part), (1, 3));
        assert!(series.parts[0].uploaded);
        assert!(!series.parts[2].uploaded);
        let queue = std::fs::read(&paths.cdrama_series_queue_json).unwrap();
        studio.cdrama.record_published_part("series", 1).unwrap();
        assert_eq!(std::fs::read(&paths.cdrama_series_queue_json).unwrap(), queue);
        studio.cdrama.record_published_part("series", 3).unwrap();
        let series = &studio.cdrama.list_series()[0];
        assert_eq!((series.uploaded_parts, series.next_part), (2, 2));
        assert_eq!(series.status, "active");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn test_growth_helpers_and_scrubbing() {
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/dQw4w9WgXcQ?t=10"),
            "dQw4w9WgXcQ"
        );
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/shorts/dQw4w9WgXcQ"),
            "dQw4w9WgXcQ"
        );
        assert_eq!(strip_non_bmp_for_drawtext("🔥 Hola 🚀 Mundo"), "Hola Mundo");

        let scrubbed = scrub_bot_tells("Tensión 95% | Parte 3/10 | Punto de quiebre | #remotion");
        assert!(!scrubbed.contains('%'));
        assert!(scrubbed.contains("Parte 3"));
        assert!(!scrubbed.to_lowercase().contains("remotion"));

        let tags = sanitize_tiktok_hashtags(
            &["#Shorts".into(), "#remotion".into(), "#dramachino".into(), "#dramachino".into()],
            &["#fyp".into()],
            5,
        );
        assert_eq!(tags, vec!["#dramachino"]);

        assert!(looks_corrupted_or_spanglish("when this game what happened you follow", "es"));
        assert!(!looks_corrupted_or_spanglish("Nadie esperaba ese final increíble", "es"));
    }

    #[test]
    fn test_vertical_filtergraph_builder() {
        let fg = build_vertical_clip_filtergraph(
            "vertical_blur",
            1080,
            1920,
            25.0,
            "NO TE PIERDAS ESTO 🔥",
            true,
            true,
            None,
        );
        assert!(fg.contains("boxblur=24:4"));
        assert!(fg.contains("drawtext="));
        assert!(fg.contains("expansion=none"));
        assert!(fg.contains("drawbox="));
        assert!(fg.contains("[vout]"));
    }

    #[test]
    fn drawtext_escape_neutralizes_filtergraph_delimiters() {
        let escaped = escape_drawtext_text("100% A:B; [0:v]null\\/'\"c");
        assert!(!escaped.contains('\''));
        assert!(!escaped.contains('"'));
        assert!(escaped.contains("%%"));
        assert!(escaped.contains("\\:"));
        assert!(escaped.contains("\\;"));
        assert!(escaped.contains("\\\\"));
        assert!(escaped.contains("\\/"));
        assert!(escaped.contains("\\["));
        assert!(escaped.contains("\\]"));
    }

    #[test]
    fn test_load_real_growth_clips_production_files() {
        let root = PathBuf::from("/home/hades/Proyectos/Projecto-9x");
        if !root.join("growth_clips/clips_index.json").exists() {
            return;
        }
        let raw = std::fs::read_to_string(root.join("growth_clips/clips_index.json")).unwrap();
        let clips: Vec<GrowthClip> = serde_json::from_str(&raw).expect("parse real clips_index.json");
        assert!(!clips.is_empty());
        assert!(!clips[0].id.is_empty());

        let raw_logs = std::fs::read_to_string(root.join("growth_clips/activity_log.json")).unwrap();
        let logs: Vec<GrowthActivityLog> =
            serde_json::from_str(&raw_logs).expect("parse real activity_log.json");
        assert!(!logs.is_empty());
    }
}
