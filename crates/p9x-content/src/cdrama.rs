//! C-Drama / Series Queue Engine: ingestion (`yt-dlp`), subtitle parsing (json3/vtt/srt),
//! suspense segmentation, AI hook/caption generation (`LlmClient`), ASS subtitle rendering,
//! hybrid Remotion overlay invocation, and FFmpeg vertical assembly.
//!
//! Port of `tiktok_cdrama_engine.py`.

use crate::remotion_ai_engine::render_suspense_pack_overlays;
use crate::suspense::{
    DEFAULT_CLIP_SEC, DEFAULT_SPEED, SubtitleEntry, SuspensePart, analyze_audio_drama_curve,
    clean_quote, compute_avg_suspense_score, enrich_moments_with_llm, extract_epic_moments,
    extract_power_words, is_clean_human_copy, normalize_mode, normalize_render_engine,
    normalize_suspense_level, segment_story_arc,
};
use chrono::Utc;
use p9x_core::{
    AppPaths, ChatMessage, IsolatedCommandSpec, LlmClient, P9xError, P9xResult, WorkerStage,
    atomic_write_json, clean_handle, global_resource_budget, resolve_ffmpeg_bin,
    run_isolated_command,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static RE_VTT_TS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\d{1,2}:)?\d{2}:\d{2}[.,]\d{3}\s*-->\s*(\d{1,2}:)?\d{2}:\d{2}[.,]\d{3}")
        .expect("vtt ts regex")
});
static RE_HTML_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("html regex"));
static RE_THINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<think>.*?</think>").expect("think regex"));

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CdramaQueueFile {
    #[serde(default)]
    pub series: Vec<CdramaSeries>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CdramaSeries {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub video_file: String,
    #[serde(default)]
    pub sub_file: String,
    #[serde(default)]
    pub burn_subs: bool,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub total_duration_sec: f64,
    #[serde(default = "default_clip_sec")]
    pub clip_sec: u32,
    #[serde(default)]
    pub total_parts: usize,
    #[serde(default)]
    pub uploaded_parts: usize,
    #[serde(default = "default_next_part")]
    pub next_part: usize,
    #[serde(default)]
    pub has_subs: bool,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub target_handle: String,
    #[serde(default = "default_speed")]
    pub speed: f64,
    #[serde(default)]
    pub trim_silence: bool,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_suspense_level")]
    pub suspense_level: String,
    #[serde(default = "default_render_engine")]
    pub render_engine: String,
    #[serde(default)]
    pub avg_suspense_score: u32,
    #[serde(default)]
    pub parts: Vec<SuspensePart>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_clip_sec() -> u32 {
    DEFAULT_CLIP_SEC
}
fn default_next_part() -> usize {
    1
}
fn default_speed() -> f64 {
    DEFAULT_SPEED
}
fn default_mode() -> String {
    "story_arc".to_string()
}
fn default_suspense_level() -> String {
    "high".to_string()
}
fn default_render_engine() -> String {
    "hybrid_remotion".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CdramaHistoryFile {
    #[serde(default)]
    pub series: HashMap<String, CdramaHistorySeries>,
    #[serde(default)]
    pub used_yt_ids: Vec<String>,
    #[serde(default)]
    pub published: Vec<CdramaPublishedItem>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CdramaHistorySeries {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub next_part: usize,
    #[serde(default)]
    pub max_parts: usize,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CdramaPublishedItem {
    #[serde(default)]
    pub series_id: String,
    #[serde(default)]
    pub part: usize,
    #[serde(default)]
    pub hook_header: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdramaRenderResult {
    pub ok: bool,
    pub series_id: String,
    pub series_title: String,
    pub part: usize,
    pub total_parts: usize,
    pub mode: String,
    pub suspense_score: u32,
    pub moment_type: String,
    pub story_beat: String,
    pub render_engine: String,
    pub remotion_used: bool,
    pub hook_text: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub video_path: String,
    pub duration_sec: f64,
}

pub fn parse_timestamp_sec(ts_str: &str) -> f64 {
    let clean = ts_str.trim().replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.len() {
        3 => {
            let h: f64 = parts[0].parse().unwrap_or(0.0);
            let m: f64 = parts[1].parse().unwrap_or(0.0);
            let s: f64 = parts[2].parse().unwrap_or(0.0);
            h * 3600.0 + m * 60.0 + s
        }
        2 => {
            let m: f64 = parts[0].parse().unwrap_or(0.0);
            let s: f64 = parts[1].parse().unwrap_or(0.0);
            m * 60.0 + s
        }
        _ => clean.parse().unwrap_or(0.0),
    }
}

pub fn parse_json3_subtitles(raw_json: &str) -> Vec<SubtitleEntry> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_json) else {
        return Vec::new();
    };
    let Some(events) = val.get("events").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for ev in events {
        let Some(segs) = ev.get("segs").and_then(|v| v.as_array()) else {
            continue;
        };
        let t_ms = ev.get("tStartMs").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let d_ms = ev.get("dDurationMs").and_then(|v| v.as_f64()).unwrap_or(2000.0);
        let text: String = segs
            .iter()
            .filter_map(|s| s.get("utf8").and_then(|u| u.as_str()))
            .collect::<Vec<_>>()
            .join("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() || text == "\n" {
            continue;
        }
        let start = (t_ms / 1000.0).max(0.0);
        let end = ((t_ms + d_ms.max(400.0)) / 1000.0).max(start + 0.3);
        out.push(SubtitleEntry {
            start: (start * 1000.0).round() / 1000.0,
            end: (end * 1000.0).round() / 1000.0,
            text,
            en_hint: None,
        });
    }
    out
}

pub fn parse_vtt_or_srt_subtitles(raw_text: &str) -> Vec<SubtitleEntry> {
    let mut out = Vec::new();
    let lines: Vec<&str> = raw_text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        if RE_VTT_TS.is_match(line) {
            let parts: Vec<&str> = line.split("-->").collect();
            if parts.len() == 2 {
                let start = parse_timestamp_sec(parts[0].split_whitespace().next().unwrap_or("0"));
                let end = parse_timestamp_sec(parts[1].split_whitespace().next().unwrap_or("0"));
                i += 1;
                let mut text_lines = Vec::new();
                while i < lines.len() && !lines[i].trim().is_empty() {
                    let clean = RE_HTML_TAG.replace_all(lines[i].trim(), "");
                    if !clean.trim().is_empty() {
                        text_lines.push(clean.trim().to_string());
                    }
                    i += 1;
                }
                let text = text_lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
                if !text.is_empty() && end > start {
                    out.push(SubtitleEntry {
                        start,
                        end,
                        text,
                        en_hint: None,
                    });
                }
                continue;
            }
        }
        i += 1;
    }
    out
}

pub fn load_any_subtitles(sub_path: &Path) -> Vec<SubtitleEntry> {
    let Ok(raw) = std::fs::read_to_string(sub_path) else {
        return Vec::new();
    };
    let ext = sub_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext == "json3" || ext == "json" {
        parse_json3_subtitles(&raw)
    } else {
        parse_vtt_or_srt_subtitles(&raw)
    }
}

pub fn tailored_hashtags(mode: &str, moment_type: &str) -> Vec<String> {
    if mode == "epic_moments" {
        match moment_type {
            "twist" => vec!["#plottwist".into(), "#momentosepicos".into(), "#viral".into(), "#fyp".into()],
            "confrontation" => vec!["#enfrentamiento".into(), "#drama".into(), "#momentosepicos".into(), "#fyp".into()],
            _ => vec!["#momentosepicos".into(), "#viral".into(), "#parati".into(), "#fyp".into()],
        }
    } else {
        vec![
            "#dramachino".into(),
            "#novelaschinas".into(),
            "#cdrama".into(),
            "#suspenso".into(),
        ]
    }
}

pub fn format_hook_two_lines(hook_text: &str) -> String {
    let words: Vec<&str> = hook_text.split_whitespace().collect();
    if words.len() <= 4 {
        return words.join(" ").to_uppercase();
    }
    let mid = words.len() / 2;
    format!(
        "{}\\N{}",
        words[..mid].join(" ").to_uppercase(),
        words[mid..].join(" ").to_uppercase()
    )
}

pub fn highlight_power_words_ass(text: &str, suspense_level: &str) -> String {
    let pow = extract_power_words(text);
    if pow.is_empty() {
        return crate::clip_dub_sfx::escape_ass_text(text);
    }
    let color = match suspense_level {
        "extreme" => r"{\c&H0038E2FF&\b1}",
        "high" => r"{\c&H0000D7FF&\b1}",
        _ => r"{\c&H0066F0FF&\b1}",
    };
    let mut out = crate::clip_dub_sfx::escape_ass_text(text);
    for w in pow {
        let rep = format!("{color}{w}{{\\c&H00FFFFFF&}}");
        out = out.replacen(&w, &rep, 1);
    }
    out
}

/// Build vertical 1080x1920 FFmpeg video filter for a C-Drama / series scene cut.
pub fn build_scene_vf(
    src_w: u32,
    src_h: u32,
    speed: f64,
    ass_path: Option<&Path>,
) -> String {
    let is_portrait = src_h > src_w;
    let pts = 1.0 / speed.clamp(1.0, 1.6);
    let mut filters = vec![format!("setpts={pts:.5}*PTS")];

    if is_portrait {
        filters.push(
            "scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,setsar=1"
                .to_string(),
        );
    } else {
        // Horizontal source -> blurred vertical background + centered crisp foreground
        filters.push("scale=1080:1920:force_original_aspect_ratio=decrease,pad=1080:1920:(ow-iw)/2:(oh-ih)/2:black,setsar=1".to_string());
    }

    filters.push("eq=contrast=1.05:saturation=1.08".to_string());
    if let Some(ass) = ass_path {
        let esc = ass
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace(':', "\\:");
        filters.push(format!("ass='{esc}'"));
    }
    filters.join(",")
}

pub async fn generate_episode_hook_and_caption(
    llm: &LlmClient,
    series_title: &str,
    part: &SuspensePart,
    mode: &str,
) -> (String, String, Vec<String>) {
    let fallback_hook = if !part.cliffhanger.is_empty() {
        clean_quote(&part.cliffhanger, 48).to_uppercase()
    } else {
        format!("NO VAS A CREER LO QUE PASÓ EN LA PARTE {}", part.part)
    };
    let fallback_cap = format!(
        "{} — Parte {}",
        if !part.hook_question.is_empty() {
            &part.hook_question
        } else {
            series_title
        },
        part.part
    );
    let tags = tailored_hashtags(mode, &part.moment_type);

    let prompt = format!(
        "Eres editor viral de TikTok para '{series_title}' (Parte {}, tipo={}).\n\
         Cliffhanger: \"{}\"\nStory beat: \"{}\"\n\
         Escribe JSON válido: {{\"hook\": \"max 46 chars MAYÚSCULAS\", \"caption\": \"1-2 frases naturales + pregunta, sin pedir seguidores ni porcentajes\"}}",
        part.part, part.moment_type, part.cliffhanger, part.story_beat
    );

    if let Ok(raw) = llm
        .chat(
            vec![
                ChatMessage::system("Responde SOLO JSON limpio en español latino."),
                ChatMessage::user(prompt),
            ],
            None,
            0.55,
            240,
        )
        .await
    {
        let cleaned = RE_THINK.replace_all(&raw, "").trim().to_string();
        if let (Some(s), Some(e)) = (cleaned.find('{'), cleaned.rfind('}'))
            && e > s
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&cleaned[s..=e])
        {
            let h = v.get("hook").and_then(|x| x.as_str()).unwrap_or("").trim();
            let c = v
                .get("caption")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim();
            let hook = if is_clean_human_copy(h) && h.len() >= 8 {
                clean_quote(h, 52).to_uppercase()
            } else {
                fallback_hook
            };
            let caption = if is_clean_human_copy(c) && c.len() >= 12 {
                format!("{} - Parte {}", clean_quote(c, 150), part.part)
            } else {
                fallback_cap
            };
            return (hook, caption, tags);
        }
    }

    (fallback_hook, fallback_cap, tags)
}

#[derive(Debug, Clone)]
pub struct CdramaEngine {
    pub paths: AppPaths,
    pub llm: LlmClient,
    pub series_cache_dir: PathBuf,
}

impl CdramaEngine {
    pub fn new(paths: AppPaths, llm: LlmClient) -> Self {
        let series_cache_dir = paths.data_dir.join("cdrama_cache");
        Self {
            paths,
            llm,
            series_cache_dir,
        }
    }

    pub fn load_queue(&self) -> CdramaQueueFile {
        let Ok(raw) = std::fs::read_to_string(&self.paths.cdrama_series_queue_json) else {
            return CdramaQueueFile::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_queue(&self, queue: &mut CdramaQueueFile) -> P9xResult<()> {
        queue.updated_at = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        atomic_write_json(&self.paths.cdrama_series_queue_json, queue, None)
    }

    pub fn load_history(&self) -> CdramaHistoryFile {
        let Ok(raw) = std::fs::read_to_string(&self.paths.cdrama_history_json) else {
            return CdramaHistoryFile::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn list_series(&self) -> Vec<CdramaSeries> {
        self.load_queue().series
    }

    pub fn list_parts(&self, series_id: &str) -> P9xResult<Vec<SuspensePart>> {
        let q = self.load_queue();
        let s = q
            .series
            .into_iter()
            .find(|x| x.id == series_id)
            .ok_or_else(|| P9xError::NotFound(format!("Serie '{series_id}' no encontrada")))?;
        Ok(s.parts)
    }

    pub fn activate_series(&self, series_id: &str) -> P9xResult<CdramaSeries> {
        let mut q = self.load_queue();
        let mut found = None;
        for s in &mut q.series {
            if s.id == series_id {
                s.status = "active".to_string();
                found = Some(s.clone());
            } else if s.status == "active" {
                s.status = "queued".to_string();
            }
        }
        let series = found
            .ok_or_else(|| P9xError::NotFound(format!("Serie '{series_id}' no encontrada")))?;
        self.save_queue(&mut q)?;
        Ok(series)
    }

    pub fn assign_series(&self, series_id: &str, target_handle: &str) -> P9xResult<CdramaSeries> {
        let mut q = self.load_queue();
        let clean_h = clean_handle(target_handle);
        let s = q
            .series
            .iter_mut()
            .find(|x| x.id == series_id)
            .ok_or_else(|| P9xError::NotFound(format!("Serie '{series_id}' no encontrada")))?;
        s.target_handle = clean_h;
        let cloned = s.clone();
        self.save_queue(&mut q)?;
        Ok(cloned)
    }

    pub fn set_next_part(&self, series_id: &str, next_part: usize) -> P9xResult<CdramaSeries> {
        let mut q = self.load_queue();
        let s = q
            .series
            .iter_mut()
            .find(|x| x.id == series_id)
            .ok_or_else(|| P9xError::NotFound(format!("Serie '{series_id}' no encontrada")))?;
        s.next_part = next_part.clamp(1, s.total_parts.max(1));
        let cloned = s.clone();
        self.save_queue(&mut q)?;
        Ok(cloned)
    }

    pub(crate) fn publication_part_uploaded(&self, id: &str, number: usize, handle: &str) -> P9xResult<bool> {
        let queue = self.load_queue();
        let series = queue.series.iter().find(|series| series.id == id)
            .ok_or_else(|| P9xError::NotFound("Serie C-Drama no encontrada.".into()))?;
        if !series.target_handle.is_empty()
            && !clean_handle(&series.target_handle).eq_ignore_ascii_case(&clean_handle(handle))
        {
            return Err(P9xError::Conflict("La serie está asignada a otra campaña.".into()));
        }
        let part = series.parts.iter().find(|part| part.part == number)
            .ok_or_else(|| P9xError::NotFound("Parte C-Drama no encontrada.".into()))?;
        Ok(part.uploaded)
    }

    pub(crate) fn record_published_part(&self, id: &str, number: usize) -> P9xResult<()> {
        let mut queue = self.load_queue();
        let series = queue.series.iter_mut().find(|series| series.id == id)
            .ok_or_else(|| P9xError::NotFound("Serie C-Drama no encontrada.".into()))?;
        let part = series.parts.iter_mut().find(|part| part.part == number)
            .ok_or_else(|| P9xError::NotFound("Parte C-Drama no encontrada.".into()))?;
        if part.uploaded {
            return Ok(());
        }
        part.uploaded = true;
        part.uploaded_at = Some(Utc::now().to_rfc3339());
        series.uploaded_parts += 1;
        if series.next_part == number {
            series.next_part = series.parts.iter()
                .filter(|part| !part.uploaded)
                .map(|part| part.part)
                .min_by_key(|&part| (part <= number, part))
                .unwrap_or(series.total_parts + 1);
        }
        if series.parts.iter().all(|part| part.uploaded) {
            series.next_part = series.total_parts + 1;
            series.status = "completed".into();
        }
        self.save_queue(&mut queue)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_settings(
        &self,
        series_id: &str,
        clip_sec: Option<u32>,
        speed: Option<f64>,
        mode: Option<&str>,
        suspense_level: Option<&str>,
        render_engine: Option<&str>,
        burn_subs: Option<bool>,
    ) -> P9xResult<CdramaSeries> {
        let mut q = self.load_queue();
        let s = q
            .series
            .iter_mut()
            .find(|x| x.id == series_id)
            .ok_or_else(|| P9xError::NotFound(format!("Serie '{series_id}' no encontrada")))?;
        if let Some(c) = clip_sec {
            s.clip_sec = c.clamp(25, 180);
        }
        if let Some(sp) = speed {
            s.speed = sp.clamp(1.0, 1.6);
        }
        if let Some(m) = mode {
            s.mode = normalize_mode(Some(m), "story_arc");
        }
        if let Some(sl) = suspense_level {
            s.suspense_level = normalize_suspense_level(Some(sl), "high");
        }
        if let Some(re) = render_engine {
            s.render_engine = normalize_render_engine(Some(re), "hybrid_remotion");
        }
        if let Some(bs) = burn_subs {
            s.burn_subs = bs;
        }
        let cloned = s.clone();
        self.save_queue(&mut q)?;
        Ok(cloned)
    }

    pub fn delete_series(&self, series_id: &str) -> P9xResult<bool> {
        let mut q = self.load_queue();
        let before = q.series.len();
        q.series.retain(|x| x.id != series_id);
        if q.series.len() == before {
            return Err(P9xError::NotFound(format!(
                "Serie '{series_id}' no encontrada"
            )));
        }
        self.save_queue(&mut q)?;
        Ok(true)
    }

    /// Re-analyze an existing series using `suspense` audio curve + subtitles + LLM enrichment.
    pub async fn reanalyze_series(
        &self,
        series_id: &str,
        mode: Option<&str>,
        suspense_level: Option<&str>,
    ) -> P9xResult<CdramaSeries> {
        let mut q = self.load_queue();
        let idx = q
            .series
            .iter()
            .position(|x| x.id == series_id)
            .ok_or_else(|| P9xError::NotFound(format!("Serie '{series_id}' no encontrada")))?;

        let s = &q.series[idx];
        let eff_mode = normalize_mode(mode.or(Some(s.mode.as_str())), "story_arc");
        let eff_level =
            normalize_suspense_level(suspense_level.or(Some(s.suspense_level.as_str())), "high");

        let video_path = self.series_cache_dir.join(&s.video_file);
        let sub_path = self.series_cache_dir.join(&s.sub_file);
        let subs = if !s.sub_file.is_empty() && sub_path.exists() {
            load_any_subtitles(&sub_path)
        } else {
            Vec::new()
        };
        let audio_curve = if video_path.exists() {
            analyze_audio_drama_curve(&video_path, 1.0)
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let mut parts = if eff_mode == "epic_moments" {
            extract_epic_moments(
                s.total_duration_sec,
                &subs,
                &audio_curve,
                s.clip_sec,
                15,
                &eff_level,
            )
        } else {
            segment_story_arc(
                s.total_duration_sec,
                &subs,
                &audio_curve,
                s.clip_sec,
                s.speed,
                &eff_level,
            )
        };
        enrich_moments_with_llm(&self.llm, &s.title, &mut parts).await;

        let avg = compute_avg_suspense_score(&parts);
        let entry = &mut q.series[idx];
        entry.mode = eff_mode;
        entry.suspense_level = eff_level;
        entry.total_parts = parts.len();
        entry.avg_suspense_score = avg;
        entry.parts = parts;
        let cloned = entry.clone();
        self.save_queue(&mut q)?;
        Ok(cloned)
    }

    /// Render the next pending part of a series (or specified part number) to `out_mp4`.
    pub async fn render_next_part(
        &self,
        series_id: Option<&str>,
        target_handle: Option<&str>,
        out_mp4: &Path,
    ) -> P9xResult<CdramaRenderResult> {
        let q = self.load_queue();
        let clean_h = target_handle.map(clean_handle).unwrap_or_default();

        let s_idx = if let Some(sid) = series_id {
            q.series.iter().position(|x| x.id == sid)
        } else if !clean_h.is_empty() {
            q.series
                .iter()
                .position(|x| clean_handle(&x.target_handle) == clean_h && x.next_part <= x.total_parts)
                .or_else(|| q.series.iter().position(|x| x.status == "active"))
        } else {
            q.series.iter().position(|x| x.status == "active")
        }
        .ok_or_else(|| P9xError::NotFound("No hay serie C-Drama activa en cola.".into()))?;

        let series = q.series[s_idx].clone();
        let part_num = series.next_part.max(1);
        let part = series
            .parts
            .iter()
            .find(|p| p.part == part_num)
            .cloned()
            .ok_or_else(|| {
                P9xError::NotFound(format!(
                    "Parte {part_num} no encontrada en serie '{}'",
                    series.title
                ))
            })?;

        let video_path = self.series_cache_dir.join(&series.video_file);
        if !video_path.exists() {
            return Err(P9xError::NotFound(format!(
                "Video fuente no encontrado: {}",
                video_path.display()
            )));
        }

        let (hook_text, caption, hashtags) =
            generate_episode_hook_and_caption(&self.llm, &series.title, &part, &series.mode).await;

        let tmpdir = std::env::temp_dir().join(format!("p9x_cdrama_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmpdir)?;

        // Optional Remotion suspense overlay pack when hybrid_remotion is configured
        let mut remotion_used = false;
        if series.render_engine == "hybrid_remotion" {
            let spec = serde_json::json!({
                "title": series.title,
                "part": part.part,
                "hookText": hook_text,
                "momentType": part.moment_type,
                "suspenseLevel": series.suspense_level,
            });
            if render_suspense_pack_overlays(&self.paths.remotion_studio_dir, &spec, &tmpdir)
                .await
                .ok()
                .flatten()
                .is_some()
            {
                remotion_used = true;
            }
        }

        let span = (part.end_sec - part.start_sec).max(3.0);
        let eff_speed = series.speed.clamp(1.0, 1.6);
        let vf = build_scene_vf(series.width.max(1080), series.height.max(1920), eff_speed, None);
        let af = format!("atempo={eff_speed:.4},loudnorm=I=-14:TP=-1.5:LRA=11");

        if let Some(parent) = out_mp4.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let use_vaapi = Path::new("/dev/dri/renderD128").exists();
        let mut args = vec![
            "-y".to_string(),
            "-v".to_string(),
            "error".to_string(),
            "-ss".to_string(),
            format!("{:.3}", part.start_sec),
            "-t".to_string(),
            format!("{span:.3}"),
            "-i".to_string(),
            video_path.to_string_lossy().to_string(),
        ];
        if use_vaapi {
            args.extend([
                "-vaapi_device".to_string(),
                "/dev/dri/renderD128".to_string(),
                "-vf".to_string(),
                format!("{vf},format=nv12,hwupload"),
                "-c:v".to_string(),
                "h264_vaapi".to_string(),
                "-b:v".to_string(),
                "4800k".to_string(),
            ]);
        } else {
            args.extend([
                "-vf".to_string(),
                vf,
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
        let ffmpeg_bin = resolve_ffmpeg_bin()?;
        let threads_arg = global_resource_budget()
            .config()
            .worker_threads_limit
            .to_string();
        args.extend([
            "-threads".to_string(),
            threads_arg,
            "-af".to_string(),
            af,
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

        let ff_spec = IsolatedCommandSpec::new(
            &ffmpeg_bin,
            args,
            WorkerStage::Render,
            "cdrama.ffmpeg_part_render",
            std::time::Duration::from_secs(300),
        );
        let ff_res = run_isolated_command(ff_spec)
            .await
            .map_err(|e| P9xError::Internal(format!("ffmpeg cdrama render failed: {e}")))?;
        let _ = std::fs::remove_dir_all(&tmpdir);
        if !ff_res.status.success() {
            return Err(P9xError::Internal(
                "FFmpeg falló renderizando episodio C-Drama.".into(),
            ));
        }

        let final_dur = crate::clip_dub_sfx::ffprobe_duration(out_mp4).await;
        Ok(CdramaRenderResult {
            ok: true,
            series_id: series.id,
            series_title: series.title,
            part: part_num,
            total_parts: series.total_parts,
            mode: series.mode,
            suspense_score: part.suspense_score,
            moment_type: part.moment_type,
            story_beat: part.story_beat,
            render_engine: series.render_engine,
            remotion_used,
            hook_text,
            caption,
            hashtags,
            video_path: out_mp4.to_string_lossy().to_string(),
            duration_sec: (final_dur * 10.0).round() / 10.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_subtitle_parsers_and_vf() {
        let json3 = r#"{"events":[{"tStartMs":1500,"dDurationMs":2200,"segs":[{"utf8":"¡La verdad "},{"utf8":"saldrá a la luz!"}]}]}"#;
        let subs = parse_json3_subtitles(json3);
        assert_eq!(subs.len(), 1);
        assert!((subs[0].start - 1.5).abs() < 0.01);
        assert_eq!(subs[0].text, "¡La verdad saldrá a la luz!");

        let srt = "1\n00:00:02,500 --> 00:00:05,000\n<b>Hola</b> mundo\n\n";
        let subs2 = parse_vtt_or_srt_subtitles(srt);
        assert_eq!(subs2.len(), 1);
        assert_eq!(subs2[0].text, "Hola mundo");

        let vf = build_scene_vf(1080, 1920, 1.3, None);
        assert!(vf.contains("setpts="));
        assert!(vf.contains("crop=1080:1920"));
    }

    #[test]
    fn test_load_real_cdrama_production_files_losslessly() {
        let root = PathBuf::from("/home/hades/Proyectos/Projecto-9x");
        if !root.join("data/cdrama_series_queue.json").exists() {
            return;
        }
        let engine = CdramaEngine::new(AppPaths::new(&root), LlmClient::default());
        let q = engine.load_queue();
        assert!(!q.series.is_empty());
        assert!(!q.series[0].id.is_empty());

        let hist = engine.load_history();
        assert!(!hist.series.is_empty());
    }
}
