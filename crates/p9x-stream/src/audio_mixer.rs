use p9x_core::P9xResult;
use rand::Rng;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};
use tokio::sync::Notify;

pub const SAMPLE_RATE: u32 = 44_100;
pub const CHANNELS: usize = 2;
pub const BYTES_PER_SAMPLE: usize = 2;
pub const TICK_MS: u64 = 20;
pub const BYTES_PER_TICK: usize = (SAMPLE_RATE as usize * CHANNELS * BYTES_PER_SAMPLE * TICK_MS as usize) / 1000; // 3528
pub const HIGH_WATER_BYTES: usize = 176_400; // 1.0s PCM
pub const LOW_WATER_BYTES: usize = 44_100;   // 0.25s PCM

/// Smooth rational soft-clipping matching `live_audio_mixer.js::softClipInt16`.
#[inline]
pub fn soft_clip_i16(sample: f32) -> i16 {
    let abs = sample.abs();
    if abs <= 26_214.0 {
        return sample.round() as i16;
    }
    let excess = (abs - 26_214.0) / 6_553.0;
    let shaped = 26_214.0 + 6_553.0 * (excess / (1.0 + excess));
    let out = shaped.round().min(32_767.0) as i16;
    if sample < 0.0 { -out } else { out }
}

pub fn sfx_duck_gain(name: &str) -> f32 {
    match name {
        "nuke_boom" => 0.50,
        "victory" => 0.52,
        "nova_blast" => 0.58,
        "burst_finish" => 0.62,
        "nuke_siren" => 0.64,
        "titan" => 0.66,
        "alarm_comeback" => 0.70,
        "ring_out" => 0.74,
        "explosion" => 0.76,
        "heli_deploy" | "x_dash" => 0.78,
        "bey_launch" => 0.80,
        "shield_up" | "missile" => 0.84,
        "cannon" | "laser" | "clash" | "combo_chime" => 0.86,
        "like_boost" | "countdown_tick" => 0.92,
        "member_join" => 0.94,
        _ => 0.88,
    }
}

/// Parses raw 16-bit PCM payload from a RIFF WAV file.
pub fn read_wav_pcm16(path: &Path) -> Option<Vec<u8>> {
    let raw = fs::read(path).ok()?;
    if raw.len() < 44 {
        return None;
    }
    let mut data_start = 44usize;
    let mut data_len = raw.len().saturating_sub(44);
    if &raw[0..4] == b"RIFF" {
        let mut pos = 12usize;
        while pos + 8 <= raw.len() {
            let tag = &raw[pos..pos + 4];
            let sz = u32::from_le_bytes([raw[pos + 4], raw[pos + 5], raw[pos + 6], raw[pos + 7]]) as usize;
            if tag == b"data" {
                data_start = pos + 8;
                data_len = sz.min(raw.len().saturating_sub(data_start));
                break;
            }
            pos += 8 + sz + (sz % 2);
        }
    }
    let aligned_len = data_len & !3;
    if aligned_len < 4 || data_start + aligned_len > raw.len() {
        return None;
    }
    Some(raw[data_start..data_start + aligned_len].to_vec())
}

/// Mixes `bgm` (scaled by `bgm_gain`) and one or more active overlay slices into `out` (stereo i16 LE).
pub fn mix_pcm16_frame(bgm: &[u8], bgm_gain: f32, overlays: &[(&[u8], f32)], out: &mut [u8]) {
    let samples = out.len() / 2;
    for i in 0..samples {
        let off = i * 2;
        let bgm_s = if off + 1 < bgm.len() {
            i16::from_le_bytes([bgm[off], bgm[off + 1]]) as f32 * bgm_gain
        } else {
            0.0
        };
        let mut acc = bgm_s;
        for (ov, gain) in overlays {
            if off + 1 < ov.len() {
                acc += i16::from_le_bytes([ov[off], ov[off + 1]]) as f32 * *gain;
            }
        }
        let clipped = soft_clip_i16(acc);
        let bytes = clipped.to_le_bytes();
        out[off] = bytes[0];
        out[off + 1] = bytes[1];
    }
}

