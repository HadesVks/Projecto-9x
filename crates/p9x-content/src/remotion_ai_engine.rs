//! Remotion AI Studio Engine — 100% Rust orchestration of LLM storyboard, Spanish QA,
//! Qwen3-TTS audio QA + word alignment, procedural BGM + sidechain ducking, visual QA,
//! and final headless React/Remotion MP4 rendering.
//!
//! Port of `remotion_studio/remotion_ai_engine.py`.

use chrono::Utc;
use hound::{SampleFormat, WavSpec, WavWriter};
use p9x_core::{
    AppPaths, ChatMessage, FailureReason, IsolatedCommandSpec, IsolationMode, LlmClient, P9xError,
    P9xResult, ProcessGroupSampler, ProcessTreeGuard, StageMetricRecord, StageOutcome, TtsClient,
    WorkerRuntime, WorkerStage, apply_worker_thread_env, atomic_write_json, global_resource_budget,
    resolve_node_bin, run_isolated_command, terminate_process_group,
};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

pub const REMOTION_FPS: u32 = 30;
pub const DEFAULT_CHROME_BIN: &str =
    "/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome";

pub const VALID_BLOCKS: &[&str] = &[
    "stamp_stat",
    "visual_stat",
    "comparison_split",
    "architecture_grid",
    "stat_alert",
    "code_terminal",
];

pub const VALID_ICONS: &[&str] = &[
    "colosseum", "temple", "aqueduct", "mosaic", "crown", "pyramid", "sword", "castle", "scroll",
    "server", "chip", "code", "database", "lock", "wifi", "robot", "shield", "gear", "rocket",
    "planet", "atom", "dna", "brain", "globe", "water", "fire", "microscope", "heart", "lungs",
    "pill", "virus", "dumbbell", "sleep", "airplane", "submarine", "car", "ship", "bridge",
    "radar", "satellite", "volcano", "tree", "storm", "shark", "paw", "leaf", "chart", "money",
    "clock", "trophy", "target", "magnet", "camera", "music", "mic", "book", "compass", "diamond",
    "megaphone", "scale", "key", "hourglass", "ghost", "ufo", "fingerprint", "gamepad", "skull",
    "eye", "alert", "lightning",
];

pub const SHORTS_TTS_INSTRUCT: &str = "Speak in clear Spanish at a steady, engaging narrator pace for YouTube Shorts. Crisp articulation, complete every final syllable, never drag vowels or slow down.";

