use chrono::Utc;
use p9x_core::{
    Account, AccountStore, DonationDefaults, EventBus, P9xError, P9xResult, atomic_write_bytes,
    short_id,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::oneshot;

pub const DANCE_PARTY_STYLES: &[&str] = &[
    "arena_royale",
    "club_neon",
    "cyber_stage",
    "pixel_arcade",
    "vtuber_live",
    "goku_host",
    "beyblade_x",
];

pub fn resolve_dance_style(raw: &str) -> String {
    let clean = raw.trim().to_ascii_lowercase();
    if DANCE_PARTY_STYLES.contains(&clean.as_str()) {
        clean
    } else {
        "arena_royale".to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyCheckResult {
    pub allowed: bool,
    pub score: u32,
    pub warnings: Vec<String>,
    pub blockers: Vec<String>,
}

/// Validates stream title and mode against TikTok LIVE anti-restriction policy rules.
/// Mirrors `stream_engine.js::validateTikTokPolicyCompliance`.
pub fn validate_tiktok_policy_compliance(title: &str, mode: &str) -> PolicyCheckResult {
    let lower = title.to_ascii_lowercase();
    let mut warnings = Vec::new();
    let mut blockers = Vec::new();
    let banned_terms = ["free money", "scam", "casino", "apuestas", "nsfw", "18+"];
    for term in banned_terms {
        if lower.contains(term) {
            blockers.push(format!("Término restringido detectado: '{term}'"));
        }
    }
    if title.trim().len() < 3 {
        warnings.push("Título demasiado corto (recomendado >= 3 caracteres)".into());
    }
    if mode == "restream" {
        warnings.push("Modo restream activo: asegúrate de habilitar Proxy SEI anti-detección".into());
    }
    let score = if !blockers.is_empty() {
        20
    } else if !warnings.is_empty() {
        75
    } else {
        100
    };
    PolicyCheckResult {
        allowed: blockers.is_empty(),
        score,
        warnings,
        blockers,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamConfig {
    pub account_id: String,
    #[serde(default)]
    pub extra_account_ids: Vec<String>,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub tiktok_title: String,
    #[serde(default)]
    pub topic_id: String,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_quality")]
    pub quality: String,
    #[serde(default = "default_encoder")]
    pub encoder: String,
    #[serde(default = "default_true")]
    pub auto_reconnect: bool,
    #[serde(default = "default_reconnect_delay")]
    pub reconnect_delay: u64,
    #[serde(default)]
    pub anti_restriction: bool,
    #[serde(default)]
    pub donation: DonationDefaults,
    #[serde(default)]
    pub dance_party: Option<serde_json::Value>,
    #[serde(default)]
    pub roblox_live: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_vpn: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_mode() -> String {
    "vertical_blur".to_string()
}
fn default_encoder() -> String {
    "auto".to_string()
}
fn default_reconnect_delay() -> u64 {
    5
}
const DEFAULT_DANCE_MUSIC: &str = "default_club_128bpm.wav";

pub fn dance_music_extension(filename: &str) -> Option<String> {
    let extension = Path::new(filename).extension()?.to_str()?.to_ascii_lowercase();
    matches!(extension.as_str(), "wav" | "mp3" | "m4a" | "ogg" | "aac").then_some(extension)
}

fn default_quality() -> String {
    "1080p30".to_string()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamStats {
    pub fps: f32,
    pub bitrate_kbps: f32,
    pub speed: String,
    pub uptime_sec: u64,
    pub reconnects: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub encoder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamSummary {
    pub id: String,
    pub status: String,
    pub account_id: String,
    pub account_name: String,
    pub platform: String,
    pub mode: String,
    pub quality: String,
    pub title: String,
    pub source_url: String,
    pub started_at: String,
    pub donation_paused: bool,
    pub stats: StreamStats,
    pub last_error: String,
    pub sei_port: Option<u16>,
    pub listen_port: Option<u16>,
    pub requested_route: String,
    pub effective_route: String,
    pub has_drawtext_filter: bool,
    pub config: StreamConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_routes: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiktok_session: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monetization: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedStreamTarget {
    pub rtmp_target: String,
    pub sei_port: Option<u16>,
    pub requested_route: String,
    pub effective_route: String,
    pub used_vpn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiktok_session: Option<serde_json::Value>,
}

pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Control handle for an active live visual producer (e.g. `p9x-dance` RGBA frame worker).
pub trait DanceFeedControl: Send + Sync {
    fn send_json_command(&self, payload: &serde_json::Value) -> bool;
    fn stop(&self);
}

/// Decoupled hook trait so `p9x-stream` stays strictly independent of `p9x-tiktok`/`p9x-dance`.
/// `p9x-server` wires concrete TikTok room creation / SEI proxy / dance worker callbacks here.
pub trait StreamPlatformHooks: Send + Sync {
    fn resolve_rtmp_target<'a>(
        &'a self,
        slot_id: &'a str,
        account: &'a Account,
        cfg: &'a StreamConfig,
    ) -> BoxFuture<'a, P9xResult<ResolvedStreamTarget>>;

    fn on_stream_stopped<'a>(
        &'a self,
        slot_id: &'a str,
        account: &'a Account,
        used_vpn: bool,
    ) -> BoxFuture<'a, ()>;

    fn start_dance_producer(
        &self,
        _slot_id: &str,
        _cfg: &StreamConfig,
        _ffmpeg_stdin: tokio::process::ChildStdin,
    ) -> Option<Arc<dyn DanceFeedControl>> {
        None
    }
}

/// Default direct RTMP hook (used for YouTube/Kick/Twitch/Facebook/custom RTMP accounts).
pub struct DirectRtmpHooks;

impl StreamPlatformHooks for DirectRtmpHooks {
    fn resolve_rtmp_target<'a>(
        &'a self,
        _slot_id: &'a str,
        account: &'a Account,
        _cfg: &'a StreamConfig,
    ) -> BoxFuture<'a, P9xResult<ResolvedStreamTarget>> {
        let server = account.rtmp_server.trim_end_matches('/').to_string();
        let key = account.stream_key.trim().to_string();
        Box::pin(async move {
            if server.is_empty() || key.is_empty() {
                return Err(P9xError::BadRequest(
                    "Cuenta sin servidor RTMP o Stream Key configurados".into(),
                ));
            }
            Ok(ResolvedStreamTarget {
                rtmp_target: format!("{server}/{key}"),
                sei_port: None,
                requested_route: "direct".into(),
                effective_route: "direct".into(),
                used_vpn: false,
                tiktok_session: None,
            })
        })
    }

    fn on_stream_stopped<'a>(
        &'a self,
        _slot_id: &'a str,
        _account: &'a Account,
        _used_vpn: bool,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

const YTDLP_RESOLVE_TIMEOUT_SECS: u64 = 25;
pub const FROZEN_STARTUP_TIMEOUT_SECS: u64 = 35;
pub const FROZEN_STALL_TIMEOUT_SECS: u64 = 20;

/// Returns `true` when `input_spec` refers to a local file (where `-re` pacing is needed)
/// rather than a live network stream or pipe (`http/https/rtmp/rtmps/rtsp/udp/srt/tcp/pipe:`).
pub fn is_local_file_input(input_spec: &str) -> bool {
    let lower = input_spec.trim().to_ascii_lowercase();
    !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("rtmp://")
        || lower.starts_with("rtmps://")
        || lower.starts_with("rtsp://")
        || lower.starts_with("udp://")
        || lower.starts_with("srt://")
        || lower.starts_with("tcp://")
        || lower.starts_with("pipe:"))
}

/// Resolves whether VAAPI should be enabled given the user's `encoder` preference
/// (`"x264"`/`"libx264"`/`"cpu"` forces software; `"auto"`/`"vaapi"` uses `vaapi_available`).
pub fn resolve_use_vaapi(encoder_pref: &str, vaapi_available: bool) -> bool {
    match encoder_pref.trim().to_ascii_lowercase().as_str() {
        "x264" | "libx264" | "cpu" | "software" => false,
        _ => vaapi_available,
    }
}

/// Returns `true` ONLY when FFmpeg stderr indicates a real VAAPI/DRI device or encoder
/// initialization failure (never on network/RTMP/HLS errors).
pub fn is_vaapi_init_error(stderr_log: &str) -> bool {
    let lower = stderr_log.to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let has_vaapi_marker = lower.contains("vaapi")
        || lower.contains("renderd128")
        || lower.contains("hwupload")
        || lower.contains("libva")
        || lower.contains("va_open")
        || lower.contains("h264_vaapi")
        || lower.contains("device creation failed");
    if !has_vaapi_marker {
        return false;
    }
    lower.contains("failed")
        || lower.contains("error")
        || lower.contains("cannot")
        || lower.contains("impossible")
        || lower.contains("permission denied")
        || lower.contains("no such file")
        || lower.contains("not found")
        || lower.contains("invalid")
        || lower.contains("unsupported")
        || lower.contains("unable")
}

/// Escapes special delimiter characters inside a `tee` muxer slave URL.
pub fn escape_tee_target(target: &str) -> String {
    target.replace('\\', "\\\\").replace('|', "\\|")
}

/// Formats an FFmpeg `tee` muxer specification for 2+ RTMP/FLV targets:
/// primary uses `onfail=abort` (so reconnect triggers), secondaries use `onfail=ignore`
/// (so a dropped secondary destination never kills the primary broadcast).
pub fn format_tee_spec(targets: &[String]) -> String {
    targets
        .iter()
        .enumerate()
        .map(|(idx, target)| {
            let onfail = if idx == 0 { "abort" } else { "ignore" };
            format!("[f=flv:onfail={onfail}]{}", escape_tee_target(target))
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Appends single-target FLV or multi-target `tee` muxer output arguments to `args`.
pub fn append_rtmp_output_args(
    args: &mut Vec<String>,
    targets: &[String],
    use_global_header: bool,
) {
    if targets.len() > 1 {
        if use_global_header {
            args.extend(["-flags".into(), "+global_header".into()]);
        }
        args.extend(["-f".into(), "tee".into(), format_tee_spec(targets)]);
    } else if let Some(target) = targets.first() {
        let lower = target.to_ascii_lowercase();
        if lower.starts_with("rtmp://") || lower.starts_with("rtmps://") {
            args.extend(["-rw_timeout".into(), "15000000".into()]);
        }
        args.extend(["-f".into(), "flv".into(), target.clone()]);
    }
}

/// Computes bounded exponential backoff in seconds respecting the configured `reconnectDelay`.
pub fn compute_reconnect_backoff_secs(base_delay_secs: u64, consecutive_failures: u32) -> u64 {
    let base = base_delay_secs.clamp(2, 60);
    let shift = consecutive_failures.saturating_sub(1).min(4);
    base.saturating_mul(1u64 << shift).min(60)
}

/// Parses `frame=<N>` from FFmpeg `-progress pipe:1` output lines.
pub fn parse_ffmpeg_frame_number(line: &str) -> Option<u64> {
    line.trim()
        .strip_prefix("frame=")
        .and_then(|value| value.split_whitespace().next())
        .and_then(|value| value.parse::<u64>().ok())
}

/// Checks whether FFmpeg has stalled (no startup frame or frozen frame counter).
pub fn check_frozen_frame(
    last_frame: u64,
    elapsed_since_progress_secs: u64,
    startup_timeout_secs: u64,
    stall_timeout_secs: u64,
) -> Option<&'static str> {
    if last_frame == 0 {
        if elapsed_since_progress_secs >= startup_timeout_secs {
            return Some("sin primer frame en arranque");
        }
    } else if elapsed_since_progress_secs >= stall_timeout_secs {
        return Some("frames congelados sin avance");
    }
    None
}

/// Builds the FFmpeg CLI arguments for VAAPI (Intel `/dev/dri/renderD128`), `libx264` fallback,
/// or true 16:9 `-c copy` passthrough (single target convenience wrapper).
pub fn build_ffmpeg_args(
    input_spec: &str,
    rtmp_target: &str,
    mode: &str,
    quality: &str,
    use_vaapi: bool,
    donation_text_file: Option<&Path>,
) -> Vec<String> {
    build_ffmpeg_args_for_targets(
        input_spec,
        &[rtmp_target.to_string()],
        mode,
        quality,
        use_vaapi,
        donation_text_file,
    )
}

/// Builds FFmpeg CLI arguments supporting single RTMP or multi-destination `tee` muxer fan-out.
pub fn build_ffmpeg_args_for_targets(
    input_spec: &str,
    rtmp_targets: &[String],
    mode: &str,
    quality: &str,
    use_vaapi: bool,
    donation_text_file: Option<&Path>,
) -> Vec<String> {
    let lower_in = input_spec.trim().to_ascii_lowercase();
    let is_http = lower_in.starts_with("http://") || lower_in.starts_with("https://");
    let is_rtmp = lower_in.starts_with("rtmp://") || lower_in.starts_with("rtmps://");
    let is_local = is_local_file_input(input_spec);
    let is_copy_passthrough = mode == "copy" && donation_text_file.is_none();
    let is_landscape = mode == "copy" || mode == "horizontal";

    let (w, h, fps, bitrate, bufsize) = if is_landscape {
        match quality {
            "480p30" => (854, 480, 30, "1500k", "3000k"),
            "720p30" => (1280, 720, 30, "2800k", "5600k"),
            "1080p60" => (1920, 1080, 60, "5500k", "11000k"),
            _ => (1920, 1080, 30, "4500k", "9000k"),
        }
    } else {
        match quality {
            "480p30" => (480, 854, 30, "1500k", "3000k"),
            "720p30" => (720, 1280, 30, "2500k", "5000k"),
            "1080p60" => (1080, 1920, 60, "5500k", "11000k"),
            _ => (1080, 1920, 30, "4000k", "8000k"),
        }
    };

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "warning".into(),
    ];

    if is_local {
        args.push("-re".into());
    } else if is_http {
        args.extend([
            "-reconnect".into(),
            "1".into(),
            "-reconnect_streamed".into(),
            "1".into(),
            "-reconnect_delay_max".into(),
            "5".into(),
            "-rw_timeout".into(),
            "15000000".into(),
        ]);
    } else if is_rtmp {
        args.extend(["-rw_timeout".into(), "15000000".into()]);
    }

    if use_vaapi && !is_copy_passthrough {
        args.extend([
            "-vaapi_device".into(),
            "/dev/dri/renderD128".into(),
        ]);
    }

    args.extend(["-i".into(), input_spec.to_string()]);

    if is_copy_passthrough {
        args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "0:a:0?".into()]);
        args.extend(["-c".into(), "copy".into()]);
        append_rtmp_output_args(&mut args, rtmp_targets, false);
        return args;
    }

    let mut vf_parts: Vec<String> = Vec::new();
    match mode {
        "vertical_crop" => {
            vf_parts.push(format!(
                "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"
            ));
        }
        "vertical_blur" => {
            vf_parts.push(format!(
                "split[bg][fg];[bg]scale=180:320:force_original_aspect_ratio=increase,crop=180:320,boxblur=6:2,scale={w}:{h}[bgs];[fg]scale={w}:-2:force_original_aspect_ratio=decrease[fgs];[bgs][fgs]overlay=(W-w)/2:(H-h)/2"
            ));
        }
        _ => {
            vf_parts.push(format!(
                "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
            ));
        }
    }

    if let Some(txt) = donation_text_file {
        let escaped = txt.to_string_lossy().replace(':', "\\:");
        vf_parts.push(format!(
            "drawtext=textfile='{escaped}':reload=1:fontcolor=white:fontsize=28:box=1:boxcolor=black@0.65:x=(w-text_w)/2:y=h-text_h-48"
        ));
    }

    args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "0:a:0?".into()]);
    if use_vaapi {
        vf_parts.push("format=nv12,hwupload".into());
        args.extend(["-vf".into(), vf_parts.join(",")]);
        args.extend([
            "-c:v".into(),
            "h264_vaapi".into(),
            "-b:v".into(),
            bitrate.into(),
            "-maxrate".into(),
            bitrate.into(),
            "-bufsize".into(),
            bufsize.into(),
            "-r".into(),
            fps.to_string(),
            "-g".into(),
            (fps * 2).to_string(),
        ]);
    } else {
        args.extend(["-vf".into(), vf_parts.join(",")]);
        args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "veryfast".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-b:v".into(),
            bitrate.into(),
            "-maxrate".into(),
            bitrate.into(),
            "-bufsize".into(),
            bufsize.into(),
            "-r".into(),
            fps.to_string(),
            "-g".into(),
            (fps * 2).to_string(),
        ]);
    }

    args.extend([
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        "-ar".into(),
        "44100".into(),
    ]);
    append_rtmp_output_args(&mut args, rtmp_targets, true);
    args
}