struct ActiveSfx {
    pcm: Arc<Vec<u8>>,
    offset: usize,
    gain: f32,
    duck_bgm: f32,
}

struct MixerState {
    bgm_queue: VecDeque<u8>,
    tts_queue: VecDeque<u8>,
    active_sfx: Vec<ActiveSfx>,
    bgm_volume: f32,
    tts_duck: f32,
    paused: bool,
    sfx_cache: HashMap<String, Vec<Arc<Vec<u8>>>>,
    sfx_last_idx: HashMap<String, usize>,
}

/// Real-time 44.1kHz stereo PCM16 audio mixer for BGM + TTS + War SFX.
/// Mirrors `live_audio_mixer.js::LiveAudioMixer`.
pub struct LiveAudioMixer {
    sfx_dir: PathBuf,
    state: Arc<Mutex<MixerState>>,
    stop_notify: Arc<Notify>,
    decoder_child: Mutex<Option<Child>>,
}

impl LiveAudioMixer {
    pub fn new(sfx_dir: PathBuf) -> Self {
        Self {
            sfx_dir,
            state: Arc::new(Mutex::new(MixerState {
                bgm_queue: VecDeque::with_capacity(HIGH_WATER_BYTES),
                tts_queue: VecDeque::with_capacity(HIGH_WATER_BYTES),
                active_sfx: Vec::new(),
                bgm_volume: 0.72,
                tts_duck: 0.35,
                paused: false,
                sfx_cache: HashMap::new(),
                sfx_last_idx: HashMap::new(),
            })),
            stop_notify: Arc::new(Notify::new()),
            decoder_child: Mutex::new(None),
        }
    }

