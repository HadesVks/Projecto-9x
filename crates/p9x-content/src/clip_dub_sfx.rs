//! Automated Spanish dubbing, procedural SFX pack generation, background ducking,
//! loudness normalization, and dynamic viral ASS subtitle generation.
//!
//! Port of `clip_dub_sfx_engine.py`.

use hound::{SampleFormat, WavSpec, WavWriter};
use p9x_core::{
    ChatMessage, IsolatedCommandSpec, LlmClient, P9xError, P9xResult, TtsClient,
    TtsSynthesizeRequest, WorkerStage, resolve_ffmpeg_bin, resolve_ffprobe_bin,
    run_isolated_command,
};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const DEFAULT_DUB_VOICE: &str = "qwen3:ryan";

pub const QWEN_VALID_SPEAKERS: &[&str] = &[
    "ryan", "aiden", "dylan", "eric", "uncle_fu", "vivian", "serena", "sohee", "ono_anna",
];

pub const QWEN_VALID_EMOTIONS: &[&str] = &["joy", "surprise", "fear", "ang", "sad", "disgust"];

pub const CJK_LANGS: &[&str] = &["zh", "ko", "ja"];

static RE_IMPACT_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(incre[ií]ble|imposible|cuidado|locura|brutal|[eé]pico|secreto|nunca|jam[aá]s|millones|gan[oó]|perdi[oó]|explot[oó]|espera|mira|revel[oó]|atrap[oó]|destruy[oó]|sorpresa|error|peligro|final|ganador|trampa|mentira|verdad|wow|dios)\b",
    )
    .expect("impact words regex")
});

static RE_CJK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\u{3040}-\u{30ff}\u{3400}-\u{4dbf}\u{4e00}-\u{9fff}\u{ac00}-\u{d7af}]")
        .expect("cjk regex")
});

