use crate::state::{end_tiktok_live_target, resolve_account_rtmp_target};
use p9x_core::{Account, AccountStore, EventBus, P9xError, P9xResult, VpnManager};
use p9x_stream::engine::{
    append_rtmp_output_args, detect_vaapi_supported, is_vaapi_init_error, resolve_use_vaapi,
};
use p9x_tiktok::TikTokManager;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::sync::{broadcast, oneshot};
use tokio::task::JoinSet;
use tokio::time::Instant;

const DEFAULT_INGEST_READ_TIMEOUT: Duration = Duration::from_secs(12);
const MPEG_TS_PACKET_SIZE: usize = 188;
const MPEG_TS_SYNC: u8 = 0x47;
const MAX_GLOBAL_PROBES: usize = 32;
const MAX_CONCURRENT_PROBES_PER_IP: usize = 4;
const MAX_PROBES_PER_IP_WINDOW: usize = 20;
const PROBE_RATE_WINDOW: Duration = Duration::from_secs(10);
const CROSS_IP_SUPERSEDE_GRACE: Duration = Duration::from_secs(2);
const LAG_WARN_THROTTLE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
enum IngestPacketStep {
    Write(Vec<u8>),
    Resync(u64),
    LaggedContinue(u64),
    Stop,
}

fn classify_ingest_recv(
    pkt: Result<IngestPacket, broadcast::error::RecvError>,
) -> IngestPacketStep {
    match pkt {
        Ok(IngestPacket::Data(bytes)) => IngestPacketStep::Write(bytes),
        Ok(IngestPacket::Reset { generation }) => IngestPacketStep::Resync(generation),
        Err(broadcast::error::RecvError::Lagged(skipped)) => {
            IngestPacketStep::LaggedContinue(skipped)
        }
        Err(broadcast::error::RecvError::Closed) => IngestPacketStep::Stop,
    }
}

pub(crate) fn is_default_allowed_ingest_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64) // Tailscale CGNAT 100.64.0.0/10
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| is_default_allowed_ingest_ip(std::net::IpAddr::V4(v4)))
        }
    }
}

pub(crate) fn ip_matches_cidr(ip: std::net::IpAddr, spec: &str) -> bool {
    let trimmed = spec.trim();
    if trimmed.eq_ignore_ascii_case("any") || trimmed == "*" {
        return true;
    }
    if let Ok(exact) = trimmed.parse::<std::net::IpAddr>() {
        return ip == exact;
    }
    let Some((net_str, prefix_str)) = trimmed.split_once('/') else {
        return false;
    };
    let (Ok(net), Ok(prefix)) = (net_str.parse::<std::net::IpAddr>(), prefix_str.parse::<u32>()) else {
        return false;
    };
    match (ip, net) {
        (std::net::IpAddr::V4(ip4), std::net::IpAddr::V4(net4)) if prefix <= 32 => {
            let mask = if prefix == 0 { 0u32 } else { u32::MAX << (32 - prefix) };
            (u32::from(ip4) & mask) == (u32::from(net4) & mask)
        }
        (std::net::IpAddr::V6(ip6), std::net::IpAddr::V6(net6)) if prefix <= 128 => {
            let mask = if prefix == 0 { 0u128 } else { u128::MAX << (128 - prefix) };
            (u128::from(ip6) & mask) == (u128::from(net6) & mask)
        }
        _ => false,
    }
}

pub(crate) fn is_allowed_ingest_ip(ip: std::net::IpAddr, custom_allowlist: Option<&str>) -> bool {
    if let Some(raw) = custom_allowlist
        && !raw.trim().is_empty()
    {
        return raw.split(',').any(|spec| ip_matches_cidr(ip, spec));
    }
    is_default_allowed_ingest_ip(ip)
}

#[derive(Default)]
struct PerIpProbeTracker {
    concurrent: std::collections::HashMap<std::net::IpAddr, usize>,
    window: std::collections::HashMap<std::net::IpAddr, std::collections::VecDeque<Instant>>,
}

impl PerIpProbeTracker {
    fn try_admit(&mut self, ip: std::net::IpAddr, now: Instant) -> bool {
        let cur = self.concurrent.get(&ip).copied().unwrap_or(0);
        if cur >= MAX_CONCURRENT_PROBES_PER_IP {
            return false;
        }
        let hist = self.window.entry(ip).or_default();
        while hist
            .front()
            .is_some_and(|ts| now.saturating_duration_since(*ts) > PROBE_RATE_WINDOW)
        {
            hist.pop_front();
        }
        if hist.len() >= MAX_PROBES_PER_IP_WINDOW {
            return false;
        }
        hist.push_back(now);
        *self.concurrent.entry(ip).or_insert(0) += 1;
        if self.window.len() > 256 {
            self.window.retain(|_, q| !q.is_empty());
        }
        true
    }

    fn release(&mut self, ip: std::net::IpAddr) {
        if let Some(cnt) = self.concurrent.get_mut(&ip) {
            *cnt = cnt.saturating_sub(1);
            if *cnt == 0 {
                self.concurrent.remove(&ip);
            }
        }
    }
}

#[derive(Debug, Clone)]
enum IngestPacket {
    Data(Vec<u8>),
    Reset { generation: u64 },
}

// The Windows sender supplies Annex B H.264 inside MPEG-TS. Look for a
// random-access picture with parameter sets on one uninterrupted video PID.
const VIDEO_FRESHNESS: Duration = Duration::from_secs(8);

#[derive(Default)]
struct VideoProbe {
    pending: Vec<u8>,
    video_pid: Option<u16>,
    continuity: Option<u8>,
    zeros: u8,
    nal_header: bool,
    sps: bool,
    pps: bool,
    last_picture: Option<Instant>,
}

impl VideoProbe {
    fn feed(&mut self, bytes: &[u8]) {
        let mut pending = std::mem::take(&mut self.pending);
        pending.extend_from_slice(bytes);
        let (packets, remainder) = pending.as_chunks::<MPEG_TS_PACKET_SIZE>();
        for packet in packets {
            self.packet(packet);
        }
        pending.drain(..pending.len() - remainder.len());
        self.pending = pending;
    }