pub fn detect_vaapi_supported() -> bool {
    static VAAPI_OK: OnceLock<bool> = OnceLock::new();
    *VAAPI_OK.get_or_init(|| {
        if !Path::new("/dev/dri/renderD128").exists() {
            return false;
        }
        std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=64x64:d=0.1",
                "-vaapi_device",
                "/dev/dri/renderD128",
                "-vf",
                "format=nv12,hwupload",
                "-c:v",
                "h264_vaapi",
                "-f",
                "null",
                "-",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

pub fn build_dance_ffmpeg_args_for_targets(
    music_path: Option<&Path>,
    rtmp_targets: &[String],
    quality: &str,
    use_vaapi: bool,
) -> Vec<String> {
    let (w, h, fps, bitrate, bufsize) = match quality {
        "480p30" => (480, 854, 24, "1500k", "3000k"),
        "720p30" => (720, 1280, 24, "2500k", "5000k"),
        "1080p60" => (1080, 1920, 30, "5000k", "10000k"),
        _ => (1080, 1920, 24, "3800k", "7600k"),
    };
    let needs_scale = w != 720 || h != 1280;

    let mut args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-stats".to_string(),
        "-stats_period".to_string(),
        "3".to_string(),
    ];
    if use_vaapi {
        args.extend([
            "-vaapi_device".to_string(),
            "/dev/dri/renderD128".to_string(),
        ]);
    }
    args.extend([
        "-f".to_string(),
        "rawvideo".to_string(),
        "-pix_fmt".to_string(),
        "rgba".to_string(),
        "-s".to_string(),
        "720x1280".to_string(),
        "-r".to_string(),
        fps.to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
    ]);

    if let Some(mp) = music_path.filter(|p| p.is_file()) {
        args.extend([
            "-stream_loop".to_string(),
            "-1".to_string(),
            "-re".to_string(),
            "-i".to_string(),
            mp.to_string_lossy().to_string(),
        ]);
    } else {
        args.extend([
            "-f".to_string(),
            "lavfi".to_string(),
            "-i".to_string(),
            "anullsrc=r=44100:cl=stereo".to_string(),
        ]);
    }

    args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into()]);
    if use_vaapi {
        let vf = if needs_scale {
            format!("format=nv12,hwupload,scale_vaapi=w={w}:h={h}")
        } else {
            "format=nv12,hwupload".to_string()
        };
        args.extend([
            "-vf".into(),
            vf,
            "-c:v".into(),
            "h264_vaapi".into(),
            "-b:v".into(),
            bitrate.into(),
            "-maxrate".into(),
            bitrate.into(),
            "-bufsize".into(),
            bufsize.into(),
            "-r".into(),
            fps.to_string(),
            "-g".into(),
            (fps * 2).to_string(),
        ]);
    } else {
        if needs_scale {
            args.extend(["-vf".into(), format!("scale={w}:{h}:flags=fast_bilinear")]);
        }
        args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "veryfast".into(),
            "-tune".into(),
            "zerolatency".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-b:v".into(),
            bitrate.into(),
            "-maxrate".into(),
            bitrate.into(),
            "-bufsize".into(),
            bufsize.into(),
            "-r".into(),
            fps.to_string(),
            "-g".into(),
            (fps * 2).to_string(),
        ]);
    }
    args.extend([
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        "-ar".into(),
        "44100".into(),
        "-shortest".into(),
    ]);
    append_rtmp_output_args(&mut args, rtmp_targets, true);
    args
}