static RE_THINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<think>.*?</think>").expect("think regex"));

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orig_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en_hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SfxPack {
    pub whoosh: PathBuf,
    pub boom: PathBuf,
    pub pop: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipDubSfxOptions {
    pub voice: String,
    pub auto_dub: bool,
    pub enable_sfx: bool,
    pub enable_subtitles: bool,
    pub width: u32,
    pub height: u32,
    pub has_orig_audio: bool,
    pub start_sec: f64,
    pub duration_sec: f64,
}

impl Default for ClipDubSfxOptions {
    fn default() -> Self {
        Self {
            voice: DEFAULT_DUB_VOICE.to_string(),
            auto_dub: true,
            enable_sfx: true,
            enable_subtitles: true,
            width: 1080,
            height: 1920,
            has_orig_audio: true,
            start_sec: 0.0,
            duration_sec: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipDubSfxResult {
    pub ok: bool,
    pub detected_language: String,
    pub language_probability: f64,
    pub dubbed: bool,
    pub dub_voice: String,
    pub segments_count: usize,
    pub sfx_count: usize,
    pub impact_times: Vec<f64>,
    pub subtitled: bool,
    pub audio_path: String,
    pub ass_path: String,
    pub transcript_es: String,
}

pub fn normalize_dub_voice(voice: &str) -> String {
    let raw = voice.trim().to_lowercase();
    if raw.is_empty() {
        return DEFAULT_DUB_VOICE.to_string();
    }
    if let Some(rest) = raw.strip_prefix("qwen3:").or_else(|| raw.strip_prefix("qwen:")) {
        let parts: Vec<&str> = rest
            .split(':')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let spk = parts
            .first()
            .copied()
            .filter(|s| QWEN_VALID_SPEAKERS.contains(s))
            .unwrap_or("ryan");
        if let Some(&emo) = parts.get(1)
            && QWEN_VALID_EMOTIONS.contains(&emo)
        {
            return format!("qwen3:{spk}:{emo}");
        }
        return format!("qwen3:{spk}");
    }
    if QWEN_VALID_SPEAKERS.contains(&raw.as_str()) {
        return format!("qwen3:{raw}");
    }
    DEFAULT_DUB_VOICE.to_string()
}

pub fn contains_cjk(text: &str) -> bool {
    RE_CJK.is_match(text)
}

pub fn is_cjk_lang(lang: &str) -> bool {
    CJK_LANGS.contains(&lang.trim().to_lowercase().as_str())
}

fn write_stereo_wav(path: &Path, samples: &[f64], sr: u32) -> P9xResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let spec = WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(path, spec)
        .map_err(|e| P9xError::Internal(format!("wav create failed: {e}")))?;
    for &s in samples {
        let pcm = (s.clamp(-0.98, 0.98) * 32767.0) as i16;
        writer
            .write_sample(pcm)
            .map_err(|e| P9xError::Internal(format!("wav write failed: {e}")))?;
        writer
            .write_sample(pcm)
            .map_err(|e| P9xError::Internal(format!("wav write failed: {e}")))?;
    }
    writer
        .finalize()
        .map_err(|e| P9xError::Internal(format!("wav finalize failed: {e}")))?;
    Ok(())
}

/// Synthesize royalty-free 48kHz stereo SFX WAV pack (`whoosh_in.wav`, `boom_impact.wav`, `pop_caption.wav`).
pub fn ensure_sfx_pack(sfx_dir: &Path) -> P9xResult<SfxPack> {
    std::fs::create_dir_all(sfx_dir)?;
    let sr = 48_000_u32;
    let mut rng = StdRng::seed_from_u64(42);

    let whoosh = sfx_dir.join("whoosh_in.wav");
    if !whoosh.exists() {
        let dur = 0.42_f64;
        let n = (sr as f64 * dur) as usize;
        let raw_noise: Vec<f64> = (0..n).map(|_| rng.gen_range(-1.0..1.0)).collect();
        let mut sig = Vec::with_capacity(n);
        for i in 0..n {
            let t = (i as f64) / (sr as f64);
            let lo = i.saturating_sub(15);
            let hi = (i + 15).min(n - 1);
            let smooth = raw_noise[lo..=hi].iter().sum::<f64>() / ((hi - lo + 1) as f64);
            let env = (PI * (t / dur)).sin().max(0.0).powf(1.6);
            let sweep = 0.22 * (2.0 * PI * (160.0 + 480.0 * (t / dur)) * t).sin() * env;
            sig.push((smooth * 0.85 * env + sweep) * 0.72);
        }
        write_stereo_wav(&whoosh, &sig, sr)?;
    }

    let boom = sfx_dir.join("boom_impact.wav");
    if !boom.exists() {
        let dur = 0.65_f64;
        let n = (sr as f64 * dur) as usize;
        let mut sig = Vec::with_capacity(n);
        let mut phase = 0.0_f64;
        for i in 0..n {
            let t = (i as f64) / (sr as f64);
            let freq = 36.0 + 84.0 * (-t * 9.5).exp();
            phase += 2.0 * PI * freq / (sr as f64);
            let sub = phase.sin() * (-t * 4.8).exp();
            let punch = (2.0 * PI * 240.0 * t).sin() * (-t * 38.0).exp() * 0.45;
            let thump = rng.gen_range(-1.0..1.0) * (-t * 28.0).exp() * 0.18;
            sig.push((sub * 0.85 + punch + thump) * 0.85);
        }
        write_stereo_wav(&boom, &sig, sr)?;
    }

    let pop = sfx_dir.join("pop_caption.wav");
    if !pop.exists() {
        let dur = 0.13_f64;
        let n = (sr as f64 * dur) as usize;
        let mut sig = Vec::with_capacity(n);
        let mut phase = 0.0_f64;
        for i in 0..n {
            let t = (i as f64) / (sr as f64);
            let freq = 500.0 + 460.0 * (t / dur);
            phase += 2.0 * PI * freq / (sr as f64);
            let env = (PI * (t / dur)).sin().max(0.0).powf(1.3) * (-t * 14.0).exp();
            sig.push(phase.sin() * env * 0.75);
        }
        write_stereo_wav(&pop, &sig, sr)?;
    }

    Ok(SfxPack { whoosh, boom, pop })
}

pub fn detect_impact_moments(segments: &[TranscriptSegment], total_dur: f64) -> Vec<f64> {
    let mut scored: Vec<(f64, f64)> = Vec::new();
    for s in segments {
        if s.start < 1.3 || s.start > total_dur - 0.9 {
            continue;
        }
        let mut sc = 0.0_f64;
        if s.text.contains('!') || s.text.contains('¡') {
            sc += 2.6;
        }
        if s.text.contains('?') || s.text.contains('¿') {
            sc += 1.8;
        }
        if RE_IMPACT_WORDS.is_match(&s.text) {
            sc += 2.5;
        }
        if sc > 0.0 {
            scored.push((sc, s.start));
        }
    }

    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.total_cmp(&b.1)));
    let mut chosen: Vec<f64> = Vec::new();
    for &(_sc, st) in &scored {
        if chosen.iter().all(|&c| (st - c).abs() >= 4.0) {
            chosen.push((st * 100.0).round() / 100.0);
        }
        if chosen.len() >= 3 {
            break;
        }
    }

    if chosen.is_empty() && total_dur >= 5.0 {
        chosen.push(((total_dur * 0.42) * 100.0).round() / 100.0);
    }
    chosen.sort_by(|a, b| a.total_cmp(b));
    chosen
}

pub fn format_ass_timestamp(sec: f64) -> String {
    let s = sec.max(0.0);
    let h = (s / 3600.0).floor() as u32;
    let m = ((s % 3600.0) / 60.0).floor() as u32;
    let rem = s % 60.0;
    format!("{h}:{m:02}:{rem:05.2}")
}

pub fn escape_ass_text(txt: &str) -> String {
    txt.replace('\\', "")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', " ")
        .trim()
        .to_string()
}

pub fn build_dynamic_ass(segments: &[TranscriptSegment], width: u32, height: u32) -> String {
    let fs = if width <= 720 { 40 } else { 56 };
    let mv = if width <= 720 { 240 } else { 360 };
    let ml = if width <= 720 { 50 } else { 75 };

    let mut lines = vec![format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {width}\nPlayResY: {height}\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: ViralSub,DejaVu Sans,{fs},&H00FFFFFF,&H0038E2FF,&H00000000,&HA0000000,-1,0,0,0,100,100,0,0,1,6,3,2,{ml},{ml},{mv},1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text"
    )];

    let mut cues: Vec<(f64, f64, String)> = Vec::new();
    for seg in segments {
        let txt = escape_ass_text(&seg.text).to_uppercase();
        let words: Vec<&str> = txt.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let span = (seg.end - seg.start).max(0.30);
        let mut groups: Vec<String> = Vec::new();
        let mut cur: Vec<&str> = Vec::new();
        for w in words {
            cur.push(w);
            let cur_len: usize = cur.iter().map(|x| x.len() + 1).sum();
            if cur.len() >= 4 || cur_len > 22 {
                groups.push(cur.join(" "));
                cur.clear();
            }
        }
        if !cur.is_empty() {
            groups.push(cur.join(" "));
        }

        let total_chars = groups.iter().map(|g| g.len()).sum::<usize>().max(1);
        let mut cursor = seg.start;
        for (gi, g) in groups.iter().enumerate() {
            let g_dur = span * (g.len() as f64 / total_chars as f64);
            let g_en = if gi + 1 == groups.len() {
                seg.end
            } else {
                seg.end.min(cursor + g_dur.max(0.24))
            };
            cues.push((cursor, g_en, g.clone()));
            cursor = g_en;
        }
    }

    for i in 0..cues.len() {
        let (st, mut en, ref txt) = cues[i];
        if let Some(next) = cues.get(i + 1)
            && en > next.0
        {
            en = (st + 0.14).max(next.0 - 0.02);
        }
        if en <= st + 0.10 {
            continue;
        }
        let is_hot = RE_IMPACT_WORDS.is_match(txt) || txt.contains('!') || txt.contains('?');
        let color_tag = if is_hot { r"\c&H0038E2FF&" } else { "" };
        let anim = format!(r"{{\fscx108\fscy108\t(0,95,\fscx100\fscy100){color_tag}}}");
        lines.push(format!(
            "Dialogue: 3,{},{},ViralSub,,0,0,0,,{anim}{txt}",
            format_ass_timestamp(st),
            format_ass_timestamp(en)
        ));
    }

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Build the FFmpeg filtergraph string for mixing placed TTS segments onto a 48kHz stereo track.
pub fn build_dub_mix_filtergraph(placed_delays_ms: &[u64]) -> String {
    let mut fc = vec![
        "[0:a]aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[base]"
            .to_string(),
    ];
    let mut mix_labels = vec!["[base]".to_string()];
    for (i, &delay_ms) in placed_delays_ms.iter().enumerate() {
        let idx = i + 1;
        fc.push(format!(
            "[{idx}:a]aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,adelay={delay_ms}|{delay_ms}[d{idx}]"
        ));
        mix_labels.push(format!("[d{idx}]"));
    }
    fc.push(format!(
        "{}amix=inputs={}:duration=first:dropout_transition=0:normalize=0,loudnorm=I=-14:TP=-1.5:LRA=9,aresample=48000[dubout]",
        mix_labels.join(""),
        mix_labels.len()
    ));
    fc.join(";")
}

/// Build the FFmpeg filtergraph for final audio mix: ducked original audio + mastered dub voice + SFX + limiter.
pub fn build_final_audio_mix_filtergraph(
    total_dur: f64,
    has_orig_audio: bool,
    has_dub: bool,
    sfx_events: &[(f64, f64)], // (at_sec, volume)
) -> String {
    let mut fc = Vec::new();
    let mut mix_labels = Vec::new();
    let mut idx = 0_usize;

    if has_orig_audio {
        if has_dub {
            fc.push(format!(
                "[{idx}:a:0]atrim=0:{total_dur:.3},asetpts=PTS-STARTPTS,highpass=f=180,lowpass=f=3200,volume=0.16,aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[orig]"
            ));
        } else {
            fc.push(format!(
                "[{idx}:a:0]atrim=0:{total_dur:.3},asetpts=PTS-STARTPTS,loudnorm=I=-14:TP=-1.5:LRA=11,aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[orig]"
            ));
        }
    } else {
        fc.push(format!(
            "[{idx}:a]aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[orig]"
        ));
    }
    mix_labels.push("[orig]".to_string());
    idx += 1;

    if has_dub {
        fc.push(format!(
            "[{idx}:a]atrim=0:{total_dur:.3},asetpts=PTS-STARTPTS,highpass=f=85,equalizer=f=150:width_type=o:width=1.2:g=2.8,equalizer=f=3200:width_type=o:width=1.3:g=3.2,equalizer=f=8500:width_type=o:width=1.4:g=1.8,acompressor=threshold=-18dB:ratio=3.2:attack=8:release=90:makeup=3.5dB,loudnorm=I=-13.5:TP=-1.2:LRA=7,aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[dub]"
        ));
        mix_labels.push("[dub]".to_string());
        idx += 1;
    }

    for (sfx_i, &(at_sec, vol)) in sfx_events.iter().enumerate() {
        let delay_ms = (at_sec.max(0.0) * 1000.0).round() as u64;
        fc.push(format!(
            "[{idx}:a]volume={vol:.3},aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,adelay={delay_ms}|{delay_ms}[sfx{sfx_i}]"
        ));
        mix_labels.push(format!("[sfx{sfx_i}]"));
        idx += 1;
    }

    let fade_st = (total_dur - 0.30).max(0.5);
    fc.push(format!(
        "{}amix=inputs={}:duration=first:dropout_transition=0:normalize=0,alimiter=limit=0.95,afade=t=out:st={fade_st:.2}:d=0.30,aresample=48000[afinal]",
        mix_labels.join(""),
        mix_labels.len()
    ));

    fc.join(";")
}

pub async fn ffprobe_duration(path: &Path) -> f64 {
    let Ok(ffprobe_bin) = resolve_ffprobe_bin() else {
        return 0.0;
    };
    let mut spec = IsolatedCommandSpec::new(
        ffprobe_bin,
        vec![
            "-v".into(),
            "error".into(),
            "-show_entries".into(),
            "format=duration".into(),
            "-of".into(),
            "default=noprint_wrappers=1:nokey=1".into(),
            path.to_string_lossy().to_string(),
        ],
        WorkerStage::Transcription,
        "clip_dub_sfx.ffprobe_duration",
        std::time::Duration::from_secs(20),
    );
    spec.heavy_render = false;
    spec.capture_output = true;
    let Ok(out) = run_isolated_command(spec).await else {
        return 0.0;
    };
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
}

pub async fn translate_segments_to_spanish(
    llm: &LlmClient,
    segments: &[TranscriptSegment],
    src_lang: &str,
) -> Vec<TranscriptSegment> {
    if segments.is_empty() {
        return Vec::new();
    }
    let is_cjk = is_cjk_lang(src_lang);
    let numbered: Vec<serde_json::Value> = segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut row = serde_json::json!({
                "i": i,
                "dur": ((s.end - s.start).max(0.6) * 10.0).round() / 10.0,
                "t": s.text,
            });
            if let Some(ref hint) = s.en_hint {
                row["en"] = serde_json::Value::String(hint.clone());
            }
            row
        })
        .collect();

    let cjk_rule = if is_cjk {
        "Si el texto está en chino/coreano/japonés, usa el campo 'en' como apoyo semántico y JAMÁS dejes caracteres CJK en la salida.\n"
    } else {
        ""
    };
    let prompt = format!(
        "Eres guionista y director de doblaje VIRAL para TikTok/Reels en español latino natural (idioma original: {src_lang}).\n\
         Adapta cada línea para que suene natural y quepa en 'dur' segundos.\n\
         {cjk_rule}\
         Responde SOLO un arreglo JSON válido: [{{\"i\": 0, \"es\": \"...\"}}, ...].\n\n\
         Líneas:\n{}",
        serde_json::to_string(&numbered).unwrap_or_default()
    );

    let mut translated_map: HashMap<usize, String> = HashMap::new();
    let max_tok = (segments.len() * 75).clamp(260, 1400) as u32;
    if let Ok(raw) = llm
        .chat(vec![ChatMessage::user(prompt)], None, 0.35, max_tok)
        .await
    {
        let cleaned = RE_THINK.replace_all(&raw, "").trim().to_string();
        if let (Some(s), Some(e)) = (cleaned.find('['), cleaned.rfind(']'))
            && e > s
            && let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&cleaned[s..=e])
        {
            for item in arr {
                if let (Some(idx), Some(es)) = (
                    item.get("i").and_then(|v| v.as_u64()),
                    item.get("es").and_then(|v| v.as_str()),
                ) {
                    let es_clean = es.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !es_clean.is_empty() {
                        translated_map.insert(idx as usize, es_clean);
                    }
                }
            }
        }
    }

    let mut result = Vec::new();
    for (idx, seg) in segments.iter().enumerate() {
        let es_txt = translated_map
            .get(&idx)
            .cloned()
            .unwrap_or_else(|| seg.text.clone());
        if contains_cjk(&es_txt) {
            continue;
        }
        result.push(TranscriptSegment {
            start: seg.start,
            end: seg.end,
            orig_text: Some(seg.text.clone()),
            text: es_txt,
            en_hint: seg.en_hint.clone(),
        });
    }
    result
}