    pub fn set_bgm_volume(&self, volume: f32) {
        if let Ok(mut g) = self.state.lock() {
            g.bgm_volume = volume.clamp(0.0, 1.5);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        if let Ok(mut g) = self.state.lock() {
            g.paused = paused;
        }
    }

    pub fn push_tts_pcm(&self, pcm: &[u8]) {
        if let Ok(mut g) = self.state.lock() {
            g.tts_queue.extend(pcm.iter().copied());
        }
    }

    pub fn trigger_sfx(&self, name: &str, gain: f32) -> bool {
        let safe: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<String>()
            .to_ascii_lowercase();
        if safe.is_empty() {
            return false;
        }
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        if !g.sfx_cache.contains_key(&safe) {
            let mut list = Vec::new();
            if let Some(base) = read_wav_pcm16(&self.sfx_dir.join(format!("{safe}.wav"))) {
                list.push(Arc::new(base));
            }
            for idx in 1..=4 {
                if let Some(v) = read_wav_pcm16(&self.sfx_dir.join(format!("{safe}_{idx}.wav"))) {
                    list.push(Arc::new(v));
                } else {
                    break;
                }
            }
            g.sfx_cache.insert(safe.clone(), list);
        }
        let variants = g.sfx_cache.get(&safe).cloned().unwrap_or_default();
        if variants.is_empty() {
            return false;
        }
        let idx = if variants.len() == 1 {
            0
        } else {
            let prev = g.sfx_last_idx.get(&safe).copied();
            let mut pick = rand::thread_rng().gen_range(0..variants.len());
            if Some(pick) == prev {
                pick = (pick + 1) % variants.len();
            }
            g.sfx_last_idx.insert(safe.clone(), pick);
            pick
        };
        g.active_sfx.push(ActiveSfx {
            pcm: variants[idx].clone(),
            offset: 0,
            gain: gain.clamp(0.05, 1.5),
            duck_bgm: sfx_duck_gain(&safe),
        });
        true
    }

    /// Generates one 20ms stereo PCM16 frame (`BYTES_PER_TICK` = 3528 bytes).
    pub fn render_tick_frame(&self) -> Vec<u8> {
        let mut out = vec![0u8; BYTES_PER_TICK];
        let Ok(mut g) = self.state.lock() else {
            return out;
        };

        let mut bgm = vec![0u8; BYTES_PER_TICK];
        if !g.paused {
            let take = g.bgm_queue.len().min(BYTES_PER_TICK);
            for b in bgm.iter_mut().take(take) {
                *b = g.bgm_queue.pop_front().unwrap_or(0);
            }
        }

        let mut tts = Vec::new();
        let has_tts = !g.tts_queue.is_empty();
        if has_tts {
            tts.resize(BYTES_PER_TICK, 0);
            let take = g.tts_queue.len().min(BYTES_PER_TICK);
            for b in tts.iter_mut().take(take) {
                *b = g.tts_queue.pop_front().unwrap_or(0);
            }
        }

        let mut duck = 1.0f32;
        if has_tts {
            duck = duck.min(g.tts_duck);
        }

        let mut sfx_slices: Vec<(Vec<u8>, f32)> = Vec::new();
        let mut i = 0;
        while i < g.active_sfx.len() {
            let s = &mut g.active_sfx[i];
            duck = duck.min(s.duck_bgm);
            let end = (s.offset + BYTES_PER_TICK).min(s.pcm.len());
            let mut chunk = vec![0u8; BYTES_PER_TICK];
            let len = end.saturating_sub(s.offset);
            chunk[..len].copy_from_slice(&s.pcm[s.offset..end]);
            sfx_slices.push((chunk, s.gain));
            s.offset = end;
            if s.offset >= s.pcm.len() {
                g.active_sfx.remove(i);
            } else {
                i += 1;
            }
        }

        let mut overlays: Vec<(&[u8], f32)> = Vec::new();
        if has_tts {
            overlays.push((&tts, 1.0));
        }
        for (chunk, gain) in &sfx_slices {
            overlays.push((chunk.as_slice(), *gain));
        }

        mix_pcm16_frame(&bgm, g.bgm_volume * duck, &overlays, &mut out);
        out
    }

    /// Starts decoding a looping BGM track via FFmpeg into `bgm_queue`.
    pub fn start_bgm_track(&self, track_path: &Path) -> P9xResult<()> {
        let mut child = Command::new("ffmpeg")
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-stream_loop",
                "-1",
                "-i",
                &track_path.to_string_lossy(),
                "-f",
                "s16le",
                "-acodec",
                "pcm_s16le",
                "-ar",
                "44100",
                "-ac",
                "2",
                "pipe:1",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()?;

        if let Some(mut stdout) = child.stdout.take() {
            let state = self.state.clone();
            let stop = self.stop_notify.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncReadExt;
                let mut buf = [0u8; 7056];
                loop {
                    tokio::select! {
                        _ = stop.notified() => break,
                        res = stdout.read(&mut buf) => {
                            match res {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    loop {
                                        let len = state.lock().map(|g| g.bgm_queue.len()).unwrap_or(HIGH_WATER_BYTES);
                                        if len < HIGH_WATER_BYTES {
                                            break;
                                        }
                                        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                                    }
                                    if let Ok(mut g) = state.lock() {
                                        g.bgm_queue.extend(&buf[..n]);
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }
        if let Ok(mut g) = self.decoder_child.lock() {
            if let Some(mut prev) = g.take() {
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        let _ = prev.kill().await;
                        let _ = prev.wait().await;
                    });
                } else {
                    let _ = prev.start_kill();
                }
            }
            *g = Some(child);
        }
        Ok(())
    }

    /// Pumps mixed 20ms PCM frames into a destination async writer (e.g. FFmpeg audio pipe).
    pub fn spawn_output_pump<W: AsyncWriteExt + Unpin + Send + 'static>(
        self: &Arc<Self>,
        mut writer: W,
    ) {
        let mixer = self.clone();
        let stop = self.stop_notify.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(TICK_MS));
            loop {
                tokio::select! {
                    _ = stop.notified() => break,
                    _ = interval.tick() => {
                        let frame = mixer.render_tick_frame();
                        if writer.write_all(&frame).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }

    pub fn stop(&self) {
        self.stop_notify.notify_waiters();
        if let Ok(mut g) = self.decoder_child.lock()
            && let Some(mut c) = g.take()
        {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = c.kill().await;
                    let _ = c.wait().await;
                });
            } else {
                let _ = c.start_kill();
            }
        }
    }
}
