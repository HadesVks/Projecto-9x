//! Photorealistic AI VTuber Video-State Engine (Google Flow / Veo 3) for Projecto 9x.
//! Faithful Rust port of `dance_party/vtuber_flow.py`.

use crate::canvas::{Canvas, FRAME_H, FRAME_W, FontBank};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub const VTUBER_W: u32 = FRAME_W;
pub const VTUBER_H: u32 = FRAME_H;
pub const FRAME_RGB_BYTES: usize = (VTUBER_W * VTUBER_H * 3) as usize;
pub const BLEND_FRAMES: usize = 10;

pub const VALID_STATES: &[&str] = &["idle", "listen", "wave", "talk", "happy", "hype"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VtuberStateKind {
    Idle,
    Listen,
    Wave,
    Talk,
    Happy,
    Hype,
}

impl VtuberStateKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Listen => "listen",
            Self::Wave => "wave",
            Self::Talk => "talk",
            Self::Happy => "happy",
            Self::Hype => "hype",
        }
    }

    pub fn label(self, is_en: bool) -> &'static str {
        match (self, is_en) {
            (Self::Idle, false) => "EN VIVO",
            (Self::Listen, false) => "ESCUCHANDO",
            (Self::Wave, false) => "SALUDANDO",
            (Self::Talk, false) => "HABLANDO",
            (Self::Happy, false) => "FELIZ",
            (Self::Hype, false) => "HYPE",
            (Self::Idle, true) => "LIVE",
            (Self::Listen, true) => "LISTENING",
            (Self::Wave, true) => "WAVING",
            (Self::Talk, true) => "TALKING",
            (Self::Happy, true) => "HAPPY",
            (Self::Hype, true) => "HYPE",
        }
    }

    pub fn fallbacks(self) -> &'static [VtuberStateKind] {
        match self {
            Self::Hype => &[Self::Happy, Self::Wave, Self::Talk, Self::Idle],
            Self::Happy => &[Self::Wave, Self::Talk, Self::Idle],
            Self::Wave => &[Self::Happy, Self::Talk, Self::Idle],
            Self::Talk => &[Self::Listen, Self::Idle],
            Self::Listen => &[Self::Idle, Self::Talk, Self::Wave, Self::Happy, Self::Hype],
            Self::Idle => &[Self::Listen, Self::Talk, Self::Wave, Self::Happy, Self::Hype],
        }
    }
}

const GREET_LINES_ES: &[&str] = &[
    "¡Hola {u}! ¡Qué gusto verte por aquí!",
    "¡Hey {u}! ¡Bienvenido al directo!",
    "¡Hola {u}! Ponte cómodo y escríbeme en el chat.",
    "¡Qué tal {u}! Qué bueno que llegaste.",
];

const GREET_LINES_EN: &[&str] = &[
    "Hey {u}! So glad to see you here!",
    "Hi {u}! Welcome to the stream!",
    "Hello {u}! Drop a message in chat!",
];

/// Fast fixed-point smoothstep S-curve crossfade between two RGB24 frames written in-place
/// into a pre-allocated destination buffer (zero per-frame heap allocations).
pub fn smoothstep_blend_into(prev: &[u8], curr: &[u8], step: usize, total: usize, dst: &mut [u8]) {
    let len = prev.len().min(curr.len()).min(dst.len());
    let u = (step as f32 / (total + 1) as f32).clamp(0.0, 1.0);
    let alpha = u * u * (3.0 - 2.0 * u);
    let w1 = (alpha * 256.0).round() as u16;
    let w0 = 256u16.saturating_sub(w1);
    if w1 == 0 {
        dst[..len].copy_from_slice(&prev[..len]);
        return;
    }
    if w1 >= 256 {
        dst[..len].copy_from_slice(&curr[..len]);
        return;
    }
    for i in 0..len {
        dst[i] = (((prev[i] as u16) * w0 + (curr[i] as u16) * w1) >> 8) as u8;
    }
}

/// Fast fixed-point smoothstep S-curve crossfade between two RGB24 frames.
pub fn smoothstep_blend(prev: &[u8], curr: &[u8], step: usize, total: usize) -> Vec<u8> {
    let mut out = vec![0u8; prev.len().min(curr.len())];
    smoothstep_blend_into(prev, curr, step, total, &mut out);
    out
}