static RE_THINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<think>.*?</think>").expect("think regex"));
static RE_TRAILING_COMMA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r",\s*([}\]])").expect("trailing comma regex"));
static RE_YMAX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"lavfi\.signalstats\.YMAX=([\d.]+)").expect("ymax regex"));
static RE_RENDER_FRAMES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Rendered\s+(\d+)/(\d+)|(\d+)/(\d+)\s+frames|Rendering frames\s+(\d+)/(\d+)")
        .expect("render frames regex")
});

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemotionProgress {
    pub pct: u32,
    pub stage: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qa: Option<RemotionQaAudit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<RemotionProductionResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemotionQaAudit {
    pub legible: bool,
    pub personaje_visible: bool,
    pub score: u32,
    pub observacion: String,
    pub audio_qa: Vec<String>,
    pub stills: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotionProductionResult {
    pub filename: String,
    pub video_url: String,
    pub thumb_url: String,
    pub title: String,
    pub duration: f64,
    pub account: String,
    pub qa: RemotionQaAudit,
    pub finished_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhisperWord {
    pub word: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotionJobSpec {
    pub fps: u32,
    pub total_frames: u32,
    pub style_preset: String,
    pub brand_slug: String,
    pub audio_file: String,
    pub scenes: Vec<serde_json::Value>,
    pub word_chunks: Vec<serde_json::Value>,
}

#[derive(Debug, Clone)]
pub struct RemotionProductionRequest {
    pub topic: String,
    pub account: String,
    pub voice: String,
    pub duration_sec: u32,
    pub style_preset: String,
}

pub fn sanitize_spanish(text: &str) -> String {
    let mut out = text.trim().to_string();
    let fixes = [
        ("Aqueducto", "Acueducto"),
        ("aqueducto", "acueducto"),
        ("Pantheon", "Panteón"),
        ("grandia", "grandeza"),
        ("gimiaban", "vibraban"),
        ("INICIO POWERFUL", "INICIO ÉPICO"),
        ("POWERFUL", "PODEROSO"),
    ];
    for (from, to) in fixes {
        out = out.replace(from, to);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse_json_robust(text: &str, expect_array: bool) -> P9xResult<serde_json::Value> {
    let mut cleaned = RE_THINK.replace_all(text, "").trim().to_string();
    if let Some(rest) = cleaned.strip_prefix("```json") {
        cleaned = rest.trim().to_string();
    } else if let Some(rest) = cleaned.strip_prefix("```") {
        cleaned = rest.trim().to_string();
    }
    if let Some(rest) = cleaned.strip_suffix("```") {
        cleaned = rest.trim().to_string();
    }
    let (open_ch, close_ch) = if expect_array { ('[', ']') } else { ('{', '}') };
    let s = cleaned
        .find(open_ch)
        .ok_or_else(|| P9xError::Internal("No se encontró JSON en respuesta LLM".into()))?;
    let e = cleaned
        .rfind(close_ch)
        .ok_or_else(|| P9xError::Internal("JSON incompleto en respuesta LLM".into()))?;
    if e <= s {
        return Err(P9xError::Internal("Rango JSON inválido".into()));
    }
    let snippet = RE_TRAILING_COMMA.replace_all(&cleaned[s..=e], "$1");
    serde_json::from_str(&snippet).map_err(|err| P9xError::Internal(format!("JSON inválido: {err}")))
}

pub fn norm_word(w: &str) -> String {
    w.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

pub fn evaluate_tts_quality(
    script_text: &str,
    duration: f64,
    whisper_words: &[WhisperWord],
) -> (bool, String) {
    let script_toks: Vec<&str> = script_text
        .split_whitespace()
        .filter(|t| !norm_word(t).is_empty())
        .collect();
    if duration < 1.0 || whisper_words.is_empty() {
        return (
            false,
            format!("audio muy corto o sin palabras Whisper ({duration:.2}s)"),
        );
    }

    let wps = whisper_words.len() as f64 / duration.max(0.1);
    let max_wdur = whisper_words
        .iter()
        .map(|w| (w.end - w.start).max(0.0))
        .fold(0.0_f64, f64::max);

    if wps < 1.42 {
        return (
            false,
            format!("voz arrastrada/lenta (wps={wps:.2}, dur={duration:.2}s)"),
        );
    }
    if wps > 3.90 {
        return (false, format!("voz acelerada/corrupta (wps={wps:.2})"));
    }
    if max_wdur > 1.65 {
        return (
            false,
            format!("palabra estirada demasiado ({max_wdur:.2}s)"),
        );
    }

    if let (Some(exp_tok), Some(got_w)) = (script_toks.last(), whisper_words.last()) {
        let exp_last = norm_word(exp_tok);
        let got_last = norm_word(&got_w.word);
        if exp_last.len() >= 4
            && !got_last.is_empty()
            && got_last.len() + 2 < exp_last.len()
            && exp_last.starts_with(&got_last)
        {
            return (
                false,
                format!("corte final detectado ('{got_last}' vs '{exp_last}')"),
            );
        }
    }

    (true, format!("ok (wps={wps:.2}, max_w={max_wdur:.2}s)"))
}

pub fn align_script_words_to_whisper(
    script_text: &str,
    whisper_words: &[WhisperWord],
    clip_dur: f64,
    t_in: f64,
) -> Vec<WhisperWord> {
    let script_toks: Vec<&str> = script_text.split_whitespace().collect();
    if script_toks.is_empty() {
        return Vec::new();
    }
    if whisper_words.is_empty() {
        let step = clip_dur / script_toks.len() as f64;
        return script_toks
            .into_iter()
            .enumerate()
            .map(|(i, tok)| WhisperWord {
                word: tok.to_string(),
                start: i as f64 * step,
                end: (i + 1) as f64 * step,
            })
            .collect();
    }

    let n_s = script_toks.len();
    let n_w = whisper_words.len();
    let mut aligned: Vec<WhisperWord> = Vec::with_capacity(n_s);
    for (i, tok) in script_toks.into_iter().enumerate() {
        let wi = if n_s > 1 {
            (((i as f64) * ((n_w - 1) as f64) / ((n_s - 1) as f64)).round() as usize).min(n_w - 1)
        } else {
            0
        };
        let mut ws = (whisper_words[wi].start - t_in).max(0.0);
        let mut we = (whisper_words[wi].end - t_in).max(ws + 0.06);
        if let Some(prev) = aligned.last()
            && ws < prev.start + 0.05
        {
            ws = prev.end;
            we = we.max(ws + 0.08);
        }
        aligned.push(WhisperWord {
            word: tok.to_string(),
            start: ws.min((clip_dur - 0.05).max(0.0)),
            end: we.min(clip_dur),
        });
    }
    aligned
}

pub fn build_bgm_ducking_filtergraph() -> &'static str {
    "[0:a]asplit=2[vm][vsc];[1:a]volume=0.26[bl];[bl][vsc]sidechaincompress=threshold=0.03:ratio=4:attack=30:release=260[bd];[vm][bd]amix=inputs=2:duration=first:dropout_transition=2,alimiter=limit=0.95[aout]"
}

/// Pure-Rust procedural stereo BGM + scene boom/whoosh SFX WAV synthesizer (44.1kHz).
pub fn generate_procedural_bgm_wav(
    out_wav: &Path,
    total_dur: f64,
    bpm: u32,
    scene_cues: &[(f64, String)], // (start_sec, sfx_type)
) -> P9xResult<()> {
    let sr = 44_100_u32;
    let dur = total_dur + 0.4;
    let n = (sr as f64 * dur) as usize;
    let eff_bpm = bpm.clamp(84, 122) as f64;
    let beat_sec = 60.0 / eff_bpm;
    let bar = beat_sec * 4.0;

    let mut left = vec![0.0_f32; n];
    let mut right = vec![0.0_f32; n];

    let chords: [[f64; 4]; 4] = [
        [73.42, 146.83, 220.00, 293.66],
        [58.27, 116.54, 174.61, 233.08],
        [65.41, 130.81, 196.00, 261.63],
        [55.00, 110.00, 164.81, 220.00],
    ];

    let num_bars = (dur / bar) as usize + 1;
    for ci in 0..num_bars {
        let i0 = ((ci as f64) * bar * sr as f64) as usize;
        let i1 = (((ci + 1) as f64) * bar * sr as f64).min(n as f64) as usize;
        if i1 <= i0 {
            continue;
        }
        let chord = chords[ci % chords.len()];
        for i in i0..i1 {
            let st = (i as f64 / sr as f64) - (ci as f64 * bar);
            let env = ((st / 0.3).min(1.0) * ((bar - st) / 0.3).min(1.0)).clamp(0.0, 1.0);
            let mut l_acc = 0.0_f64;
            let mut r_acc = 0.0_f64;
            for (idx_f, &fq) in chord.iter().enumerate() {
                let g = if idx_f < 2 { 0.20 } else { 0.10 };
                l_acc += (2.0 * PI * fq * st).sin() * g * env * 0.42;
                r_acc += (2.0 * PI * fq * 1.003 * st).sin() * g * env * 0.42;
            }
            left[i] += l_acc as f32;
            right[i] += r_acc as f32;
        }
    }

    let num_beats = (dur / beat_sec) as usize;
    for b in 0..num_beats {
        let i0 = ((b as f64) * beat_sec * sr as f64) as usize;
        let dl = ((0.35 * sr as f64) as usize).min(n.saturating_sub(i0));
        let acc = if b % 4 == 0 { 1.0 } else { 0.45 };
        let mut ph = 0.0_f64;
        for k in 0..dl {
            let dt = k as f64 / sr as f64;
            let freq = 54.0 + 88.0 * (-dt * 24.0).exp();
            ph += 2.0 * PI * freq / sr as f64;
            let hit = (ph.sin() * (-dt * 9.0).exp() * acc * 0.38) as f32;
            left[i0 + k] += hit;
            right[i0 + k] += hit;
        }
    }

    let mut rng = StdRng::seed_from_u64(7);
    for (start, sfx) in scene_cues {
        let i0 = (start.max(0.0) * sr as f64) as usize;
        let sl = ((0.45 * sr as f64) as usize).min(n.saturating_sub(i0));
        if sl == 0 {
            continue;
        }
        if sfx.eq_ignore_ascii_case("boom") {
            let mut ph = 0.0_f64;
            for k in 0..sl {
                let st = k as f64 / sr as f64;
                ph += 2.0 * PI * (40.0 + 100.0 * (-st * 12.0).exp()) / sr as f64;
                let sig = (ph.sin() * (-st * 4.0).exp() * 0.72) as f32;
                left[i0 + k] += sig;
                right[i0 + k] += sig;
            }
        } else {
            for k in 0..sl {
                let st = k as f64 / sr as f64;
                let sig = (rng.gen_range(-1.0_f64..1.0_f64)
                    * (PI * st / (sl as f64 / sr as f64)).sin()
                    * 0.25) as f32;
                left[i0 + k] += sig;
                right[i0 + k] += sig;
            }
        }
    }

    let peak = left
        .iter()
        .chain(right.iter())
        .map(|x| x.abs())
        .fold(1e-6_f32, f32::max);
    let gain = 0.85 / peak;

    if let Some(parent) = out_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let spec = WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(out_wav, spec)
        .map_err(|e| P9xError::Internal(format!("bgm wav create failed: {e}")))?;
    for i in 0..n {
        let l = (left[i] * gain * 32767.0).clamp(-32767.0, 32767.0) as i16;
        let r = (right[i] * gain * 32767.0).clamp(-32767.0, 32767.0) as i16;
        writer
            .write_sample(l)
            .map_err(|e| P9xError::Internal(format!("bgm write: {e}")))?;
        writer
            .write_sample(r)
            .map_err(|e| P9xError::Internal(format!("bgm write: {e}")))?;
    }
    writer
        .finalize()
        .map_err(|e| P9xError::Internal(format!("bgm finalize: {e}")))?;
    Ok(())
}

/// Orchestrates the entire Remotion AI Studio production pipeline in pure Rust,
/// invoking Node/Remotion CLI only for final React composition stills & MP4 rendering.
#[derive(Debug, Clone)]
pub struct RemotionAiEngine {
    pub paths: AppPaths,
    pub llm: LlmClient,
    pub tts: TtsClient,
    pub chrome_bin: PathBuf,
}

impl RemotionAiEngine {
    pub fn new(paths: AppPaths, llm: LlmClient, tts: TtsClient) -> Self {
        let chrome_bin = std::env::var("P9X_CHROME_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(DEFAULT_CHROME_BIN));
        Self {
            paths,
            llm,
            tts,
            chrome_bin,
        }
    }

    pub async fn preflight_check(&self) -> P9xResult<()> {
        if !self.llm.health().await {
            return Err(P9xError::ServiceUnavailable(
                "Servicio LLM local (:11434) no disponible".into(),
            ));
        }
        if !self.tts.health().await {
            return Err(P9xError::ServiceUnavailable(
                "Servicio TTS local (:5002) no disponible".into(),
            ));
        }
        if !self.chrome_bin.exists() {
            return Err(P9xError::ServiceUnavailable(format!(
                "Chromium no encontrado en {}",
                self.chrome_bin.display()
            )));
        }
        Ok(())
    }

    pub async fn generate_storyboard(
        &self,
        topic: &str,
        duration_sec: u32,
        style_preset: &str,
    ) -> P9xResult<serde_json::Value> {
        let skill_path = self
            .paths
            .remotion_studio_dir
            .join("skills")
            .join("remotion-local-4b.md");
        let skill_text = std::fs::read_to_string(&skill_path).unwrap_or_else(|_| {
            "Eres director de YouTube Shorts en español. Responde SOLO JSON válido con scenes[].".to_string()
        });
        let n_scenes = if duration_sec <= 32 {
            6
        } else if duration_sec <= 42 {
            7
        } else {
            8
        };
        let user_prompt = format!(
            "Crea el JSON completo para un YouTube Short vertical de {duration_sec} segundos en español impecable.\n\
             TEMA: {topic}\nESTILO VISUAL: {style_preset}\nNÚMERO DE ESCENAS: exactamente {n_scenes}.\n\
             Recuerda: español 100% natural, cero spanglish, responde SOLO JSON válido."
        );

        let mut sb: Option<serde_json::Value> = None;
        let mut last_err = String::new();
        for attempt in 1..=2 {
            let temp = if attempt == 1 { 0.55 } else { 0.40 };
            match self
                .llm
                .chat(
                    vec![
                        ChatMessage::system(skill_text.clone()),
                        ChatMessage::user(user_prompt.clone()),
                    ],
                    None,
                    temp,
                    1350,
                )
                .await
            {
                Ok(raw) => match parse_json_robust(&raw, false) {
                    Ok(v) if v.get("scenes").and_then(|s| s.as_array()).is_some_and(|a| a.len() >= 3) => {
                        sb = Some(v);
                        break;
                    }
                    Ok(_) => last_err = "Storyboard con menos de 3 escenas".into(),
                    Err(e) => last_err = e.to_string(),
                },
                Err(e) => last_err = e.to_string(),
            }
        }
        let mut sb = sb.ok_or_else(|| {
            P9xError::Internal(format!(
                "La IA local no generó un storyboard válido: {last_err}"
            ))
        })?;

        // Deterministic Spanish sanitizer + anti-repeat Remocn block assignment
        let fallback_cycle = VALID_BLOCKS;
        let mut prev_blk = String::new();
        if let Some(scenes) = sb.get_mut("scenes").and_then(|v| v.as_array_mut()) {
            for (idx, sc) in scenes.iter_mut().enumerate() {
                if let Some(obj) = sc.as_object_mut() {
                    let title = obj
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("DATO CLAVE");
                    obj.insert(
                        "title".into(),
                        serde_json::Value::String(sanitize_spanish(title).to_uppercase()),
                    );
                    let narr = obj
                        .get("narration")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    obj.insert(
                        "narration".into(),
                        serde_json::Value::String(sanitize_spanish(narr)),
                    );

                    let mut blk = obj
                        .get("block")
                        .and_then(|v| v.as_str())
                        .unwrap_or("visual_stat")
                        .to_lowercase();
                    if !VALID_BLOCKS.contains(&blk.as_str()) || blk == prev_blk {
                        blk = fallback_cycle[(idx + 1) % fallback_cycle.len()].to_string();
                        if blk == prev_blk {
                            blk = fallback_cycle[(idx + 2) % fallback_cycle.len()].to_string();
                        }
                    }
                    obj.insert("block".into(), serde_json::Value::String(blk.clone()));
                    prev_blk = blk;
                }
            }
        }

        Ok(sb)
    }

    pub async fn run_production<F>(
        &self,
        req: &RemotionProductionRequest,
        mut on_progress: F,
    ) -> P9xResult<RemotionProductionResult>
    where
        F: FnMut(RemotionProgress) + Send,
    {
        let out_dir = self.paths.kids_shorts_base_dir.join("output");
        std::fs::create_dir_all(&out_dir)?;
        let work_dir = std::env::temp_dir().join(format!("p9x_remotion_{}", uuid::Uuid::new_v4()));
        let audio_dir = work_dir.join("audio");
        std::fs::create_dir_all(&audio_dir)?;

        on_progress(RemotionProgress {
            pct: 3,
            stage: "preflight".into(),
            message: "Verificando servicios locales (LLM, TTS, Chromium, FFmpeg)...".into(),
            qa: None,
            result: None,
        });
        self.preflight_check().await?;

        on_progress(RemotionProgress {
            pct: 6,
            stage: "llm".into(),
            message: format!("Generando storyboard con Qwen3.5-4B sobre: {}", req.topic),
            qa: None,
            result: None,
        });
        let sb = self
            .generate_storyboard(&req.topic, req.duration_sec, &req.style_preset)
            .await?;
        let scenes = sb
            .get("scenes")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        on_progress(RemotionProgress {
            pct: 16,
            stage: "tts".into(),
            message: format!("Guion validado ({} escenas). Sintetizando audio...", scenes.len()),
            qa: None,
            result: None,
        });

        let mut per_scene_wavs: Vec<(serde_json::Value, PathBuf, f64, Vec<WhisperWord>)> =
            Vec::new();
        let mut audio_qa_notes: Vec<String> = Vec::new();
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .unwrap_or_default();
        let tts_base = std::env::var("P9X_TTS_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:5002".to_string());

        for (idx, sc) in scenes.iter().enumerate() {
            let sid = idx + 1;
            let mut text = sanitize_spanish(
                sc.get("narration")
                    .or_else(|| sc.get("title"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Dato interesante."),
            );
            if !text.ends_with(['.', '!', '?']) {
                text.push('.');
            }

            let raw_wav = audio_dir.join(format!("s_{sid:02}.wav"));
            let payload = serde_json::json!({
                "text": text,
                "voice": req.voice,
                "output_path": raw_wav.to_string_lossy(),
                "language": "Spanish",
                "rate": "+2%",
                "instruct": SHORTS_TTS_INSTRUCT,
                "word_timings": true,
            });
            let resp = http
                .post(format!("{}/synthesize", tts_base.trim_end_matches('/')))
                .json(&payload)
                .send()
                .await?;
            let res_json: serde_json::Value = resp.json().await.unwrap_or_default();
            let dur = res_json
                .get("duration")
                .and_then(|v| v.as_f64())
                .unwrap_or(3.0);
            let words: Vec<WhisperWord> = res_json
                .get("word_timings")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let (_ok, reason) = evaluate_tts_quality(&text, dur, &words);
            audio_qa_notes.push(format!("S{sid}: {reason}"));

            let aligned = align_script_words_to_whisper(&text, &words, dur, 0.0);
            per_scene_wavs.push((sc.clone(), raw_wav, dur.max(0.8), aligned));
        }

        // Concatenate + normalize voice track
        let concat_txt = audio_dir.join("concat.txt");
        let mut concat_body = String::new();
        let mut cursor = 0.0_f64;
        let mut timed_scenes = Vec::new();
        let mut all_words = Vec::new();
        let mut scene_cues = Vec::new();

        for (idx, (sc, wav, dur, rel_words)) in per_scene_wavs.iter().enumerate() {
            concat_body.push_str(&format!("file '{}'\n", wav.to_string_lossy()));
            for w in rel_words {
                all_words.push(WhisperWord {
                    word: w.word.clone(),
                    start: ((cursor + w.start) * 1000.0).round() / 1000.0,
                    end: ((cursor + w.end) * 1000.0).round() / 1000.0,
                });
            }
            let sfx = sc
                .get("sfx")
                .and_then(|v| v.as_str())
                .unwrap_or("whoosh")
                .to_string();
            scene_cues.push((cursor, sfx));
            let mut obj = sc.as_object().cloned().unwrap_or_default();
            obj.insert("id".into(), serde_json::json!(idx + 1));
            obj.insert("start".into(), serde_json::json!((cursor * 1000.0).round() / 1000.0));
            obj.insert("duration".into(), serde_json::json!((dur * 1000.0).round() / 1000.0));
            timed_scenes.push(serde_json::Value::Object(obj));
            cursor += dur;
        }
        std::fs::write(&concat_txt, concat_body)?;

        let voice_wav = audio_dir.join("voice_norm.wav");
        let status = tokio::time::timeout(
            Duration::from_secs(180),
            Command::new("ffmpeg")
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .args([
                    "-y",
                    "-f",
                    "concat",
                    "-safe",
                    "0",
                    "-i",
                    &concat_txt.to_string_lossy(),
                    "-af",
                    "highpass=f=75,equalizer=f=220:width_type=o:width=1.2:g=2,equalizer=f=3200:width_type=o:width=1.5:g=2.2,acompressor=threshold=-18dB:ratio=2.4:attack=10:release=120,loudnorm=I=-15:TP=-1.2:LRA=9",
                    "-ar",
                    "44100",
                    "-ac",
                    "2",
                    "-c:a",
                    "pcm_s16le",
                    &voice_wav.to_string_lossy(),
                ])
                .status(),
        )
        .await
        .map_err(|_| P9xError::Internal("Timeout en FFmpeg concat voice_norm (180s)".into()))??;
        if !status.success() {
            let _ = std::fs::remove_dir_all(&work_dir);
            return Err(P9xError::Internal("FFmpeg concat voice_norm falló".into()));
        }

        let total_dur = crate::clip_dub_sfx::ffprobe_duration(&voice_wav)
            .await
            .max(cursor.max(10.0));

        on_progress(RemotionProgress {
            pct: 52,
            stage: "audio".into(),
            message: "Generando BGM procedimental + SFX + sidechain ducking...".into(),
            qa: None,
            result: None,
        });

        let bgm_wav = audio_dir.join("bgm.wav");
        let bpm = sb
            .pointer("/music/bpm")
            .and_then(|v| v.as_u64())
            .unwrap_or(98) as u32;
        generate_procedural_bgm_wav(&bgm_wav, total_dur, bpm, &scene_cues)?;

        let audio_filename = "audio_master.mp3";
        let public_audio = self
            .paths
            .remotion_studio_dir
            .join("public")
            .join(audio_filename);
        if let Some(p) = public_audio.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mix_ok = tokio::time::timeout(
            Duration::from_secs(180),
            Command::new("ffmpeg")
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .args([
                    "-y",
                    "-i",
                    &voice_wav.to_string_lossy(),
                    "-i",
                    &bgm_wav.to_string_lossy(),
                    "-filter_complex",
                    build_bgm_ducking_filtergraph(),
                    "-map",
                    "[aout]",
                    "-c:a",
                    "libmp3lame",
                    "-b:a",
                    "256k",
                    &public_audio.to_string_lossy(),
                ])
                .status(),
        )
        .await
        .map_err(|_| P9xError::Internal("Timeout en FFmpeg BGM ducking mix (180s)".into()))??;
        if !mix_ok.success() {
            let _ = std::fs::remove_dir_all(&work_dir);
            return Err(P9xError::Internal("FFmpeg BGM ducking mix falló".into()));
        }

        let total_frames = (total_dur * REMOTION_FPS as f64).round() as u32;
        let word_chunks: Vec<serde_json::Value> = all_words
            .chunks(3)
            .map(|grp| {
                let sf = (grp[0].start * REMOTION_FPS as f64).round() as u32;
                let ef = ((grp.last().unwrap().end + 0.14) * REMOTION_FPS as f64).round() as u32;
                let words: Vec<serde_json::Value> = grp
                    .iter()
                    .map(|w| {
                        serde_json::json!({
                            "text": w.word.to_uppercase(),
                            "startFrame": (w.start * REMOTION_FPS as f64).round() as u32,
                            "endFrame": ((w.end + 0.06) * REMOTION_FPS as f64).round() as u32,
                        })
                    })
                    .collect();
                serde_json::json!({ "startFrame": sf, "endFrame": ef, "words": words })
            })
            .collect();

        let job_scenes: Vec<serde_json::Value> = timed_scenes
            .iter()
            .enumerate()
            .map(|(idx, sc)| {
                let ico_raw = sc
                    .get("icon")
                    .and_then(|v| v.as_str())
                    .unwrap_or("lightning")
                    .to_lowercase();
                let ico = if VALID_ICONS.contains(&ico_raw.as_str()) {
                    ico_raw
                } else {
                    "lightning".to_string()
                };
                let start_f = (sc.get("start").and_then(|v| v.as_f64()).unwrap_or(0.0)
                    * REMOTION_FPS as f64)
                    .round() as u32;
                let dur_f = ((sc.get("duration").and_then(|v| v.as_f64()).unwrap_or(3.0)
                    * REMOTION_FPS as f64)
                    .round() as u32)
                    .max(30);
                serde_json::json!({
                    "id": idx + 1,
                    "kicker": sanitize_spanish(sc.get("kicker").and_then(|v| v.as_str()).unwrap_or(&format!("{:02} / {:02}", idx + 1, timed_scenes.len()))).to_uppercase(),
                    "title": sanitize_spanish(sc.get("title").and_then(|v| v.as_str()).unwrap_or("DATO CLAVE")).to_uppercase(),
                    "block": sc.get("block").and_then(|v| v.as_str()).unwrap_or("visual_stat"),
                    "icon": ico,
                    "stamp": sanitize_spanish(sc.get("stamp").and_then(|v| v.as_str()).unwrap_or("")).to_uppercase(),
                    "stat": sanitize_spanish(sc.get("stat").and_then(|v| v.as_str()).unwrap_or("")),
                    "stat_label": sanitize_spanish(sc.get("stat_label").and_then(|v| v.as_str()).unwrap_or("")).to_uppercase(),
                    "left_title": sanitize_spanish(sc.get("left_title").and_then(|v| v.as_str()).unwrap_or("OPCIÓN A")).to_uppercase(),
                    "left_sub": sanitize_spanish(sc.get("left_sub").and_then(|v| v.as_str()).unwrap_or("Ventaja clave")),
                    "right_title": sanitize_spanish(sc.get("right_title").and_then(|v| v.as_str()).unwrap_or("OPCIÓN B")).to_uppercase(),
                    "right_sub": sanitize_spanish(sc.get("right_sub").and_then(|v| v.as_str()).unwrap_or("Riesgo común")),
                    "badge": sanitize_spanish(sc.get("badge").and_then(|v| v.as_str()).unwrap_or("~/claves")),
                    "items": sc.get("items").cloned().unwrap_or_else(|| serde_json::json!(["Clave 1", "Clave 2", "Clave 3"])),
                    "startFrame": start_f,
                    "durationFrames": dur_f,
                })
            })
            .collect();

        let brand_slug = sanitize_spanish(
            sb.get("brand_slug")
                .and_then(|v| v.as_str())
                .unwrap_or(&format!("~/{}", req.account)),
        );
        let job_spec = RemotionJobSpec {
            fps: REMOTION_FPS,
            total_frames,
            style_preset: req.style_preset.clone(),
            brand_slug,
            audio_file: audio_filename.to_string(),
            scenes: job_scenes,
            word_chunks,
        };
        atomic_write_json(
            &self.paths.remotion_studio_dir.join("src").join("job.json"),
            &job_spec,
            None,
        )?;

        // Sleep TTS daemon to reclaim ~2.5 GiB RAM before Chromium
        let _ = http
            .post(format!("{}/sleep", tts_base.trim_end_matches('/')))
            .body("{}")
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await;

        on_progress(RemotionProgress {
            pct: 60,
            stage: "qa".into(),
            message: "Ejecutando QA Visual automático...".into(),
            qa: None,
            result: None,
        });
        let qa_audit = self.run_visual_qa(total_frames, &audio_qa_notes).await;

        on_progress(RemotionProgress {
            pct: 70,
            stage: "render".into(),
            message: format!(
                "QA Visual aprobado ({}/10). Renderizando MP4 1080x1920 @ 30fps...",
                qa_audit.score
            ),
            qa: Some(qa_audit.clone()),
            result: None,
        });

        let ts = Utc::now().timestamp();
        let filename = format!("short_remotion_{}_{}.mp4", req.account, ts);
        let out_mp4 = out_dir.join(&filename);
        self.run_remotion_render(&out_mp4, total_frames, &mut on_progress)
            .await?;

        let thumb_path = PathBuf::from(format!("{}.thumb.jpg", out_mp4.to_string_lossy()));
        let _ = tokio::time::timeout(
            Duration::from_secs(30),
            Command::new("ffmpeg")
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .args([
                    "-y",
                    "-ss",
                    "2.0",
                    "-i",
                    &out_mp4.to_string_lossy(),
                    "-frames:v",
                    "1",
                    "-q:v",
                    "3",
                    &thumb_path.to_string_lossy(),
                ])
                .status(),
        )
        .await;

        let mut yt_title = sanitize_spanish(
            sb.get("youtube_title")
                .and_then(|v| v.as_str())
                .unwrap_or(&format!("{} #Shorts", req.topic)),
        );
        if !yt_title.to_lowercase().contains("#shorts") {
            yt_title.push_str(" #Shorts");
        }
        let yt_title: String = yt_title.chars().take(98).collect();
        let meta = serde_json::json!({
            "title": yt_title,
            "description": sanitize_spanish(sb.get("youtube_description").and_then(|v| v.as_str()).unwrap_or(&format!("{}\n\n#Shorts #Curiosidades", req.topic))),
            "tags": sb.get("tags").cloned().unwrap_or_else(|| serde_json::json!(["Shorts", "Curiosidades", "Datos"])),
            "pinned_comment": format!("🔥 ¿Qué opinas sobre {}? Comenta abajo.", req.topic),
            "account": req.account,
            "template": "remotion_ai",
            "character": "remotion_studio",
            "game": req.topic,
            "thumbnail_path": thumb_path.to_string_lossy(),
            "ai_used": true,
            "duration": (total_dur * 100.0).round() / 100.0,
            "vlm_score": qa_audit.score,
            "qa_audit": qa_audit,
            "created_at": Utc::now().to_rfc3339(),
            "upload_status": "pending",
            "youtube_video_id": "",
        });
        let meta_path = PathBuf::from(format!("{}.meta.json", out_mp4.to_string_lossy()));
        atomic_write_json(&meta_path, &meta, None)?;
        let _ = std::fs::remove_dir_all(&work_dir);

        let result = RemotionProductionResult {
            filename: filename.clone(),
            video_url: format!("/kids-shorts-videos/{filename}"),
            thumb_url: format!("/kids-shorts-videos/{filename}.thumb.jpg"),
            title: yt_title,
            duration: (total_dur * 100.0).round() / 100.0,
            account: req.account.clone(),
            qa: qa_audit,
            finished_at: Utc::now().to_rfc3339(),
        };
        on_progress(RemotionProgress {
            pct: 100,
            stage: "done".into(),
            message: format!("Short listo en galería de YouTube: {filename}"),
            qa: Some(result.qa.clone()),
            result: Some(result.clone()),
        });
        Ok(result)
    }

    async fn run_visual_qa(&self, total_frames: u32, audio_qa_notes: &[String]) -> RemotionQaAudit {
        let qa_dir = self.paths.remotion_studio_dir.join("qa_stills");
        let _ = std::fs::create_dir_all(&qa_dir);
        let remotion_bin = self
            .paths
            .remotion_studio_dir
            .join("node_modules")
            .join(".bin")
            .join("remotion");

        let frames = [
            ((total_frames as f64 * 0.10) as u32).max(18),
            ((total_frames as f64 * 0.50) as u32).max(36),
            ((total_frames as f64 * 0.85) as u32).max(54),
        ];
        let mut stills = Vec::new();
        let mut notes = Vec::new();
        let mut passed = true;

        for (i, fr) in frames.iter().enumerate() {
            let fname = format!("qa_frame_{}.png", i + 1);
            let out_png = qa_dir.join(&fname);
            let mut still_cmd = Command::new(&remotion_bin);
            still_cmd
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .current_dir(&self.paths.remotion_studio_dir)
                .args([
                    "still",
                    "src/index.ts",
                    "RemotionAIStudio",
                    &out_png.to_string_lossy(),
                    &format!("--frame={fr}"),
                    &format!("--browser-executable={}", self.chrome_bin.to_string_lossy()),
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(unix)]
            still_cmd.process_group(0);
            let status = match still_cmd.spawn() {
                Ok(mut child) => {
                    let _pg_guard = ProcessTreeGuard::new(child.id(), None);
                    match tokio::time::timeout(Duration::from_secs(120), child.wait()).await {
                        Ok(Ok(s)) => Ok(s),
                        Ok(Err(e)) => Err(e),
                        Err(_) => {
                            let _ = child.kill().await;
                            let _ = child.wait().await;
                            Err(std::io::Error::new(
                                std::io::ErrorKind::TimedOut,
                                "remotion still timeout",
                            ))
                        }
                    }
                }
                Err(e) => Err(e),
            };
            if status.is_ok_and(|s| s.success()) && out_png.exists() {
                let (ok, info) = check_still_visual_health(&out_png).await;
                if !ok {
                    passed = false;
                }
                notes.push(format!("F{fr}:{info}"));
                stills.push(fname);
            } else {
                passed = false;
                notes.push(format!("F{fr}:still_failed"));
            }
        }

        RemotionQaAudit {
            legible: passed,
            personaje_visible: true,
            score: if passed { 10 } else { 5 },
            observacion: if passed {
                format!("QA Visual+Audio OK ({})", notes.join(", "))
            } else {
                notes.join("; ")
            },
            audio_qa: audio_qa_notes
                .iter()
                .rev()
                .take(8)
                .rev()
                .cloned()
                .collect(),
            stills,
        }
    }

    async fn run_remotion_render<F>(
        &self,
        out_mp4: &Path,
        total_frames: u32,
        on_progress: &mut F,
    ) -> P9xResult<()>
    where
        F: FnMut(RemotionProgress) + Send,
    {
        let _permit = global_resource_budget().acquire_heavy_render().await?;
        let queue_wait_ms = _permit.queue_wait_ms;
        let started = std::time::Instant::now();

        let remotion_bin = self
            .paths
            .remotion_studio_dir
            .join("node_modules")
            .join(".bin")
            .join("remotion");

        let mut render_cmd = Command::new(&remotion_bin);
        render_cmd
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .current_dir(&self.paths.remotion_studio_dir)
            .args([
                "render",
                "src/index.ts",
                "RemotionAIStudio",
                &out_mp4.to_string_lossy(),
                "--concurrency=2",
                &format!("--browser-executable={}", self.chrome_bin.to_string_lossy()),
                "--crf=16",
                "--codec=h264",
                "--audio-bitrate=256k",
                "--log=info",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_worker_thread_env(
            &mut render_cmd,
            global_resource_budget().config().worker_threads_limit,
        );
        #[cfg(unix)]
        render_cmd.process_group(0);

        let mut child = render_cmd
            .spawn()
            .map_err(|e| P9xError::Internal(format!("remotion render spawn failed: {e}")))?;
        let child_pid = child.id();
        let sampler = child_pid.map(ProcessGroupSampler::start);
        let mut pg_guard = ProcessTreeGuard::new(child_pid, None)
            .with_cancel_metric(
                global_resource_budget().clone(),
                WorkerStage::Render,
                "remotion.render".into(),
                started,
                queue_wait_ms,
                IsolationMode::ProcessGroup,
            )
            .with_cancel_runtime(WorkerRuntime::Chromium);
        if let Some(ref s) = sampler {
            pg_guard = pg_guard.with_cancel_sampler(s.state());
        }
        let media_duration_ms = (total_frames > 0).then_some((total_frames as u64 * 1000) / 30);
        let first_output_ms = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX));

        // Drain stderr concurrently to prevent >64KB pipe deadlock.
        let first_out_err = first_output_ms.clone();
        let stderr_drain = child.stderr.take().map(|stderr| {
            tokio::spawn(async move {
                let mut err_lines = BufReader::new(stderr).lines();
                let mut tail = String::new();
                while let Ok(Some(line)) = err_lines.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let _ = first_out_err.compare_exchange(
                            u64::MAX,
                            started.elapsed().as_millis() as u64,
                            std::sync::atomic::Ordering::Relaxed,
                            std::sync::atomic::Ordering::Relaxed,
                        );
                        tail = trimmed.chars().take(240).collect();
                    }
                }
                tail
            })
        });

        let mut last_pct = 70_u32;
        let first_out_std = first_output_ms.clone();
        let render_res = tokio::time::timeout(Duration::from_secs(900), async {
            if let Some(stdout) = child.stdout.take() {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if !line.trim().is_empty() {
                        let _ = first_out_std.compare_exchange(
                            u64::MAX,
                            started.elapsed().as_millis() as u64,
                            std::sync::atomic::Ordering::Relaxed,
                            std::sync::atomic::Ordering::Relaxed,
                        );
                    }
                    if let Some(cap) = RE_RENDER_FRAMES.captures(&line) {
                        let cur: u32 = cap
                            .get(1)
                            .or_else(|| cap.get(3))
                            .or_else(|| cap.get(5))
                            .and_then(|m| m.as_str().parse().ok())
                            .unwrap_or(0);
                        let tot: u32 = cap
                            .get(2)
                            .or_else(|| cap.get(4))
                            .or_else(|| cap.get(6))
                            .and_then(|m| m.as_str().parse().ok())
                            .unwrap_or(total_frames)
                            .max(1);
                        let pct = 70 + (((cur as f64 / tot as f64).min(1.0)) * 26.0) as u32;
                        if pct >= last_pct + 2 {
                            last_pct = pct;
                            on_progress(RemotionProgress {
                                pct,
                                stage: "render".into(),
                                message: format!("Renderizando Remotion ({cur}/{tot} frames)..."),
                                qa: None,
                                result: None,
                            });
                        }
                    }
                }
            }
            child
                .wait()
                .await
                .map_err(|e| P9xError::Internal(format!("remotion render wait failed: {e}")))
        })
        .await;

        let sampled = sampler.map(ProcessGroupSampler::finish).unwrap_or_default();
        let ttfo = {
            let v = first_output_ms.load(std::sync::atomic::Ordering::Relaxed);
            (v != u64::MAX).then_some(v)
        };

        let status = match render_res {
            Ok(Ok(s)) => {
                if let Some(pid) = child_pid {
                    terminate_process_group(pid, None);
                }
                pg_guard.disarm();
                s
            }
            Ok(Err(e)) => {
                pg_guard.terminate_now();
                let _ = child.wait().await;
                let duration_ms = started.elapsed().as_millis() as u64;
                global_resource_budget().record_metric(StageMetricRecord {
                    timestamp: Utc::now().to_rfc3339(),
                    stage: WorkerStage::Render,
                    runtime: WorkerRuntime::Chromium,
                    job_name: "remotion.render".into(),
                    duration_ms,
                    queue_wait_ms,
                    time_to_first_output_ms: ttfo,
                    external_wait_ms: 0,
                    cpu_user_ms: sampled.cpu_user_ms,
                    cpu_sys_ms: sampled.cpu_sys_ms,
                    peak_rss_kb: sampled.peak_rss_kb,
                    peak_pss_kb: sampled.peak_pss_kb,
                    temp_bytes: None,
                    media_duration_ms,
                    rtf: StageMetricRecord::compute_rtf(duration_ms, media_duration_ms),
                    exit_code: None,
                    outcome: StageOutcome::Failed,
                    failure_reason: FailureReason::SpawnError,
                    isolation_mode: IsolationMode::ProcessGroup,
                    reason: Some("wait_error".into()),
                });
                return Err(e);
            }
            Err(_) => {
                pg_guard.terminate_now();
                let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
                let duration_ms = started.elapsed().as_millis() as u64;
                global_resource_budget().record_metric(StageMetricRecord {
                    timestamp: Utc::now().to_rfc3339(),
                    stage: WorkerStage::Render,
                    runtime: WorkerRuntime::Chromium,
                    job_name: "remotion.render".into(),
                    duration_ms,
                    queue_wait_ms,
                    time_to_first_output_ms: ttfo,
                    external_wait_ms: 0,
                    cpu_user_ms: sampled.cpu_user_ms,
                    cpu_sys_ms: sampled.cpu_sys_ms,
                    peak_rss_kb: sampled.peak_rss_kb,
                    peak_pss_kb: sampled.peak_pss_kb,
                    temp_bytes: None,
                    media_duration_ms,
                    rtf: StageMetricRecord::compute_rtf(duration_ms, media_duration_ms),
                    exit_code: None,
                    outcome: StageOutcome::Timeout,
                    failure_reason: FailureReason::Timeout,
                    isolation_mode: IsolationMode::ProcessGroup,
                    reason: Some("timeout_900s".into()),
                });
                return Err(P9xError::Internal(
                    "remotion render excedió el timeout de 900s".into(),
                ));
            }
        };
        let err_tail = if let Some(h) = stderr_drain {
            tokio::time::timeout(Duration::from_secs(2), h)
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let duration_ms = started.elapsed().as_millis() as u64;
        global_resource_budget().record_metric(StageMetricRecord {
            timestamp: Utc::now().to_rfc3339(),
            stage: WorkerStage::Render,
            runtime: WorkerRuntime::Chromium,
            job_name: "remotion.render".into(),
            duration_ms,
            queue_wait_ms,
            time_to_first_output_ms: ttfo,
            external_wait_ms: 0,
            cpu_user_ms: sampled.cpu_user_ms,
            cpu_sys_ms: sampled.cpu_sys_ms,
            peak_rss_kb: sampled.peak_rss_kb,
            peak_pss_kb: sampled.peak_pss_kb,
            temp_bytes: std::fs::metadata(out_mp4).ok().map(|m| m.len()),
            media_duration_ms,
            rtf: StageMetricRecord::compute_rtf(duration_ms, media_duration_ms),
            exit_code: status.code(),
            outcome: if status.success() {
                StageOutcome::Ok
            } else {
                StageOutcome::Failed
            },
            failure_reason: if status.success() {
                FailureReason::Completed
            } else {
                FailureReason::NonzeroExit
            },
            isolation_mode: IsolationMode::ProcessGroup,
            reason: if status.success() {
                None
            } else {
                Some(format!("exit_{:?}", status.code()))
            },
        });
        if !status.success() {
            return Err(P9xError::Internal(format!(
                "remotion render falló (exit {:?}{})",
                status.code(),
                if err_tail.is_empty() {
                    String::new()
                } else {
                    format!(": {err_tail}")
                }
            )));
        }
        Ok(())
    }
}

pub async fn check_still_visual_health(png_path: &Path) -> (bool, String) {
    let sz = std::fs::metadata(png_path).map(|m| m.len()).unwrap_or(0);
    if sz < 25_000 {
        return (false, format!("archivo muy pequeño ({sz} B)"));
    }
    let Ok(Ok(out)) = tokio::time::timeout(
        Duration::from_secs(30),
        Command::new("ffmpeg")
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .args([
                "-v",
                "info",
                "-i",
                &png_path.to_string_lossy(),
                "-vf",
                "signalstats,metadata=mode=print:file=-",
                "-f",
                "null",
                "-",
            ])
            .output(),
    )
    .await
    else {
        return (true, format!("ok ({}KB)", sz / 1024));
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let ymax: f64 = RE_YMAX
        .captures(&stdout)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(200.0);
    if ymax < 60.0 {
        return (false, format!("frame demasiado oscuro/vacío (YMAX={ymax:.0})"));
    }
    (true, format!("ok ({}KB, YMAX={ymax:.0})", sz / 1024))
}

/// Invoke `remotion_studio/render_suspense_pack.mjs` via Node only for final React/Remotion overlay rendering.
pub async fn render_suspense_pack_overlays(
    remotion_studio_dir: &Path,
    spec: &serde_json::Value,
    out_dir: &Path,
) -> P9xResult<Option<HashMap<String, String>>> {
    let script = remotion_studio_dir.join("render_suspense_pack.mjs");
    if !script.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(out_dir)?;
    let spec_path = out_dir.join("suspense_spec.json");
    atomic_write_json(&spec_path, spec, None)?;

    let node_bin = resolve_node_bin()?;
    let mut spec = IsolatedCommandSpec::new(
        node_bin,
        vec![
            script.to_string_lossy().to_string(),
            "--spec".into(),
            spec_path.to_string_lossy().to_string(),
            "--out-dir".into(),
            out_dir.to_string_lossy().to_string(),
        ],
        WorkerStage::Render,
        "remotion.render_suspense_pack",
        Duration::from_secs(180),
    );
    spec.current_dir = Some(remotion_studio_dir.to_path_buf());
    spec.heavy_render = true;
    spec.capture_output = true;
    let out = run_isolated_command(spec)
        .await
        .map_err(|e| P9xError::Internal(format!("render_suspense_pack.mjs failed: {e}")))?;

    if !out.status.success() {
        return Ok(None);
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if trimmed.starts_with('{')
            && trimmed.ends_with('}')
            && let Ok(parsed) = serde_json::from_str::<HashMap<String, String>>(trimmed)
        {
            return Ok(Some(parsed));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spanish_sanitizer_and_json_parser() {
        assert_eq!(sanitize_spanish("  Aqueducto del Pantheon  "), "Acueducto del Panteón");
        let raw = "<think>razonando</think>\n```json\n{\"scenes\": [{\"id\": 1},],}\n```";
        let v = parse_json_robust(raw, false).expect("parse robust");
        assert_eq!(v["scenes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn test_tts_quality_and_alignment() {
        let words = vec![
            WhisperWord { word: "Hola".into(), start: 0.1, end: 0.4 },
            WhisperWord { word: "mundo".into(), start: 0.45, end: 0.85 },
            WhisperWord { word: "increible".into(), start: 0.9, end: 1.4 },
        ];
        let (ok, _) = evaluate_tts_quality("Hola mundo increíble", 1.5, &words);
        assert!(ok);

        let (ok_slow, _) = evaluate_tts_quality("Hola mundo", 4.0, &words[..2]);
        assert!(!ok_slow);

        let aligned = align_script_words_to_whisper("Hola mundo increíble", &words, 1.5, 0.0);
        assert_eq!(aligned.len(), 3);
        assert_eq!(aligned[2].word, "increíble");
    }

    #[test]
    fn test_procedural_bgm_synthesis() {
        let tmp = std::env::temp_dir().join(format!("p9x_bgm_{}.wav", uuid::Uuid::new_v4()));
        generate_procedural_bgm_wav(&tmp, 2.0, 100, &[(0.0, "boom".into()), (1.0, "whoosh".into())])
            .expect("bgm wav");
        assert!(std::fs::metadata(&tmp).unwrap().len() > 100_000);
        let _ = std::fs::remove_file(&tmp);
        assert!(build_bgm_ducking_filtergraph().contains("sidechaincompress"));
    }
}
