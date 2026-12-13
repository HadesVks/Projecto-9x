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
    #[serde(default = "default_true")]
    pub auto_reconnect: bool,
    #[serde(default)]
    pub anti_restriction: bool,
    #[serde(default)]
    pub donation: DonationDefaults,
    #[serde(default)]
    pub dance_party: Option<serde_json::Value>,
    #[serde(default)]
    pub roblox_live: Option<serde_json::Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_mode() -> String {
    "vertical_blur".to_string()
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
    ) -> BoxFuture<'a, P9xResult<(String, Option<u16>)>>;

    fn on_stream_stopped<'a>(&'a self, slot_id: &'a str, account: &'a Account) -> BoxFuture<'a, ()>;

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
    ) -> BoxFuture<'a, P9xResult<(String, Option<u16>)>> {
        let server = account.rtmp_server.trim_end_matches('/').to_string();
        let key = account.stream_key.trim().to_string();
        Box::pin(async move {
            if server.is_empty() || key.is_empty() {
                return Err(P9xError::BadRequest(
                    "Cuenta sin servidor RTMP o Stream Key configurados".into(),
                ));
            }
            Ok((format!("{server}/{key}"), None))
        })
    }

    fn on_stream_stopped<'a>(&'a self, _slot_id: &'a str, _account: &'a Account) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// Builds the FFmpeg CLI arguments for VAAPI (Intel `/dev/dri/renderD128`) or `libx264` fallback.
