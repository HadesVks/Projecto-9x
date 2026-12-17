//! Multi-signal suspense, narrative arc, and epic moments analyzer.
//!
//! Port of `suspense_analyzer.py`:
//! 1. Acoustic drama curve (FFmpeg single-pass 8kHz mono s16le PCM -> RMS, peak, dramatic silence drops, contrast).
//! 2. Speech pacing & scene dynamics (dialogue density, rapid turn switches, impact pauses, dead filler).
//! 3. Narrative intrigue scoring (multi-genre ES+EN drama lexicon + optional local LLM enrichment via `LlmClient`).

use p9x_core::{
    ChatMessage, IsolatedCommandSpec, LlmClient, P9xError, P9xResult, WorkerStage,
    resolve_ffmpeg_bin, run_isolated_command,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

pub const SILENCE_GAP_SEC: f64 = 0.35;
pub const DEFAULT_SPEED: f64 = 1.30;
pub const DEFAULT_CLIP_SEC: u32 = 66;
pub const DEFAULT_TEASER_SPEED: f64 = 1.23;

pub const VALID_MODES: &[&str] = &["story_arc", "epic_moments"];
pub const VALID_SUSPENSE_LEVELS: &[&str] = &["normal", "high", "extreme"];
pub const VALID_RENDER_ENGINES: &[&str] = &["hybrid_remotion", "ffmpeg_fast"];
pub const VALID_MOMENT_TYPES: &[&str] = &[
    "climax",
    "twist",
    "confrontation",
    "revelation",
    "cliffhanger",
    "epic_peak",
];

static RE_REVELATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(verdad|secreto|identidad|descubr\w*|confes\w*|pruebas?|evidencia|testamento|adn|resultados?|dueñ[oa]|presidente|jefa?|millonari[oa]|billonari[oa]|hereder[oa]|hija|hijo|padre|madre|espos[oa]|result[oó]\s+ser|nadie\s+sab[ií]a|en\s+realidad|quien\s+realmente|secret|truth|revealed|billionaire|ceo|owner)\b",
    )
    .expect("revelation regex")
});

static RE_TWIST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(traici[oó]n|traicion\w*|mentiras?|mentist\w*|enga[ñn]\w*|trampa|complot|imposible|no\s+puede\s+ser|giro|inesperad[oa]|sorpresa|nunca\s+imagin\w*|jam[aá]s\s+pens\w*|ocult\w*|fing\w*|doble\s+vida|plot\s+twist|betray\w*|impossible|no\s+way)\b",
    )
    .expect("twist regex")
});

static RE_CONFRONTATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(c[aá]llate|arrod[ií]lla\w*|ruegue|fuera\s+de\s+aqu[ií]|largo\s+de|guardias|polic[ií]a|c[aá]rcel|despedid[oa]|divorci[oa]|venganza|arrepentir[aá]s|pagar[aá]s|idiota|verg[üu]enza|rid[ií]culo|humill\w*|qu[ií]tense\w*|qu[ií]tatelo|desnud[oa]|te\s+atreves|qui[eé]n\s+eres|qui[eé]n\s+te\s+crees|ruina|quiebra|demand\w*|amenaz\w*|destruir\w*|pelea|batalla|enfrent\w*|fired|guards|kneel|revenge)\b",
    )
    .expect("confrontation regex")
});

static RE_CLIMAX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(morir|muert[eo]|matar|sangre|dispar\w*|arma|hospital|cirug[ií]a|emergencia|accidente|explosi[oó]n|fuego|peligro|salva\w*|escap\w*|embaraz[oa]|millones|contrato|firma\w*|juicio|sentencia|final|definitiv[oa]|decisi[oó]n|todo\s+o\s+nada)\b",
    )
    .expect("climax regex")
});

static RE_EPIC_PEAK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b([eé]pic[oa]|incre[ií]ble|brutal|locura|hist[oó]ric[oa]|legendari[oa]|r[eé]cord|clutch|victoria|campe[oó]n|golazo|knockout|ko|jefe\s+final|transformaci[oó]n|poder\s+real|nivel\s+dios|insano|espectacular|remontada|imparable|destroz[oó]|humill[oó]|insane|legendary|epic)\b",
    )
    .expect("epic regex")
});

static RE_CLIFFHANGER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(espera|escucha|mira\s+esto|no\s+te\s+vayas|alto|detente|qu[eé]\s+hiciste|qu[eé]\s+pas[oó]|qu[eé]\s+va\s+a\s+pasar|d[oó]nde\s+est[aá]|por\s+qu[eé]|c[oó]mo\s+pudiste|ahora\s+ver[aá]s|esto\s+no\s+termina|prep[aá]rate|wait|stop|what\s+did\s+you)\b",
    )
    .expect("cliffhanger regex")
});