fn build_ytdlp_resolve_args(source_url: &str) -> Vec<String> {
    vec![
        "--ignore-config".into(),
        "--no-warnings".into(),
        "--no-playlist".into(),
        "--socket-timeout".into(),
        "10".into(),
        "-g".into(),
        "-f".into(),
        "best[height<=1080][protocol^=http]/best[height<=1080]/best".into(),
        "--".into(),
        source_url.to_string(),
    ]
}

async fn resolve_restream_input(root: &Path, source_url: &str) -> P9xResult<String> {
    let trimmed = source_url.trim();
    if trimmed.is_empty() {
        return Err(P9xError::BadRequest(
            "Falta URL fuente (YouTube/Twitch/RTMP) para el stream.".into(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("rtmp://")
        || lower.starts_with("rtmps://")
        || lower.starts_with("rtsp://")
    {
        p9x_core::util::assert_safe_url_with_schemes(trimmed, &["rtmp", "rtmps", "rtsp"])?;
        return Ok(trimmed.to_string());
    }
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(P9xError::BadRequest(
            "Solo se permiten URLs remotas http(s)/rtmp(s)/rtsp válidas (rutas locales prohibidas)."
                .into(),
        ));
    }
    p9x_core::assert_safe_media_source_url(trimmed)?;
    if lower.ends_with(".m3u8")
        || lower.ends_with(".mp4")
        || lower.ends_with(".flv")
        || lower.ends_with(".ts")
    {
        return Ok(trimmed.to_string());
    }

    let venv_ytdlp = root.join("venv/bin/yt-dlp");
    let bin = if venv_ytdlp.exists() {
        venv_ytdlp.to_string_lossy().to_string()
    } else {
        "yt-dlp".to_string()
    };

    let ytdlp_args = build_ytdlp_resolve_args(trimmed);
    let mut cmd = Command::new(&bin);
    cmd.args(&ytdlp_args)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    let child = cmd
        .spawn()
        .map_err(|e| P9xError::Internal(format!("No se pudo ejecutar yt-dlp: {e}")))?;

    let out = match tokio::time::timeout(
        std::time::Duration::from_secs(YTDLP_RESOLVE_TIMEOUT_SECS),
        child.wait_with_output(),
    )
    .await
    {
        Ok(res) => res.map_err(|e| P9xError::Internal(format!("Error esperando yt-dlp: {e}")))?,
        Err(_) => {
            return Err(P9xError::Internal(format!(
                "yt-dlp excedió timeout de {YTDLP_RESOLVE_TIMEOUT_SECS}s resolviendo origen."
            )));
        }
    };
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(P9xError::Internal(format!(
            "yt-dlp falló resolviendo origen: {}",
            if err.is_empty() { "sin detalle" } else { &err }
        )));
    }
    let resolved = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    if resolved.is_empty() {
        return Err(P9xError::Internal(
            "yt-dlp no devolvió URL de stream reproducible.".into(),
        ));
    }
    p9x_core::util::assert_safe_url_with_schemes(&resolved, &["http", "https", "rtmp", "rtmps", "rtsp"])?;
    Ok(resolved)
}

fn is_local_tcp_listening(port: u16) -> bool {
    let suffix = format!(":{port:04X}");
    for proc_file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(raw) = fs::read_to_string(proc_file) else {
            continue;
        };
        for line in raw.lines().skip(1) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4
                && parts[3] == "0A"
                && parts[1].to_ascii_uppercase().ends_with(&suffix)
            {
                return true;
            }
        }
    }
    false
}

fn is_sei_daemon_alive(data_dir: &Path, session_id: &str, sei_port: Option<u16>, used_vpn: bool) -> bool {
    let Some(port) = sei_port else {
        return true;
    };
    if !used_vpn {
        return is_local_tcp_listening(port);
    }
    let clean_sid: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(64)
        .collect();
    let pid_file = data_dir
        .join("tiktok_sessions")
        .join(if clean_sid.is_empty() { "default" } else { &clean_sid })
        .join("daemon.pid");
    let Ok(raw) = fs::read_to_string(pid_file) else {
        return false;
    };
    let Ok(pid) = raw.trim().parse::<u32>() else {
        return false;
    };
    pid > 0 && Path::new(&format!("/proc/{pid}")).exists()
}

fn stderr_indicates_proxy_drop(stderr_log: &str) -> bool {
    let lower = stderr_log.to_ascii_lowercase();
    lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("broken pipe")
        || lower.contains("end of file")
        || lower.contains("i/o error")
        || lower.contains("timed out")
}

pub fn ffmpeg_has_output_frame(line: &str) -> bool {
    parse_ffmpeg_frame_number(line).is_some_and(|frames| frames > 0)
}

fn parse_ffmpeg_stats_line(line: &str, stats: &mut StreamStats) -> bool {
    let mut changed = false;
    for tok in line.split_whitespace() {
        if let Some(val) = tok.strip_prefix("fps=")
            && let Ok(v) = val.parse::<f32>()
        {
            stats.fps = v;
            changed = true;
        } else if let Some(val) = tok.strip_prefix("bitrate=") {
            let num = val.trim_end_matches("kbits/s").trim();
            if let Ok(v) = num.parse::<f32>() {
                stats.bitrate_kbps = v;
                changed = true;
            }
        } else if let Some(val) = tok.strip_prefix("speed=") {
            stats.speed = val.to_string();
            changed = true;
        }
    }
    changed
}

#[derive(Debug, Clone)]
struct ExtraTargetEntry {
    sub_slot_id: String,
    account: Account,
    rtmp_target: String,
    sei_port: Option<u16>,
    used_vpn: bool,
    requested_route: String,
    effective_route: String,
}

struct SlotEntry {
    summary: StreamSummary,
    config: StreamConfig,
    account: Account,
    used_vpn: bool,
    extra_targets: Vec<ExtraTargetEntry>,
    logs: VecDeque<String>,
    ffmpeg_child: Option<Child>,
    ytdlp_child: Option<Child>,
    stop_tx: Option<oneshot::Sender<()>>,
    stop_requested: Arc<AtomicBool>,
    remote_ended: Arc<AtomicBool>,
    dance_feed: Option<Arc<dyn DanceFeedControl>>,
    audio_mixer: Option<Arc<crate::audio_mixer::LiveAudioMixer>>,
    donation_file: Option<PathBuf>,
}

/// Multi-slot concurrent stream manager. Mirrors `stream_engine.js::StreamManager`.
pub struct StreamManager {
    store: Arc<AccountStore>,
    bus: EventBus,
    hooks: Arc<dyn StreamPlatformHooks>,
    slots: RwLock<HashMap<String, SlotEntry>>,
}

impl StreamManager {
    pub fn new(
        store: Arc<AccountStore>,
        bus: EventBus,
        hooks: Option<Arc<dyn StreamPlatformHooks>>,
    ) -> Self {
        Self {
            store,
            bus,
            hooks: hooks.unwrap_or_else(|| Arc::new(DirectRtmpHooks)),
            slots: RwLock::new(HashMap::new()),
        }
    }

    pub fn list_streams(&self) -> Vec<StreamSummary> {
        self.slots
            .read()
            .map(|g| g.values().map(|s| s.summary.clone()).collect())
            .unwrap_or_default()
    }

    pub fn get_stream(&self, id: &str) -> Option<StreamSummary> {
        self.slots
            .read()
            .ok()
            .and_then(|g| g.get(id).map(|s| s.summary.clone()))
    }

    pub fn attach_audio_mixer(
        &self,
        id: &str,
        mixer: Arc<crate::audio_mixer::LiveAudioMixer>,
    ) -> bool {
        if let Ok(mut g) = self.slots.write()
            && let Some(slot) = g.get_mut(id)
        {
            slot.audio_mixer = Some(mixer);
            return true;
        }
        false
    }