    fn packet(&mut self, packet: &[u8]) {
        if packet[0] != MPEG_TS_SYNC {
            self.invalidate();
            return;
        }
        let pid = u16::from_be_bytes([packet[1] & 0x1f, packet[2]]);
        let start = packet[1] & 0x40 != 0;
        let counter = packet[3] & 0x0f;
        if packet[1] & 0x80 != 0 || packet[3] & 0xc0 != 0 {
            if self.video_pid == Some(pid) {
                self.invalidate();
            }
            return;
        }
        if packet[3] & 0x10 == 0 || pid == 0x1fff {
            return;
        }
        let offset = if packet[3] & 0x20 != 0 {
            5 + usize::from(packet[4])
        } else {
            4
        };
        let Some(payload) = packet.get(offset..) else {
            if self.video_pid == Some(pid) {
                self.invalidate();
            }
            return;
        };
        let video = if start {
            if !matches!(payload, [0, 0, 1, 0xe0..=0xef, _, _, flags, _, _, ..] if flags & 0xc0 == 0x80)
            {
                return;
            }
            let Some(video) = payload.get(9 + usize::from(payload[8])..) else {
                return;
            };
            if self.video_pid != Some(pid) {
                self.invalidate();
                self.video_pid = Some(pid);
            }
            video
        } else if self.video_pid == Some(pid) && self.continuity.is_some() {
            payload
        } else {
            return;
        };
        if let Some(previous) = self.continuity {
            if counter == previous {
                return; // Duplicate TS packet.
            }
            if counter != (previous + 1) & 0x0f {
                self.invalidate();
                if !start {
                    return;
                }
            }
        }
        self.continuity = Some(counter);
        for &byte in video {
            if self.nal_header {
                self.nal_header = false;
                if byte & 0x80 == 0 && byte & 0x60 != 0 {
                    match byte & 0x1f {
                        7 => {
                            self.sps = true;
                            self.pps = false;
                        }
                        8 if self.sps => self.pps = true,
                        5 if self.pps => self.last_picture = Some(Instant::now()),
                        _ => {}
                    }
                }
            } else if byte == 1 && self.zeros >= 2 {
                self.nal_header = true;
            }
            self.zeros = if byte == 0 {
                self.zeros.saturating_add(1)
            } else {
                0
            };
        }
    }

    fn invalidate(&mut self) {
        self.continuity = None;
        self.last_picture = None;
        self.zeros = 0;
        self.nal_header = false;
        self.sps = false;
        self.pps = false;
    }
}

#[derive(Debug, Clone, Default)]
struct IngestSnapshot {
    connected: bool,
    pending_tcp: usize,
    last_picture: Option<Instant>,
    streaming: bool,
    live_epoch: u64,
    kbps: u32,
    remote_ip: String,
    port: u16,
    conn_generation: u64,
    last_data_at: Option<Instant>,
    live: bool,
    account_name: String,
    last_error: String,
    requested_route: String,
    effective_route: String,
    proxy_port: Option<u16>,
    encoder: String,
    extra_routes: Vec<serde_json::Value>,
}

impl IngestSnapshot {
    fn tcp_connected(&self) -> bool {
        self.connected || self.pending_tcp > 0
    }

    fn video_ready(&self) -> bool {
        self.connected
            && self
                .last_picture
                .is_some_and(|at| at.elapsed() < VIDEO_FRESHNESS)
    }
}

#[derive(Debug, Clone)]
struct RemoteSessionCleanup {
    session_id: String,
    cookies_abs: Option<PathBuf>,
    token_file_abs: Option<PathBuf>,
    should_end_remote: bool,
    used_vpn: bool,
}

struct ActiveLiveHandle {
    stop_tx: Option<oneshot::Sender<()>>,
    remote_ended: Arc<AtomicBool>,
    primary: RemoteSessionCleanup,
    extras: Vec<RemoteSessionCleanup>,
}

pub struct RobloxGoLiveRequest {
    pub account: Account,
    pub extra_accounts: Vec<Account>,
    pub title: String,
    pub layout: String,
    pub quality: String,
    pub audio_mode: String,
    pub encoder: String,
    pub mix_music: bool,
    pub music_path: Option<PathBuf>,
    pub music_volume_pct: u32,
    pub use_vpn: Option<bool>,
}

fn output_profile(layout: &str, quality: &str) -> (u32, u32, &'static str, &'static str) {
    let is_horizontal = layout == "horizontal";
    match (is_horizontal, quality) {
        (true, "1080p30") => (1920, 1080, "4500k", "9000k"),
        (true, "480p30") => (854, 480, "1500k", "3000k"),
        (true, _) => (1280, 720, "2800k", "5600k"),
        (false, "1080p30") => (1080, 1920, "4200k", "8400k"),
        (false, "480p30") => (480, 854, "1400k", "2800k"),
        (false, _) => (720, 1280, "2600k", "5200k"),
    }

}

