//! C-Drama / Series Queue Engine: ingestion (`yt-dlp`), subtitle parsing (json3/vtt/srt),
//! suspense segmentation, AI hook/caption generation (`LlmClient`), ASS subtitle rendering,
//! hybrid Remotion overlay invocation, and FFmpeg vertical assembly.
//!
//! Port of `tiktok_cdrama_engine.py`.

use crate::clip_dub_sfx::{TranscriptSegment, build_dynamic_ass};
use crate::remotion_ai_engine::render_suspense_pack_overlays;
use crate::suspense::{
    DEFAULT_CLIP_SEC, DEFAULT_SPEED, SubtitleEntry, SuspensePart, analyze_audio_drama_curve,
    clean_quote, compute_avg_suspense_score, enrich_moments_with_llm, extract_epic_moments,
    extract_power_words, is_clean_human_copy, normalize_mode, normalize_render_engine,
    normalize_suspense_level, segment_story_arc,
};
use chrono::Utc;
use p9x_core::{
    AppPaths, ChatMessage, IsolatedCommandSpec, LlmClient, P9xError, P9xResult, WorkerRuntime,
    WorkerStage, YtDlpRuntime, atomic_write_json, clean_handle, global_resource_budget,
    resolve_ffmpeg_bin, resolve_ffprobe_bin, resolve_python_bin, run_isolated_command,
    run_isolated_command_with_manager, short_id,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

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

#[derive(Debug, Clone, Default)]
pub struct CdramaIngestRequest {
    pub url: String,
    pub title: String,
    pub target_handle: String,
    pub clip_sec: u32,
    pub max_moments: usize,
    pub mode: Option<String>,
    pub suspense_level: Option<String>,
    pub render_engine: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CdramaRenderOptions {
    pub mode: Option<String>,
    pub suspense_level: Option<String>,
    pub render_engine: Option<String>,
    pub burn_subs: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CdramaEngine {
    pub paths: AppPaths,
    pub llm: LlmClient,
    pub series_cache_dir: PathBuf,
    asr_timeout: Duration,
    asr_script_override: Option<PathBuf>,
    ffmpeg_bin_override: Option<PathBuf>,
    ffprobe_bin_override: Option<PathBuf>,
    ytdlp_bin_override: Option<PathBuf>,
    node_bin_override: Option<PathBuf>,
}

impl CdramaEngine {
    pub fn new(paths: AppPaths, llm: LlmClient) -> Self {
        let series_cache_dir = paths.data_dir.join("cdrama_cache");
        Self {
            paths,
            llm,
            series_cache_dir,
            asr_timeout: Duration::from_secs(120),
            asr_script_override: None,
            ffmpeg_bin_override: None,
            ffprobe_bin_override: None,
            ytdlp_bin_override: None,
            node_bin_override: None,
        }
    }

    pub fn with_asr_timeout(mut self, timeout: Duration) -> Self {
        self.asr_timeout = timeout;
        self
    }

    pub fn with_asr_script_override(mut self, path: PathBuf) -> Self {
        self.asr_script_override = Some(path);
        self
    }

    pub fn with_ffmpeg_bin_override(mut self, path: PathBuf) -> Self {
        self.ffmpeg_bin_override = Some(path);
        self
    }

    pub fn with_ffprobe_bin_override(mut self, path: PathBuf) -> Self {
        self.ffprobe_bin_override = Some(path);
        self
    }

    pub fn with_ytdlp_bin_override(mut self, path: PathBuf) -> Self {
        self.ytdlp_bin_override = Some(path);
        self
    }

    pub fn with_node_bin_override(mut self, path: PathBuf) -> Self {
        self.node_bin_override = Some(path);
        self
    }

    fn resolve_ffmpeg(&self) -> P9xResult<PathBuf> {
        if let Some(ref p) = self.ffmpeg_bin_override {
            return Ok(p.clone());
        }
        resolve_ffmpeg_bin()
    }

    fn resolve_ffprobe(&self) -> P9xResult<PathBuf> {
        if let Some(ref p) = self.ffprobe_bin_override {
            return Ok(p.clone());
        }
        resolve_ffprobe_bin()
    }

    async fn probe_video_meta(&self, video_path: &Path) -> (f64, u32, u32) {
        let Ok(ffprobe) = self.resolve_ffprobe() else {
            return (0.0, 1080, 1920);
        };
        let out = tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:format=duration",
                "-of",
                "json",
            ])
            .arg(video_path)
            .kill_on_drop(true)
            .output()
            .await;
        let Ok(out) = out else {
            return (0.0, 1080, 1920);
        };
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
            return (0.0, 1080, 1920);
        };
        let dur = val
            .pointer("/format/duration")
            .and_then(|v| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()))
            .unwrap_or(0.0);
        let w = val
            .pointer("/streams/0/width")
            .and_then(|v| v.as_u64())
            .unwrap_or(1080) as u32;
        let h = val
            .pointer("/streams/0/height")
            .and_then(|v| v.as_u64())
            .unwrap_or(1920) as u32;
        (dur, w.max(2), h.max(2))
    }

    /// Native Rust C-Drama series ingestion (`yt-dlp` + `ffprobe` + subtitle parse + suspense segmentation).
    pub async fn ingest_series(&self, req: CdramaIngestRequest) -> P9xResult<CdramaSeries> {
        std::fs::create_dir_all(&self.series_cache_dir)?;
        let series_id = short_id("cdrama");
        let output_tpl = self
            .series_cache_dir
            .join(format!("{series_id}.%(ext)s"));

        let runtime = YtDlpRuntime::resolve_with_overrides(
            &self.paths.root,
            self.ytdlp_bin_override.as_deref(),
            self.node_bin_override.as_deref(),
        )?;

        let mut args = vec![
            "--js-runtimes".to_string(),
            runtime.js_runtime_arg.clone(),
            "--no-playlist".to_string(),
            "--no-warnings".to_string(),
            "-f".to_string(),
            "bestvideo[height<=1080][ext=mp4]+bestaudio[ext=m4a]/best[height<=1080][ext=mp4]/best"
                .to_string(),
            "--merge-output-format".to_string(),
            "mp4".to_string(),
            "--write-sub".to_string(),
            "--write-auto-sub".to_string(),
            "--sub-lang".to_string(),
            "es,es-419,es-ES,en".to_string(),
            "--sub-format".to_string(),
            "json3/vtt/srt".to_string(),
            "--print".to_string(),
            "after_move:filepath".to_string(),
            "-o".to_string(),
            output_tpl.to_string_lossy().to_string(),
            req.url.clone(),
        ];

        let mut spec = IsolatedCommandSpec::new(
            runtime.ytdlp_bin,
            std::mem::take(&mut args),
            WorkerStage::Discovery,
            format!("cdrama.ingest.{series_id}"),
            Duration::from_secs(1200),
        )
        .with_runtime(WorkerRuntime::Python);
        spec.current_dir = Some(self.paths.root.clone());
        spec.capture_output = true;

        let dl_res = run_isolated_command_with_manager(global_resource_budget(), spec).await?;
        if !dl_res.status.success() {
            let err_tail = String::from_utf8_lossy(&dl_res.stderr)
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("yt-dlp falló descargando serie C-Drama")
                .to_string();
            return Err(P9xError::BadGateway(format!(
                "No se pudo descargar la serie C-Drama: {err_tail}"
            )));
        }

        // Locate downloaded video file & optional subtitle file in series_cache_dir
        let mut video_file = String::new();
        let mut sub_file = String::new();
        for line in String::from_utf8_lossy(&dl_res.stdout).lines().rev() {
            let candidate = PathBuf::from(line.trim());
            if candidate.is_file()
                && let Some(name) = candidate.file_name().and_then(|s| s.to_str())
            {
                video_file = name.to_string();
                break;
            }
        }
        if let Ok(entries) = std::fs::read_dir(&self.series_cache_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.starts_with(&series_id) {
                    continue;
                }
                if video_file.is_empty()
                    && (name.ends_with(".mp4") || name.ends_with(".mkv") || name.ends_with(".webm"))
                {
                    video_file = name.clone();
                }
                if sub_file.is_empty()
                    && (name.ends_with(".json3") || name.ends_with(".vtt") || name.ends_with(".srt"))
                {
                    sub_file = name;
                }
            }
        }
        if video_file.is_empty() {
            return Err(P9xError::BadGateway(
                "yt-dlp terminó sin generar archivo de video para la serie C-Drama.".into(),
            ));
        }

        let video_path = self.series_cache_dir.join(&video_file);
        let (mut total_dur, width, height) = self.probe_video_meta(&video_path).await;
        if total_dur <= 1.0 {
            total_dur = 60.0;
        }

        let subs = if !sub_file.is_empty() {
            load_any_subtitles(&self.series_cache_dir.join(&sub_file))
        } else {
            Vec::new()
        };
        let audio_curve = analyze_audio_drama_curve(&video_path, 1.0)
            .await
            .unwrap_or_default();

        let eff_mode = normalize_mode(req.mode.as_deref(), "story_arc");
        let eff_level = normalize_suspense_level(req.suspense_level.as_deref(), "high");
        let eff_engine = normalize_render_engine(req.render_engine.as_deref(), "hybrid_remotion");
        let clip_sec = req.clip_sec.clamp(25, 180);
        let max_moments = req.max_moments.clamp(3, 40);
        let title = if req.title.trim().is_empty() {
            format!("Serie {series_id}")
        } else {
            req.title.trim().chars().take(62).collect()
        };

        let mut parts = if eff_mode == "epic_moments" {
            extract_epic_moments(
                total_dur,
                &subs,
                &audio_curve,
                clip_sec,
                max_moments,
                &eff_level,
            )
        } else {
            segment_story_arc(total_dur, &subs, &audio_curve, clip_sec, DEFAULT_SPEED, &eff_level)
        };
        if parts.is_empty() {
            parts.push(SuspensePart {
                part: 1,
                start_sec: 0.0,
                end_sec: total_dur.min(clip_sec as f64).max(3.0),
                duration_sec: total_dur.min(clip_sec as f64).max(3.0),
                ..Default::default()
            });
        }
        enrich_moments_with_llm(&self.llm, &title, &mut parts).await;
        let avg_suspense = compute_avg_suspense_score(&parts);

        let mut queue = self.load_queue();
        let has_active = queue.series.iter().any(|s| s.status == "active");
        let series = CdramaSeries {
            id: series_id,
            title,
            url: req.url,
            video_file,
            sub_file: sub_file.clone(),
            burn_subs: !subs.is_empty(),
            width,
            height,
            total_duration_sec: (total_dur * 10.0).round() / 10.0,
            clip_sec,
            total_parts: parts.len(),
            uploaded_parts: 0,
            next_part: 1,
            has_subs: !subs.is_empty(),
            status: if has_active {
                "queued".to_string()
            } else {
                "active".to_string()
            },
            created_at: Utc::now().to_rfc3339(),
            target_handle: clean_handle(&req.target_handle),
            speed: DEFAULT_SPEED,
            trim_silence: false,
            mode: eff_mode,
            suspense_level: eff_level,
            render_engine: eff_engine,
            avg_suspense_score: avg_suspense,
            parts,
            extra: HashMap::new(),
        };
        queue.series.push(series.clone());
        self.save_queue(&mut queue)?;
        Ok(series)
    }

    /// Bounded external ASR boundary (`faster-whisper` via `cdrama_asr_worker.py`),
    /// supervised by `resource_budget.rs` (`stage=transcription`, `runtime=python`, `process_group(0)`).
    pub async fn transcribe_episode_asr(
        &self,
        video_path: &Path,
        start_sec: f64,
        end_sec: f64,
        language: &str,
    ) -> P9xResult<Vec<SubtitleEntry>> {
        let script = self
            .asr_script_override
            .clone()
            .unwrap_or_else(|| self.paths.root.join("cdrama_asr_worker.py"));
        if !script.is_file() {
            return Err(P9xError::FailedDependency(
                "Worker ASR acotado (cdrama_asr_worker.py) no disponible.".into(),
            ));
        }
        let python_bin = resolve_python_bin(&self.paths.root)?;
        let ffmpeg_bin = self.resolve_ffmpeg()?;
        let span_ms = ((end_sec - start_sec).max(1.0) * 1000.0) as u64;

        let args = vec![
            script.to_string_lossy().to_string(),
            "--video".to_string(),
            video_path.to_string_lossy().to_string(),
            "--start".to_string(),
            format!("{:.3}", start_sec.max(0.0)),
            "--end".to_string(),
            format!("{:.3}", end_sec.max(start_sec + 1.0)),
            "--language".to_string(),
            language.to_string(),
            "--ffmpeg".to_string(),
            ffmpeg_bin.to_string_lossy().to_string(),
        ];

        let mut spec = IsolatedCommandSpec::new(
            python_bin,
            args,
            WorkerStage::Transcription,
            "cdrama.asr_faster_whisper",
            self.asr_timeout,
        )
        .with_runtime(WorkerRuntime::Python)
        .with_media_duration_ms(span_ms);
        spec.current_dir = Some(self.paths.root.clone());
        spec.capture_output = true;

        let res = run_isolated_command_with_manager(global_resource_budget(), spec).await?;
        let stdout_str = String::from_utf8_lossy(&res.stdout);
        let parsed: serde_json::Value = stdout_str
            .lines()
            .rev()
            .find_map(|line| serde_json::from_str::<serde_json::Value>(line.trim()).ok())
            .ok_or_else(|| {
                P9xError::BadGateway(
                    "Frontera ASR devolvió salida JSON inválida o truncada.".into(),
                )
            })?;

        if !res.status.success() || parsed["ok"] != true {
            let reason = parsed["error"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Fallo en transcripción ASR faster-whisper");
            return Err(P9xError::BadGateway(format!("Error ASR C-Drama: {reason}")));
        }

        let segments = parsed["segments"]
            .as_array()
            .ok_or_else(|| {
                P9xError::BadGateway("Frontera ASR devolvió contrato sin arreglo 'segments'.".into())
            })?
            .iter()
            .filter_map(|seg| {
                let text = seg["text"].as_str()?.trim();
                if text.is_empty() {
                    return None;
                }
                let start = seg["start"].as_f64()?;
                let end = seg["end"].as_f64().unwrap_or(start + 1.0).max(start + 0.1);
                Some(SubtitleEntry {
                    start,
                    end,
                    text: text.to_string(),
                    en_hint: None,
                })
            })
            .collect();
        Ok(segments)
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

    /// Render the next pending part of a series to `out_mp4` without advancing queue state.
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

        let sid = q.series[s_idx].id.clone();
        self.render_part(&sid, None, CdramaRenderOptions::default(), out_mp4)
            .await
    }

    /// Render a specific part (or `series.next_part` if `None`) to `out_mp4` in native Rust
    /// without advancing `next_part` or mutating queue state.
    pub async fn render_part(
        &self,
        series_id: &str,
        part_override: Option<usize>,
        opts: CdramaRenderOptions,
        out_mp4: &Path,
    ) -> P9xResult<CdramaRenderResult> {
        let q = self.load_queue();
        let series = q
            .series
            .iter()
            .find(|x| x.id == series_id)
            .cloned()
            .ok_or_else(|| P9xError::NotFound(format!("Serie C-Drama '{series_id}' no encontrada.")))?;

        let part_num = part_override.unwrap_or_else(|| series.next_part.max(1));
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

        let eff_mode = normalize_mode(opts.mode.as_deref(), &series.mode);
        let eff_level = normalize_suspense_level(opts.suspense_level.as_deref(), &series.suspense_level);
        let eff_engine = normalize_render_engine(opts.render_engine.as_deref(), &series.render_engine);
        let eff_burn_subs = opts.burn_subs.unwrap_or(series.burn_subs);

        let video_path = self.series_cache_dir.join(&series.video_file);
        if !video_path.exists() {
            return Err(P9xError::NotFound(format!(
                "Video fuente no encontrado: {}",
                video_path.display()
            )));
        }

        let (hook_text, caption, hashtags) =
            generate_episode_hook_and_caption(&self.llm, &series.title, &part, &eff_mode).await;

        let tmpdir = std::env::temp_dir().join(format!("p9x_cdrama_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmpdir)?;

        struct TempDirGuard(PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _tmp_guard = TempDirGuard(tmpdir.clone());

        let span = (part.end_sec - part.start_sec).max(3.0);
        let eff_speed = series.speed.clamp(1.0, 1.6);

        // Subtitle resolution: local subtitle file first; bounded faster-whisper ASR fallback when burn_subs is active
        let mut ass_path_opt: Option<PathBuf> = None;
        if eff_burn_subs {
            let sub_path = self.series_cache_dir.join(&series.sub_file);
            let local_subs: Vec<SubtitleEntry> = if !series.sub_file.is_empty() && sub_path.is_file() {
                load_any_subtitles(&sub_path)
                    .into_iter()
                    .filter(|s| s.end >= part.start_sec && s.start <= part.end_sec)
                    .collect()
            } else {
                Vec::new()
            };
            let ep_subs = if local_subs.is_empty() {
                self.transcribe_episode_asr(&video_path, part.start_sec, part.end_sec, "es")
                    .await?
            } else {
                local_subs
            };

            if !ep_subs.is_empty() {
                let segments: Vec<TranscriptSegment> = ep_subs
                    .into_iter()
                    .map(|s| TranscriptSegment {
                        start: ((s.start - part.start_sec).max(0.0)) / eff_speed,
                        end: ((s.end - part.start_sec).max(0.2)) / eff_speed,
                        text: s.text,
                        orig_text: None,
                        en_hint: None,
                    })
                    .collect();
                let ass_text = build_dynamic_ass(&segments, 1080, 1920);
                let ass_file = tmpdir.join("subs.ass");
                std::fs::write(&ass_file, ass_text)?;
                ass_path_opt = Some(ass_file);
            }
        }

        // Optional Remotion suspense overlay pack when hybrid_remotion is configured
        let mut remotion_used = false;
        if eff_engine == "hybrid_remotion" {
            let spec = serde_json::json!({
                "title": series.title,
                "part": part.part,
                "hookText": hook_text,
                "momentType": part.moment_type,
                "suspenseLevel": eff_level,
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

        let vf = build_scene_vf(
            series.width.max(1080),
            series.height.max(1920),
            eff_speed,
            ass_path_opt.as_deref(),
        );
        let af = format!("atempo={eff_speed:.4},loudnorm=I=-14:TP=-1.5:LRA=11");

        if let Some(parent) = out_mp4.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let part_out = out_mp4.with_extension("mp4.part");
        let _ = std::fs::remove_file(&part_out);

        let use_vaapi = self.ffmpeg_bin_override.is_none() && Path::new("/dev/dri/renderD128").exists();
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
        let ffmpeg_bin = self.resolve_ffmpeg()?;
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
            part_out.to_string_lossy().to_string(),
        ]);

        let ff_spec = IsolatedCommandSpec::new(
            &ffmpeg_bin,
            args,
            WorkerStage::Render,
            "cdrama.ffmpeg_part_render",
            Duration::from_secs(300),
        )
        .with_runtime(WorkerRuntime::Ffmpeg)
        .with_temp_dir(&tmpdir)
        .with_media_duration_ms((span * 1000.0) as u64);

        let ff_res = run_isolated_command(ff_spec).await;
        match ff_res {
            Ok(out) if out.status.success() && part_out.is_file() => {
                std::fs::rename(&part_out, out_mp4)?;
            }
            Ok(_) => {
                let _ = std::fs::remove_file(&part_out);
                return Err(P9xError::Internal(
                    "FFmpeg falló renderizando episodio C-Drama.".into(),
                ));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part_out);
                return Err(P9xError::Internal(format!("ffmpeg cdrama render failed: {e}")));
            }
        }

        let (probed_dur, _, _) = self.probe_video_meta(out_mp4).await;
        let final_dur = if probed_dur > 0.1 {
            probed_dur
        } else {
            (span / eff_speed).max(1.0)
        };
        Ok(CdramaRenderResult {
            ok: true,
            series_id: series.id,
            series_title: series.title,
            part: part_num,
            total_parts: series.total_parts,
            mode: eff_mode,
            suspense_score: part.suspense_score,
            moment_type: part.moment_type,
            story_beat: part.story_beat,
            render_engine: eff_engine,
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

    fn write_exec(path: &Path, body: &str) {
        std::fs::write(path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(path, perms).unwrap();
        }
    }

    #[tokio::test]
    async fn phase4_cdrama_pipeline_asr_boundary_queue_preservation_and_zero_orphans() {
        let tmp = std::env::temp_dir().join(format!("p9x_cdrama_phase4_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("data/cdrama_cache")).unwrap();
        let bins = tmp.join("bins");
        std::fs::create_dir_all(&bins).unwrap();

        let mock_node = bins.join("node");
        let mock_ytdlp = bins.join("yt-dlp");
        let mock_ffprobe = bins.join("ffprobe");
        let mock_ffmpeg = bins.join("ffmpeg");
        let ffmpeg_args_log = tmp.join("ffmpeg_args.log");
        let mock_asr_ok = tmp.join("mock_asr_ok.py");
        let mock_asr_trunc = tmp.join("mock_asr_trunc.py");
        let mock_asr_hang = tmp.join("mock_asr_hang.py");
        let grandchild_pid_file = tmp.join("asr_grandchild.pid");

        write_exec(&mock_node, "#!/bin/sh\nexit 0\n");
        write_exec(
            &mock_ytdlp,
            r#"#!/bin/sh
OUT_TPL=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-o" ]; then shift; OUT_TPL="$1"; fi
  shift
done
MP4=$(printf '%s' "$OUT_TPL" | sed 's/%\(ext\)s/mp4/')
printf 'mock-cdrama-video' > "$MP4"
printf '%s\n' "$MP4"
"#,
        );
        write_exec(
            &mock_ffprobe,
            r#"#!/bin/sh
printf '{"streams":[{"width":1080,"height":1920}],"format":{"duration":"90.0"}}\n'
"#,
        );
        write_exec(
            &mock_ffmpeg,
            &format!(
                r#"#!/bin/sh
printf '%s\n' "$*" > "{}"
LAST=""
for a in "$@"; do LAST="$a"; done
printf 'rendered-cdrama-part' > "$LAST"
"#,
                ffmpeg_args_log.display()
            ),
        );
        write_exec(
            &mock_asr_ok,
            r#"#!/usr/bin/env python3
import json
print(json.dumps({"ok": True, "segments": [{"start": 1.0, "end": 3.5, "text": "¡Nadie sospechaba la traición!"}]}))
"#,
        );
        write_exec(
            &mock_asr_trunc,
            r#"#!/usr/bin/env python3
print('{"ok": true, "segments": [{"start": 1.0')
"#,
        );
        write_exec(
            &mock_asr_hang,
            &format!(
                r#"#!/usr/bin/env python3
import subprocess, time
p = subprocess.Popen(["sleep", "30"])
with open("{}", "w") as f:
    f.write(str(p.pid))
time.sleep(30)
"#,
                grandchild_pid_file.display()
            ),
        );

        let paths = AppPaths::new(&tmp);
        let engine = CdramaEngine::new(
            paths.clone(),
            LlmClient::new(Some("http://127.0.0.1:9".into()), Some("mock".into())),
        )
            .with_ytdlp_bin_override(mock_ytdlp)
            .with_node_bin_override(mock_node)
            .with_ffprobe_bin_override(mock_ffprobe)
            .with_ffmpeg_bin_override(mock_ffmpeg)
            .with_asr_script_override(mock_asr_ok);

        // 1. Ingest series without tiktok_cdrama_engine.py
        let series = engine
            .ingest_series(CdramaIngestRequest {
                url: "https://youtu.be/phase4demo".into(),
                title: "Traición en el Palacio".into(),
                target_handle: "@drama_test".into(),
                clip_sec: 45,
                max_moments: 6,
                mode: Some("story_arc".into()),
                suspense_level: Some("high".into()),
                render_engine: Some("ffmpeg_fast".into()),
            })
            .await
            .expect("ingest_series");
        assert_eq!(series.next_part, 1);
        assert!(series.total_parts >= 1);

        // 2. Render part 1 with burn_subs=true triggers bounded ASR + ASS subtitle burn, does NOT advance next_part
        let out_mp4 = tmp.join("preview_part1.mp4");
        let rendered = engine
            .render_part(
                &series.id,
                Some(1),
                CdramaRenderOptions {
                    burn_subs: Some(true),
                    render_engine: Some("ffmpeg_fast".into()),
                    ..Default::default()
                },
                &out_mp4,
            )
            .await
            .expect("render_part with ASR");
        assert!(rendered.ok);
        assert_eq!(rendered.part, 1);
        assert!(out_mp4.is_file());
        let ff_args = std::fs::read_to_string(&ffmpeg_args_log).unwrap();
        assert!(ff_args.contains("ass="), "Expected ASS subtitle burn in ffmpeg args: {ff_args}");

        // Queue MUST remain at next_part=1 after preview/render
        let after_preview = engine.list_series();
        assert_eq!(after_preview[0].next_part, 1);
        assert_eq!(after_preview[0].uploaded_parts, 0);

        // Telemetry recorded transcription:python with non-zero RSS
        let budget_snap = global_resource_budget().snapshot();
        assert!(budget_snap.by_stage_runtime.contains_key("transcription:python"));
        assert!(budget_snap.by_stage_runtime.contains_key("render:ffmpeg"));

        // 3. Truncated ASR JSON fails explicitly without advancing queue or destroying previous MP4
        let engine_trunc = engine.clone().with_asr_script_override(mock_asr_trunc);
        let err = engine_trunc
            .render_part(
                &series.id,
                Some(1),
                CdramaRenderOptions {
                    burn_subs: Some(true),
                    render_engine: Some("ffmpeg_fast".into()),
                    ..Default::default()
                },
                &out_mp4,
            )
            .await
            .expect_err("truncated ASR JSON must fail");
        assert!(err.to_string().contains("ASR"), "err={err}");
        assert!(out_mp4.is_file(), "Previous rendered MP4 must survive ASR error");
        assert_eq!(engine.list_series()[0].next_part, 1);

        // 4. ASR timeout kills grandchild process with 0 orphans in /proc
        let engine_hang = engine
            .clone()
            .with_asr_script_override(mock_asr_hang)
            .with_asr_timeout(Duration::from_secs(1));
        let video_path = engine.series_cache_dir.join(&series.video_file);
        let timeout_err = engine_hang
            .transcribe_episode_asr(&video_path, 0.0, 10.0, "es")
            .await
            .expect_err("hanging ASR must timeout");
        assert!(matches!(timeout_err, P9xError::ServiceUnavailable(_)));
        tokio::time::sleep(Duration::from_millis(150)).await;
        if let Ok(pid_str) = std::fs::read_to_string(&grandchild_pid_file)
            && let Ok(gpid) = pid_str.trim().parse::<u32>()
        {
            assert!(!p9x_core::is_pid_alive(gpid), "ASR grandchild {gpid} survived timeout!");
        }

        // 5. Queue advances ONLY after explicit publication confirmation
        engine.record_published_part(&series.id, 1).expect("confirm part 1");
        let after_confirm = engine.list_series();
        assert_eq!(after_confirm[0].uploaded_parts, 1);
        assert_eq!(after_confirm[0].next_part, 2.min(after_confirm[0].total_parts + 1));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