    /// Injects synthesized TTS WAV audio into matching active streams (`stream_id` or `"all"`).
    /// Returns the exact count of streams that actually received audio or TTS playback commands.
    pub fn play_tts_on_stream(
        &self,
        stream_id: &str,
        file_path: &Path,
        volume_pct: u32,
        duck_music_pct: u32,
    ) -> usize {
        if !file_path.is_file() {
            return 0;
        }
        let pcm_opt = crate::audio_mixer::read_wav_pcm16(file_path).map(|mut raw| {
            let gain = (volume_pct as f32 / 100.0).clamp(0.0, 2.0);
            if (gain - 1.0).abs() > 0.01 {
                for chunk in raw.as_chunks_mut::<2>().0 {
                    let s = i16::from_le_bytes(*chunk) as f32 * gain;
                    let clamped = s.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                    *chunk = clamped.to_le_bytes();
                }
            }
            raw
        });

        struct TtsTarget {
            mixer: Option<Arc<crate::audio_mixer::LiveAudioMixer>>,
            feed: Option<Arc<dyn DanceFeedControl>>,
        }

        let targets: Vec<TtsTarget> = {
            let Ok(g) = self.slots.read() else {
                return 0;
            };
            g.iter()
                .filter(|(id, slot)| {
                    let active = matches!(
                        slot.summary.status.as_str(),
                        "starting" | "running"
                    );
                    active && (stream_id.is_empty() || stream_id == "all" || id.as_str() == stream_id)
                })
                .map(|(_id, slot)| TtsTarget {
                    mixer: slot.audio_mixer.clone(),
                    feed: slot.dance_feed.clone(),
                })
                .collect()
        };

        let mut delivered = 0usize;
        for target in targets {
            let mut sent_this = false;
            if let (Some(mixer), Some(pcm)) = (target.mixer, pcm_opt.as_ref()) {
                mixer.push_tts_pcm(pcm);
                sent_this = true;
            }
            if let Some(feed) = target.feed
                && feed.send_json_command(&serde_json::json!({
                    "type": "tts_audio",
                    "path": file_path.to_string_lossy(),
                    "volumePct": volume_pct,
                    "duckMusicPct": duck_music_pct,
                }))
            {
                sent_this = true;
            }
            if sent_this {
                delivered += 1;
            }
        }
        delivered
    }

    pub fn get_stream_config(&self, id: &str) -> Option<StreamConfig> {
        self.slots
            .read()
            .ok()
            .and_then(|g| g.get(id).map(|s| s.config.clone()))
    }

    pub fn is_slot_using_vpn(&self, id: &str) -> Option<bool> {
        self.slots
            .read()
            .ok()
            .and_then(|g| g.get(id).map(|s| s.used_vpn))
    }

    pub fn is_stream_active(&self, id: &str) -> bool {
        self.slots
            .read()
            .ok()
            .and_then(|g| g.get(id).map(|s| {
                matches!(
                    s.summary.status.as_str(),
                    "checking" | "starting" | "running" | "reconnecting" | "stopping"
                )
            }))
            .unwrap_or(false)
    }

    pub fn is_account_in_use(&self, account_id: &str) -> bool {
        self.slots
            .read()
            .map(|g| {
                g.values().any(|s| {
                    let active = matches!(
                        s.summary.status.as_str(),
                        "checking" | "starting" | "running" | "reconnecting" | "stopping"
                    );
                    active
                        && (s.summary.account_id == account_id
                            || s.extra_targets.iter().any(|ex| ex.account.id == account_id))
                })
            })
            .unwrap_or(false)
    }

    pub fn get_logs(&self, id: &str) -> Vec<String> {
        self.slots
            .read()
            .ok()
            .and_then(|g| g.get(id).map(|s| s.logs.iter().cloned().collect()))
            .unwrap_or_default()
    }

    pub fn push_log(&self, id: &str, line: impl Into<String>) {
        let msg = line.into();
        if let Ok(mut g) = self.slots.write()
            && let Some(slot) = g.get_mut(id)
        {
            slot.logs.push_back(msg.clone());
            while slot.logs.len() > 200 {
                slot.logs.pop_front();
            }
        }
        self.bus.emit(
            "stream_log",
            serde_json::json!({ "id": id, "line": msg, "ts": Utc::now().to_rfc3339() }),
        );
    }