/// Builds FFmpeg CLI arguments for Roblox MPEG-TS ingest -> RTMP/RTMPS (single or `tee` multistream),
/// supporting Intel VAAPI (`h264_vaapi`), `libx264` fallback, and `audioMode == "roblox_game"` (`0:a:0`).
#[allow(clippy::too_many_arguments)]
pub fn build_roblox_ffmpeg_args(
    rtmp_targets: &[String],
    layout: &str,
    quality: &str,
    audio_mode: &str,
    mix_music: bool,
    music_path: Option<&Path>,
    music_volume_pct: u32,
    use_vaapi: bool,
) -> Vec<String> {
    let (w, h, bitrate, bufsize) = output_profile(layout, quality);
    let fit = format!("scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2");

    let base_vf = match layout {
        "vertical_crop" => format!(
            "crop=w='trunc(min(iw,ih*{w}/{h})/2)*2':h='trunc(min(ih,iw*{h}/{w})/2)*2',scale={w}:{h}"
        ),
        "vertical_blur" => format!("{fit},pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x0a0d1c"),
        "horizontal" => format!("{fit},pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"),
        _ => {
            let box_h = ((f64::from(h) * 0.53 / 2.0).round() as u32) * 2;
            format!(
                "crop=w='trunc(min(iw,ih*1.06)/2)*2':h=ih,scale={w}:{box_h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
            )
        }
    };
    let base_vf = format!("{base_vf},setsar=1");

    let mut ff_args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "warning".into(),
    ];

    if use_vaapi {
        ff_args.extend(["-vaapi_device".into(), "/dev/dri/renderD128".into()]);
    }

    ff_args.extend([
        "-fflags".into(),
        "+genpts+discardcorrupt".into(),
        "-f".into(),
        "mpegts".into(),
        "-i".into(),
        "pipe:0".into(),
    ]);

    let clean_audio_mode = audio_mode.trim().to_ascii_lowercase();
    let has_music = (clean_audio_mode == "web_dj"
        || (clean_audio_mode.is_empty() && mix_music))
        && music_path.is_some_and(|p| p.exists());

    if clean_audio_mode == "roblox_game" {
        // Preserve original game audio from MPEG-TS input without overlaying web DJ or anullsrc.
        ff_args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "0:a:0?".into()]);
    } else if has_music {
        let mpath = music_path.unwrap().to_string_lossy().to_string();
        let vol = (music_volume_pct.min(100) as f64) / 100.0;
        ff_args.extend([
            "-stream_loop".into(),
            "-1".into(),
            "-re".into(),
            "-i".into(),
            mpath,
            "-map".into(),
            "0:v:0".into(),
            "-map".into(),
            "1:a:0".into(),
            "-filter:a".into(),
            format!("volume={vol:.2}"),
        ]);
    } else {
        ff_args.extend([
            "-f".into(),
            "lavfi".into(),
            "-i".into(),
            "anullsrc=r=44100:cl=stereo".into(),
            "-map".into(),
            "0:v:0".into(),
            "-map".into(),
            "1:a:0".into(),
        ]);
    }

    if use_vaapi {
        ff_args.extend([
            "-vf".into(),
            format!("{base_vf},format=nv12,hwupload"),
            "-c:v".into(),
            "h264_vaapi".into(),
            "-b:v".into(),
            bitrate.into(),
            "-maxrate".into(),
            bitrate.into(),
            "-bufsize".into(),
            bufsize.into(),
            "-r".into(),
            "30".into(),
            "-g".into(),
            "60".into(),
        ]);
    } else {
        ff_args.extend([
            "-vf".into(),
            base_vf,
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
            "30".into(),
            "-g".into(),
            "60".into(),
        ]);
    }

    ff_args.extend([
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        "-ar".into(),
        "44100".into(),
    ]);
    append_rtmp_output_args(&mut ff_args, rtmp_targets, true);
    ff_args
}

async fn cleanup_remote_sessions(
    tiktok: &TikTokManager,
    vpn: &VpnManager,
    primary: &RemoteSessionCleanup,
    extras: &[RemoteSessionCleanup],
) {
    if primary.should_end_remote {
        end_tiktok_live_target(
            tiktok,
            vpn,
            primary.used_vpn,
            &primary.session_id,
            primary.cookies_abs.as_deref(),
            primary.token_file_abs.as_deref(),
        )
        .await;
    }
    for ex in extras {
        if ex.should_end_remote {
            end_tiktok_live_target(
                tiktok,
                vpn,
                ex.used_vpn,
                &ex.session_id,
                ex.cookies_abs.as_deref(),
                ex.token_file_abs.as_deref(),
            )
            .await;
        }
    }
}

pub struct RobloxIngestHub {
    bus: EventBus,
    state: Mutex<IngestSnapshot>,
    tx: broadcast::Sender<IngestPacket>,
    active_live: tokio::sync::Mutex<Option<ActiveLiveHandle>>,
    read_timeout: Duration,
}

impl RobloxIngestHub {
    pub fn new(bus: EventBus, port: u16) -> Arc<Self> {
        Self::with_read_timeout(bus, port, DEFAULT_INGEST_READ_TIMEOUT)
    }

    pub fn with_read_timeout(bus: EventBus, port: u16, read_timeout: Duration) -> Arc<Self> {
        let (tx, _) = broadcast::channel(128);
        Arc::new(Self {
            bus,
            state: Mutex::new(IngestSnapshot {
                port,
                ..IngestSnapshot::default()
            }),
            tx,
            active_live: tokio::sync::Mutex::new(None),
            read_timeout,
        })
    }

    pub(crate) fn require_video(&self) -> P9xResult<()> {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.video_ready() {
            return Ok(());
        }
        let detail = if s.tcp_connected() {
            "TCP conectado sin vídeo H.264 válido en :19550; verifica OBS/capturadora antes de iniciar."
        } else {
            "Captura de vídeo no detectada en :19550; ejecuta Iniciar_Roblox_Live.bat y verifica OBS/capturadora."
        };
        Err(P9xError::BadRequest(detail.into()))
    }

    pub fn status_json(&self) -> serde_json::Value {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({
            "ok": true,
            "connected": s.connected,
            "tcpConnected": s.tcp_connected(),
            "videoReady": s.video_ready(),
            "streaming": s.streaming,
            "kbps": s.kbps,
            "remoteIp": s.remote_ip,
            "port": s.port,
            "live": s.live,
            "accountName": s.account_name,
            "lastError": s.last_error,
            "requestedRoute": s.requested_route,
            "effectiveRoute": s.effective_route,
            "proxyPort": s.proxy_port,
            "encoder": s.encoder,
            "extraRoutes": s.extra_routes,
        })
    }

    fn emit_status(&self) {
        self.bus.emit_both("roblox_ingest", self.status_json());
    }

    pub fn start(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        let port = hub.state.lock().unwrap_or_else(|e| e.into_inner()).port;
        tokio::spawn(async move {
            let bind_addr = format!("0.0.0.0:{port}");
            let listener = match TcpListener::bind(&bind_addr).await {
                Ok(l) => {
                    tracing::info!("Roblox TCP MPEG-TS ingest listening on {bind_addr}");
                    l
                }
                Err(e) => {
                    tracing::warn!("Could not bind Roblox ingest on {bind_addr}: {e}");
                    return;
                }
            };
            hub.run_accept_loop(listener).await;
        });
    }