static RE_POWER_WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(verdad|secreto|traici[oó]n|venganza|imposible|millonari[oa]|billonari[oa]|presidente|dueñ[oa]|despedid[oa]|divorci[oa]|arrod[ií]lla\w*|guardias|polic[ií]a|c[aá]rcel|muert[eo]|morir|embaraz[oa]|contrato|millones|mentira|trampa|humill\w*|arrepentir[aá]s|pagar[aá]s|c[aá]llate|[eé]pic[oa]|brutal|locura|legendari[oa]|victoria|clutch|r[eé]cord|jam[aá]s|nunca|nadie|todo|final|peligro|sangre|prueba)\b",
    )
    .expect("power word regex")
});

static RE_BANNED_BAIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(s[ií]gueme|dale\s+like|comenta\s+(?:para|con|tu|abajo|qu[eé]|si|aqu[ií]|lo\s+que|esto)|deja\s+tu\s+comentario|escribe\s+en\s+los\s+comentarios|dime\s+en\s+los\s+comentarios|en\s+los\s+comentarios|1k|live|subscribe|follow\s+me|like\s+y\s+comparte)\b",
    )
    .expect("banned bait regex")
});

static RE_BOT_TELL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(%|tensi[oó]n|momento\s+[eé]pico|punto\s+de\s+quiebre|momento\s+decisivo|\bantes\s*:|historia\s+completa\s+en\s+el\s+perfil|contin[uú]a\s+en\s+la\s+parte|\bparte\s*\d+\s*/\s*\d+)",
    )
    .expect("bot tell regex")
});

static RE_WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("ws regex"));
static RE_THINK_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<think>.*?</think>").expect("think regex"));