    pub async fn create_and_start_stream(
        self: &Arc<Self>,
        cfg: StreamConfig,
        account: Account,
    ) -> P9xResult<StreamSummary> {
        if self.is_account_in_use(&account.id) {
            return Err(P9xError::Conflict(format!(
                "La cuenta '{}' ya tiene una transmisión activa",
                account.name
            )));
        }
        let is_dance = cfg.mode == "dance_party" || DANCE_PARTY_STYLES.contains(&cfg.mode.as_str());
        if !is_dance && cfg.source_url.trim().is_empty() {
            return Err(P9xError::BadRequest(
                "Falta URL fuente (YouTube/Twitch/RTMP/archivo) para iniciar el restream.".into(),
            ));
        }

        let id = short_id("live");
        let needs_donation_file = !is_dance && (cfg.mode != "copy" || cfg.donation.enabled);
        let donation_file = if needs_donation_file {
            let p = self.store.paths().data_dir.join(format!("donation_{id}.txt"));
            let txt = if cfg.donation.enabled {
                cfg.donation.text.as_bytes()
            } else {
                b""
            };
            let _ = atomic_write_bytes(&p, txt, None);
            Some(p)
        } else {
            None
        };

        let initial_route = match cfg.use_vpn.or(account.use_vpn) {
            Some(true) => "p9x-vpn",
            Some(false) => "direct",
            None => "direct",
        };
        let summary = StreamSummary {
            id: id.clone(),
            status: "starting".to_string(),
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            platform: account.platform.clone(),
            mode: cfg.mode.clone(),
            quality: cfg.quality.clone(),
            title: cfg.tiktok_title.clone(),
            source_url: cfg.source_url.clone(),
            started_at: Utc::now().to_rfc3339(),
            donation_paused: !cfg.donation.enabled,
            stats: StreamStats::default(),
            last_error: String::new(),
            sei_port: None,
            listen_port: None,
            requested_route: initial_route.to_string(),
            effective_route: initial_route.to_string(),
            has_drawtext_filter: donation_file.is_some(),
            config: cfg.clone(),
            extra_routes: Vec::new(),
            tiktok_session: None,
            monetization: None,
        };

        let stop_requested = Arc::new(AtomicBool::new(false));
        let remote_ended = Arc::new(AtomicBool::new(false));
        {
            let mut g = self
                .slots
                .write()
                .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
            g.insert(
                id.clone(),
                SlotEntry {
                    summary: summary.clone(),
                    config: cfg.clone(),
                    account: account.clone(),
                    used_vpn: false,
                    extra_targets: Vec::new(),
                    logs: VecDeque::with_capacity(200),
                    ffmpeg_child: None,
                    ytdlp_child: None,
                    stop_tx: None,
                    stop_requested: Arc::clone(&stop_requested),
                    remote_ended: Arc::clone(&remote_ended),
                    dance_feed: None,
                    audio_mixer: None,
                    donation_file: donation_file.clone(),
                },
            );
        }

        self.bus
            .emit("stream_status", serde_json::to_value(&summary)?);

        match self.hooks.resolve_rtmp_target(&id, &account, &cfg).await {
            Ok(resolved) => {
                // Resolve extra multistream destinations (tee fan-out) respecting each account's route.
                let mut extra_targets: Vec<ExtraTargetEntry> = Vec::new();
                let mut extra_routes_json: Vec<serde_json::Value> = Vec::new();
                let mut seen_extra: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                seen_extra.insert(account.id.clone());

                for (idx, raw_extra_id) in cfg.extra_account_ids.iter().enumerate() {
                    let extra_id = raw_extra_id.trim();
                    if extra_id.is_empty() || !seen_extra.insert(extra_id.to_string()) {
                        continue;
                    }
                    let Some(extra_acc) = self.store.get_account_raw(extra_id) else {
                        self.push_log(
                            &id,
                            format!("Simulcast: cuenta extra '{extra_id}' no encontrada, omitida."),
                        );
                        continue;
                    };
                    if self.is_account_in_use(&extra_acc.id) {
                        self.push_log(
                            &id,
                            format!("Simulcast: cuenta '{}' ya en uso, omitida.", extra_acc.name),
                        );
                        continue;
                    }
                    let sub_slot_id = format!("{id}_x{}", idx + 1);
                    let mut extra_cfg = cfg.clone();
                    // Each extra account uses its own Account.use_vpn / platform default route
                    extra_cfg.use_vpn = None;
                    match self
                        .hooks
                        .resolve_rtmp_target(&sub_slot_id, &extra_acc, &extra_cfg)
                        .await
                    {
                        Ok(ex_res) => {
                            extra_routes_json.push(serde_json::json!({
                                "accountId": extra_acc.id,
                                "accountName": extra_acc.name,
                                "platform": extra_acc.platform,
                                "requestedRoute": ex_res.requested_route,
                                "effectiveRoute": ex_res.effective_route,
                                "listenPort": ex_res.sei_port,
                            }));
                            extra_targets.push(ExtraTargetEntry {
                                sub_slot_id,
                                account: extra_acc,
                                rtmp_target: ex_res.rtmp_target,
                                sei_port: ex_res.sei_port,
                                used_vpn: ex_res.used_vpn,
                                requested_route: ex_res.requested_route,
                                effective_route: ex_res.effective_route,
                            });
                        }
                        Err(err) => {
                            self.push_log(
                                &id,
                                format!(
                                    "Simulcast '{}' falló al preparar destino (sin fallback): {err}",
                                    extra_acc.name
                                ),
                            );
                            extra_routes_json.push(serde_json::json!({
                                "accountId": extra_acc.id,
                                "accountName": extra_acc.name,
                                "platform": extra_acc.platform,
                                "error": err.to_string(),
                            }));
                        }
                    }
                }

                let (stop_tx, stop_rx) = oneshot::channel::<()>();
                {
                    let mut g = self
                        .slots
                        .write()
                        .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
                    if let Some(slot) = g.get_mut(&id) {
                        slot.used_vpn = resolved.used_vpn;
                        slot.extra_targets = extra_targets.clone();
                        slot.summary.sei_port = resolved.sei_port;
                        slot.summary.listen_port = resolved.sei_port;
                        slot.summary.requested_route = resolved.requested_route.clone();
                        slot.summary.effective_route = resolved.effective_route.clone();
                        slot.summary.extra_routes = extra_routes_json;
                        slot.summary.tiktok_session = resolved.tiktok_session.clone();
                        slot.stop_tx = Some(stop_tx);
                        let updated = slot.summary.clone();
                        drop(g);
                        self.bus
                            .emit("stream_status", serde_json::to_value(&updated)?);
                        self.spawn_stream_supervisor(
                            id.clone(),
                            resolved,
                            extra_targets,
                            cfg,
                            account,
                            donation_file,
                            stop_requested,
                            remote_ended,
                            stop_rx,
                        );
                        return Ok(updated);
                    }
                }
            }
            Err(e) => {
                if let Some(ref df) = donation_file {
                    let _ = fs::remove_file(df);
                }
                if let Ok(mut g) = self.slots.write()
                    && let Some(slot) = g.get_mut(&id)
                {
                    slot.summary.status = "error".to_string();
                    slot.summary.last_error = e.to_string();
                    let updated = slot.summary.clone();
                    drop(g);
                    self.bus
                        .emit("stream_status", serde_json::to_value(&updated)?);
                }
                return Err(e);
            }
        }
        Ok(summary)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_stream_supervisor(
        self: &Arc<Self>,
        id: String,
        mut primary_target: ResolvedStreamTarget,
        mut extra_targets: Vec<ExtraTargetEntry>,
        cfg: StreamConfig,
        account: Account,
        donation_file: Option<PathBuf>,
        stop_requested: Arc<AtomicBool>,
        remote_ended: Arc<AtomicBool>,
        mut stop_rx: oneshot::Receiver<()>,
    ) {
        let mgr = Arc::clone(self);
        let root = self.store.paths().root.clone();
        let data_dir = self.store.paths().data_dir.clone();
        let music_dir = self.store.paths().dance_music_dir.clone();

        tokio::spawn(async move {
            let is_dance =
                cfg.mode == "dance_party" || DANCE_PARTY_STYLES.contains(&cfg.mode.as_str());
            let mut use_vaapi = resolve_use_vaapi(&cfg.encoder, detect_vaapi_supported());
            let mut consecutive_failures = 0u32;
            let mut attempt = 0u32;
            let mut prev_stderr_combined = String::new();
            let started_at = std::time::Instant::now();

            loop {
                if stop_requested.load(Ordering::Relaxed) {
                    break;
                }

                let cur_cfg = mgr
                    .slots
                    .read()
                    .ok()
                    .and_then(|g| g.get(&id).map(|s| s.config.clone()))
                    .unwrap_or_else(|| cfg.clone());

                // On reconnect, verify SEI proxy/daemon health and re-resolve target if needed.
                if attempt > 0 {
                    let proxy_dead = primary_target.sei_port.is_some()
                        && (!is_sei_daemon_alive(
                            &data_dir,
                            &id,
                            primary_target.sei_port,
                            primary_target.used_vpn,
                        ) || stderr_indicates_proxy_drop(&prev_stderr_combined));
                    let should_re_resolve = primary_target.sei_port.is_none() || proxy_dead;
                    if should_re_resolve {
                        if primary_target.sei_port.is_some() {
                            mgr.push_log(
                                &id,
                                "Reconectando: daemon SEI/proxy inactivo; renovando sesión y puerto...",
                            );
                            mgr.hooks
                                .on_stream_stopped(&id, &account, primary_target.used_vpn)
                                .await;
                        }
                        match mgr.hooks.resolve_rtmp_target(&id, &account, &cur_cfg).await {
                            Ok(fresh) => {
                                primary_target = fresh;
                                if let Ok(mut g) = mgr.slots.write()
                                    && let Some(slot) = g.get_mut(&id)
                                {
                                    slot.used_vpn = primary_target.used_vpn;
                                    slot.summary.sei_port = primary_target.sei_port;
                                    slot.summary.listen_port = primary_target.sei_port;
                                    slot.summary.requested_route =
                                        primary_target.requested_route.clone();
                                    slot.summary.effective_route =
                                        primary_target.effective_route.clone();
                                    slot.summary.tiktok_session =
                                        primary_target.tiktok_session.clone();
                                }
                            }
                            Err(err) => {
                                mgr.push_log(
                                    &id,
                                    format!("Error re-resolviendo destino RTMP: {err}"),
                                );
                                consecutive_failures += 1;
                                if !cur_cfg.auto_reconnect || consecutive_failures >= 5 {
                                    if let Ok(mut g) = mgr.slots.write()
                                        && let Some(slot) = g.get_mut(&id)
                                    {
                                        slot.summary.status = "error".into();
                                        slot.summary.last_error = err.to_string();
                                    }
                                    break;
                                }
                                let delay = compute_reconnect_backoff_secs(
                                    cur_cfg.reconnect_delay,
                                    consecutive_failures,
                                );
                                tokio::select! {
                                    _ = tokio::time::sleep(std::time::Duration::from_secs(delay)) => {}
                                    _ = &mut stop_rx => break,
                                }
                                continue;
                            }
                        }
                    }

                    // Verify/refresh extra simulcast targets
                    for ex in &mut extra_targets {
                        let ex_dead = ex.sei_port.is_some()
                            && !is_sei_daemon_alive(
                                &data_dir,
                                &ex.sub_slot_id,
                                ex.sei_port,
                                ex.used_vpn,
                            );
                        if ex.sei_port.is_none() || ex_dead {
                            if ex.sei_port.is_some() {
                                mgr.hooks
                                    .on_stream_stopped(&ex.sub_slot_id, &ex.account, ex.used_vpn)
                                    .await;
                            }
                            let mut ex_cfg = cur_cfg.clone();
                            ex_cfg.use_vpn = None;
                            if let Ok(fresh) = mgr
                                .hooks
                                .resolve_rtmp_target(&ex.sub_slot_id, &ex.account, &ex_cfg)
                                .await
                            {
                                ex.rtmp_target = fresh.rtmp_target;
                                ex.sei_port = fresh.sei_port;
                                ex.used_vpn = fresh.used_vpn;
                                ex.requested_route = fresh.requested_route;
                                ex.effective_route = fresh.effective_route;
                            }
                        }
                    }
                    if let Ok(mut g) = mgr.slots.write()
                        && let Some(slot) = g.get_mut(&id)
                    {
                        slot.extra_targets = extra_targets.clone();
                    }
                }
                attempt += 1;
                prev_stderr_combined.clear();

                let mut rtmp_targets = vec![primary_target.rtmp_target.clone()];
                for ex in &extra_targets {
                    rtmp_targets.push(ex.rtmp_target.clone());
                }

                let is_copy_mode = !is_dance && cur_cfg.mode == "copy" && donation_file.is_none();
                let active_encoder_label = if is_copy_mode {
                    "copy"
                } else if use_vaapi {
                    "h264_vaapi"
                } else {
                    "libx264"
                };

                let args = if is_dance {
                    let track_name = cur_cfg
                        .dance_party
                        .as_ref()
                        .and_then(|d| d.get("musicTrack"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .or_else(|| mgr.list_dance_music_tracks().into_iter().next());
                    let music_path = track_name
                        .filter(|n| !n.contains('/') && !n.contains('\\') && !n.contains(".."))
                        .map(|n| music_dir.join(n));
                    build_dance_ffmpeg_args_for_targets(
                        music_path.as_deref(),
                        &rtmp_targets,
                        &cur_cfg.quality,
                        use_vaapi,
                    )
                } else {
                    match resolve_restream_input(&root, &cur_cfg.source_url).await {
                        Ok(input_spec) => {
                            let mut a = build_ffmpeg_args_for_targets(
                                &input_spec,
                                &rtmp_targets,
                                &cur_cfg.mode,
                                &cur_cfg.quality,
                                use_vaapi,
                                donation_file.as_deref(),
                            );
                            a.insert(3, "-stats".into());
                            a.insert(4, "-stats_period".into());
                            a.insert(5, "3".into());
                            a
                        }
                        Err(e) => {
                            mgr.push_log(&id, format!("Error resolviendo origen: {e}"));
                            consecutive_failures += 1;
                            if !cur_cfg.auto_reconnect || consecutive_failures >= 5 {
                                if let Ok(mut g) = mgr.slots.write()
                                    && let Some(slot) = g.get_mut(&id)
                                {
                                    slot.summary.status = "error".into();
                                    slot.summary.last_error = e.to_string();
                                }
                                break;
                            }
                            let delay = compute_reconnect_backoff_secs(
                                cur_cfg.reconnect_delay,
                                consecutive_failures,
                            );
                            tokio::select! {
                                _ = tokio::time::sleep(std::time::Duration::from_secs(delay)) => {}
                                _ = &mut stop_rx => break,
                            }
                            continue;
                        }
                    }
                };

                let mut cmd = Command::new("ffmpeg");
                cmd.args(["-progress", "pipe:1"])
                    .args(&args)
                    .stdin(if is_dance {
                        Stdio::piped()
                    } else {
                        Stdio::null()
                    })
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true);

                let mut child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(e) => {
                        mgr.push_log(&id, format!("Error iniciando FFmpeg: {e}"));
                        if let Ok(mut g) = mgr.slots.write()
                            && let Some(slot) = g.get_mut(&id)
                        {
                            slot.summary.status = "error".into();
                            slot.summary.last_error = format!("Error iniciando FFmpeg: {e}");
                        }
                        break;
                    }
                };

                let dance_feed = if is_dance {
                    child
                        .stdin
                        .take()
                        .and_then(|stdin| mgr.hooks.start_dance_producer(&id, &cur_cfg, stdin))
                } else {
                    None
                };

                let frame_progress = Arc::new(std::sync::Mutex::new((
                    0u64,
                    std::time::Instant::now(),
                )));

                let progress_task = child.stdout.take().map(|stdout| {
                    let mgr = Arc::clone(&mgr);
                    let id = id.clone();
                    let progress_ref = Arc::clone(&frame_progress);
                    tokio::spawn(async move {
                        let mut lines = BufReader::new(stdout).lines();
                        let mut confirmed = false;
                        while let Ok(Some(line)) = lines.next_line().await {
                            if let Some(frame_num) = parse_ffmpeg_frame_number(&line) {
                                if let Ok(mut fp) = progress_ref.lock()
                                    && frame_num > fp.0
                                {
                                    fp.0 = frame_num;
                                    fp.1 = std::time::Instant::now();
                                }
                                if !confirmed && frame_num > 0 {
                                    confirmed = true;
                                    let snapshot = mgr.slots.write().ok().and_then(|mut slots| {
                                        let slot = slots.get_mut(&id)?;
                                        if slot.summary.status != "starting"
                                            || slot.stop_requested.load(Ordering::Relaxed)
                                        {
                                            return None;
                                        }
                                        slot.summary.status = "running".into();
                                        Some(slot.summary.clone())
                                    });
                                    if let Some(snapshot) = snapshot
                                        && let Ok(value) = serde_json::to_value(snapshot)
                                    {
                                        mgr.bus.emit("stream_status", value);
                                    }
                                }
                            }
                        }
                    })
                });

                let last_err_line = Arc::new(std::sync::Mutex::new(String::new()));
                let recent_stderr = Arc::new(std::sync::Mutex::new(VecDeque::<String>::with_capacity(32)));
                let stderr_task = child.stderr.take().map(|stderr| {
                    let mgr_log = Arc::clone(&mgr);
                    let id_log = id.clone();
                    let err_ref = Arc::clone(&last_err_line);
                    let recent_ref = Arc::clone(&recent_stderr);
                    tokio::spawn(async move {
                        let mut lines = BufReader::new(stderr).lines();
                        while let Ok(Some(line)) = lines.next_line().await {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            if let Ok(mut g) = mgr_log.slots.write()
                                && let Some(slot) = g.get_mut(&id_log)
                            {
                                slot.summary.stats.uptime_sec = started_at.elapsed().as_secs();
                                if parse_ffmpeg_stats_line(trimmed, &mut slot.summary.stats) {
                                    let snap = slot.summary.clone();
                                    drop(g);
                                    mgr_log.bus.emit(
                                        "stream_stats",
                                        serde_json::json!({
                                            "id": snap.id,
                                            "stats": snap.stats,
                                            "monetization": snap.monetization,
                                        }),
                                    );
                                    if let Ok(v) = serde_json::to_value(&snap) {
                                        mgr_log.bus.emit("stream_status", v);
                                    }
                                    continue;
                                }
                            }
                            if let Ok(mut le) = err_ref.lock() {
                                *le = trimmed.chars().take(280).collect();
                            }
                            if let Ok(mut rec) = recent_ref.lock() {
                                if rec.len() >= 30 {
                                    rec.pop_front();
                                }
                                rec.push_back(trimmed.to_string());
                            }
                            mgr_log.push_log(&id_log, trimmed.to_string());
                        }
                    })
                });

                // Persist active Child in SlotEntry.ffmpeg_child so stop_stream/remove_stream can kill immediately.
                if let Ok(mut g) = mgr.slots.write()
                    && let Some(slot) = g.get_mut(&id)
                {
                    slot.ffmpeg_child = Some(child);
                    slot.dance_feed = dance_feed.clone();
                    slot.summary.status = "starting".into();
                    slot.summary.stats.encoder = active_encoder_label.to_string();
                    slot.summary.last_error.clear();
                    let snap = slot.summary.clone();
                    drop(g);
                    if let Ok(v) = serde_json::to_value(&snap) {
                        mgr.bus.emit("stream_status", v);
                    }
                } else {
                    let _ = child.kill().await;
                    break;
                }

                let run_started = std::time::Instant::now();
                let mut stopped_manually = false;
                let mut frozen_reason: Option<&'static str> = None;
                let mut poll_interval =
                    tokio::time::interval(std::time::Duration::from_millis(250));
                poll_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

                let exit_status: Option<std::io::Result<std::process::ExitStatus>> = loop {
                    tokio::select! {
                        _ = &mut stop_rx => {
                            stopped_manually = true;
                            if let Some(ref df) = dance_feed {
                                df.stop();
                            }
                            let taken = mgr.slots.write().ok().and_then(|mut g| {
                                g.get_mut(&id).and_then(|s| s.ffmpeg_child.take())
                            });
                            if let Some(mut c) = taken {
                                let _ = c.kill().await;
                                let _ = c.wait().await;
                            }
                            break None;
                        }
                        _ = poll_interval.tick() => {
                            let poll_res = mgr.slots.write().ok().and_then(|mut g| {
                                let slot = g.get_mut(&id)?;
                                match slot.ffmpeg_child.as_mut() {
                                    Some(c) => match c.try_wait() {
                                        Ok(Some(st)) => {
                                            slot.ffmpeg_child = None;
                                            Some(Ok(st))
                                        }
                                        Ok(None) => None,
                                        Err(e) => {
                                            slot.ffmpeg_child = None;
                                            Some(Err(e))
                                        }
                                    },
                                    None => {
                                        // Child was taken & killed externally (stop_stream/remove_stream)
                                        stopped_manually = true;
                                        Some(Err(std::io::Error::new(
                                            std::io::ErrorKind::Interrupted,
                                            "stopped",
                                        )))
                                    }
                                }
                            });
                            if let Some(res) = poll_res {
                                break if stopped_manually { None } else { Some(res) };
                            }

                            // Frozen-frame watchdog check
                            let frozen = frame_progress.lock().ok().and_then(|fp| {
                                check_frozen_frame(
                                    fp.0,
                                    fp.1.elapsed().as_secs(),
                                    FROZEN_STARTUP_TIMEOUT_SECS,
                                    FROZEN_STALL_TIMEOUT_SECS,
                                )
                            });
                            if let Some(reason) = frozen {
                                frozen_reason = Some(reason);
                                mgr.push_log(
                                    &id,
                                    format!("Watchdog FFmpeg ({reason}); reiniciando encoder..."),
                                );
                                if let Some(ref df) = dance_feed {
                                    df.stop();
                                }
                                let taken = mgr.slots.write().ok().and_then(|mut g| {
                                    g.get_mut(&id).and_then(|s| s.ffmpeg_child.take())
                                });
                                if let Some(mut c) = taken {
                                    let _ = c.kill().await;
                                    let _ = c.wait().await;
                                }
                                break None;
                            }
                        }
                    }
                };

                if let Some(task) = progress_task {
                    task.abort();
                    let _ = task.await;
                }
                if let Some(task) = stderr_task {
                    let _ = tokio::time::timeout(std::time::Duration::from_millis(250), task).await;
                }

                if let Some(ref df) = dance_feed {
                    df.stop();
                }
                if let Ok(mut g) = mgr.slots.write()
                    && let Some(slot) = g.get_mut(&id)
                {
                    slot.dance_feed = None;
                    if let Some(mut c) = slot.ffmpeg_child.take() {
                        let _ = c.start_kill();
                    }
                }

                if stopped_manually || stop_requested.load(Ordering::Relaxed) {
                    break;
                }

                let ran_secs = run_started.elapsed().as_secs();
                if ran_secs > 30 && frozen_reason.is_none() {
                    consecutive_failures = 0;
                } else {
                    consecutive_failures += 1;
                }

                prev_stderr_combined = recent_stderr
                    .lock()
                    .map(|q| q.iter().cloned().collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();

                // Fallback from VAAPI to libx264 ONLY on verified VAAPI/DRI init failure
                // (never on transient network/RTMP/HLS errors).
                if use_vaapi
                    && !is_copy_mode
                    && ran_secs < 10
                    && is_vaapi_init_error(&prev_stderr_combined)
                {
                    use_vaapi = false;
                    mgr.push_log(
                        &id,
                        "VAAPI falló al inicializar hardware; cambiando automáticamente a libx264 (CPU).",
                    );
                    continue;
                }

                let err_detail = last_err_line
                    .lock()
                    .map(|s| s.clone())
                    .unwrap_or_default();
                let code_desc = if let Some(reason) = frozen_reason {
                    format!("Watchdog: {reason}")
                } else {
                    match exit_status {
                        Some(Ok(st)) => format!("FFmpeg salió ({st})"),
                        Some(Err(e)) => format!("FFmpeg wait error: {e}"),
                        None => "detenido".into(),
                    }
                };
                let full_err = if err_detail.is_empty() {
                    code_desc
                } else {
                    format!("{code_desc}: {err_detail}")
                };
                mgr.push_log(&id, full_err.clone());

                if !cur_cfg.auto_reconnect || consecutive_failures >= 5 {
                    if let Ok(mut g) = mgr.slots.write()
                        && let Some(slot) = g.get_mut(&id)
                    {
                        slot.summary.status = "error".into();
                        slot.summary.last_error = full_err;
                    }
                    break;
                }

                let delay =
                    compute_reconnect_backoff_secs(cur_cfg.reconnect_delay, consecutive_failures);
                if let Ok(mut g) = mgr.slots.write()
                    && let Some(slot) = g.get_mut(&id)
                {
                    slot.summary.status = "reconnecting".into();
                    slot.summary.stats.reconnects += 1;
                    slot.summary.last_error = full_err;
                    let snap = slot.summary.clone();
                    drop(g);
                    if let Ok(v) = serde_json::to_value(&snap) {
                        mgr.bus.emit("stream_status", v);
                    }
                }
                mgr.push_log(
                    &id,
                    format!("Reintento #{consecutive_failures} en {delay}s (backoff exponencial)..."),
                );
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(delay)) => {}
                    _ = &mut stop_rx => break,
                }
            }

            if !remote_ended.swap(true, Ordering::AcqRel) {
                mgr.hooks
                    .on_stream_stopped(&id, &account, primary_target.used_vpn)
                    .await;
                for ex in &extra_targets {
                    mgr.hooks
                        .on_stream_stopped(&ex.sub_slot_id, &ex.account, ex.used_vpn)
                        .await;
                }
            }
            if let Some(ref df) = donation_file {
                let _ = fs::remove_file(df);
            }
            if let Ok(mut g) = mgr.slots.write()
                && let Some(slot) = g.get_mut(&id)
            {
                if stop_requested.load(Ordering::Relaxed) || slot.summary.status != "error" {
                    slot.summary.status = "stopped".into();
                }
                let snap = slot.summary.clone();
                drop(g);
                if let Ok(v) = serde_json::to_value(&snap) {
                    mgr.bus.emit("stream_status", v);
                }
            }
        });
    }

