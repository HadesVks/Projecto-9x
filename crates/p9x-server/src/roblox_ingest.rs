use crate::state::{create_tiktok_live_target, end_tiktok_live_target};
use p9x_core::{Account, EventBus, P9xError, P9xResult, VpnManager};
use p9x_tiktok::TikTokManager;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::sync::{broadcast, oneshot};
use tokio::time::Instant;

#[derive(Debug, Clone, Default)]
struct IngestSnapshot {
    connected: bool,
    kbps: u32,
    remote_ip: String,
    port: u16,
    live: bool,
    account_name: String,
    last_error: String,
}

struct ActiveLiveHandle {
    stop_tx: Option<oneshot::Sender<()>>,
    session_id: String,
    cookies_path: Option<String>,
    is_tiktok_cookies: bool,
}

pub struct RobloxGoLiveRequest {
    pub account: Account,
    pub cookies_abs: PathBuf,
    pub title: String,
    pub layout: String,
    pub quality: String,
    pub mix_music: bool,
    pub music_path: Option<PathBuf>,
    pub music_volume_pct: u32,
}

pub struct RobloxIngestHub {
    bus: EventBus,
    state: Mutex<IngestSnapshot>,
    tx: broadcast::Sender<Vec<u8>>,
    active_live: tokio::sync::Mutex<Option<ActiveLiveHandle>>,
}

impl RobloxIngestHub {
    pub fn new(bus: EventBus, port: u16) -> Arc<Self> {
        let (tx, _) = broadcast::channel(128);
        Arc::new(Self {
            bus,
            state: Mutex::new(IngestSnapshot {
                connected: false,
                kbps: 0,
                remote_ip: String::new(),
                port,
                live: false,
                account_name: String::new(),
                last_error: String::new(),
            }),
            tx,
            active_live: tokio::sync::Mutex::new(None),
        })
    }