pub fn build_ffmpeg_args(
    input_spec: &str,
    rtmp_target: &str,
    mode: &str,
    quality: &str,
    use_vaapi: bool,
    donation_text_file: Option<&Path>,
) -> Vec<String> {
    let (w, h, fps, bitrate) = match quality {
        "480p30" => (480, 854, 30, "1500k"),
        "720p30" => (720, 1280, 30, "2500k"),
        "1080p60" => (1080, 1920, 60, "5500k"),
        _ => (1080, 1920, 30, "4000k"),
    };

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "warning".into(),
        "-re".into(),
    ];

    if use_vaapi {
        args.extend([
            "-vaapi_device".into(),
            "/dev/dri/renderD128".into(),
        ]);
    }

    args.extend(["-i".into(), input_spec.to_string()]);

    let mut vf_parts: Vec<String> = Vec::new();
    match mode {
        "vertical_crop" => {
            vf_parts.push(format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"));
        }
        "vertical_blur" => {
            vf_parts.push(format!(
                "split[bg][fg];[bg]scale=180:320:force_original_aspect_ratio=increase,crop=180:320,boxblur=6:2,scale={w}:{h}[bgs];[fg]scale={w}:-2:force_original_aspect_ratio=decrease[fgs];[bgs][fgs]overlay=(W-w)/2:(H-h)/2"
            ));
        }
        _ => {
            vf_parts.push(format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"));
        }
    }

    if let Some(txt) = donation_text_file {
        let escaped = txt.to_string_lossy().replace(':', "\\:");
        vf_parts.push(format!(
            "drawtext=textfile='{escaped}':reload=1:fontcolor=white:fontsize=28:box=1:boxcolor=black@0.65:x=(w-text_w)/2:y=h-text_h-48"
        ));
    }

    if use_vaapi {
        vf_parts.push("format=nv12,hwupload".into());
        args.extend(["-vf".into(), vf_parts.join(",")]);
        args.extend([
            "-c:v".into(),
            "h264_vaapi".into(),
            "-b:v".into(),
            bitrate.into(),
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
        "-f".into(),
        "flv".into(),
        rtmp_target.to_string(),
    ]);
    args
}

fn detect_vaapi_supported() -> bool {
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

fn build_dance_ffmpeg_args(
    music_path: Option<&Path>,
    rtmp_target: &str,
    quality: &str,
    use_vaapi: bool,
) -> Vec<String> {
    let (w, h, fps, bitrate) = match quality {
        "480p30" => (480, 854, 24, "1500k"),
        "720p30" => (720, 1280, 24, "2500k"),
        "1080p60" => (1080, 1920, 30, "5000k"),
        _ => (1080, 1920, 24, "3800k"),
    };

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
        args.extend([
            "-vf".into(),
            format!("scale={w}:{h}:flags=fast_bilinear,format=nv12,hwupload"),
            "-c:v".into(),
            "h264_vaapi".into(),
            "-b:v".into(),
            bitrate.into(),
            "-r".into(),
            fps.to_string(),
            "-g".into(),
            (fps * 2).to_string(),
        ]);
    } else {
        args.extend([
            "-vf".into(),
            format!("scale={w}:{h}:flags=fast_bilinear"),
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
        "-f".into(),
        "flv".into(),
        rtmp_target.to_string(),
    ]);
    args
}

async fn resolve_restream_input(root: &Path, source_url: &str) -> P9xResult<String> {
    let trimmed = source_url.trim();
    if trimmed.is_empty() {
        return Err(P9xError::BadRequest(
            "Falta URL fuente (YouTube/Twitch/RTMP/archivo) para el stream.".into(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("rtmp://")
        || lower.starts_with("rtmps://")
        || lower.starts_with("rtsp://")
        || Path::new(trimmed).exists()
        || (lower.starts_with("http")
            && (lower.ends_with(".m3u8")
                || lower.ends_with(".mp4")
                || lower.ends_with(".flv")
                || lower.ends_with(".ts")))
    {
        return Ok(trimmed.to_string());
    }

    let venv_ytdlp = root.join("venv/bin/yt-dlp");
    let bin = if venv_ytdlp.exists() {
        venv_ytdlp.to_string_lossy().to_string()
    } else {
        "yt-dlp".to_string()
    };

    let out = Command::new(&bin)
        .args([
            "--no-warnings",
            "--no-playlist",
            "-g",
            "-f",
            "best[height<=1080][protocol^=http]/best[height<=1080]/best",
            trimmed,
        ])
        .output()
        .await
        .map_err(|e| P9xError::Internal(format!("No se pudo ejecutar yt-dlp: {e}")))?;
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
    Ok(resolved)
}

fn ffmpeg_has_output_frame(line: &str) -> bool {
    line.strip_prefix("frame=")
        .and_then(|value| value.split_whitespace().next())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|frames| frames > 0)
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

struct SlotEntry {
    summary: StreamSummary,
    config: StreamConfig,
    account: Account,
    logs: VecDeque<String>,
    ffmpeg_child: Option<Child>,
    ytdlp_child: Option<Child>,
    stop_tx: Option<oneshot::Sender<()>>,
    stop_requested: Arc<AtomicBool>,
    dance_feed: Option<Arc<dyn DanceFeedControl>>,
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

    pub fn is_account_in_use(&self, account_id: &str) -> bool {
        self.slots
            .read()
            .map(|g| {
                g.values().any(|s| {
                    s.summary.account_id == account_id
                        && matches!(
                            s.summary.status.as_str(),
                            "checking" | "starting" | "running" | "reconnecting" | "stopping"
                        )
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
        let donation_file = if !is_dance {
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
        };

        let stop_requested = Arc::new(AtomicBool::new(false));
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
                    logs: VecDeque::with_capacity(200),
                    ffmpeg_child: None,
                    ytdlp_child: None,
                    stop_tx: None,
                    stop_requested: Arc::clone(&stop_requested),
                    dance_feed: None,
                    donation_file: donation_file.clone(),
                },
            );
        }

        self.bus
            .emit("stream_status", serde_json::to_value(&summary)?);

        match self.hooks.resolve_rtmp_target(&id, &account, &cfg).await {
            Ok((rtmp_target, sei_port)) => {
                let (stop_tx, stop_rx) = oneshot::channel::<()>();
                {
                    let mut g = self
                        .slots
                        .write()
                        .map_err(|_| P9xError::Internal("slots lock poisoned".into()))?;
                    if let Some(slot) = g.get_mut(&id) {
                        slot.summary.sei_port = sei_port;
                        slot.stop_tx = Some(stop_tx);
                        let updated = slot.summary.clone();
                        drop(g);
                        self.bus
                            .emit("stream_status", serde_json::to_value(&updated)?);
                        self.spawn_stream_supervisor(
                            id.clone(),
                            rtmp_target,
                            cfg,
                            account,
                            donation_file,
                            stop_requested,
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
        rtmp_target: String,
        cfg: StreamConfig,
        account: Account,
        donation_file: Option<PathBuf>,
        stop_requested: Arc<AtomicBool>,
        mut stop_rx: oneshot::Receiver<()>,
    ) {
        let mgr = Arc::clone(self);
        let root = self.store.paths().root.clone();
        let music_dir = self.store.paths().dance_music_dir.clone();

        tokio::spawn(async move {
            let is_dance =
                cfg.mode == "dance_party" || DANCE_PARTY_STYLES.contains(&cfg.mode.as_str());
            let mut use_vaapi = detect_vaapi_supported();
            let mut consecutive_failures = 0u32;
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
                    build_dance_ffmpeg_args(
                        music_path.as_deref(),
                        &rtmp_target,
                        &cur_cfg.quality,
                        use_vaapi,
                    )
                } else {
                    match resolve_restream_input(&root, &cur_cfg.source_url).await {
                        Ok(input_spec) => {
                            let mut a = build_ffmpeg_args(
                                &input_spec,
                                &rtmp_target,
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
                            tokio::select! {
                                _ = tokio::time::sleep(std::time::Duration::from_secs(4)) => {}
                                _ = &mut stop_rx => break,
                            }
                            continue;
                        }
                    }
                };

                let mut cmd = Command::new("ffmpeg");
                cmd.args(["-progress", "pipe:1"]).args(&args)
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

                if let Ok(mut g) = mgr.slots.write()
                    && let Some(slot) = g.get_mut(&id)
                {
                    slot.dance_feed = dance_feed.clone();
                    slot.summary.status = "starting".into();
                    slot.summary.last_error.clear();
                    let snap = slot.summary.clone();
                    drop(g);
                    if let Ok(v) = serde_json::to_value(&snap) {
                        mgr.bus.emit("stream_status", v);
                    }
                }

                let progress_task = child.stdout.take().map(|stdout| {
                    let mgr = Arc::clone(&mgr);
                    let id = id.clone();
                    tokio::spawn(async move {
                        let mut lines = BufReader::new(stdout).lines();
                        let mut confirmed = false;
                        while let Ok(Some(line)) = lines.next_line().await {
                            if !confirmed && ffmpeg_has_output_frame(&line) {
                                confirmed = true;
                                let snapshot = mgr.slots.write().ok().and_then(|mut slots| {
                                    let slot = slots.get_mut(&id)?;
                                    if slot.summary.status != "starting"
                                        || slot.stop_requested.load(Ordering::Relaxed) {
                                        return None;
                                    }
                                    slot.summary.status = "running".into();
                                    Some(slot.summary.clone())
                                });
                                if let Some(snapshot) = snapshot
                                    && let Ok(value) = serde_json::to_value(snapshot) {
                                    mgr.bus.emit("stream_status", value);
                                }
                            }
                        }
                    })
                });
                let last_err_line = Arc::new(std::sync::Mutex::new(String::new()));
                if let Some(stderr) = child.stderr.take() {
                    let mgr_log = Arc::clone(&mgr);
                    let id_log = id.clone();
                    let err_ref = Arc::clone(&last_err_line);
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
                                    if let Ok(v) = serde_json::to_value(&snap) {
                                        mgr_log.bus.emit("stream_status", v);
                                    }
                                    continue;
                                }
                            }
                            if let Ok(mut le) = err_ref.lock() {
                                *le = trimmed.chars().take(280).collect();
                            }
                            mgr_log.push_log(&id_log, trimmed.to_string());
                        }
                    });
                }

                let run_started = std::time::Instant::now();
                let mut stopped_manually = false;
                let exit_status = tokio::select! {
                    _ = &mut stop_rx => {
                        stopped_manually = true;
                        if let Some(ref df) = dance_feed {
                            df.stop();
                        }
                        let _ = child.kill().await;
                        None
                    }
                    res = child.wait() => Some(res),
                };

                if let Some(task) = progress_task {
                    task.abort();
                    let _ = task.await;
                }

                if let Some(ref df) = dance_feed {
                    df.stop();
                }
                if let Ok(mut g) = mgr.slots.write()
                    && let Some(slot) = g.get_mut(&id)
                {
                    slot.dance_feed = None;
                }

                if stopped_manually || stop_requested.load(Ordering::Relaxed) {
                    break;
                }

                let ran_secs = run_started.elapsed().as_secs();
                if ran_secs > 30 {
                    consecutive_failures = 0;
                } else {
                    consecutive_failures += 1;
                }

                // Automatic fallback from VAAPI to libx264 if GPU encode failed immediately
                if use_vaapi && ran_secs < 10 {
                    use_vaapi = false;
                    mgr.push_log(
                        &id,
                        "VAAPI falló al iniciar; cambiando automáticamente a libx264 (CPU).",
                    );
                    continue;
                }

                let err_detail = last_err_line
                    .lock()
                    .map(|s| s.clone())
                    .unwrap_or_default();
                let code_desc = match exit_status {
                    Some(Ok(st)) => format!("FFmpeg salió ({st})"),
                    Some(Err(e)) => format!("FFmpeg wait error: {e}"),
                    None => "detenido".into(),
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
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(3)) => {}
                    _ = &mut stop_rx => break,
                }
            }

            mgr.hooks.on_stream_stopped(&id, &account).await;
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
        let (account, summary, donation_file) = {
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
            if let Some(mut child) = slot.ffmpeg_child.take() {
                let _ = child.start_kill();
            }
            if let Some(mut child) = slot.ytdlp_child.take() {
                let _ = child.start_kill();
            }
            slot.summary.status = "stopped".to_string();
            (
                slot.account.clone(),
                slot.summary.clone(),
                slot.donation_file.clone(),
            )
        };
        if let Some(ref df) = donation_file {
            let _ = fs::remove_file(df);
        }
        self.hooks.on_stream_stopped(id, &account).await;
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
        if target.exists() {
            fs::remove_file(target)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}


#[cfg(test)]
mod startup_tests {
    use super::ffmpeg_has_output_frame;

    #[test]
    fn ffmpeg_spawn_and_zero_frames_are_not_live_confirmation() {
        for line in ["progress=continue", "frame=0", "frame=invalid", "Connection refused"] {
            assert!(!ffmpeg_has_output_frame(line), "{line}");
        }
        assert!(ffmpeg_has_output_frame("frame=1"));
        assert!(ffmpeg_has_output_frame("frame=    14 fps=12"));
    }
}