const TRAILING_DANGLING_WORDS: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "de", "del", "al", "a", "en", "con",
    "por", "para", "sin", "que", "y", "o", "ni", "mi", "tu", "su",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleEntry {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDramaPoint {
    pub t: f64,
    pub rms_db: f64,
    pub peak_db: f64,
    pub energy: f64,
    pub contrast: f64,
    pub silence_drop: f64,
    pub audio_drama: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PacingAnalysis {
    pub turns_per_min: f64,
    pub words_per_sec: f64,
    pub rapid_exchanges: usize,
    pub dramatic_pauses: usize,
    pub speech_ratio: f64,
    pub pacing_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NarrativeScore {
    pub score: f64,
    pub moment_type: String,
    pub power_words: Vec<String>,
    pub category_hits: HashMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowScore {
    pub start_sec: f64,
    pub end_sec: f64,
    pub suspense_score: u32,
    pub audio_score: f64,
    pub pacing_score: f64,
    pub narrative_score: f64,
    pub moment_type: String,
    pub cliffhanger: String,
    pub hook_question: String,
    pub story_beat: String,
    pub power_words: Vec<String>,
    pub climax_sec: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SuspensePart {
    pub part: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    #[serde(default)]
    pub raw_span_sec: f64,
    #[serde(default)]
    pub duration_sec: f64,
    #[serde(default)]
    pub suspense_score: u32,
    #[serde(default)]
    pub moment_type: String,
    #[serde(default)]
    pub cliffhanger: String,
    #[serde(default)]
    pub hook_question: String,
    #[serde(default)]
    pub story_beat: String,
    #[serde(default)]
    pub prev_recap: String,
    #[serde(default)]
    pub teaser_start_sec: f64,
    #[serde(default)]
    pub teaser_end_sec: f64,
    #[serde(default)]
    pub power_words: Vec<String>,
    #[serde(default)]
    pub uploaded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploaded_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

pub fn normalize_mode(val: Option<&str>, default: &str) -> String {
    let raw = val.unwrap_or("").trim().to_lowercase();
    match raw.as_str() {
        "epic_moments" | "epic" | "moments" | "viral_moments" => "epic_moments".to_string(),
        "story_arc" | "story" | "arc" | "cdrama" | "cdrama_narrated" | "novela" => {
            "story_arc".to_string()
        }
        _ => {
            if VALID_MODES.contains(&default) {
                default.to_string()
            } else {
                "story_arc".to_string()
            }
        }
    }
}

pub fn normalize_suspense_level(val: Option<&str>, default: &str) -> String {
    let raw = val.unwrap_or("").trim().to_lowercase();
    if VALID_SUSPENSE_LEVELS.contains(&raw.as_str()) {
        raw
    } else if VALID_SUSPENSE_LEVELS.contains(&default) {
        default.to_string()
    } else {
        "high".to_string()
    }
}

pub fn normalize_render_engine(val: Option<&str>, default: &str) -> String {
    let raw = val.unwrap_or("").trim().to_lowercase();
    match raw.as_str() {
        "ffmpeg_fast" | "ffmpeg" | "fast" => "ffmpeg_fast".to_string(),
        "hybrid_remotion" | "remotion" | "hybrid" => "hybrid_remotion".to_string(),
        _ => {
            if VALID_RENDER_ENGINES.contains(&default) {
                default.to_string()
            } else {
                "hybrid_remotion".to_string()
            }
        }
    }
}

pub fn normalize_moment_type(val: Option<&str>, default: &str) -> String {
    let raw = val.unwrap_or("").trim().to_lowercase();
    if VALID_MOMENT_TYPES.contains(&raw.as_str()) {
        return raw;
    }
    match raw.as_str() {
        "betrayal" | "plot_twist" => "twist".to_string(),
        "humiliation" | "argument" | "fight" => "confrontation".to_string(),
        "epic" | "highlight" | "peak" => "epic_peak".to_string(),
        _ => {
            if VALID_MOMENT_TYPES.contains(&default) {
                default.to_string()
            } else {
                "climax".to_string()
            }
        }
    }
}

pub fn extract_power_words(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for m in RE_POWER_WORD.find_iter(text) {
        let w = m.as_str().trim();
        let k = w.to_lowercase();
        if seen.insert(k) {
            out.push(w.to_string());
        }
    }
    out
}

pub fn clean_quote(raw_text: &str, max_len: usize) -> String {
    let collapsed = RE_WHITESPACE.replace_all(raw_text.trim(), " ");
    let mut quote = collapsed
        .trim_start_matches(|c: char| ",.;:-— \t".contains(c))
        .trim()
        .to_string();

    if quote.chars().count() > max_len {
        let cut: String = quote.chars().take(max_len).collect();
        quote = if let Some(idx) = cut.rfind(' ') {
            cut[..idx].to_string()
        } else {
            cut
        };
        quote = quote
            .trim_end_matches(|c: char| ".,;:¿¡".contains(c))
            .to_string();
    }

    let mut words: Vec<&str> = quote.split_whitespace().collect();
    while words.len() > 3 {
        let last_norm = words
            .last()
            .copied()
            .unwrap_or("")
            .to_lowercase()
            .trim_matches(|c: char| ".,;:!?¡¿".contains(c))
            .to_string();
        if TRAILING_DANGLING_WORDS.contains(&last_norm.as_str()) {
            words.pop();
        } else {
            break;
        }
    }
    let mut result = words
        .join(" ")
        .trim_end_matches(|c: char| ".,;:¿¡-— ".contains(c))
        .to_string();
    if result.starts_with('¿') && !result.ends_with('?') {
        result.push('?');
    }
    if result.starts_with('¡') && !result.ends_with('!') {
        result.push('!');
    }
    result
}

pub fn is_clean_human_copy(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    !RE_BANNED_BAIT.is_match(t) && !RE_BOT_TELL.is_match(t)
}

pub fn fallback_hook_question(moment_type: &str) -> &'static str {
    match moment_type {
        "revelation" => "¿Qué pasará cuando todos sepan la verdad?",
        "twist" => "¿Quién estaba detrás de todo esto?",
        "confrontation" => "¿Cómo va a responder después de esto?",
        "climax" => "¿Cómo logrará salir de esta?",
        "epic_peak" => "¿Te esperabas que pasara eso?",
        "cliffhanger" => "¿Qué crees que va a hacer ahora?",
        _ => "¿Cómo va a terminar esto?",
    }
}

pub fn fallback_story_beat(moment_type: &str) -> &'static str {
    match moment_type {
        "revelation" => "Una revelación inesperada cambia el rumbo de la escena.",
        "twist" => "Un giro imprevisto deja sin palabras a todos los presentes.",
        "confrontation" => "El conflicto estalla en un enfrentamiento directo sin vuelta atrás.",
        "climax" => "La situación llega a su punto más crítico e irreversible.",
        "epic_peak" => "Un instante decisivo cambia el ritmo de toda la escena.",
        "cliffhanger" => "La escena queda suspendida justo antes de la decisión clave.",
        _ => "La tensión llega a un punto sin retorno.",
    }
}

/// Compute acoustic drama curve from raw 8kHz mono s16le PCM samples.
/// Pure function so it can be unit-tested without spawning FFmpeg.
pub fn compute_audio_drama_from_pcm(
    pcm_s16le: &[i16],
    sample_rate: usize,
    bucket_sec: f64,
) -> Vec<AudioDramaPoint> {
    let sr = sample_rate.max(1000);
    let bsec = bucket_sec.max(0.5);
    let samples_per_bucket = ((sr as f64) * bsec).round().max(1.0) as usize;
    if pcm_s16le.len() < samples_per_bucket {
        return Vec::new();
    }

    let mut rms_dbs = Vec::new();
    let mut peak_dbs = Vec::new();

    for chunk in pcm_s16le.chunks_exact(samples_per_bucket) {
        let mut sum_sq = 0.0_f64;
        let mut peak = 0.0_f64;
        for &s in chunk {
            let v = (s as f64) / 32768.0;
            sum_sq += v * v;
            let av = v.abs();
            if av > peak {
                peak = av;
            }
        }
        let rms = (sum_sq / (chunk.len() as f64)).sqrt().max(1e-6);
        let rms_db = 20.0 * rms.log10();
        let peak_db = 20.0 * peak.max(1e-6).log10();
        rms_dbs.push(rms_db);
        peak_dbs.push(peak_db);
    }

    let n = rms_dbs.len();
    if n == 0 {
        return Vec::new();
    }

    let mut sorted = rms_dbs.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p15 = sorted[(n as f64 * 0.15) as usize];
    let p92 = sorted[((n as f64 * 0.92) as usize).min(n - 1)];
    let span = (p92 - p15).max(8.0);

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let energy = ((rms_dbs[i] - p15) / span).clamp(0.0, 1.0);
        let prev = if i > 0 { rms_dbs[i - 1] } else { rms_dbs[i] };
        let prev2 = if i > 1 { rms_dbs[i - 2] } else { prev };
        let delta_up = (rms_dbs[i] - prev.min(prev2)).max(0.0);
        let contrast = (delta_up / 14.0).clamp(0.0, 1.0);
        let drop = (prev - rms_dbs[i]).max(0.0);
        let silence_drop = if drop >= 7.5 && rms_dbs[i] < p15 + span * 0.35 {
            ((drop - 6.0) / 14.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let peak_boost = ((peak_dbs[i] + 18.0) / 16.0).clamp(0.0, 1.0);
        let audio_drama =
            (energy * 0.45 + contrast * 0.30 + silence_drop * 0.15 + peak_boost * 0.10)
                .clamp(0.0, 1.0);
        out.push(AudioDramaPoint {
            t: (i as f64 * bsec * 100.0).round() / 100.0,
            rms_db: (rms_dbs[i] * 100.0).round() / 100.0,
            peak_db: (peak_dbs[i] * 100.0).round() / 100.0,
            energy: (energy * 1000.0).round() / 1000.0,
            contrast: (contrast * 1000.0).round() / 1000.0,
            silence_drop: (silence_drop * 1000.0).round() / 1000.0,
            audio_drama: (audio_drama * 1000.0).round() / 1000.0,
        });
    }
    out
}

/// Single-pass FFmpeg 8kHz mono PCM scan -> second-by-second acoustic drama curve.
pub async fn analyze_audio_drama_curve(
    video_path: &Path,
    bucket_sec: f64,
) -> P9xResult<Vec<AudioDramaPoint>> {
    if !video_path.is_file() {
        return Ok(Vec::new());
    }
    let ffmpeg_bin = resolve_ffmpeg_bin()?;
    let mut spec = IsolatedCommandSpec::new(
        ffmpeg_bin,
        vec![
            "-hide_banner".into(),
            "-v".into(),
            "error".into(),
            "-vn".into(),
            "-i".into(),
            video_path.to_string_lossy().to_string(),
            "-ac".into(),
            "1".into(),
            "-ar".into(),
            "8000".into(),
            "-f".into(),
            "s16le".into(),
            "-".into(),
        ],
        WorkerStage::Transcription,
        "suspense.ffmpeg_audio_drama_scan",
        std::time::Duration::from_secs(180),
    );
    spec.heavy_render = false;
    spec.capture_output = true;
    let output = run_isolated_command(spec)
        .await
        .map_err(|e| P9xError::Internal(format!("ffmpeg audio drama scan failed: {e}")))?;

    if !output.status.success() || output.stdout.len() < 3200 {
        return Ok(Vec::new());
    }

    let samples: Vec<i16> = output
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();

    Ok(compute_audio_drama_from_pcm(&samples, 8000, bucket_sec))
}

pub fn analyze_speech_pacing(
    subs: &[SubtitleEntry],
    start_sec: f64,
    end_sec: f64,
) -> PacingAnalysis {
    let span = (end_sec - start_sec).max(1.0);
    let in_win: Vec<&SubtitleEntry> = subs
        .iter()
        .filter(|s| s.end > start_sec && s.start < end_sec)
        .collect();
    if in_win.is_empty() {
        return PacingAnalysis {
            turns_per_min: 0.0,
            words_per_sec: 0.0,
            rapid_exchanges: 0,
            dramatic_pauses: 0,
            speech_ratio: 0.0,
            pacing_score: 0.2,
        };
    }

    let mut speech_dur = 0.0_f64;
    let mut words = 0_usize;
    let mut rapid = 0_usize;
    let mut pauses = 0_usize;

    for (i, s) in in_win.iter().enumerate() {
        let cs = s.start.max(start_sec);
        let ce = s.end.min(end_sec);
        speech_dur += (ce - cs).max(0.0);
        words += s.text.split_whitespace().count();
        if i + 1 < in_win.len() {
            let gap = (in_win[i + 1].start - s.end).max(0.0);
            if gap < 0.35 && (s.end - s.start) < 2.6 {
                rapid += 1;
            } else if (0.8..=3.2).contains(&gap) {
                pauses += 1;
            }
        }
    }

    let turns_per_min = (in_win.len() as f64) * 60.0 / span;
    let words_per_sec = (words as f64) / span;
    let speech_ratio = (speech_dur / span).clamp(0.0, 1.0);

    let turn_norm = (turns_per_min / 26.0).clamp(0.0, 1.0);
    let rapid_norm = ((rapid as f64) / (span / 8.0).max(1.0)).clamp(0.0, 1.0);
    let pause_norm = ((pauses as f64) / 3.0).clamp(0.0, 1.0);
    let pacing_score = (turn_norm * 0.40
        + rapid_norm * 0.30
        + speech_ratio * 0.20
        + pause_norm * 0.10)
        .clamp(0.0, 1.0);

    PacingAnalysis {
        turns_per_min: (turns_per_min * 10.0).round() / 10.0,
        words_per_sec: (words_per_sec * 100.0).round() / 100.0,
        rapid_exchanges: rapid,
        dramatic_pauses: pauses,
        speech_ratio: (speech_ratio * 1000.0).round() / 1000.0,
        pacing_score: (pacing_score * 1000.0).round() / 1000.0,
    }
}

pub fn score_narrative_text(text: &str, gap_after: f64) -> NarrativeScore {
    let mut total = 0.0_f64;
    let mut best_cat = "climax";
    let mut best_cat_score = 0.0_f64;
    let mut category_hits = HashMap::new();

    let patterns: &[(&str, f64, &Regex)] = &[
        ("revelation", 22.0, &RE_REVELATION),
        ("twist", 24.0, &RE_TWIST),
        ("confrontation", 21.0, &RE_CONFRONTATION),
        ("climax", 20.0, &RE_CLIMAX),
        ("epic_peak", 22.0, &RE_EPIC_PEAK),
        ("cliffhanger", 16.0, &RE_CLIFFHANGER),
    ];

    for &(cat, weight, re) in patterns {
        let hits = re.find_iter(text).count();
        if hits > 0 {
            category_hits.insert(cat.to_string(), hits);
            let cat_score = weight * (1.0 + ((hits - 1) as f64) * 0.45);
            total += cat_score;
            if cat_score > best_cat_score {
                best_cat_score = cat_score;
                best_cat = cat;
            }
        }
    }

    if text.contains('?') || text.contains('¿') {
        total += 10.0;
    }
    if text.contains('!') || text.contains('¡') {
        total += 12.0;
    }
    if gap_after >= 0.7 {
        total += (gap_after * 4.5).min(14.0);
    }

    NarrativeScore {
        score: (total / 100.0).clamp(0.0, 1.0),
        moment_type: best_cat.to_string(),
        power_words: extract_power_words(text),
        category_hits,
    }
}

pub fn score_cliffhanger_line(text: &str, gap_after: f64, audio_drama_at_end: f64) -> f64 {
    let narr = score_narrative_text(text, gap_after);
    let mut sc = narr.score * 65.0 + audio_drama_at_end.clamp(0.0, 1.0) * 25.0;
    let trimmed = text.trim();
    if trimmed.ends_with('?') || trimmed.contains('¿') {
        sc += 14.0;
    }
    if trimmed.ends_with('!') || trimmed.contains('¡') {
        sc += 10.0;
    }
    if trimmed.ends_with("...") {
        sc += 8.0;
    }
    if trimmed.len() < 8 {
        sc *= 0.55;
    }
    sc.clamp(0.0, 100.0)
}

pub fn score_window(
    start_sec: f64,
    end_sec: f64,
    subs: &[SubtitleEntry],
    audio_curve: &[AudioDramaPoint],
    suspense_level: &str,
) -> WindowScore {
    let win_subs: Vec<&SubtitleEntry> = subs
        .iter()
        .filter(|s| s.end > start_sec && s.start < end_sec)
        .collect();
    let combined_text = win_subs
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");

    let narr = score_narrative_text(&combined_text, 0.0);
    let pacing = analyze_speech_pacing(subs, start_sec, end_sec);

    let win_audio: Vec<&AudioDramaPoint> = audio_curve
        .iter()
        .filter(|p| p.t >= start_sec && p.t <= end_sec)
        .collect();
    let (audio_score, climax_sec) = if win_audio.is_empty() {
        (0.45, (start_sec + end_sec) * 0.5)
    } else {
        let avg = win_audio.iter().map(|p| p.audio_drama).sum::<f64>() / win_audio.len() as f64;
        let peak_pt = win_audio
            .iter()
            .max_by(|a, b| a.audio_drama.total_cmp(&b.audio_drama))
            .unwrap();
        ((avg * 0.55 + peak_pt.audio_drama * 0.45).clamp(0.0, 1.0), peak_pt.t)
    };

    let (w_narr, w_audio, w_pace) = match suspense_level {
        "extreme" => (0.45, 0.35, 0.20),
        "normal" => (0.50, 0.25, 0.25),
        _ => (0.48, 0.30, 0.22),
    };

    let raw_score = (narr.score * w_narr + audio_score * w_audio + pacing.pacing_score * w_pace)
        * 100.0;
    let suspense_score = raw_score.round().clamp(15.0, 99.0) as u32;

    let cliffhanger = win_subs
        .last()
        .map(|s| clean_quote(&s.text, 72))
        .unwrap_or_default();
    let hook_question = fallback_hook_question(&narr.moment_type).to_string();
    let story_beat = if let Some(first_pow) = narr.power_words.first() {
        format!(
            "{} ({})",
            fallback_story_beat(&narr.moment_type),
            first_pow.to_lowercase()
        )
    } else {
        fallback_story_beat(&narr.moment_type).to_string()
    };

    WindowScore {
        start_sec: (start_sec * 100.0).round() / 100.0,
        end_sec: (end_sec * 100.0).round() / 100.0,
        suspense_score,
        audio_score: (audio_score * 100.0).round() / 100.0,
        pacing_score: (pacing.pacing_score * 100.0).round() / 100.0,
        narrative_score: (narr.score * 100.0).round() / 100.0,
        moment_type: narr.moment_type,
        cliffhanger,
        hook_question,
        story_beat,
        power_words: narr.power_words,
        climax_sec: (climax_sec * 100.0).round() / 100.0,
    }
}

/// Select the best teaser climax window `(start_sec, end_sec)` inside `[part_start, part_end]`.
pub fn select_climax_window(
    part_start: f64,
    part_end: f64,
    subs: &[SubtitleEntry],
    audio_curve: &[AudioDramaPoint],
    teaser_dur: f64,
) -> (f64, f64) {
    let span = (part_end - part_start).max(1.0);
    let td = teaser_dur.clamp(3.0, (span * 0.45).max(3.0));
    if span <= td + 2.0 {
        return (part_start, (part_start + td).min(part_end));
    }

    let search_start = part_start + span * 0.35;
    let search_end = (part_end - td).max(search_start);
    let mut best_t = search_start;
    let mut best_sc = -1.0_f64;

    let mut t = search_start;
    while t <= search_end {
        let ws = score_window(t, t + td, subs, audio_curve, "high");
        let sc = ws.suspense_score as f64;
        if sc > best_sc {
            best_sc = sc;
            best_t = t;
        }
        t += 2.0;
    }

    (
        (best_t * 100.0).round() / 100.0,
        ((best_t + td).min(part_end) * 100.0).round() / 100.0,
    )
}

/// Mode A (`story_arc`): chronologically segment a full episode/series into suspenseful parts
/// with cliffhanger cuts, teaser windows, and `prev_recap` continuity.
pub fn segment_story_arc(
    total_dur: f64,
    subs: &[SubtitleEntry],
    audio_curve: &[AudioDramaPoint],
    clip_sec: u32,
    speed: f64,
    suspense_level: &str,
) -> Vec<SuspensePart> {
    if total_dur <= 5.0 {
        return Vec::new();
    }
    let eff_speed = speed.clamp(1.0, 1.6);
    let target_raw_span = (clip_sec.clamp(25, 180) as f64) * eff_speed;
    let min_span = (target_raw_span * 0.65).max(20.0);
    let max_span = (target_raw_span * 1.35).max(min_span + 10.0);

    let mut parts = Vec::new();
    let mut cursor = 2.0_f64.min(total_dur * 0.05);
    let mut part_num = 1_usize;
    let mut prev_beat = String::new();

    while cursor < total_dur - 12.0 {
        let ideal_end = (cursor + target_raw_span).min(total_dur);
        let search_lo = (cursor + min_span).min(total_dur);
        let search_hi = (cursor + max_span).min(total_dur);

        let mut chosen_end = ideal_end;
        if search_hi < total_dur - 8.0 && !subs.is_empty() {
            let mut best_end = ideal_end;
            let mut best_cliff = -1.0_f64;
            for (idx, s) in subs.iter().enumerate() {
                if s.end >= search_lo && s.end <= search_hi {
                    let gap_after = subs
                        .get(idx + 1)
                        .map(|nx| (nx.start - s.end).max(0.0))
                        .unwrap_or(1.5);
                    let audio_end = audio_curve
                        .iter()
                        .find(|p| (p.t - s.end).abs() <= 1.0)
                        .map(|p| p.audio_drama)
                        .unwrap_or(0.5);
                    let sc = score_cliffhanger_line(&s.text, gap_after, audio_end);
                    if sc > best_cliff {
                        best_cliff = sc;
                        best_end = s.end;
                    }
                }
            }
            chosen_end = best_end;
        } else if total_dur - cursor <= max_span {
            chosen_end = total_dur;
        }

        let raw_span = (chosen_end - cursor).max(1.0);
        let ws = score_window(cursor, chosen_end, subs, audio_curve, suspense_level);
        let (t_start, t_end) = select_climax_window(cursor, chosen_end, subs, audio_curve, 5.5);

        parts.push(SuspensePart {
            part: part_num,
            start_sec: (cursor * 100.0).round() / 100.0,
            end_sec: (chosen_end * 100.0).round() / 100.0,
            raw_span_sec: (raw_span * 10.0).round() / 10.0,
            duration_sec: ((raw_span / eff_speed) * 10.0).round() / 10.0,
            suspense_score: ws.suspense_score,
            moment_type: ws.moment_type,
            cliffhanger: ws.cliffhanger,
            hook_question: ws.hook_question,
            story_beat: ws.story_beat.clone(),
            prev_recap: prev_beat.clone(),
            teaser_start_sec: t_start,
            teaser_end_sec: t_end,
            power_words: ws.power_words,
            uploaded: false,
            uploaded_at: None,
            extra: HashMap::new(),
        });

        prev_beat = ws.story_beat;
        cursor = chosen_end;
        part_num += 1;
        if part_num > 200 {
            break;
        }
    }

    parts
}

/// Mode B (`epic_moments`): scan full video and return top N non-overlapping moments ranked by `suspense_score`.
pub fn extract_epic_moments(
    total_dur: f64,
    subs: &[SubtitleEntry],
    audio_curve: &[AudioDramaPoint],
    clip_sec: u32,
    max_moments: usize,
    suspense_level: &str,
) -> Vec<SuspensePart> {
    if total_dur <= 15.0 {
        return Vec::new();
    }
    let win_len = (clip_sec.clamp(20, 120) as f64).min(total_dur);
    let step = (win_len * 0.35).clamp(10.0, 25.0);

    let mut candidates = Vec::new();
    let mut t = 2.0_f64;
    while t + win_len <= total_dur + 2.0 {
        let end = (t + win_len).min(total_dur);
        candidates.push(score_window(t, end, subs, audio_curve, suspense_level));
        t += step;
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.suspense_score));

    let mut picked: Vec<WindowScore> = Vec::new();
    for cand in candidates {
        let overlaps = picked
            .iter()
            .any(|p| cand.start_sec < p.end_sec + 6.0 && cand.end_sec > p.start_sec - 6.0);
        if !overlaps {
            picked.push(cand);
            if picked.len() >= max_moments.max(1) {
                break;
            }
        }
    }

    picked
        .into_iter()
        .enumerate()
        .map(|(i, ws)| {
            let span = (ws.end_sec - ws.start_sec).max(1.0);
            let (t_start, t_end) =
                select_climax_window(ws.start_sec, ws.end_sec, subs, audio_curve, 5.0);
            SuspensePart {
                part: i + 1,
                start_sec: ws.start_sec,
                end_sec: ws.end_sec,
                raw_span_sec: (span * 10.0).round() / 10.0,
                duration_sec: (span * 10.0).round() / 10.0,
                suspense_score: ws.suspense_score,
                moment_type: ws.moment_type,
                cliffhanger: ws.cliffhanger,
                hook_question: ws.hook_question,
                story_beat: ws.story_beat,
                prev_recap: String::new(),
                teaser_start_sec: t_start,
                teaser_end_sec: t_end,
                power_words: ws.power_words,
                uploaded: false,
                uploaded_at: None,
                extra: HashMap::new(),
            }
        })
        .collect()
}

pub fn compute_avg_suspense_score(parts: &[SuspensePart]) -> u32 {
    if parts.is_empty() {
        return 0;
    }
    let sum: u64 = parts.iter().map(|p| p.suspense_score as u64).sum();
    ((sum as f64) / (parts.len() as f64)).round() as u32
}

/// Optional LLM enrichment of `hook_question` and `story_beat` using local `LlmClient`.
pub async fn enrich_moments_with_llm(
    llm: &LlmClient,
    series_title: &str,
    parts: &mut [SuspensePart],
) {
    if parts.is_empty() {
        return;
    }
    let sample: Vec<serde_json::Value> = parts
        .iter()
        .take(12)
        .map(|p| {
            serde_json::json!({
                "part": p.part,
                "moment_type": p.moment_type,
                "cliffhanger": p.cliffhanger,
                "power_words": p.power_words,
            })
        })
        .collect();

    let prompt = format!(
        "Eres guionista viral de TikTok para la serie '{}'. Para cada parte, escribe un hook_question natural (max 70 chars) y story_beat (max 90 chars) en español latino sin clichés ni palabras prohibidas.\nDatos: {}\nResponde SOLO JSON array: [{{\"part\":1,\"hook_question\":\"...\",\"story_beat\":\"...\"}}]",
        series_title,
        serde_json::to_string(&sample).unwrap_or_default()
    );

    let Ok(raw) = llm
        .chat(
            vec![
                ChatMessage::system("Respondes únicamente JSON válido sin explicaciones."),
                ChatMessage::user(prompt),
            ],
            None,
            0.45,
            900,
        )
        .await
    else {
        return;
    };

    let cleaned = RE_THINK_TAG.replace_all(&raw, "").trim().to_string();
    let Some(s) = cleaned.find('[') else { return };
    let Some(e) = cleaned.rfind(']') else { return };
    if e <= s {
        return;
    }
    let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(&cleaned[s..=e]) else {
        return;
    };

    for item in items {
        let Some(pnum) = item.get("part").and_then(|v| v.as_u64()) else {
            continue;
        };
        if let Some(target) = parts.iter_mut().find(|p| p.part == pnum as usize) {
            if let Some(hq) = item.get("hook_question").and_then(|v| v.as_str())
                && is_clean_human_copy(hq)
            {
                target.hook_question = clean_quote(hq, 78);
            }
            if let Some(sb) = item.get("story_beat").and_then(|v| v.as_str())
                && is_clean_human_copy(sb)
            {
                target.story_beat = clean_quote(sb, 96);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalizers_and_power_words() {
        assert_eq!(normalize_mode(Some("epic"), "story_arc"), "epic_moments");
        assert_eq!(normalize_mode(Some("cdrama"), "epic_moments"), "story_arc");
        assert_eq!(normalize_suspense_level(Some("extreme"), "high"), "extreme");
        assert_eq!(normalize_suspense_level(Some("unknown"), "high"), "high");
        assert_eq!(normalize_render_engine(Some("fast"), "hybrid_remotion"), "ffmpeg_fast");
        assert_eq!(normalize_moment_type(Some("betrayal"), "climax"), "twist");

        let pw = extract_power_words("La verdad sobre la traición del presidente millonario");
        assert!(pw.iter().any(|w| w.eq_ignore_ascii_case("verdad")));
        assert!(pw.iter().any(|w| w.eq_ignore_ascii_case("presidente")));
    }

    #[test]
    fn test_clean_quote_and_human_copy_guard() {
        let q = clean_quote("  — ¿Qué hiciste con el secreto de la ", 45);
        assert_eq!(q, "¿Qué hiciste con el secreto?");
        assert!(!is_clean_human_copy("Tensión 95% en el punto de quiebre"));
        assert!(!is_clean_human_copy("Sígueme para la parte 2"));
        assert!(is_clean_human_copy("¿Cómo va a responder después de esto?"));
    }

    #[test]
    fn test_audio_drama_curve_and_segmentation() {
        // Synthesize 6 seconds of 8kHz audio: quiet -> loud spike -> sudden silence drop
        let sr = 8000;
        let mut pcm = vec![0_i16; sr * 6];
        for (i, sample) in pcm.iter_mut().enumerate() {
            let sec = i / sr;
            let amp = match sec {
                0 | 1 => 300.0,
                2 | 3 => 18000.0,
                _ => 120.0,
            };
            *sample = (amp * ((i as f64) * 0.2).sin()) as i16;
        }
        let curve = compute_audio_drama_from_pcm(&pcm, sr, 1.0);
        assert_eq!(curve.len(), 6);
        assert!(curve[2].audio_drama > curve[0].audio_drama);
        assert!(curve[4].silence_drop > 0.0);

        let subs = vec![
            SubtitleEntry { start: 5.0, end: 12.0, text: "Escucha bien la verdad sobre el secreto.".into(), en_hint: None },
            SubtitleEntry { start: 13.0, end: 22.0, text: "¡Es una traición imposible! ¿Quién eres realmente?".into(), en_hint: None },
            SubtitleEntry { start: 85.0, end: 95.0, text: "¡Guardias, arrodíllate ahora mismo! ¿Qué hiciste?".into(), en_hint: None },
            SubtitleEntry { start: 165.0, end: 175.0, text: "El presidente reveló el testamento final.".into(), en_hint: None },
        ];
        let parts = segment_story_arc(200.0, &subs, &curve, 66, 1.30, "high");
        assert!(!parts.is_empty());
        assert!(compute_avg_suspense_score(&parts) > 0);

        let epics = extract_epic_moments(200.0, &subs, &curve, 40, 3, "extreme");
        assert!(!epics.is_empty());
        assert!(epics.len() <= 3);
    }
}