/// Synthesize dubbed voice track via `TtsClient` + FFmpeg `atempo` slot fitting + `amix`.
pub async fn build_dubbed_voice_track(
    tts: &TtsClient,
    segments: &[TranscriptSegment],
    out_dub_wav: &Path,
    voice: &str,
    total_dur: f64,
    tmpdir: &Path,
) -> P9xResult<(bool, Vec<TranscriptSegment>)> {
    let safe_voice = normalize_dub_voice(voice);
    let mut placed: Vec<(PathBuf, u64)> = Vec::new();
    let mut final_segments: Vec<TranscriptSegment> = Vec::new();

    for (idx, seg) in segments.iter().enumerate() {
        let txt = seg.text.trim();
        if txt.is_empty() {
            continue;
        }
        let raw_wav = tmpdir.join(format!("tts_{idx:03}.wav"));
        let req = TtsSynthesizeRequest {
            text: txt.to_string(),
            voice: Some(safe_voice.clone()),
            speed: Some(1.10),
            instruct: None,
            lang: Some("es".to_string()),
            ..Default::default()
        };
        let Ok(audio_bytes) = tts.synthesize(&req).await else {
            continue;
        };
        if audio_bytes.len() < 200 {
            continue;
        }
        std::fs::write(&raw_wav, &audio_bytes)?;
        let tts_dur = ffprobe_duration(&raw_wav).await;
        if tts_dur <= 0.08 {
            continue;
        }

        let mut st = seg.start;
        let next_st = segments.get(idx + 1).map(|n| n.start).unwrap_or(total_dur);
        let slot = (seg.end - st)
            .max(next_st - st - 0.06)
            .min(total_dur - st)
            .max(0.85);

        let mut use_wav = raw_wav.clone();
        let mut eff_dur = tts_dur;
        if tts_dur > slot && slot > 0.4 {
            let tempo = (tts_dur / slot).clamp(1.02, 1.38);
            let fit_wav = tmpdir.join(format!("tts_fit_{idx:03}.wav"));
            let status = if let Ok(ffmpeg_bin) = resolve_ffmpeg_bin() {
                let mut fit_spec = IsolatedCommandSpec::new(
                    ffmpeg_bin,
                    vec![
                        "-y".into(),
                        "-v".into(),
                        "error".into(),
                        "-i".into(),
                        raw_wav.to_string_lossy().to_string(),
                        "-af".into(),
                        format!("atempo={tempo:.4},aresample=48000"),
                        "-ar".into(),
                        "48000".into(),
                        "-ac".into(),
                        "2".into(),
                        fit_wav.to_string_lossy().to_string(),
                    ],
                    WorkerStage::Tts,
                    "clip_dub_sfx.tts_fit",
                    std::time::Duration::from_secs(60),
                );
                fit_spec.heavy_render = false;
                run_isolated_command(fit_spec).await.ok().map(|r| r.status)
            } else {
                None
            };
            if let Some(s) = status
                && s.success()
                && fit_wav.exists()
            {
                use_wav = fit_wav;
                eff_dur = tts_dur / tempo;
            }
        }

        if let Some(prev) = final_segments.last()
            && st < prev.end + 0.04
        {
            st = ((prev.end + 0.04) * 1000.0).round() / 1000.0;
        }
        if st >= total_dur - 0.15 {
            break;
        }
        let en = ((st + eff_dur).min(total_dur) * 1000.0).round() / 1000.0;
        placed.push((use_wav, (st * 1000.0).round() as u64));
        final_segments.push(TranscriptSegment {
            start: (st * 1000.0).round() / 1000.0,
            end: en,
            text: txt.to_string(),
            orig_text: seg.orig_text.clone(),
            en_hint: None,
        });
    }

    if placed.is_empty() {
        return Ok((false, segments.to_vec()));
    }

    let delays: Vec<u64> = placed.iter().map(|p| p.1).collect();
    let fc = build_dub_mix_filtergraph(&delays);

    let mut args = vec![
        "-y".to_string(),
        "-v".to_string(),
        "error".to_string(),
        "-f".to_string(),
        "lavfi".to_string(),
        "-t".to_string(),
        format!("{total_dur:.3}"),
        "-i".to_string(),
        "anullsrc=channel_layout=stereo:sample_rate=48000".to_string(),
    ];
    for (p, _) in &placed {
        args.push("-i".to_string());
        args.push(p.to_string_lossy().to_string());
    }
    args.extend([
        "-filter_complex".to_string(),
        fc,
        "-map".to_string(),
        "[dubout]".to_string(),
        "-ar".to_string(),
        "48000".to_string(),
        "-ac".to_string(),
        "2".to_string(),
        "-c:a".to_string(),
        "pcm_s16le".to_string(),
        out_dub_wav.to_string_lossy().to_string(),
    ]);

    let ffmpeg_bin = resolve_ffmpeg_bin()?;
    let mut mix_spec = IsolatedCommandSpec::new(
        ffmpeg_bin,
        args,
        WorkerStage::Tts,
        "clip_dub_sfx.ffmpeg_dub_mix",
        std::time::Duration::from_secs(180),
    );
    mix_spec.heavy_render = false;
    let mix_res = run_isolated_command(mix_spec)
        .await
        .map_err(|e| P9xError::Internal(format!("ffmpeg dub mix failed: {e}")))?;
    if !mix_res.status.success() {
        return Err(P9xError::Internal("ffmpeg dub mix exited non-zero".into()));
    }

    Ok((true, final_segments))
}