    pub async fn run_accept_loop(self: Arc<Self>, listener: TcpListener) {
        let mut active_cancel: Option<oneshot::Sender<()>> = None;
        let mut generation: u64 = 0;
        let mut probes = JoinSet::new();
        let mut ip_tracker = PerIpProbeTracker::default();
        let custom_allowlist = std::env::var("P9X_ROBLOX_INGEST_ALLOWLIST")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let expected_token = std::env::var("P9X_ROBLOX_INGEST_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        loop {
            let (mut socket, peer, my_gen, header) = tokio::select! {
                accepted = listener.accept() => {
                    let Ok((mut socket, peer)) = accepted else { continue };
                    let peer_ip = peer.ip();
                    if !is_allowed_ingest_ip(peer_ip, custom_allowlist.as_deref()) {
                        tracing::warn!("Roblox ingest rechazado desde IP fuera de allowlist: {peer_ip}");
                        drop(socket);
                        continue;
                    }
                    if probes.len() >= MAX_GLOBAL_PROBES || !ip_tracker.try_admit(peer_ip, Instant::now()) {
                        tracing::warn!("Roblox ingest rate-limit/cuota de probes alcanzada para {peer_ip}");
                        drop(socket);
                        continue;
                    }
                    generation += 1;
                    let accepted_generation = generation;
                    let read_timeout = self.read_timeout;
                    let expected_tok = expected_token.clone();
                    let hub = Arc::clone(&self);
                    probes.spawn(async move {
                        if let Some(tok) = expected_tok {
                            let expected_prefix = format!("P9X1:{tok}\n");
                            let mut prefix_buf = vec![0u8; expected_prefix.len()];
                            if !matches!(
                                tokio::time::timeout(read_timeout, socket.read_exact(&mut prefix_buf)).await,
                                Ok(Ok(_))
                            ) || !p9x_core::util::constant_time_eq(&prefix_buf, expected_prefix.as_bytes()) {
                                return (peer_ip, false, None);
                            }
                        }
                        {
                            let mut state = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                            state.pending_tcp += 1;
                        }
                        hub.emit_status();
                        // A connectivity probe or a wrong protocol must not replace a live capture.
                        let mut header = vec![0; MPEG_TS_PACKET_SIZE + 1];
                        if !matches!(
                            tokio::time::timeout(read_timeout, socket.read_exact(&mut header)).await,
                            Ok(Ok(_))
                        ) || header[0] != MPEG_TS_SYNC || header[MPEG_TS_PACKET_SIZE] != MPEG_TS_SYNC {
                            return (peer_ip, true, None);
                        }
                        (peer_ip, true, Some((socket, peer, accepted_generation, header)))
                    });
                    continue;
                }
                ready = probes.join_next(), if !probes.is_empty() => {
                    let Some(Ok((peer_ip, pending, maybe_conn))) = ready else { continue };
                    ip_tracker.release(peer_ip);
                    if pending {
                        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        state.pending_tcp -= 1;
                    }
                    if maybe_conn.is_none() {
                        self.emit_status();
                    }
                    let Some(connection) = maybe_conn else { continue };
                    connection
                }
            };
            let mut video = VideoProbe::default();
            video.feed(&header);
            let _ = socket.set_nodelay(true);
            let remote_ip = peer.ip().to_string();
            {
                let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if my_gen <= s.conn_generation {
                    continue;
                }
                // Protect an active capture from cross-IP hijacking while data is actively flowing.
                if s.connected
                    && !s.remote_ip.is_empty()
                    && s.remote_ip != remote_ip
                    && s.last_data_at
                        .is_some_and(|ts| ts.elapsed() < CROSS_IP_SUPERSEDE_GRACE)
                {
                    tracing::warn!(
                        "Roblox ingest bloqueó supersede desde otra IP ({remote_ip}) mientras {} transmite",
                        s.remote_ip
                    );
                    continue;
                }
                s.connected = true;
                s.last_picture = video.last_picture;
                s.streaming = false;
                s.kbps = 0;
                s.remote_ip = remote_ip.clone();
                s.last_data_at = Some(Instant::now());
                s.conn_generation = my_gen;
                let _ = self.tx.send(IngestPacket::Reset { generation: my_gen });
                let _ = self.tx.send(IngestPacket::Data(header));
            }
            if let Some(prev_cancel) = active_cancel.take() {
                let _ = prev_cancel.send(());
            }
            let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
            active_cancel = Some(cancel_tx);
            self.emit_status();
            tracing::info!("Roblox PC capture connected from {remote_ip} (gen={my_gen})");

            let hub = Arc::clone(&self);
            let read_timeout = self.read_timeout;
            tokio::spawn(async move {
                let mut buf = vec![0u8; 64 * 1024];
                let mut window_bytes: u64 = 0;
                let mut last_tick = Instant::now();
                let mut read_deadline = last_tick + read_timeout;

                loop {
                    let expires_at = video.last_picture.map(|at| at + VIDEO_FRESHNESS);
                    tokio::select! {
                        _ = async {
                            if let Some(at) = expires_at {
                                tokio::time::sleep_until(at).await;
                            } else {
                                std::future::pending::<()>().await;
                            }
                        } => {
                            video.last_picture = None;
                            let mut state = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                            if state.conn_generation != my_gen {
                                break;
                            }
                            state.last_picture = None;
                            drop(state);
                            hub.emit_status();
                        }
                        _ = &mut cancel_rx => {
                            tracing::info!("Roblox PC capture superseded ({remote_ip}, gen={my_gen})");
                            break;
                        }
                        read_res = tokio::time::timeout_at(read_deadline, socket.read(&mut buf)) => {
                            match read_res {
                                Ok(Ok(0)) => break,
                                Ok(Ok(n)) => {
                                    read_deadline = Instant::now() + read_timeout;
                                    video.feed(&buf[..n]);
                                    let readiness_changed = {
                                        let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                                        if s.conn_generation != my_gen {
                                            break;
                                        }
                                        let was_ready = s.last_picture.is_some();
                                        s.last_picture = video.last_picture.filter(|at| at.elapsed() < VIDEO_FRESHNESS);
                                        s.last_data_at = Some(Instant::now());
                                        let _ = hub.tx.send(IngestPacket::Data(buf[..n].to_vec()));
                                        was_ready != s.last_picture.is_some()
                                    };
                                    if readiness_changed {
                                        hub.emit_status();
                                    }
                                    window_bytes += n as u64;
                                    let elapsed = last_tick.elapsed().as_secs_f64();
                                    if elapsed >= 1.0 {
                                        let kbps = ((window_bytes as f64 * 8.0) / (elapsed * 1000.0))
                                            .round() as u32;
                                        window_bytes = 0;
                                        last_tick = Instant::now();
                                        let updated = {
                                            let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                                            if s.conn_generation == my_gen {
                                                s.kbps = kbps;
                                                true
                                            } else {
                                                false
                                            }
                                        };
                                        if updated {
                                            hub.emit_status();
                                        }
                                    }
                                }
                                Ok(Err(_)) => break,
                                Err(_) => {
                                    tracing::warn!(
                                        "Roblox PC capture read timeout ({}s) from {remote_ip} (gen={my_gen})",
                                        read_timeout.as_secs()
                                    );
                                    break;
                                }
                            }
                        }
                    }
                }

                let was_current = {
                    let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.conn_generation == my_gen {
                        s.connected = false;
                        s.last_picture = None;
                        s.streaming = false;
                        s.last_data_at = None;
                        s.kbps = 0;
                        s.remote_ip.clear();
                        let _ = hub.tx.send(IngestPacket::Reset { generation: my_gen });
                        true
                    } else {
                        false
                    }
                };
                if was_current {
                    hub.emit_status();
                    tracing::info!("Roblox PC capture disconnected ({remote_ip}, gen={my_gen})");
                }
            });
        }
    }