/// Discover multi-variant MP4 clips (`{state}_1.mp4`, `{state}.mp4`) in a profile directory.
pub fn discover_state_clips(pdir: &Path, state: &str) -> Vec<PathBuf> {
    if !pdir.exists() {
        return Vec::new();
    }
    let prefix = format!("{}_", state.to_lowercase());
    let mut numbered: Vec<(u32, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(pdir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let low = fname.to_lowercase();
            if low.starts_with(&prefix) && low.ends_with(".mp4") {
                let num_part = &low[prefix.len()..low.len() - 4];
                if let Ok(n) = num_part.parse::<u32>()
                    && entry.metadata().map(|m| m.len() > 1024).unwrap_or(false)
                {
                    numbered.push((n, path));
                }
            }
        }
    }
    numbered.sort_by_key(|(n, _)| *n);
    let mut clips: Vec<PathBuf> = numbered.into_iter().map(|(_, p)| p).collect();
    let base = pdir.join(format!("{state}.mp4"));
    if base.is_file() && base.metadata().map(|m| m.len() > 1024).unwrap_or(false) && clips.is_empty() {
        clips.push(base);
    }
    clips
}

struct ClipStreamReader {
    path: PathBuf,
    child: Option<Child>,
    /// Pre-allocated single RGB24 buffer reused across all frames (zero per-frame allocations).
    frame_buf: Vec<u8>,
    has_frame: bool,
}

impl ClipStreamReader {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            child: None,
            frame_buf: Vec::new(),
            has_frame: false,
        }
    }

    fn ensure_proc(&mut self) {
        if self.child.is_some() {
            return;
        }
        let child = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-stream_loop",
                "-1",
                "-i",
                &self.path.to_string_lossy(),
                "-vf",
                "scale=720:1280:force_original_aspect_ratio=increase,crop=720:1280,fps=24",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "-",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        self.child = child;
    }

    fn read_frame_into(&mut self, dst: &mut [u8]) -> bool {
        self.ensure_proc();
        if let Some(child) = self.child.as_mut()
            && let Some(stdout) = child.stdout.as_mut()
        {
            if self.frame_buf.len() != FRAME_RGB_BYTES {
                self.frame_buf.resize(FRAME_RGB_BYTES, 0);
            }
            if stdout.read_exact(&mut self.frame_buf).is_ok() {
                self.has_frame = true;
                dst[..FRAME_RGB_BYTES].copy_from_slice(&self.frame_buf);
                return true;
            }
            self.close();
        }
        if self.has_frame && self.frame_buf.len() == FRAME_RGB_BYTES {
            dst[..FRAME_RGB_BYTES].copy_from_slice(&self.frame_buf);
            true
        } else {
            false
        }
    }

    fn close(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for ClipStreamReader {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Debug, Clone)]
pub struct VtuberChatItem {
    pub kind: String,
    pub user: String,
    pub text: String,
    pub ts: f64,
}

#[derive(Debug, Clone)]
pub struct VtuberBanner {
    pub user: String,
    pub text: String,
    pub until: f64,
}

/// State machine & video clip mixer for a Google Flow / Veo 3 AI VTuber.
pub struct VtuberFlowState {
    pub lang: String,
    pub profiles_dir: PathBuf,
    pub profile_id: String,
    pub profile_name: String,
    pub show_chat: bool,
    pub show_subtitles: bool,

    pub clip_variants: HashMap<VtuberStateKind, Vec<PathBuf>>,
    last_variant: HashMap<VtuberStateKind, PathBuf>,
    readers: HashMap<PathBuf, ClipStreamReader>,

    pub active_state: VtuberStateKind,
    pub active_clip_path: Option<PathBuf>,
    prev_clip_path: Option<PathBuf>,
    /// Reusable pre-allocated RGB24 buffers (zero per-frame heap allocations).
    raw_frame_buf: Vec<u8>,
    prev_frame_buf: Vec<u8>,
    has_prev_frame: bool,
    out_frame_buf: Vec<u8>,
    has_out_frame: bool,
    blend_frames_left: usize,
    blend_total: usize,

    pub state_until: f64,
    pub speech_text: String,
    pub speech_user: String,
    pub speech_until: f64,
    pub talking: bool,