    pub async fn stop_stream(&self, id: &str) -> P9xResult<StreamSummary> {
        let (account, used_vpn, extra_targets, remote_ended, ffmpeg_child, ytdlp_child, summary, donation_file) = {
            let mut g = self
                .slots
                .write()
                .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
            let slot = g
                .get_mut(id)
                .ok_or_else(|| P9xError::NotFound(format!("Stream '{id}' no encontrado")))?;
            slot.stop_requested.store(true, Ordering::Relaxed);
            if let Some(tx) = slot.stop_tx.take() {
                let _ = tx.send(());
            }
            if let Some(ref df) = slot.dance_feed {
                df.stop();
            }
            let ffmpeg_child = slot.ffmpeg_child.take();
            let ytdlp_child = slot.ytdlp_child.take();
            slot.summary.status = "stopped".to_string();
            (
                slot.account.clone(),
                slot.used_vpn,
                slot.extra_targets.clone(),
                Arc::clone(&slot.remote_ended),
                ffmpeg_child,
                ytdlp_child,
                slot.summary.clone(),
                slot.donation_file.clone(),
            )
        };
        if let Some(mut child) = ffmpeg_child {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        if let Some(mut child) = ytdlp_child {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        if let Some(ref df) = donation_file {
            let _ = fs::remove_file(df);
        }
        if !remote_ended.swap(true, Ordering::AcqRel) {
            self.hooks.on_stream_stopped(id, &account, used_vpn).await;
            for ex in &extra_targets {
                self.hooks
                    .on_stream_stopped(&ex.sub_slot_id, &ex.account, ex.used_vpn)
                    .await;
            }
        }
        self.bus
            .emit("stream_status", serde_json::to_value(&summary)?);
        Ok(summary)
    }

    pub fn remove_stream(&self, id: &str) -> P9xResult<bool> {
        let removed = {
            let mut g = self
                .slots
                .write()
                .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
            if let Some(mut slot) = g.remove(id) {
                slot.stop_requested.store(true, Ordering::Relaxed);
                if let Some(tx) = slot.stop_tx.take() {
                    let _ = tx.send(());
                }
                if let Some(ref df) = slot.dance_feed {
                    df.stop();
                }
                if let Some(mut c) = slot.ffmpeg_child.take() {
                    let _ = c.start_kill();
                }
                if let Some(mut c) = slot.ytdlp_child.take() {
                    let _ = c.start_kill();
                }
                if let Some(ref df) = slot.donation_file {
                    let _ = fs::remove_file(df);
                }
                true
            } else {
                false
            }
        };
        if removed {
            self.bus
                .emit("stream_removed", serde_json::json!({ "id": id }));
        }
        Ok(removed)
    }

    pub fn update_donation(&self, id: &str, paused: Option<bool>, text: Option<String>) -> P9xResult<StreamSummary> {
        let mut g = self
            .slots
            .write()
            .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
        let slot = g
            .get_mut(id)
            .ok_or_else(|| P9xError::NotFound(format!("Stream '{id}' no encontrado")))?;
        if let Some(p) = paused {
            slot.summary.donation_paused = p;
            slot.config.donation.enabled = !p;
        }
        if let Some(t) = text {
            slot.config.donation.text = t;
        }
        slot.summary.config.donation = slot.config.donation.clone();
        if let Some(ref df) = slot.donation_file {
            let content = if slot.config.donation.enabled {
                slot.config.donation.text.as_bytes()
            } else {
                b""
            };
            let _ = atomic_write_bytes(df, content, None);
        }
        let updated = slot.summary.clone();
        drop(g);
        self.bus
            .emit("stream_status", serde_json::to_value(&updated)?);
        Ok(updated)
    }

    pub fn update_dance_config(
        &self,
        id: &str,
        patch: serde_json::Value,
    ) -> P9xResult<serde_json::Value> {
        let mut g = self
            .slots
            .write()
            .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
        let slot = g
            .get_mut(id)
            .ok_or_else(|| P9xError::NotFound(format!("Stream '{id}' no encontrado")))?;
        let mut dp = slot
            .config
            .dance_party
            .take()
            .unwrap_or_else(|| serde_json::json!({}));
        if let (Some(dst), Some(src)) = (dp.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        if let Some(ref feed) = slot.dance_feed {
            if let Some(style) = patch.get("style").and_then(|v| v.as_str()) {
                feed.send_json_command(&serde_json::json!({ "type": "style", "style": style }));
            }
            if patch.get("teamA").is_some() || patch.get("teamB").is_some() {
                feed.send_json_command(&serde_json::json!({
                    "type": "teams",
                    "teamA": patch.get("teamA"),
                    "teamB": patch.get("teamB"),
                }));
            }
            if patch.get("giftHudMode").is_some()
                || patch.get("giftHudPos").is_some()
                || patch.get("giftHudTitle").is_some()
                || patch.get("giftLabels").is_some()
            {
                feed.send_json_command(&serde_json::json!({
                    "type": "hud",
                    "giftHudMode": patch.get("giftHudMode"),
                    "giftHudPos": patch.get("giftHudPos"),
                    "giftHudTitle": patch.get("giftHudTitle"),
                    "giftLabels": patch.get("giftLabels"),
                }));
            }
        }
        slot.config.dance_party = Some(dp.clone());
        slot.summary.config.dance_party = Some(dp.clone());
        Ok(dp)
    }

    pub fn dispatch_dance_event(&self, id: &str, payload: &serde_json::Value) -> P9xResult<bool> {
        let g = self
            .slots
            .read()
            .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
        let slot = g
            .get(id)
            .ok_or_else(|| P9xError::NotFound(format!("Stream '{id}' no encontrado")))?;
        Ok(slot
            .dance_feed
            .as_ref()
            .is_some_and(|f| f.send_json_command(payload)))
    }

    // ── Dance Music Track Helpers ────────────────────────────────────────────
    pub fn list_dance_music_tracks(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.store.paths().dance_music_dir) else {
            return Vec::new();
        };
        let mut files: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| dance_music_extension(name).is_some())
            .collect();
        files.sort_by(|a, b| {
            (a != DEFAULT_DANCE_MUSIC, a).cmp(&(b != DEFAULT_DANCE_MUSIC, b))
        });
        files
    }

    pub fn dance_music_catalog(&self) -> Vec<serde_json::Value> {
        let dir = &self.store.paths().dance_music_dir;
        self.list_dance_music_tracks()
            .into_iter()
            .filter_map(|filename| {
                let size = fs::metadata(dir.join(&filename)).ok()?.len();
                Some(serde_json::json!({
                    "filename": filename,
                    "isDefault": filename == DEFAULT_DANCE_MUSIC,
                    "sizeBytes": size,
                }))
            })
            .collect()
    }

    pub fn delete_dance_music_track(&self, filename: &str) -> P9xResult<bool> {
        if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
            return Err(P9xError::BadRequest("Nombre de archivo inválido".into()));
        }
        if filename == DEFAULT_DANCE_MUSIC || dance_music_extension(filename).is_none() {
            return Err(P9xError::BadRequest("No se puede eliminar esta pista.".into()));
        }
        let target: PathBuf = self.store.paths().dance_music_dir.join(filename);
        if fs::symlink_metadata(&target).is_ok() {
            let verified = p9x_core::util::ensure_existing_path_within(
                &self.store.paths().dance_music_dir,
                &target,
            )?;
            fs::remove_file(verified)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}


#[cfg(test)]
mod startup_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn ffmpeg_spawn_and_zero_frames_are_not_live_confirmation() {
        for line in ["progress=continue", "frame=0", "frame=invalid", "Connection refused"] {
            assert!(!ffmpeg_has_output_frame(line), "{line}");
        }
        assert!(ffmpeg_has_output_frame("frame=1"));
        assert!(ffmpeg_has_output_frame("frame=    14 fps=12"));
    }

    #[test]
    fn copy_mode_passthrough_and_16_9_with_overlay() {
        // Live HLS input in copy mode without donation file -> pure -c copy, no -re, no -vf, HLS reconnect flags
        let copy_args = build_ffmpeg_args(
            "https://cdn.example.com/live/stream.m3u8",
            "rtmp://a.rtmp.youtube.com/live2/k",
            "copy",
            "1080p30",
            true,
            None,
        );
        assert!(!copy_args.iter().any(|a| a == "-re"));
        assert!(!copy_args.iter().any(|a| a == "-vf"));
        assert!(!copy_args.iter().any(|a| a == "-vaapi_device"));
        assert!(copy_args.windows(2).any(|w| w == ["-c", "copy"]));
        assert!(copy_args.windows(2).any(|w| w == ["-reconnect", "1"]));
        assert!(copy_args.windows(2).any(|w| w == ["-reconnect_streamed", "1"]));
        assert!(copy_args.windows(2).any(|w| w == ["-reconnect_delay_max", "5"]));
        assert!(copy_args.windows(2).any(|w| w == ["-rw_timeout", "15000000"]));

        // Copy mode WITH donation overlay -> 16:9 landscape 1280x720 with VAAPI (not 9:16!)
        let overlay_args = build_ffmpeg_args(
            "rtmp://origin.example.com/live/src",
            "rtmp://a.rtmp.youtube.com/live2/k",
            "copy",
            "720p30",
            true,
            Some(Path::new("/tmp/donation.txt")),
        );
        assert!(!overlay_args.iter().any(|a| a == "-re"));
        assert!(overlay_args.windows(2).any(|w| w == ["-c:v", "h264_vaapi"]));
        let vf = overlay_args
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].as_str())
            .unwrap_or("");
        assert!(vf.contains("scale=1280:720"), "expected 16:9 scale, got: {vf}");
        assert!(vf.contains("drawtext="), "expected drawtext overlay, got: {vf}");
        assert!(vf.contains("format=nv12,hwupload"), "expected VAAPI upload, got: {vf}");