    pub async fn start_live(
        self: &Arc<Self>,
        store: Arc<AccountStore>,
        tiktok: Arc<TikTokManager>,
        vpn: Arc<VpnManager>,
        global_use_vpn: bool,
        req: RobloxGoLiveRequest,
    ) -> P9xResult<serde_json::Value> {
        self.require_video()?;

        // Detener cualquier directo previo de Roblox respetando su propia ruta
        self.stop_live(Arc::clone(&tiktok), Arc::clone(&vpn), global_use_vpn)
            .await;

        let (w, h, _, _) = output_profile(&req.layout, &req.quality);

        let session_id = p9x_core::short_id("rbx");
        let clean_title = if req.title.trim().is_empty() {
            "Roblox Dance Live"
        } else {
            req.title.trim()
        };
        let res_str = format!("{w}x{h}");
        let resolved = resolve_account_rtmp_target(
            &store,
            &tiktok,
            &vpn,
            global_use_vpn,
            &session_id,
            &req.account,
            req.use_vpn,
            clean_title,
            "5",
            &res_str,
        )
        .await?;

        let primary_cleanup = RemoteSessionCleanup {
            session_id: session_id.clone(),
            cookies_abs: (req.account.platform == "tiktok" && req.account.auth_type == "cookies")
                .then(|| store.account_cookies_abs_path(&req.account)),
            token_file_abs: (req.account.platform == "tiktok"
                && req.account.auth_type == "streamlabs")
                .then(|| store.account_streamlabs_abs_path(&req.account))
                .filter(|p| p.is_file()),
            should_end_remote: resolved.used_vpn
                || (req.account.platform == "tiktok"
                    && matches!(req.account.auth_type.as_str(), "cookies" | "streamlabs")),
            used_vpn: resolved.used_vpn,
        };

        // Resolve extra simulcast destinations (tee muxer) honoring each account's own route.
        let mut rtmp_targets = vec![resolved.rtmp_target.clone()];
        let mut extra_cleanups: Vec<RemoteSessionCleanup> = Vec::new();
        let mut extra_routes_json: Vec<serde_json::Value> = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();
        seen_ids.insert(req.account.id.clone());

        for (idx, extra_acc) in req.extra_accounts.iter().enumerate() {
            if !seen_ids.insert(extra_acc.id.clone()) {
                continue;
            }
            let sub_sid = format!("{session_id}_x{}", idx + 1);
            match resolve_account_rtmp_target(
                &store,
                &tiktok,
                &vpn,
                global_use_vpn,
                &sub_sid,
                extra_acc,
                None,
                clean_title,
                "5",
                &res_str,
            )
            .await
            {
                Ok(ex_res) => {
                    rtmp_targets.push(ex_res.rtmp_target);
                    extra_routes_json.push(serde_json::json!({
                        "accountId": extra_acc.id,
                        "accountName": extra_acc.name,
                        "platform": extra_acc.platform,
                        "requestedRoute": ex_res.requested_route,
                        "effectiveRoute": ex_res.effective_route,
                        "proxyPort": ex_res.sei_port,
                    }));
                    extra_cleanups.push(RemoteSessionCleanup {
                        session_id: sub_sid,
                        cookies_abs: (extra_acc.platform == "tiktok"
                            && extra_acc.auth_type == "cookies")
                            .then(|| store.account_cookies_abs_path(extra_acc)),
                        token_file_abs: (extra_acc.platform == "tiktok"
                            && extra_acc.auth_type == "streamlabs")
                            .then(|| store.account_streamlabs_abs_path(extra_acc))
                            .filter(|p| p.is_file()),
                        should_end_remote: ex_res.used_vpn
                            || (extra_acc.platform == "tiktok"
                                && matches!(
                                    extra_acc.auth_type.as_str(),
                                    "cookies" | "streamlabs"
                                )),
                        used_vpn: ex_res.used_vpn,
                    });
                }
                Err(err) => {
                    tracing::warn!(
                        "Roblox simulcast '{}' falló al resolver destino (sin fallback): {err}",
                        extra_acc.name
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

        if let Err(error) = self.require_video() {
            cleanup_remote_sessions(&tiktok, &vpn, &primary_cleanup, &extra_cleanups).await;
            return Err(error);
        }

        let initial_vaapi = resolve_use_vaapi(&req.encoder, detect_vaapi_supported());
        let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
        let remote_ended = Arc::new(AtomicBool::new(false));
        let mut rx = self.tx.subscribe();

        let live_epoch = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.live = true;
            s.streaming = false;
            s.live_epoch += 1;
            s.account_name = req.account.name.clone();
            s.last_error.clear();
            s.requested_route = resolved.requested_route;
            s.effective_route = resolved.effective_route;
            s.proxy_port = resolved.sei_port;
            s.encoder = if initial_vaapi {
                "h264_vaapi".into()
            } else {
                "libx264".into()
            };
            s.extra_routes = extra_routes_json;
            s.live_epoch
        };
        self.emit_status();

        {
            let mut active = self.active_live.lock().await;
            *active = Some(ActiveLiveHandle {
                stop_tx: Some(stop_tx),
                remote_ended: Arc::clone(&remote_ended),
                primary: primary_cleanup.clone(),
                extras: extra_cleanups.clone(),
            });
        }

        let hub = Arc::clone(self);
        let tiktok_clone = Arc::clone(&tiktok);
        let vpn_clone = Arc::clone(&vpn);
        let sid_clone = session_id.clone();
        let layout = req.layout;
        let quality = req.quality;
        let audio_mode = req.audio_mode;
        let mix_music = req.mix_music;
        let music_path = req.music_path;
        let music_volume_pct = req.music_volume_pct;

        tokio::spawn(async move {
            let mut use_vaapi = initial_vaapi;
            let mut consecutive_failures = 0u32;
            let mut pending_first_chunk: Option<Vec<u8>> = None;

            tracing::info!(
                "Roblox FFmpeg LIVE pipeline started (session={sid_clone}, targets={}, vaapi={use_vaapi})",
                rtmp_targets.len()
            );

            'outer: loop {
                let ff_args = build_roblox_ffmpeg_args(
                    &rtmp_targets,
                    &layout,
                    &quality,
                    &audio_mode,
                    mix_music,
                    music_path.as_deref(),
                    music_volume_pct,
                    use_vaapi,
                );

                {
                    let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                    s.encoder = if use_vaapi {
                        "h264_vaapi".into()
                    } else {
                        "libx264".into()
                    };
                }

                let mut child = match Command::new("ffmpeg")
                    .args(["-nostats", "-progress", "pipe:1"])
                    .args(&ff_args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn()
                {
                    Ok(c) => c,
                    Err(e) => {
                        tracing::error!("No se pudo iniciar FFmpeg Roblox: {e}");
                        let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                        s.last_error = format!("No se pudo iniciar FFmpeg: {e}");
                        break 'outer;
                    }
                };

                let stdout = child.stdout.take().expect("progress output piped");
                let mut progress = BufReader::new(stdout).lines();
                let recent_stderr = Arc::new(Mutex::new(VecDeque::<String>::with_capacity(32)));
                let stderr_task = child.stderr.take().map(|stderr| {
                    let hub_err = Arc::clone(&hub);
                    let rec_ref = Arc::clone(&recent_stderr);
                    tokio::spawn(async move {
                        let mut lines = BufReader::new(stderr).lines();
                        while let Ok(Some(line)) = lines.next_line().await {
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                tracing::warn!("Roblox FFmpeg: {trimmed}");
                                {
                                    let mut rec = rec_ref.lock().unwrap_or_else(|e| e.into_inner());
                                    if rec.len() >= 30 {
                                        rec.pop_front();
                                    }
                                    rec.push_back(trimmed.to_string());
                                }
                                let mut s = hub_err.state.lock().unwrap_or_else(|e| e.into_inner());
                                s.last_error = trimmed.chars().take(240).collect();
                            }
                        }
                    })
                });

                let Some(mut stdin) = child.stdin.take() else {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    break 'outer;
                };

                let capture_generation = hub.state.lock().unwrap_or_else(|e| e.into_inner()).conn_generation;
                let run_started = Instant::now();
                let mut resync_requested = false;
                let mut stopped_manually = false;
                let mut progress_open = true;
                let mut last_lag_warn: Option<Instant> = None;
                let mut lag_skipped_accum: u64 = 0;

                if let Some(first) = pending_first_chunk.take()
                    && stdin.write_all(&first).await.is_err()
                {
                    // Child died immediately; handle below
                } else {
                    loop {
                        tokio::select! {
                            _ = &mut stop_rx => {
                                stopped_manually = true;
                                break;
                            }
                            line = progress.next_line(), if progress_open => {
                                if let Ok(Some(line)) = line {
                                    if line.strip_prefix("frame=").and_then(|n| n.trim().parse::<u64>().ok()).is_some_and(|n| n > 0) {
                                        hub.set_streaming(live_epoch, capture_generation, true);
                                    }
                                } else {
                                    progress_open = false;
                                }
                            }
                            pkt = rx.recv() => {
                                match classify_ingest_recv(pkt) {
                                    IngestPacketStep::Write(bytes) => {
                                        if stdin.write_all(&bytes).await.is_err() {
                                            break;
                                        }
                                    }
                                    IngestPacketStep::Resync(generation) => {
                                        tracing::info!(
                                            "Roblox ingest TCP cut/reconnected (gen={generation}); resyncing FFmpeg pipeline"
                                        );
                                        resync_requested = true;
                                        break;
                                    }
                                    IngestPacketStep::LaggedContinue(skipped) => {
                                        lag_skipped_accum = lag_skipped_accum.saturating_add(skipped);
                                        if last_lag_warn.is_none_or(|ts| ts.elapsed() >= LAG_WARN_THROTTLE) {
                                            tracing::warn!(
                                                "Roblox ingest atrasado: {lag_skipped_accum} fragmentos descartados; continuando FFmpeg sin cortar el directo"
                                            );
                                            lag_skipped_accum = 0;
                                            last_lag_warn = Some(Instant::now());
                                        }
                                        continue;
                                    }
                                    IngestPacketStep::Stop => {
                                        stopped_manually = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }

                hub.set_streaming(live_epoch, capture_generation, false);
                drop(stdin);
                let _ = child.kill().await;
                let status = child.wait().await;
                if let Some(t) = stderr_task {
                    let _ = tokio::time::timeout(Duration::from_millis(250), t).await;
                }
                tracing::info!("Roblox FFmpeg LIVE cycle exited: {:?}", status);

                if stopped_manually {
                    break 'outer;
                }

                if resync_requested {
                    // Wait cleanly for fresh MPEG-TS packets from the new PC connection before respawning FFmpeg.
                    loop {
                        tokio::select! {
                            _ = &mut stop_rx => break 'outer,
                            pkt = rx.recv() => {
                                match pkt {
                                    Ok(IngestPacket::Data(bytes)) => {
                                        pending_first_chunk = Some(bytes);
                                        consecutive_failures = 0;
                                        break;
                                    }
                                    Ok(IngestPacket::Reset { .. }) => continue,
                                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                                    Err(broadcast::error::RecvError::Closed) => break 'outer,
                                }
                            }
                        }
                    }
                    continue 'outer;
                }

                let ran_secs = run_started.elapsed().as_secs();
                let stderr_combined = recent_stderr
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");

                // Fallback VAAPI -> libx264 ONLY on verified VAAPI/DRI initialization error.
                if use_vaapi && ran_secs < 10 && is_vaapi_init_error(&stderr_combined) {
                    tracing::warn!(
                        "Roblox VAAPI failed to initialize; falling back to libx264 (CPU)"
                    );
                    use_vaapi = false;
                    continue 'outer;
                }

                if ran_secs > 30 {
                    consecutive_failures = 0;
                } else {
                    consecutive_failures += 1;
                }
                if consecutive_failures >= 5 {
                    tracing::error!(
                        "Roblox FFmpeg pipeline exceeded max retries ({consecutive_failures}); stopping"
                    );
                    break 'outer;
                }

                let delay = (consecutive_failures as u64 * 2).min(10);
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
                    _ = &mut stop_rx => break 'outer,
                }
            }

            if !remote_ended.swap(true, Ordering::AcqRel) {
                cleanup_remote_sessions(
                    &tiktok_clone,
                    &vpn_clone,
                    &primary_cleanup,
                    &extra_cleanups,
                )
                .await;
            }

            {
                let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                if s.live_epoch == live_epoch {
                    s.live = false;
                    s.streaming = false;
                    s.proxy_port = None;
                    s.extra_routes.clear();
                }
            }
            hub.emit_status();
        });

        Ok(self.status_json())
    }

    fn set_streaming(&self, epoch: u64, capture_generation: u64, streaming: bool) {
        let changed = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let streaming = streaming && s.connected && s.conn_generation == capture_generation;
            if s.live_epoch != epoch || !s.live || s.streaming == streaming {
                false
            } else {
                s.streaming = streaming;
                true
            }
        };
        if changed {
            self.emit_status();
        }
    }

    pub async fn stop_live(
        &self,
        tiktok: Arc<TikTokManager>,
        vpn: Arc<VpnManager>,
        _fallback_use_vpn: bool,
    ) {
        let handle = {
            let mut active = self.active_live.lock().await;
            active.take()
        };
        if let Some(mut h) = handle {
            if let Some(tx) = h.stop_tx.take() {
                let _ = tx.send(());
            }
            if !h.remote_ended.swap(true, Ordering::AcqRel) {
                cleanup_remote_sessions(&tiktok, &vpn, &h.primary, &h.extras).await;
            }
        }
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.live = false;
            s.streaming = false;
            s.live_epoch += 1;
            s.proxy_port = None;
            s.extra_routes.clear();
        }
        self.emit_status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpStream;

    #[test]
    fn build_roblox_ffmpeg_args_vaapi_x264_roblox_game_and_tee() {
        let single = vec!["rtmp://10.200.9.2:19350/live/obs".to_string()];
        let vaapi_game = build_roblox_ffmpeg_args(
            &single,
            "vertical_blur",
            "720p30",
            "roblox_game",
            false,
            None,
            65,
            true,
        );
        assert!(vaapi_game.windows(2).any(|w| w == ["-vaapi_device", "/dev/dri/renderD128"]));
        assert!(vaapi_game.windows(2).any(|w| w == ["-c:v", "h264_vaapi"]));
        assert!(vaapi_game.windows(2).any(|w| w == ["-map", "0:a:0?"]));
        assert!(!vaapi_game.iter().any(|a| a.contains("anullsrc")));
        assert!(vaapi_game.windows(2).any(|w| w == ["-rw_timeout", "15000000"]));

        let multi = vec![
            "rtmp://10.200.9.2:19350/live/obs".to_string(),
            "rtmp://a.rtmp.youtube.com/live2/yt_key".to_string(),
        ];
        let x264_tee = build_roblox_ffmpeg_args(
            &multi,
            "horizontal",
            "1080p30",
            "silent",
            false,
            None,
            50,
            false,
        );
        assert!(x264_tee.windows(2).any(|w| w == ["-c:v", "libx264"]));
        assert!(x264_tee.windows(2).any(|w| w == ["-flags", "+global_header"]));
        assert!(x264_tee.windows(2).any(|w| w == ["-f", "tee"]));
        let tee_spec = x264_tee.last().map(String::as_str).unwrap_or("");
        assert!(tee_spec.contains("[f=flv:onfail=abort]rtmp://10.200.9.2:19350/live/obs"));
        assert!(tee_spec.contains("|[f=flv:onfail=ignore]rtmp://a.rtmp.youtube.com/live2/yt_key"));
    }

    #[tokio::test]
    async fn roblox_ingest_replaces_stale_connection_and_triggers_reset() {
        let bus = EventBus::new(32);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let hub = RobloxIngestHub::with_read_timeout(bus, addr.port(), Duration::from_millis(400));
        let mut rx = hub.tx.subscribe();

        let accept_task = tokio::spawn(Arc::clone(&hub).run_accept_loop(listener));

        let mut ts1 = vec![0; MPEG_TS_PACKET_SIZE + 1];
        ts1[0] = MPEG_TS_SYNC;
        ts1[MPEG_TS_PACKET_SIZE] = MPEG_TS_SYNC;
        let mut ts2 = ts1.clone();
        ts2[1] = 1;

        let probe = TcpStream::connect(addr).await.expect("route probe");
        drop(probe);
        assert!(tokio::time::timeout(Duration::from_millis(40), rx.recv()).await.is_err());
        assert_eq!(hub.status_json()["connected"], false);

        let mut pc1 = TcpStream::connect(addr).await.expect("pc1 connect");
        pc1.write_all(&ts1[..100]).await.expect("partial header");
        assert!(tokio::time::timeout(Duration::from_millis(40), rx.recv()).await.is_err());
        pc1.write_all(&ts1[100..]).await.expect("complete header");

        let mut saw_reset1 = false;
        let mut saw_data1 = false;
        for _ in 0..4 {
            let pkt = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                .await
                .expect("recv1")
                .expect("pkt1");
            match pkt {
                IngestPacket::Reset { generation: 2 } => saw_reset1 = true,
                IngestPacket::Data(b) if b == ts1 => {
                    saw_data1 = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_reset1 && saw_data1);
        assert_eq!(hub.status_json()["connected"], true);

        // A wrong protocol leaves the current capture intact.
        let mut invalid = TcpStream::connect(addr).await.expect("invalid connection");
        invalid.write_all(&[0; MPEG_TS_PACKET_SIZE + 1]).await.expect("invalid header");
        assert!(tokio::time::timeout(Duration::from_millis(40), rx.recv()).await.is_err());
        assert_eq!(hub.status_json()["connected"], true);

        // A second MPEG-TS connection replaces pc1 while it is still connected.
        let mut pc2 = TcpStream::connect(addr).await.expect("pc2 connect");
        pc2.write_all(&ts2).await.expect("pc2 write");

        let mut saw_reset2 = false;
        let mut saw_data2 = false;
        for _ in 0..6 {
            let pkt = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                .await
                .expect("recv2")
                .expect("pkt2");
            match pkt {
                IngestPacket::Reset { generation: 4 } => saw_reset2 = true,
                IngestPacket::Data(b) if b == ts2 => {
                    saw_data2 = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_reset2 && saw_data2, "new PC connection must replace old and emit Reset");
        // Drop old pc1; hub must remain connected because pc2 is active.
        drop(pc1);
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(hub.status_json()["connected"], true);

        // 3. pc2 stalls past read_timeout (400ms) -> hub must auto-disconnect!
        tokio::time::sleep(Duration::from_millis(550)).await;
        assert_eq!(hub.status_json()["connected"], false);

        drop(pc2);
        accept_task.abort();
    }

    #[tokio::test]
    async fn video_readiness_requires_h264_recovers_after_disconnect_and_expires() {
        use tokio::net::TcpStream;

        let output = std::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=s=32x32:r=10",
                "-frames:v",
                "3",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-g",
                "2",
                "-f",
                "mpegts",
                "pipe:1",
            ])
            .output()
            .expect("ffmpeg fixture");
        assert!(output.status.success());
        let ts = output.stdout;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hub = RobloxIngestHub::with_read_timeout(
            EventBus::new(32),
            addr.port(),
            Duration::from_secs(2),
        );
        let accept_task = tokio::spawn(Arc::clone(&hub).run_accept_loop(listener));
        async fn wait(hub: &RobloxIngestHub, tcp: bool, video: bool) {
            tokio::time::timeout(Duration::from_secs(1), async {
                loop {
                    let status = hub.status_json();
                    if status["tcpConnected"] == tcp && status["videoReady"] == video {
                        assert_eq!(status["streaming"], false);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("capture state");
        }
        let mut pc = TcpStream::connect(addr).await.unwrap();
        wait(&hub, true, false).await;
        assert!(hub.require_video().is_err());
        let mut garbage = [0; MPEG_TS_PACKET_SIZE * 2];
        garbage[0] = MPEG_TS_SYNC;
        garbage[MPEG_TS_PACKET_SIZE] = MPEG_TS_SYNC;
        pc.write_all(&garbage).await.unwrap();
        wait(&hub, true, false).await;
        assert!(hub.require_video().is_err());
        for chunk in ts.chunks(137) {
            pc.write_all(chunk).await.unwrap();
        }
        wait(&hub, true, true).await;
        assert!(hub.require_video().is_ok());
        hub.state.lock().unwrap().last_picture = Some(Instant::now() - VIDEO_FRESHNESS);
        wait(&hub, true, false).await;
        drop(pc);
        wait(&hub, false, false).await;
        let mut pc = TcpStream::connect(addr).await.unwrap();
        pc.write_all(&ts).await.unwrap();
        wait(&hub, true, true).await;
        accept_task.abort();
    }

    #[test]
    fn ingest_allowlist_rate_limit_and_lagged_recovery_do_not_kill_ffmpeg() {
        use std::net::IpAddr;

        // Default allowlist permits loopback, LAN (10.0.0.0/24), and Tailscale (100.64.0.0/10)
        for ok_ip in [
            "127.0.0.1",
            "::1",
            "10.0.0.8",
            "10.0.0.42",
            "192.168.1.50",
            "100.109.45.25",
            "::ffff:10.0.0.8",
            "::ffff:100.109.45.25",
        ] {
            let ip: IpAddr = ok_ip.parse().unwrap();
            assert!(is_allowed_ingest_ip(ip, None), "should allow {ok_ip}");
        }
        // Public external IPs are rejected by default
        for bad_ip in ["8.8.8.8", "1.1.1.1", "203.0.113.10", "2001:db8::1"] {
            let ip: IpAddr = bad_ip.parse().unwrap();
            assert!(!is_allowed_ingest_ip(ip, None), "should reject {bad_ip}");
        }
        // Custom CIDR override works
        assert!(is_allowed_ingest_ip(
            "203.0.113.42".parse().unwrap(),
            Some("127.0.0.1,203.0.113.0/24")
        ));
        assert!(!is_allowed_ingest_ip(
            "198.51.100.5".parse().unwrap(),
            Some("127.0.0.1,203.0.113.0/24")
        ));

        // Per-IP concurrent probe limit protects global pool from single-IP DoS
        let mut tracker = PerIpProbeTracker::default();
        let now = Instant::now();
        let noisy_ip: IpAddr = "10.0.0.99".parse().unwrap();
        let pc_ip: IpAddr = "10.0.0.15".parse().unwrap();
        for _ in 0..MAX_CONCURRENT_PROBES_PER_IP {
            assert!(tracker.try_admit(noisy_ip, now));
        }
        assert!(!tracker.try_admit(noisy_ip, now));
        // Another legitimate LAN IP is still admitted unaffected
        assert!(tracker.try_admit(pc_ip, now));
        tracker.release(noisy_ip);
        assert!(tracker.try_admit(noisy_ip, now));

        // RecvError::Lagged must classify as LaggedContinue (NOT Resync / Stop)
        assert_eq!(
            classify_ingest_recv(Err(broadcast::error::RecvError::Lagged(17))),
            IngestPacketStep::LaggedContinue(17)
        );
        assert_eq!(
            classify_ingest_recv(Ok(IngestPacket::Reset { generation: 3 })),
            IngestPacketStep::Resync(3)
        );
        assert_eq!(
            classify_ingest_recv(Err(broadcast::error::RecvError::Closed)),
            IngestPacketStep::Stop
        );
    }
}