/// Full clip dubbing + SFX + dynamic ASS subtitle pipeline.
#[allow(clippy::too_many_arguments)]
pub async fn process_clip(
    input_mp4: &Path,
    out_audio_wav: &Path,
    out_ass: &Path,
    sfx_dir: &Path,
    llm: &LlmClient,
    tts: &TtsClient,
    raw_segments: Vec<TranscriptSegment>,
    detected_lang: &str,
    lang_prob: f64,
    opts: &ClipDubSfxOptions,
) -> P9xResult<ClipDubSfxResult> {
    let voice = normalize_dub_voice(&opts.voice);
    let src_dur = ffprobe_duration(input_mp4).await;
    if src_dur <= 0.5 {
        return Err(P9xError::BadRequest(
            "Clip de entrada vacío o ilegible.".into(),
        ));
    }
    let eff_start = opts.start_sec.clamp(0.0, (src_dur - 1.0).max(0.0));
    let rem_dur = (src_dur - eff_start).max(0.5);
    let total_dur = if opts.duration_sec > 0.5 {
        rem_dur.min(opts.duration_sec)
    } else {
        rem_dur
    };

    let sfx_pack = if opts.enable_sfx {
        Some(ensure_sfx_pack(sfx_dir)?)
    } else {
        None
    };

    let lang = detected_lang.trim().to_lowercase();
    let should_dub = opts.auto_dub
        && opts.has_orig_audio
        && !raw_segments.is_empty()
        && lang != "es"
        && lang != "unknown"
        && lang_prob >= 0.45;

    let tmpdir = std::env::temp_dir().join(format!("p9x_dub_mix_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmpdir)?;

    let mut dubbed = false;
    let mut dub_wav: Option<PathBuf> = None;
    let mut active_segments = raw_segments;

    if should_dub {
        let es_segments = translate_segments_to_spanish(llm, &active_segments, &lang).await;
        let cand_dub = tmpdir.join("dub_voice.wav");
        if let Ok((true, synced)) =
            build_dubbed_voice_track(tts, &es_segments, &cand_dub, &voice, total_dur, &tmpdir).await
        {
            dub_wav = Some(cand_dub);
            dubbed = true;
            active_segments = synced;
        }
    }

    let impact_times = detect_impact_moments(&active_segments, total_dur);
    let mut sfx_paths_and_events: Vec<(PathBuf, f64, f64)> = Vec::new();
    if let Some(ref pack) = sfx_pack {
        sfx_paths_and_events.push((pack.whoosh.clone(), 0.06, 0.36));
        for (i, &t_imp) in impact_times.iter().enumerate() {
            let (p, vol) = if i < 2 {
                (pack.boom.clone(), 0.30)
            } else {
                (pack.pop.clone(), 0.25)
            };
            let at = (t_imp - 0.06).max(0.4);
            if at < total_dur - 0.15 {
                sfx_paths_and_events.push((p, at, vol));
            }
        }
    }

    let sfx_meta: Vec<(f64, f64)> = sfx_paths_and_events.iter().map(|x| (x.1, x.2)).collect();
    let fc = build_final_audio_mix_filtergraph(
        total_dur,
        opts.has_orig_audio,
        dub_wav.is_some(),
        &sfx_meta,
    );

    let mut args = vec!["-y".to_string(), "-v".to_string(), "error".to_string()];
    if opts.has_orig_audio {
        if eff_start > 0.01 {
            args.extend(["-ss".to_string(), format!("{eff_start:.3}")]);
        }
        args.extend([
            "-t".to_string(),
            format!("{total_dur:.3}"),
            "-i".to_string(),
            input_mp4.to_string_lossy().to_string(),
        ]);
    } else {
        args.extend([
            "-f".to_string(),
            "lavfi".to_string(),
            "-t".to_string(),
            format!("{total_dur:.3}"),
            "-i".to_string(),
            "anullsrc=channel_layout=stereo:sample_rate=48000".to_string(),
        ]);
    }
    if let Some(ref dw) = dub_wav {
        args.extend(["-i".to_string(), dw.to_string_lossy().to_string()]);
    }
    for (p, _, _) in &sfx_paths_and_events {
        args.extend(["-i".to_string(), p.to_string_lossy().to_string()]);
    }
    if let Some(parent) = out_audio_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }
    args.extend([
        "-filter_complex".to_string(),
        fc,
        "-map".to_string(),
        "[afinal]".to_string(),
        "-ar".to_string(),
        "48000".to_string(),
        "-ac".to_string(),
        "2".to_string(),
        "-c:a".to_string(),
        "pcm_s16le".to_string(),
        out_audio_wav.to_string_lossy().to_string(),
    ]);

    let ffmpeg_bin = resolve_ffmpeg_bin()?;
    let mut final_spec = IsolatedCommandSpec::new(
        ffmpeg_bin,
        args,
        WorkerStage::Render,
        "clip_dub_sfx.ffmpeg_final_audio_mix",
        std::time::Duration::from_secs(180),
    );
    final_spec.heavy_render = false;
    let final_res = run_isolated_command(final_spec)
        .await
        .map_err(|e| P9xError::Internal(format!("ffmpeg final audio mix failed: {e}")))?;
    let _ = std::fs::remove_dir_all(&tmpdir);
    if !final_res.status.success() {
        return Err(P9xError::Internal(
            "ffmpeg final audio mix exited non-zero".into(),
        ));
    }

    let mut subtitled = false;
    if opts.enable_subtitles && !active_segments.is_empty() {
        let ass = build_dynamic_ass(&active_segments, opts.width, opts.height);
        if let Some(parent) = out_ass.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(out_ass, ass)?;
        subtitled = true;
    }

    let transcript_es: String = active_segments
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(400)
        .collect();

    Ok(ClipDubSfxResult {
        ok: true,
        detected_language: lang,
        language_probability: (lang_prob * 1000.0).round() / 1000.0,
        dubbed,
        dub_voice: if dubbed { voice } else { String::new() },
        segments_count: active_segments.len(),
        sfx_count: sfx_paths_and_events.len(),
        impact_times,
        subtitled,
        audio_path: out_audio_wav.to_string_lossy().to_string(),
        ass_path: if subtitled {
            out_ass.to_string_lossy().to_string()
        } else {
            String::new()
        },
        transcript_es,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voice_normalization_and_cjk() {
        assert_eq!(normalize_dub_voice(""), "qwen3:ryan");
        assert_eq!(normalize_dub_voice("aiden"), "qwen3:aiden");
        assert_eq!(normalize_dub_voice("qwen3:vivian:joy"), "qwen3:vivian:joy");
        assert_eq!(normalize_dub_voice("qwen:unknown:bad"), "qwen3:ryan");
        assert!(contains_cjk("你好世界"));
        assert!(!contains_cjk("Hola mundo"));
        assert!(is_cjk_lang("zh"));
        assert!(!is_cjk_lang("es"));
    }

    #[test]
    fn test_sfx_pack_synthesis_and_filtergraphs() {
        let tmp = std::env::temp_dir().join(format!("p9x_sfx_test_{}", uuid::Uuid::new_v4()));
        let pack = ensure_sfx_pack(&tmp).expect("sfx pack");
        assert!(pack.whoosh.exists());
        assert!(pack.boom.exists());
        assert!(pack.pop.exists());
        assert!(std::fs::metadata(&pack.boom).unwrap().len() > 10_000);
        let _ = std::fs::remove_dir_all(&tmp);

        let dub_fg = build_dub_mix_filtergraph(&[120, 3400]);
        assert!(dub_fg.contains("adelay=120|120[d1]"));
        assert!(dub_fg.contains("adelay=3400|3400[d2]"));
        assert!(dub_fg.contains("loudnorm=I=-14"));

        let final_fg = build_final_audio_mix_filtergraph(20.0, true, true, &[(0.06, 0.36), (5.5, 0.30)]);
        assert!(final_fg.contains("volume=0.16"));
        assert!(final_fg.contains("acompressor=threshold=-18dB"));
        assert!(final_fg.contains("alimiter=limit=0.95"));
    }

    #[test]
    fn test_impact_moments_and_dynamic_ass() {
        let segs = vec![
            TranscriptSegment { start: 0.2, end: 1.1, text: "Inicio normal".into(), orig_text: None, en_hint: None },
            TranscriptSegment { start: 2.5, end: 5.0, text: "¡Increíble! Nadie vio venir esta trampa".into(), orig_text: None, en_hint: None },
            TranscriptSegment { start: 9.0, end: 12.0, text: "¿Qué pasó al final con el ganador?".into(), orig_text: None, en_hint: None },
        ];
        let impacts = detect_impact_moments(&segs, 15.0);
        assert_eq!(impacts, vec![2.5, 9.0]);

        let ass = build_dynamic_ass(&segs, 1080, 1920);
        assert!(ass.contains("PlayResX: 1080"));
        assert!(ass.contains("Dialogue: 3,"));
        assert!(ass.contains(r"\c&H0038E2FF&"));
    }
}