        // Local file keeps -re pacing
        let file_args = build_ffmpeg_args(
            "/tmp/local_video.mp4",
            "rtmp://127.0.0.1:19350/live/obs",
            "vertical_blur",
            "720p30",
            false,
            None,
        );
        assert!(file_args.iter().any(|a| a == "-re"));
        assert!(file_args.windows(2).any(|w| w == ["-c:v", "libx264"]));
    }

    #[test]
    fn multistream_tee_muxer_and_dance_party_no_cpu_scale_on_720p() {
        let targets = vec![
            "rtmp://10.200.9.2:19350/live/obs".to_string(),
            "rtmp://a.rtmp.youtube.com/live2/yt_key".to_string(),
        ];
        let args = build_ffmpeg_args_for_targets(
            "https://cdn.example.com/live/feed.m3u8",
            &targets,
            "vertical_blur",
            "720p30",
            true,
            None,
        );
        assert!(args.windows(2).any(|w| w == ["-flags", "+global_header"]));
        assert!(args.windows(2).any(|w| w == ["-f", "tee"]));
        let tee_spec = args.last().map(String::as_str).unwrap_or("");
        assert!(tee_spec.contains("[f=flv:onfail=abort]rtmp://10.200.9.2:19350/live/obs"));
        assert!(tee_spec.contains("|[f=flv:onfail=ignore]rtmp://a.rtmp.youtube.com/live2/yt_key"));

        // Dance Party 720p30 VAAPI: no scale filter at all (source is already 720x1280)
        let dp_720_vaapi = build_dance_ffmpeg_args_for_targets(None, &targets, "720p30", true);
        let vf_720 = dp_720_vaapi
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].as_str())
            .unwrap_or("");
        assert_eq!(vf_720, "format=nv12,hwupload");
        assert!(dp_720_vaapi.windows(2).any(|w| w == ["-f", "tee"]));

        // Dance Party 720p30 x264: no -vf at all!
        let dp_720_cpu = build_dance_ffmpeg_args_for_targets(None, &targets[..1], "720p30", false);
        assert!(!dp_720_cpu.iter().any(|a| a == "-vf"));

        // Dance Party 1080p30 VAAPI: GPU scale_vaapi (zero CPU scaling)
        let dp_1080_vaapi =
            build_dance_ffmpeg_args_for_targets(None, &targets[..1], "1080p30", true);
        let vf_1080 = dp_1080_vaapi
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].as_str())
            .unwrap_or("");
        assert_eq!(vf_1080, "format=nv12,hwupload,scale_vaapi=w=1080:h=1920");
    }

    #[test]
    fn encoder_pref_vaapi_error_detection_backoff_and_frozen_watchdog() {
        assert!(resolve_use_vaapi("auto", true));
        assert!(!resolve_use_vaapi("auto", false));
        assert!(!resolve_use_vaapi("x264", true));
        assert!(!resolve_use_vaapi("libx264", true));

        // Real VAAPI init failures trigger fallback
        assert!(is_vaapi_init_error(
            "[AVHWDeviceContext] Failed to initialise VAAPI connection: -1 (unknown libva error)."
        ));
        assert!(is_vaapi_init_error(
            "Device creation failed: -13. /dev/dri/renderD128: Permission denied"
        ));
        // Network errors NEVER trigger permanent fallback to CPU
        assert!(!is_vaapi_init_error(
            "rtmp://10.200.9.2:19350/live/obs: Connection refused"
        ));
        assert!(!is_vaapi_init_error(
            "av_interleaved_write_frame(): Broken pipe\nServer returned 403 Forbidden"
        ));

        // Exponential backoff respecting reconnectDelay
        assert_eq!(compute_reconnect_backoff_secs(5, 1), 5);
        assert_eq!(compute_reconnect_backoff_secs(5, 2), 10);
        assert_eq!(compute_reconnect_backoff_secs(5, 3), 20);
        assert_eq!(compute_reconnect_backoff_secs(5, 4), 40);
        assert_eq!(compute_reconnect_backoff_secs(5, 5), 60);
        assert_eq!(compute_reconnect_backoff_secs(1, 1), 2); // min clamp

        // Frozen-frame watchdog
        assert_eq!(check_frozen_frame(0, 10, 35, 20), None);
        assert!(check_frozen_frame(0, 35, 35, 20).is_some());
        assert_eq!(check_frozen_frame(120, 19, 35, 20), None);
        assert!(check_frozen_frame(120, 20, 35, 20).is_some());
    }

    #[tokio::test]
    async fn restream_input_blocks_local_files_ssrf_and_hardens_ytdlp_args() {
        let args = build_ytdlp_resolve_args("https://example.com/watch?v=1");
        assert!(args.iter().any(|a| a == "--ignore-config"));
        let sep_pos = args.iter().position(|a| a == "--").expect("missing --");
        assert_eq!(args.get(sep_pos + 1).map(String::as_str), Some("https://example.com/watch?v=1"));

        let root = std::env::temp_dir();
        for bad in [
            "/etc/passwd",
            "file:///etc/passwd",
            "--exec=id",
            "http://[::1]:9090/live.m3u8",
            "http://[::ffff:127.0.0.1]/live.m3u8",
            "http://127.0.0.1:9090/live.m3u8",
            "rtmp://127.0.0.1/live/test",
            "rtsp://[::1]:8554/stream",
        ] {
            let res = resolve_restream_input(&root, bad).await;
            assert!(res.is_err(), "resolve_restream_input should reject {bad}");
        }

        let ok = resolve_restream_input(&root, "https://example.com/stream.m3u8")
            .await
            .unwrap();
        assert_eq!(ok, "https://example.com/stream.m3u8");
    }
}