    pub greet_queue: VecDeque<String>,
    recent_joins: HashMap<String, f64>,
    pub greeted_total: u64,
    pub last_greet_at: f64,
    pub welcome_banner: Option<VtuberBanner>,
    pub gift_banner: Option<VtuberBanner>,
    pub chat_feed: VecDeque<VtuberChatItem>,

    pub like_burst_count: u32,
    pub last_like_at: f64,
    pub last_like_react_at: f64,
    pub pending_sfx: Vec<(String, f32)>,
    rng: StdRng,
}

impl VtuberFlowState {
    pub fn new(profiles_dir: PathBuf, profile_id: &str, lang: &str) -> Self {
        let mut s = Self {
            lang: if lang.eq_ignore_ascii_case("en") { "en".into() } else { "es".into() },
            profiles_dir,
            profile_id: Self::sanitize_id(profile_id),
            profile_name: "VTuber IA".to_string(),
            show_chat: true,
            show_subtitles: true,
            clip_variants: HashMap::new(),
            last_variant: HashMap::new(),
            readers: HashMap::new(),
            active_state: VtuberStateKind::Idle,
            active_clip_path: None,
            prev_clip_path: None,
            raw_frame_buf: Vec::new(),
            prev_frame_buf: Vec::new(),
            has_prev_frame: false,
            out_frame_buf: Vec::new(),
            has_out_frame: false,
            blend_frames_left: 0,
            blend_total: BLEND_FRAMES,
            state_until: 0.0,
            speech_text: String::new(),
            speech_user: String::new(),
            speech_until: 0.0,
            talking: false,
            greet_queue: VecDeque::with_capacity(30),
            recent_joins: HashMap::new(),
            greeted_total: 0,
            last_greet_at: 0.0,
            welcome_banner: None,
            gift_banner: None,
            chat_feed: VecDeque::with_capacity(5),
            like_burst_count: 0,
            last_like_at: 0.0,
            last_like_react_at: 0.0,
            pending_sfx: Vec::new(),
            rng: StdRng::seed_from_u64(777),
        };
        let pid = s.profile_id.clone();
        s.load_profile(&pid);
        s
    }

    pub fn sanitize_id(raw: &str) -> String {
        let clean: String = raw
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(32)
            .collect();
        if clean.is_empty() { "default".to_string() } else { clean }
    }

    pub fn close(&mut self) {
        for (_, mut r) in self.readers.drain() {
            r.close();
        }
    }

    pub fn drain_sfx(&mut self) -> Vec<(String, f32)> {
        std::mem::take(&mut self.pending_sfx)
    }

    pub fn load_profile(&mut self, profile_id: &str) {
        let pid = Self::sanitize_id(profile_id);
        self.profile_id = pid.clone();
        let pdir = self.profiles_dir.join(&pid);
        let meta_path = pdir.join("profile.json");
        if let Ok(raw) = std::fs::read_to_string(&meta_path)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            self.profile_name = val
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(&pid)
                .chars()
                .take(24)
                .collect();
            if let Some(l) = val.get("lang").and_then(|v| v.as_str())
                && (l == "es" || l == "en")
            {
                self.lang = l.to_string();
            }
            self.show_chat = val.get("showChat").and_then(|v| v.as_bool()).unwrap_or(true);
            self.show_subtitles = val.get("showSubtitles").and_then(|v| v.as_bool()).unwrap_or(true);
        } else {
            self.profile_name = if pid == "default" { "VTuber IA".to_string() } else { pid };
        }

        self.close();
        self.clip_variants.clear();
        self.last_variant.clear();
        self.active_clip_path = None;
        self.prev_clip_path = None;
        self.has_prev_frame = false;
        self.has_out_frame = false;
        self.blend_frames_left = 0;