    pub fn status_json(&self) -> serde_json::Value {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({
            "ok": true,
            "connected": s.connected,
            "kbps": s.kbps,
            "remoteIp": s.remote_ip,
            "port": s.port,
            "live": s.live,
            "accountName": s.account_name,
            "lastError": s.last_error,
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

            loop {
                let Ok((mut socket, peer)) = listener.accept().await else {
                    continue;
                };
                let remote_ip = peer.ip().to_string();
                {
                    let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                    s.connected = true;
                    s.kbps = 0;
                    s.remote_ip = remote_ip.clone();
                }
                hub.emit_status();
                tracing::info!("Roblox PC capture connected from {remote_ip}");

                let mut buf = vec![0u8; 64 * 1024];
                let mut window_bytes: u64 = 0;
                let mut last_tick = Instant::now();

                loop {
                    match socket.read(&mut buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            let _ = hub.tx.send(buf[..n].to_vec());
                            window_bytes += n as u64;
                            let elapsed = last_tick.elapsed().as_secs_f64();
                            if elapsed >= 1.0 {
                                let kbps =
                                    ((window_bytes as f64 * 8.0) / (elapsed * 1000.0)).round()
                                        as u32;
                                window_bytes = 0;
                                last_tick = Instant::now();
                                {
                                    let mut s =
                                        hub.state.lock().unwrap_or_else(|e| e.into_inner());
                                    s.kbps = kbps;
                                }
                                hub.emit_status();
                            }
                        }
                        Err(_) => break,
                    }
                }

                {
                    let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                    s.connected = false;
                    s.kbps = 0;
                    s.remote_ip.clear();
                }
                hub.emit_status();
                tracing::info!("Roblox PC capture disconnected ({remote_ip})");
            }
        });
    }

    pub async fn start_live(
        self: &Arc<Self>,
        tiktok: Arc<TikTokManager>,
        vpn: Arc<VpnManager>,
        use_vpn: bool,
        req: RobloxGoLiveRequest,
    ) -> P9xResult<serde_json::Value> {
        let is_connected = self.state.lock().unwrap_or_else(|e| e.into_inner()).connected;
        if !is_connected {
            return Err(P9xError::BadRequest(
                "No se detecta la captura de PC en puerto 19550. Ejecuta Iniciar_Roblox_Live.bat primero."
                    .into(),
            ));
        }

        // Detener cualquier directo previo de Roblox
        self.stop_live(Arc::clone(&tiktok), Arc::clone(&vpn), use_vpn).await;

        let is_horizontal = req.layout == "horizontal";
        let (w, h, bitrate, bufsize) = match (is_horizontal, req.quality.as_str()) {
            (true, "1080p30") => (1920, 1080, "4500k", "9000k"),
            (true, "480p30") => (854, 480, "1500k", "3000k"),
            (true, _) => (1280, 720, "2800k", "5600k"),
            (false, "1080p30") => (1080, 1920, "4200k", "8400k"),
            (false, "480p30") => (480, 854, "1400k", "2800k"),
            (false, _) => (720, 1280, "2600k", "5200k"),
        };

        let session_id = p9x_core::short_id("rbx");
        let is_tiktok_cookies =
            req.account.platform == "tiktok" && req.account.auth_type == "cookies";
        let cookies_str = req.cookies_abs.to_string_lossy().to_string();

        let rtmp_target = if is_tiktok_cookies {
            let clean_title = if req.title.trim().is_empty() {
                "Roblox Dance Live"
            } else {
                req.title.trim()
            };
            let (url, _port) = create_tiktok_live_target(
                &tiktok,
                &vpn,
                use_vpn,
                &session_id,
                &req.cookies_abs,
                clean_title,
                "5",
                "",
                &format!("{w}x{h}"),
            )
            .await?;
            url
        } else {
            let server = req.account.rtmp_server.trim().trim_end_matches('/');
            let key = req.account.stream_key.trim();
            if server.is_empty() || key.is_empty() {
                return Err(P9xError::BadRequest(
                    "Cuenta sin servidor RTMP o Stream Key configurados.".into(),
                ));
            }
            format!("{server}/{key}")
        };

        let vf = match req.layout.as_str() {
            "vertical_crop" => format!(
                "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"
            ),
            "vertical_blur" => format!(
                "split[bg][fg];[bg]scale=180:320:force_original_aspect_ratio=increase,crop=180:320,boxblur=6:2,scale={w}:{h}[bgs];[fg]scale={w}:-2:force_original_aspect_ratio=decrease[fgs];[bgs][fgs]overlay=(W-w)/2:(H-h)/2"
            ),
            "horizontal" => format!(
                "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
            ),
            _ => format!(
                "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x0b0d17"
            ),
        };

        let mut ff_args: Vec<String> = vec![
            "-hide_banner".into(),
            "-loglevel".into(),
            "warning".into(),
            "-fflags".into(),
            "+genpts+discardcorrupt".into(),
            "-f".into(),
            "mpegts".into(),
            "-i".into(),
            "pipe:0".into(),
        ];

        let has_music = req.mix_music
            && req
                .music_path
                .as_ref()
                .map(|p| p.exists())
                .unwrap_or(false);
        if has_music {
            let mpath = req.music_path.as_ref().unwrap().to_string_lossy().to_string();
            let vol = (req.music_volume_pct.min(100) as f64) / 100.0;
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

        ff_args.extend([
            "-vf".into(),
            vf,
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
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "128k".into(),
            "-ar".into(),
            "44100".into(),
            "-f".into(),
            "flv".into(),
            rtmp_target,
        ]);

        let mut child = match Command::new("ffmpeg")
            .args(&ff_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                if is_tiktok_cookies {
                    end_tiktok_live_target(&tiktok, &vpn, use_vpn, &session_id, Some(&req.cookies_abs)).await;
                }
                return Err(P9xError::Internal(format!("No se pudo iniciar FFmpeg: {e}")));
            }
        };

        if let Some(stderr) = child.stderr.take() {
            let hub_err = Arc::clone(self);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        tracing::warn!("Roblox FFmpeg: {trimmed}");
                        let mut s = hub_err.state.lock().unwrap_or_else(|e| e.into_inner());
                        s.last_error = trimmed.chars().take(240).collect();
                    }
                }
            });
        }

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| P9xError::Internal("FFmpeg sin stdin".into()))?;
        let mut rx = self.tx.subscribe();
        let (stop_tx, mut stop_rx) = oneshot::channel::<()>();

        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.live = true;
            s.account_name = req.account.name.clone();
            s.last_error.clear();
        }
        self.emit_status();

        {
            let mut active = self.active_live.lock().await;
            *active = Some(ActiveLiveHandle {
                stop_tx: Some(stop_tx),
                session_id: session_id.clone(),
                cookies_path: if is_tiktok_cookies {
                    Some(cookies_str.clone())
                } else {
                    None
                },
                is_tiktok_cookies,
            });
        }

        let hub = Arc::clone(self);
        let tiktok_clone = Arc::clone(&tiktok);
        let vpn_clone = Arc::clone(&vpn);
        let sid_clone = session_id.clone();
        let cookies_clone = if is_tiktok_cookies {
            Some(req.cookies_abs.clone())
        } else {
            None
        };

        tokio::spawn(async move {
            tracing::info!("Roblox FFmpeg LIVE pipeline started (session={sid_clone})");
            loop {
                tokio::select! {
                    _ = &mut stop_rx => {
                        let _ = child.kill().await;
                        break;
                    }
                    chunk = rx.recv() => {
                        match chunk {
                            Ok(bytes) => {
                                if stdin.write_all(&bytes).await.is_err() {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
            drop(stdin);
            let status = child.wait().await;
            tracing::info!("Roblox FFmpeg LIVE pipeline exited: {:?}", status);

            if is_tiktok_cookies {
                end_tiktok_live_target(
                    &tiktok_clone,
                    &vpn_clone,
                    use_vpn,
                    &sid_clone,
                    cookies_clone.as_deref(),
                )
                .await;
            }

            {
                let mut s = hub.state.lock().unwrap_or_else(|e| e.into_inner());
                s.live = false;
            }
            hub.emit_status();
        });

        Ok(self.status_json())
    }

    pub async fn stop_live(&self, tiktok: Arc<TikTokManager>, vpn: Arc<VpnManager>, use_vpn: bool) {
        let handle = {
            let mut active = self.active_live.lock().await;
            active.take()
        };
        if let Some(mut h) = handle {
            if let Some(tx) = h.stop_tx.take() {
                let _ = tx.send(());
            }
            if h.is_tiktok_cookies {
                let cpath = h.cookies_path.map(PathBuf::from);
                end_tiktok_live_target(&tiktok, &vpn, use_vpn, &h.session_id, cpath.as_deref())
                    .await;
            }
        }
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.live = false;
        }
        self.emit_status();
    }
}