        for st in [
            VtuberStateKind::Idle,
            VtuberStateKind::Listen,
            VtuberStateKind::Wave,
            VtuberStateKind::Talk,
            VtuberStateKind::Happy,
            VtuberStateKind::Hype,
        ] {
            let variants = discover_state_clips(&pdir, st.as_str());
            if !variants.is_empty() {
                self.clip_variants.insert(st, variants);
            }
        }
    }

    fn resolve_clip_state(&self, desired: VtuberStateKind) -> Option<VtuberStateKind> {
        if self.clip_variants.contains_key(&desired) {
            return Some(desired);
        }
        desired
            .fallbacks()
            .iter()
            .copied()
            .find(|fb| self.clip_variants.contains_key(fb))
    }

    fn pick_variant(&mut self, state: VtuberStateKind, avoid: Option<&Path>) -> Option<PathBuf> {
        let variants = self.clip_variants.get(&state)?;
        if variants.is_empty() {
            return None;
        }
        let chosen = if variants.len() == 1 {
            variants[0].clone()
        } else {
            let last_used = avoid.or_else(|| self.last_variant.get(&state).map(|p| p.as_path()));
            let cands: Vec<&PathBuf> = variants
                .iter()
                .filter(|p| Some(p.as_path()) != last_used)
                .collect();
            let pool = if cands.is_empty() {
                variants.iter().collect::<Vec<_>>()
            } else {
                cands
            };
            pool[self.rng.gen_range(0..pool.len())].clone()
        };
        self.last_variant.insert(state, chosen.clone());
        Some(chosen)
    }

    /// Number of currently live clip decoders (guaranteed <= 2: active + transition).
    pub fn active_reader_count(&self) -> usize {
        self.readers.len()
    }

    /// Prunes decoder processes so ONLY the active clip (and optionally the previous clip
    /// during crossfade) stays alive — at most 2 FFmpeg decoders instead of 5+.
    fn prune_readers(&mut self) {
        let keep_active = self.active_clip_path.clone();
        let keep_prev = if self.blend_frames_left > 0 {
            self.prev_clip_path.clone()
        } else {
            self.prev_clip_path = None;
            None
        };
        let to_remove: Vec<PathBuf> = self
            .readers
            .keys()
            .filter(|p| Some(*p) != keep_active.as_ref() && Some(*p) != keep_prev.as_ref())
            .cloned()
            .collect();
        for path in to_remove {
            if let Some(mut r) = self.readers.remove(&path) {
                r.close();
            }
        }
    }

    pub fn switch_state(&mut self, desired: VtuberStateKind, now: f64, duration: f64) {
        if desired == self.active_state && self.active_clip_path.is_some() {
            self.state_until = self.state_until.max(now + duration);
            self.prune_readers();
            return;
        }
        self.state_until = now + duration;
        if let Some(resolved) = self.resolve_clip_state(desired)
            && let Some(next_path) = self.pick_variant(resolved, None)
            && self.active_clip_path.as_ref() != Some(&next_path)
        {
            self.prev_clip_path = self.active_clip_path.clone();
            if self.has_out_frame && self.out_frame_buf.len() == FRAME_RGB_BYTES {
                if self.prev_frame_buf.len() != FRAME_RGB_BYTES {
                    self.prev_frame_buf.resize(FRAME_RGB_BYTES, 0);
                }
                self.prev_frame_buf.copy_from_slice(&self.out_frame_buf);
                self.has_prev_frame = true;
                self.blend_total = BLEND_FRAMES;
                self.blend_frames_left = BLEND_FRAMES;
            }
            self.active_clip_path = Some(next_path);
            self.prune_readers();
        }
        self.active_state = desired;
    }

    fn push_chat(&mut self, kind: &str, user: &str, text: String, now: f64) {
        if self.chat_feed.len() >= 5 {
            self.chat_feed.pop_back();
        }
        self.chat_feed.push_front(VtuberChatItem {
            kind: kind.to_string(),
            user: user.to_string(),
            text,
            ts: now,
        });
    }

    pub fn handle_member(&mut self, user: &str, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "amigo".to_string() } else { clean_u };
        self.greeted_total += 1;
        let msg = if self.lang == "en" { "Joined the LIVE!" } else { "¡Entró al LIVE!" };
        self.welcome_banner = Some(VtuberBanner {
            user: clean_u.clone(),
            text: msg.to_string(),
            until: now + 3.6,
        });
        self.push_chat("join", &clean_u, msg.to_string(), now);

        let key = clean_u.to_lowercase();
        let last = self.recent_joins.get(&key).copied().unwrap_or(-999.0);
        if (now - last) >= 15.0 {
            self.recent_joins.insert(key, now);
            if !self.greet_queue.contains(&clean_u) {
                if self.greet_queue.len() >= 30 {
                    self.greet_queue.pop_front();
                }
                self.greet_queue.push_back(clean_u);
            }
        }
        self.pending_sfx.push(("member_join".to_string(), 0.42));
    }

    pub fn handle_chat(&mut self, user: &str, text: &str, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "viewer".to_string() } else { clean_u };
        let clean_t: String = text.trim().chars().take(76).collect();
        if clean_t.is_empty() {
            return;
        }
        self.push_chat("chat", &clean_u, clean_t, now);
        if !matches!(self.active_state, VtuberStateKind::Hype | VtuberStateKind::Happy) && !self.talking {
            self.switch_state(VtuberStateKind::Listen, now, 4.5);
        }
    }

    pub fn handle_speech(&mut self, user: &str, text: &str, duration: f64, mood: &str, now: f64) {
        let clean_t: String = text.trim().chars().take(160).collect();
        if clean_t.is_empty() {
            return;
        }
        let dur = duration.clamp(1.8, 14.0);
        self.speech_user = user.trim().trim_start_matches('@').chars().take(20).collect();
        self.speech_text = clean_t;
        self.speech_until = now + dur;
        self.talking = true;
        let desired = match mood {
            "member" => VtuberStateKind::Wave,
            "follow" => VtuberStateKind::Happy,
            "gift" => VtuberStateKind::Hype,
            _ => VtuberStateKind::Talk,
        };
        self.switch_state(desired, now, dur);
    }

    pub fn handle_like(&mut self, _user: &str, count: u32, now: f64) {
        let cnt = count.max(1);
        if (now - self.last_like_at) > 4.0 {
            self.like_burst_count = 0;
        }
        self.last_like_at = now;
        self.like_burst_count += cnt;
        if (self.like_burst_count >= 15 || cnt >= 10)
            && (now - self.last_like_react_at) >= 8.0
            && !self.talking
        {
            self.last_like_react_at = now;
            self.like_burst_count = 0;
            self.switch_state(VtuberStateKind::Happy, now, 3.2);
            self.pending_sfx.push(("like_boost".to_string(), 0.50));
        }
    }

    pub fn handle_follow(&mut self, user: &str, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "amigo".to_string() } else { clean_u };
        let msg = if self.lang == "en" { "Followed!" } else { "¡Nuevo seguidor!" };
        self.push_chat("follow", &clean_u, msg.to_string(), now);
        self.switch_state(VtuberStateKind::Happy, now, 3.8);
        self.pending_sfx.push(("victory".to_string(), 0.50));
    }

    pub fn handle_gift(&mut self, user: &str, gift_name: &str, coins: u32, repeat: u32, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "VIP".to_string() } else { clean_u };
        let total = coins.max(1).saturating_mul(repeat.max(1));
        let txt = format!("{} ({} coins)", gift_name.chars().take(20).collect::<String>(), total);
        self.gift_banner = Some(VtuberBanner {
            user: clean_u.clone(),
            text: txt.clone(),
            until: now + 4.5,
        });
        self.push_chat("gift", &clean_u, txt, now);
        let st = if total >= 20 { VtuberStateKind::Hype } else { VtuberStateKind::Happy };
        self.switch_state(st, now, 4.5);
        self.pending_sfx.push(("combo_chime".to_string(), 0.72));
    }

    pub fn tick(&mut self, now: f64) {
        self.talking = now < self.speech_until;
        if self.active_state != VtuberStateKind::Idle && now > self.state_until && !self.talking {
            self.switch_state(VtuberStateKind::Idle, now, 8.0);
        }
        if !self.greet_queue.is_empty() && !self.talking && (now - self.last_greet_at) >= 3.0
            && let Some(uname) = self.greet_queue.pop_front()
        {
            self.last_greet_at = now;
            let pool = if self.lang == "en" { GREET_LINES_EN } else { GREET_LINES_ES };
            let tpl = pool[self.rng.gen_range(0..pool.len())];
            let line = tpl.replace("{u}", &uname);
            self.handle_speech(&uname, &line, 3.2, "member", now);
        }
    }

    fn next_video_frame(&mut self) -> Option<&[u8]> {
        let path = self.active_clip_path.clone()?;
        self.prune_readers();
        if self.raw_frame_buf.len() != FRAME_RGB_BYTES {
            self.raw_frame_buf.resize(FRAME_RGB_BYTES, 0);
        }
        if self.out_frame_buf.len() != FRAME_RGB_BYTES {
            self.out_frame_buf.resize(FRAME_RGB_BYTES, 0);
        }

        let reader = self
            .readers
            .entry(path.clone())
            .or_insert_with(|| ClipStreamReader::new(path));
        if !reader.read_frame_into(&mut self.raw_frame_buf) {
            return None;
        }

        if self.blend_frames_left > 0 && self.has_prev_frame && self.prev_frame_buf.len() == FRAME_RGB_BYTES {
            let step = self.blend_total.saturating_sub(self.blend_frames_left) + 1;
            self.blend_frames_left -= 1;
            smoothstep_blend_into(
                &self.prev_frame_buf,
                &self.raw_frame_buf,
                step,
                self.blend_total,
                &mut self.out_frame_buf,
            );
            if self.blend_frames_left == 0 {
                self.prune_readers();
            }
        } else {
            self.blend_frames_left = 0;
            self.out_frame_buf.copy_from_slice(&self.raw_frame_buf);
            if self.prev_clip_path.is_some() {
                self.prune_readers();
            }
        }
        self.has_out_frame = true;
        Some(&self.out_frame_buf)
    }
}

/// Render a 720x1280 VTuber Flow frame (decoded clip or animated studio placeholder + HUD).
pub fn render_vtuber_frame(
    canvas: &mut Canvas,
    state: &mut VtuberFlowState,
    now: f64,
    fonts: &FontBank,
) {
    let w = VTUBER_W as f32;
    let h = VTUBER_H as f32;
    let is_en = state.lang == "en";

    if let Some(rgb) = state.next_video_frame() {
        canvas.copy_rgb24_fullscreen(rgb);
    } else {
        // Stylized studio backdrop placeholder when MP4 clips are not on disk
        let t = now as f32;
        canvas.fill_vertical_gradient(0.0, 0.0, w, h, (18, 16, 38, 255), (36, 22, 64, 255));
        let pulse = 1.0 + (t * 2.2).sin() * 0.06;
        canvas.fill_circle(w * 0.5, h * 0.44, 190.0 * pulse, (168, 85, 247, 55));
        canvas.fill_circle(w * 0.5, h * 0.44, 130.0 * pulse, (56, 189, 248, 70));
        canvas.draw_centered_text(
            fonts,
            &state.profile_name,
            w * 0.5,
            h * 0.42,
            34.0,
            (255, 255, 255, 255),
            (12, 12, 24, 220),
            2.0,
            true,
        );
        canvas.draw_centered_text(
            fonts,
            state.active_state.label(is_en),
            w * 0.5,
            h * 0.48,
            20.0,
            (56, 189, 248, 255),
            (0, 0, 0, 200),
            1.5,
            true,
        );
    }

    // Top-left live state pill
    canvas.fill_rounded_rect(18.0, 20.0, 220.0, 42.0, 21.0, (14, 18, 30, 200));
    canvas.stroke_rounded_rect(18.0, 20.0, 220.0, 42.0, 21.0, 2.0, (236, 72, 153, 230));
    canvas.fill_circle(38.0, 41.0, 7.0, (239, 68, 68, 255));
    let badge = format!("{} • {}", state.profile_name.chars().take(10).collect::<String>(), state.active_state.label(is_en));
    canvas.draw_text(fonts, &badge, 54.0, 31.0, 15.0, (255, 255, 255, 255), true);

    // Welcome or Gift banner
    if let Some(gb) = &state.gift_banner
        && now < gb.until
    {
        canvas.fill_rounded_rect(36.0, 82.0, w - 72.0, 56.0, 14.0, (28, 16, 48, 225));
        canvas.stroke_rounded_rect(36.0, 82.0, w - 72.0, 56.0, 14.0, 2.0, (250, 204, 21, 240));
        let txt = format!("@{} • {}", gb.user, gb.text);
        canvas.draw_centered_text(fonts, &txt, w * 0.5, 98.0, 18.0, (250, 204, 21, 255), (0, 0, 0, 220), 1.5, true);
    } else if let Some(wb) = &state.welcome_banner
        && now < wb.until
    {
        canvas.fill_rounded_rect(36.0, 82.0, w - 72.0, 46.0, 12.0, (14, 24, 44, 210));
        let txt = format!("@{} {}", wb.user, wb.text);
        canvas.draw_centered_text(fonts, &txt, w * 0.5, 95.0, 17.0, (56, 189, 248, 255), (0, 0, 0, 200), 1.0, true);
    }

    // Subtitles bar
    if state.show_subtitles && state.talking && !state.speech_text.is_empty() {
        let lines = fonts.wrap_text(&state.speech_text, 22.0, w - 84.0, 3, true);
        let box_h = 28.0 + (lines.len() as f32) * 30.0;
        let box_y = h - 340.0 - box_h;
        canvas.fill_rounded_rect(26.0, box_y, w - 52.0, box_h, 16.0, (12, 14, 24, 215));
        canvas.stroke_rounded_rect(26.0, box_y, w - 52.0, box_h, 16.0, 2.0, (56, 189, 248, 210));
        for (i, line) in lines.iter().enumerate() {
            canvas.draw_centered_text(
                fonts,
                line,
                w * 0.5,
                box_y + 14.0 + (i as f32) * 30.0,
                22.0,
                (255, 255, 255, 255),
                (0, 0, 0, 220),
                1.5,
                true,
            );
        }
    }

    // Chat feed
    if state.show_chat {
        let feed_y = h - 220.0;
        for (idx, item) in state.chat_feed.iter().take(4).enumerate() {
            let y = feed_y + (idx as f32) * 38.0;
            canvas.fill_rounded_rect(18.0, y, 420.0, 32.0, 10.0, (12, 16, 26, 180));
            let line = format!("@{}: {}", item.user, item.text);
            let clipped: String = line.chars().take(40).collect();
            canvas.draw_text(fonts, &clipped, 28.0, y + 7.0, 15.0, (245, 248, 255, 255), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothstep_blend_into_reuses_destination_buffer_accurately() {
        let prev = vec![0u8; 16];
        let curr = vec![200u8; 16];
        let mut dst = vec![99u8; 16];

        smoothstep_blend_into(&prev, &curr, 0, 10, &mut dst);
        assert_eq!(dst, prev);

        smoothstep_blend_into(&prev, &curr, 5, 9, &mut dst);
        assert!(dst.iter().all(|&b| (90..=110).contains(&b)));

        smoothstep_blend_into(&prev, &curr, 11, 10, &mut dst);
        assert_eq!(dst, curr);
    }

    #[test]
    fn vtuber_prunes_readers_to_at_most_two_across_all_state_switches() {
        let mut st = VtuberFlowState::new(PathBuf::from("/nonexistent"), "default", "es");
        let states = [
            VtuberStateKind::Idle,
            VtuberStateKind::Listen,
            VtuberStateKind::Wave,
            VtuberStateKind::Talk,
            VtuberStateKind::Happy,
            VtuberStateKind::Hype,
        ];
        for s in states {
            let p = PathBuf::from(format!("/tmp/mock_{}.mp4", s.as_str()));
            st.clip_variants.insert(s, vec![p.clone()]);
            // Pre-populate reader entries (no subprocess spawned) to simulate 6 cached decoders.
            st.readers.insert(p, ClipStreamReader::new(PathBuf::from("/tmp/none")));
        }
        // Seed a rendered frame so switch_state activates crossfade blending.
        st.out_frame_buf = vec![128u8; FRAME_RGB_BYTES];
        st.has_out_frame = true;

        let mut t = 1.0;
        for s in states {
            t += 1.0;
            st.switch_state(s, t, 4.0);
            assert!(
                st.active_reader_count() <= 2,
                "active readers must stay <= 2 during transition, got {}",
                st.active_reader_count()
            );
        }
        // Once transition completes, pruning leaves at most 1 active decoder.
        st.blend_frames_left = 0;
        st.prune_readers();
        assert!(
            st.active_reader_count() <= 1,
            "steady state must keep <= 1 decoder, got {}",
            st.active_reader_count()
        );
    }
}
