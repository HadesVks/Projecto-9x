//! Real-time Dance Party / 3D War / Beyblade / Goku / VTuber Worker Loop & World State.
//! Faithful Rust port of `dance_party/dance_worker.py` piping raw 720x1280 RGBA frames
//! directly to FFmpeg stdin with zero Python/PIL/IPC overhead.

use crate::canvas::{Canvas, FRAME_H, FRAME_W, FontBank, Rgb};
use crate::goku_host::{GokuHostState, render_goku_frame};
use crate::vtuber_flow::{VtuberFlowState, render_vtuber_frame};
use crate::war_engine::{
    BEYBLADE_PALETTE_255, CYAN_255, DanceSignal, GOLD_255, GREEN_255,
    WarBattlefield3D, normalize_gift_hud_mode, normalize_gift_hud_pos, sanitize_gift_labels,
};
use crate::war_renderer_3d::{DrawInstance, InstanceKind, Vec3, WarRenderer3D, spinner_bowl_height};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

fn shared_fonts() -> &'static FontBank {
    static CACHED_FONTS: OnceLock<FontBank> = OnceLock::new();
    CACHED_FONTS.get_or_init(FontBank::load_system)
}

pub const DANCE_W: u32 = FRAME_W;
pub const DANCE_H: u32 = FRAME_H;
pub const DANCE_FRAME_BYTES: usize = (DANCE_W * DANCE_H * 4) as usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DanceStyle {
    FactionWar,
    ArenaRoyale,
    KingDuel,
    SpinnerClash,
    ClubPlaza,
    GokuLive,
    VtuberFlow,
}

impl DanceStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FactionWar => "faction_war",
            Self::ArenaRoyale => "arena_royale",
            Self::KingDuel => "king_duel",
            Self::SpinnerClash => "spinner_clash",
            Self::ClubPlaza => "club_plaza",
            Self::GokuLive => "goku_live",
            Self::VtuberFlow => "vtuber_flow",
        }
    }

    pub fn is_war_3d(self) -> bool {
        matches!(
            self,
            Self::FactionWar | Self::ArenaRoyale | Self::KingDuel | Self::SpinnerClash
        )
    }
}

/// Resolve raw style string + legacy aliases identically to `stream_engine.js` & `dance_worker.py`.
pub fn resolve_dance_style(raw: &str, fallback: DanceStyle) -> DanceStyle {
    match raw.trim().to_lowercase().as_str() {
        "faction_war" | "team_battle" | "base_war" | "war" => DanceStyle::FactionWar,
        "arena_royale" | "boss_raid" => DanceStyle::ArenaRoyale,
        "king_duel" => DanceStyle::KingDuel,
        "spinner_clash" | "vip_race" => DanceStyle::SpinnerClash,
        "club_plaza" => DanceStyle::ClubPlaza,
        "goku_live" | "goku" | "goku_chat" => DanceStyle::GokuLive,
        "vtuber_flow" | "vtuber" | "flow" => DanceStyle::VtuberFlow,
        _ => fallback,
    }
}

/// Configuration for launching a `DanceWorldState` / `spawn_dance_worker`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DanceConfig {
    pub fps: u32,
    pub lang: String,
    pub style: DanceStyle,
    pub goal_coins: u32,
    pub ambient_bots: bool,
    pub team_a: String,
    pub team_b: String,
    pub gift_hud_mode: String,
    pub gift_hud_pos: String,
    pub gift_hud_title: String,
    pub gift_labels: HashMap<String, String>,
    pub vtuber_profile: String,
    pub sfx_enabled: bool,
    pub vtuber_profiles_dir: PathBuf,
}

impl Default for DanceConfig {
    fn default() -> Self {
        Self {
            fps: 24,
            lang: "es".to_string(),
            style: DanceStyle::FactionWar,
            goal_coins: 500,
            ambient_bots: true,
            team_a: String::new(),
            team_b: String::new(),
            gift_hud_mode: "floating".to_string(),
            gift_hud_pos: "bottom_right".to_string(),
            gift_hud_title: String::new(),
            gift_labels: HashMap::new(),
            vtuber_profile: "default".to_string(),
            sfx_enabled: true,
            vtuber_profiles_dir: PathBuf::from("/home/hades/Proyectos/Projecto-9x/dance_party/vtuber_profiles"),
        }
    }
}

/// Inbound JSON IPC control & TikTok Live events matching `stream_engine.js::sendDanceEvent`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DanceEvent {
    Style {
        style: String,
    },
    VtuberProfile {
        profile: String,
    },
    VtuberSpeech {
        #[serde(default)]
        user: String,
        text: String,
        #[serde(default = "default_speech_dur")]
        duration: f64,
        #[serde(default = "default_mood")]
        mood: String,
    },
    GokuSpeech {
        #[serde(default)]
        user: String,
        text: String,
        #[serde(default = "default_speech_dur")]
        duration: f64,
        #[serde(default = "default_mood")]
        mood: String,
    },
    Hud {
        #[serde(rename = "giftHudMode", alias = "mode")]
        gift_hud_mode: Option<String>,
        #[serde(rename = "giftHudPos", alias = "pos")]
        gift_hud_pos: Option<String>,
        #[serde(rename = "giftHudTitle")]
        gift_hud_title: Option<String>,
        #[serde(rename = "giftLabels")]
        gift_labels: Option<HashMap<String, String>>,
    },
    Teams {
        #[serde(rename = "teamA")]
        team_a: Option<String>,
        #[serde(rename = "teamB")]
        team_b: Option<String>,
    },
    Goal {
        target: u32,
        #[serde(default)]
        reset: bool,
    },
    Viewers {
        count: u32,
    },
    Ticker {
        text: String,
    },
    Member {
        #[serde(default, alias = "nickname")]
        user: String,
    },
    Follow {
        #[serde(default, alias = "nickname")]
        user: String,
    },
    Chat {
        #[serde(default, alias = "nickname")]
        user: String,
        #[serde(default)]
        text: String,
    },
    Like {
        #[serde(default, alias = "nickname")]
        user: String,
        #[serde(default = "default_one")]
        count: u32,
    },
    Gift {
        #[serde(default, alias = "nickname")]
        user: String,
        #[serde(rename = "giftName", default)]
        gift_name: String,
        #[serde(default = "default_one")]
        coins: u32,
        #[serde(rename = "repeatCount", default = "default_one")]
        repeat_count: u32,
    },
}

fn default_speech_dur() -> f64 {
    3.6
}
fn default_mood() -> String {
    "chat".to_string()
}
fn default_one() -> u32 {
    1
}

impl DanceEvent {
    pub fn from_json_line(line: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(line.trim())
    }
}

#[derive(Debug, Clone)]
pub struct ArenaFighter {
    pub user: String,
    pub x: f32,
    pub z: f32,
    pub vx: f32,
    pub vz: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub rpm: f32,
    pub kills: u32,
    pub color: Rgb,
    pub scale: f32,
    pub is_king: bool,
    pub is_bot: bool,
    pub shield_until: f64,
    pub turbo_until: f64,
    pub alive: bool,
}

#[derive(Debug, Clone)]
pub struct ClubDancer {
    pub user: String,
    pub score: u32,
    pub color: Rgb,
    pub vip: bool,
    pub gold: bool,
    pub shield_power: u32,
    pub turbo_until: f64,
}

/// Unified multi-mode world state managing all 7 Dance/War/Goku/VTuber styles.
pub struct DanceWorldState {
    pub lang: String,
    pub style: DanceStyle,
    pub goal_coins: u32,
    pub goal_target: u32,
    pub live_viewers: u32,
    pub custom_ticker: String,

    pub gift_hud_mode: String,
    pub gift_hud_pos: String,
    pub gift_hud_title: String,
    pub gift_labels: HashMap<String, String>,

    pub hype: f32,
    pub fever_until: f64,
    pub round_start: f64,
    pub storm_radius: f32,

    pub donor_totals: HashMap<String, u32>,
    pub total_likes_by_user: HashMap<String, u32>,

    pub war3d: WarBattlefield3D,
    pub goku: GokuHostState,
    pub vtuber: VtuberFlowState,

    pub fighters: Vec<ArenaFighter>,
    pub king: Option<ClubDancer>,
    pub king_shield_until: f64,
    pub dj: Option<ClubDancer>,
    pub ring_dancers: Vec<ClubDancer>,

    pub signals: Vec<DanceSignal>,
    rng: StdRng,
}

impl DanceWorldState {
    pub fn new(cfg: &DanceConfig, now: f64) -> Self {
        let lang = if cfg.lang.eq_ignore_ascii_case("en") { "en" } else { "es" };
        let war3d = WarBattlefield3D::new(lang, &cfg.team_a, &cfg.team_b, cfg.ambient_bots, now);
        let goku = GokuHostState::new(lang);
        let vtuber = VtuberFlowState::new(cfg.vtuber_profiles_dir.clone(), &cfg.vtuber_profile, lang);
        let mut s = Self {
            lang: lang.to_string(),
            style: cfg.style,
            goal_coins: 0,
            goal_target: cfg.goal_coins.clamp(100, 50_000),
            live_viewers: 0,
            custom_ticker: String::new(),
            gift_hud_mode: normalize_gift_hud_mode(&cfg.gift_hud_mode),
            gift_hud_pos: normalize_gift_hud_pos(&cfg.gift_hud_pos),
            gift_hud_title: cfg.gift_hud_title.trim().chars().take(24).collect(),
            gift_labels: sanitize_gift_labels(&cfg.gift_labels),
            hype: 15.0,
            fever_until: -999.0,
            round_start: now,
            storm_radius: 6.4,
            donor_totals: HashMap::new(),
            total_likes_by_user: HashMap::new(),
            war3d,
            goku,
            vtuber,
            fighters: Vec::with_capacity(24),
            king: Some(ClubDancer {
                user: "@king_bot".to_string(),
                score: 50,
                color: GOLD_255,
                vip: true,
                gold: true,
                shield_power: 100,
                turbo_until: -999.0,
            }),
            king_shield_until: -999.0,
            dj: Some(ClubDancer {
                user: "@dj_hades".to_string(),
                score: 20,
                color: CYAN_255,
                vip: true,
                gold: false,
                shield_power: 0,
                turbo_until: -999.0,
            }),
            ring_dancers: Vec::with_capacity(12),
            signals: Vec::new(),
            rng: StdRng::seed_from_u64(2026),
        };
        if cfg.ambient_bots {
            s.seed_arena_fighters();
        }
        s
    }

    fn seed_arena_fighters(&mut self) {
        self.fighters.clear();
        for i in 0..8 {
            let ang = (i as f32 / 8.0) * TAU;
            let r = 3.2;
            self.fighters.push(ArenaFighter {
                user: format!("@bot_{}", i + 1),
                x: ang.cos() * r,
                z: ang.sin() * r,
                vx: -ang.sin() * 1.4,
                vz: ang.cos() * 1.4,
                hp: 180.0,
                max_hp: 180.0,
                rpm: 2600.0,
                kills: 0,
                color: BEYBLADE_PALETTE_255[i % BEYBLADE_PALETTE_255.len()],
                scale: if i == 0 && self.style == DanceStyle::KingDuel { 1.45 } else { 1.0 },
                is_king: i == 0 && self.style == DanceStyle::KingDuel,
                is_bot: true,
                shield_until: -999.0,
                turbo_until: -999.0,
                alive: true,
            });
        }
    }

    fn norm_user(raw: &str) -> String {
        let trimmed = raw.trim().trim_start_matches('@');
        let clean: String = trimmed.chars().take(18).collect();
        if clean.is_empty() {
            "@viewer".to_string()
        } else {
            format!("@{clean}")
        }
    }

    fn add_hype(&mut self, amount: f32, now: f64) {
        self.hype = (self.hype + amount).clamp(0.0, 100.0);
        if self.hype >= 100.0 {
            self.hype = 30.0;
            self.fever_until = now + 18.0;
        }
    }

    pub fn is_fever(&self, now: f64) -> bool {
        now < self.fever_until
    }

    pub fn drain_signals(&mut self) -> Vec<DanceSignal> {
        let mut out = std::mem::take(&mut self.signals);
        out.extend(self.war3d.drain_signals());
        for (name, gain) in self.goku.drain_sfx() {
            out.push(DanceSignal::Sfx { name, gain });
        }
        for (name, gain) in self.vtuber.drain_sfx() {
            out.push(DanceSignal::Sfx { name, gain });
        }
        out
    }

    fn ensure_fighter(&mut self, uname: &str) -> usize {
        if let Some(idx) = self.fighters.iter().position(|f| f.user.eq_ignore_ascii_case(uname)) {
            self.fighters[idx].alive = true;
            return idx;
        }
        if self.fighters.len() >= 18
            && let Some(bot_i) = self.fighters.iter().position(|f| f.is_bot)
        {
            self.fighters.remove(bot_i);
        }
        let ang = self.rng.gen_range(0.0..TAU);
        let r = self.rng.gen_range(1.6..4.0);
        let col = BEYBLADE_PALETTE_255[self.fighters.len() % BEYBLADE_PALETTE_255.len()];
        self.fighters.push(ArenaFighter {
            user: uname.to_string(),
            x: ang.cos() * r,
            z: ang.sin() * r,
            vx: -ang.sin() * 1.8,
            vz: ang.cos() * 1.8,
            hp: 200.0,
            max_hp: 200.0,
            rpm: 2800.0,
            kills: 0,
            color: col,
            scale: 1.05,
            is_king: false,
            is_bot: false,
            shield_until: -999.0,
            turbo_until: -999.0,
            alive: true,
        });
        self.fighters.len() - 1
    }

    /// Apply any inbound `DanceEvent` (IPC command or TikTok Live event) at timestamp `now`.
    pub fn apply_event(&mut self, event: DanceEvent, now: f64) {
        match event {
            DanceEvent::Style { style } => {
                self.style = resolve_dance_style(&style, self.style);
                self.round_start = now;
                self.storm_radius = 6.4;
                if matches!(
                    self.style,
                    DanceStyle::ArenaRoyale | DanceStyle::KingDuel | DanceStyle::SpinnerClash
                ) {
                    self.seed_arena_fighters();
                }
            }
            DanceEvent::VtuberProfile { profile } => {
                self.vtuber.load_profile(&profile);
            }
            DanceEvent::VtuberSpeech {
                user,
                text,
                duration,
                mood,
            } => {
                self.vtuber.handle_speech(&user, &text, duration, &mood, now);
            }
            DanceEvent::GokuSpeech {
                user,
                text,
                duration,
                mood,
            } => {
                self.goku.handle_speech(&user, &text, duration, &mood, now);
            }
            DanceEvent::Hud {
                gift_hud_mode,
                gift_hud_pos,
                gift_hud_title,
                gift_labels,
            } => {
                if let Some(m) = gift_hud_mode {
                    self.gift_hud_mode = normalize_gift_hud_mode(&m);
                }
                if let Some(p) = gift_hud_pos {
                    self.gift_hud_pos = normalize_gift_hud_pos(&p);
                }
                if let Some(t) = gift_hud_title {
                    self.gift_hud_title = t.trim().chars().take(24).collect();
                }
                if let Some(l) = gift_labels {
                    self.gift_labels = sanitize_gift_labels(&l);
                }
            }
            DanceEvent::Teams { team_a, team_b } => {
                self.war3d.set_teams(team_a.as_deref(), team_b.as_deref());
            }
            DanceEvent::Goal { target, reset } => {
                self.goal_target = target.clamp(100, 50_000);
                if reset {
                    self.goal_coins = 0;
                }
            }
            DanceEvent::Viewers { count } => {
                self.live_viewers = count;
            }
            DanceEvent::Ticker { text } => {
                self.custom_ticker = text.trim().chars().take(64).collect();
            }
            DanceEvent::Member { user } => {
                let uname = Self::norm_user(&user);
                match self.style {
                    DanceStyle::VtuberFlow => self.vtuber.handle_member(&uname, now),
                    DanceStyle::GokuLive => self.goku.handle_member(&uname, now),
                    DanceStyle::FactionWar => {
                        let team = self.war3d.pick_team_for_user(&uname, None);
                        self.war3d.spawn_unit(team, crate::war_engine::UnitType::Trooper, &uname, None, now, false, false, 0.0, 1.0, 1.0, None);
                        self.war3d.emit_sfx("member_join", now, 0.54, 1.6);
                    }
                    _ => {
                        self.ensure_fighter(&uname);
                        self.signals.push(DanceSignal::Sfx {
                            name: "member_join".into(),
                            gain: 0.54,
                        });
                    }
                }
                self.add_hype(4.0, now);
            }
            DanceEvent::Follow { user } => {
                let uname = Self::norm_user(&user);
                match self.style {
                    DanceStyle::VtuberFlow => self.vtuber.handle_follow(&uname, now),
                    DanceStyle::GokuLive => self.goku.handle_follow(&uname, now),
                    DanceStyle::FactionWar => {
                        self.war3d.handle_follow(&uname, now);
                    }
                    _ => {
                        let idx = self.ensure_fighter(&uname);
                        self.fighters[idx].shield_until = now + 4.5;
                        self.fighters[idx].hp = (self.fighters[idx].hp + 45.0).min(self.fighters[idx].max_hp);
                        self.signals.push(DanceSignal::Sfx {
                            name: "shield_up".into(),
                            gain: 0.76,
                        });
                    }
                }
                self.add_hype(12.0, now);
            }
            DanceEvent::Chat { user, text } => {
                let uname = Self::norm_user(&user);
                match self.style {
                    DanceStyle::VtuberFlow => self.vtuber.handle_chat(&uname, &text, now),
                    DanceStyle::GokuLive => self.goku.handle_chat(&uname, &text, now),
                    DanceStyle::FactionWar => {
                        self.war3d.handle_chat(&uname, &text, now);
                    }
                    _ => {
                        let idx = self.ensure_fighter(&uname);
                        if self.style == DanceStyle::SpinnerClash {
                            self.fighters[idx].rpm = (self.fighters[idx].rpm + 160.0).min(4800.0);
                        }
                        self.fighters[idx].turbo_until = now + 3.8;
                    }
                }
                self.add_hype(5.0, now);
            }
            DanceEvent::Like { user, count } => {
                let uname = Self::norm_user(&user);
                let cnt = count.max(1);
                let tot = {
                    let entry = self.total_likes_by_user.entry(uname.to_lowercase()).or_insert(0);
                    *entry += cnt;
                    *entry
                };
                match self.style {
                    DanceStyle::VtuberFlow => self.vtuber.handle_like(&uname, cnt, now),
                    DanceStyle::GokuLive => self.goku.handle_like(&uname, cnt, now),
                    DanceStyle::FactionWar => {
                        self.war3d.handle_like(&uname, cnt, tot, now);
                    }
                    _ => {
                        let idx = self.ensure_fighter(&uname);
                        self.fighters[idx].hp = (self.fighters[idx].hp + 20.0).min(self.fighters[idx].max_hp);
                        self.fighters[idx].rpm = (self.fighters[idx].rpm + 120.0).min(4800.0);
                        self.signals.push(DanceSignal::Sfx {
                            name: "like_boost".into(),
                            gain: 0.62,
                        });
                    }
                }
                self.add_hype(((cnt as f32) * 2.2).min(22.0), now);
            }
            DanceEvent::Gift {
                user,
                gift_name,
                coins,
                repeat_count,
            } => {
                let uname = Self::norm_user(&user);
                let total_coins = coins.max(1).saturating_mul(repeat_count.max(1));
                *self.donor_totals.entry(uname.clone()).or_insert(0) += total_coins;
                self.goal_coins = self.goal_coins.saturating_add(total_coins);
                if self.goal_coins >= self.goal_target {
                    self.add_hype(100.0, now);
                    if self.goal_target < 50_000 {
                        self.goal_target = (self.goal_target * 2).min(50_000);
                    }
                }

                match self.style {
                    DanceStyle::VtuberFlow => {
                        self.vtuber.handle_gift(&uname, &gift_name, coins, repeat_count, now);
                    }
                    DanceStyle::GokuLive => {
                        self.goku.handle_gift(&uname, &gift_name, coins, repeat_count, now);
                    }
                    DanceStyle::FactionWar => {
                        self.war3d.handle_gift(&uname, total_coins, &gift_name, now);
                    }
                    DanceStyle::ClubPlaza => {
                        self.handle_club_gift(&uname, total_coins, now);
                    }
                    _ => {
                        let idx = self.ensure_fighter(&uname);
                        self.fighters[idx].max_hp = (self.fighters[idx].max_hp + (total_coins as f32) * 8.0).min(900.0);
                        self.fighters[idx].hp = self.fighters[idx].max_hp;
                        self.fighters[idx].scale = (self.fighters[idx].scale + 0.15).min(1.85);
                        self.fighters[idx].shield_until = now + 8.0;
                        if total_coins >= 20 && self.style == DanceStyle::KingDuel {
                            for f in &mut self.fighters {
                                f.is_king = false;
                            }
                            self.fighters[idx].is_king = true;
                        }
                        let sfx = if total_coins >= 100 {
                            "nuke_boom"
                        } else if total_coins >= 30 {
                            "titan"
                        } else if self.style == DanceStyle::SpinnerClash {
                            "x_dash"
                        } else {
                            "nova_blast"
                        };
                        self.signals.push(DanceSignal::Sfx {
                            name: sfx.into(),
                            gain: 0.85,
                        });
                    }
                }
                self.add_hype((16.0 + (total_coins as f32) * 1.5).min(100.0), now);
            }
        }
    }

    fn handle_club_gift(&mut self, uname: &str, total_coins: u32, now: f64) {
        if total_coins >= 100 {
            let shield_active = now < self.king_shield_until
                && self
                    .king
                    .as_ref()
                    .map(|k| !k.user.eq_ignore_ascii_case(uname) && total_coins <= k.shield_power)
                    .unwrap_or(false);
            if !shield_active {
                self.king = Some(ClubDancer {
                    user: uname.to_string(),
                    score: total_coins,
                    color: GOLD_255,
                    vip: true,
                    gold: true,
                    shield_power: total_coins,
                    turbo_until: now + 8.0,
                });
                self.king_shield_until = now + 30.0;
                self.signals.push(DanceSignal::Sfx {
                    name: "victory".into(),
                    gain: 0.90,
                });
                return;
            }
        } else if total_coins >= 20 {
            self.dj = Some(ClubDancer {
                user: uname.to_string(),
                score: total_coins,
                color: CYAN_255,
                vip: true,
                gold: true,
                shield_power: 0,
                turbo_until: now + 6.0,
            });
            self.signals.push(DanceSignal::Sfx {
                name: "combo_chime".into(),
                gain: 0.80,
            });
            return;
        }
        if let Some(d) = self.ring_dancers.iter_mut().find(|d| d.user.eq_ignore_ascii_case(uname)) {
            d.score += total_coins;
            d.vip = true;
            d.gold = total_coins >= 5;
            d.turbo_until = now + 5.0;
        } else {
            if self.ring_dancers.len() >= 10 {
                self.ring_dancers.remove(0);
            }
            self.ring_dancers.push(ClubDancer {
                user: uname.to_string(),
                score: total_coins,
                color: if total_coins >= 5 { GOLD_255 } else { CYAN_255 },
                vip: total_coins >= 5,
                gold: total_coins >= 5,
                shield_power: 0,
                turbo_until: now + 5.0,
            });
        }
    }

    /// Advance active mode simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32, now: f64) {
        let fever = self.is_fever(now);
        match self.style {
            DanceStyle::FactionWar => self.war3d.step(dt, now, fever),
            DanceStyle::GokuLive => self.goku.tick(now),
            DanceStyle::VtuberFlow => self.vtuber.tick(now),
            DanceStyle::ArenaRoyale | DanceStyle::KingDuel | DanceStyle::SpinnerClash => {
                self.step_arena_fighters(dt, now);
            }
            DanceStyle::ClubPlaza => {}
        }
    }

    fn step_arena_fighters(&mut self, dt: f32, now: f64) {
        if self.style == DanceStyle::ArenaRoyale {
            let elapsed = (now - self.round_start) as f32;
            self.storm_radius = (6.4 - elapsed * 0.045).max(2.0);
        }
        let n = self.fighters.len();
        for i in 0..n {
            if !self.fighters[i].alive {
                continue;
            }
            let spd_mult = if now < self.fighters[i].turbo_until { 1.45 } else { 1.0 };
            self.fighters[i].x += self.fighters[i].vx * dt * spd_mult;
            self.fighters[i].z += self.fighters[i].vz * dt * spd_mult;

            // Pull gently toward center bowl / arena
            let r = self.fighters[i].x.hypot(self.fighters[i].z);
            let max_r = if self.style == DanceStyle::ArenaRoyale {
                self.storm_radius
            } else {
                5.4
            };
            if r > max_r && r > 1e-4 {
                let nx = self.fighters[i].x / r;
                let nz = self.fighters[i].z / r;
                self.fighters[i].x = nx * max_r;
                self.fighters[i].z = nz * max_r;
                self.fighters[i].vx = -nx * 2.1 + nz * 0.9;
                self.fighters[i].vz = -nz * 2.1 - nx * 0.9;
            } else if self.style == DanceStyle::SpinnerClash && r > 0.3 {
                // Concave bowl gravity + orbital swirl
                self.fighters[i].vx -= (self.fighters[i].x / r) * 1.4 * dt;
                self.fighters[i].vz -= (self.fighters[i].z / r) * 1.4 * dt;
            }
        }

        // Elastic pairwise collisions
        for i in 0..n {
            for j in (i + 1)..n {
                if !self.fighters[i].alive || !self.fighters[j].alive {
                    continue;
                }
                let dx = self.fighters[j].x - self.fighters[i].x;
                let dz = self.fighters[j].z - self.fighters[i].z;
                let dist = dx.hypot(dz);
                let min_d = 0.85 * (self.fighters[i].scale + self.fighters[j].scale) * 0.5;
                if dist < min_d && dist > 1e-4 {
                    let nx = dx / dist;
                    let nz = dz / dist;
                    self.fighters[i].vx -= nx * 2.4;
                    self.fighters[i].vz -= nz * 2.4;
                    self.fighters[j].vx += nx * 2.4;
                    self.fighters[j].vz += nz * 2.4;
                    if now >= self.fighters[i].shield_until {
                        self.fighters[i].hp -= 12.0;
                    }
                    if now >= self.fighters[j].shield_until {
                        self.fighters[j].hp -= 12.0;
                    }
                    if self.fighters[i].hp <= 0.0 {
                        self.fighters[i].alive = false;
                        self.fighters[j].kills += 1;
                    }
                    if self.fighters[j].hp <= 0.0 {
                        self.fighters[j].alive = false;
                        self.fighters[i].kills += 1;
                    }
                }
            }
        }

        // Auto-respawn round if <= 1 fighter remains
        let alive_cnt = self.fighters.iter().filter(|f| f.alive).count();
        if alive_cnt <= 1 {
            self.round_start = now;
            self.storm_radius = 6.4;
            for f in &mut self.fighters {
                f.alive = true;
                f.hp = f.max_hp;
            }
        }
    }

    /// Render the current frame for whichever style is active into `canvas` (720x1280).
    pub fn render_frame(&mut self, canvas: &mut Canvas, renderer: &WarRenderer3D, fonts: &FontBank, now: f64) {
        match self.style {
            DanceStyle::FactionWar => {
                self.war3d.render_frame(
                    canvas,
                    renderer,
                    fonts,
                    now,
                    self.live_viewers,
                    &self.gift_hud_mode,
                    &self.gift_hud_pos,
                    &self.gift_hud_title,
                    &self.gift_labels,
                );
            }
            DanceStyle::GokuLive => {
                render_goku_frame(canvas, &self.goku, now, fonts);
            }
            DanceStyle::VtuberFlow => {
                render_vtuber_frame(canvas, &mut self.vtuber, now, fonts);
            }
            DanceStyle::ArenaRoyale | DanceStyle::KingDuel | DanceStyle::SpinnerClash => {
                let style_str = self.style.as_str();
                let vp = renderer.compute_camera(style_str, now, 0.0, 0.0);
                let instances: Vec<DrawInstance> = self
                    .fighters
                    .iter()
                    .filter(|f| f.alive)
                    .map(|f| {
                        let y = if self.style == DanceStyle::SpinnerClash {
                            spinner_bowl_height(f.x, f.z)
                        } else {
                            0.12
                        };
                        let kind = if self.style == DanceStyle::SpinnerClash {
                            InstanceKind::Beyblade
                        } else if f.is_king {
                            InstanceKind::Titan
                        } else {
                            InstanceKind::Tank
                        };
                        DrawInstance {
                            kind,
                            pos: Vec3::new(f.x, y, f.z),
                            yaw: f.vx.atan2(f.vz),
                            turret_yaw: f.vx.atan2(f.vz),
                            scale: f.scale,
                            color: f.color,
                            accent: if f.is_king { GOLD_255 } else { (240, 246, 255) },
                            hp_ratio: Some(f.hp / f.max_hp),
                            shield: now < f.shield_until,
                            hit_flash: false,
                            label: Some(f.user.clone()),
                        }
                    })
                    .collect();
                renderer.render_scene(canvas, style_str, now, &vp, &instances, self.storm_radius, 0.0, 0.0);
                self.draw_arena_hud(canvas, fonts);
            }
            DanceStyle::ClubPlaza => {
                self.render_club_plaza(canvas, fonts, now);
            }
        }
    }

    fn draw_arena_hud(&self, canvas: &mut Canvas, fonts: &FontBank) {
        let w = DANCE_W as f32;
        let title = match self.style {
            DanceStyle::SpinnerClash => "BEYBLADE XTREME 3D",
            DanceStyle::KingDuel => "CITADEL KING SIEGE 3D",
            _ => "ARENA ROYALE 3D",
        };
        canvas.fill_rounded_rect(18.0, 18.0, w - 36.0, 68.0, 14.0, (12, 16, 28, 218));
        canvas.stroke_rounded_rect(18.0, 18.0, w - 36.0, 68.0, 14.0, 2.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 230));
        canvas.draw_centered_text(fonts, title, w * 0.5, 28.0, 20.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 255), (0, 0, 0, 220), 1.5, true);
        let sub = format!("LIVE {} • GOAL {}/{}", self.live_viewers, self.goal_coins, self.goal_target);
        canvas.draw_centered_text(fonts, &sub, w * 0.5, 56.0, 14.0, (235, 242, 255, 255), (0, 0, 0, 200), 1.0, false);
    }

    fn render_club_plaza(&self, canvas: &mut Canvas, fonts: &FontBank, now: f64) {
        let w = DANCE_W as f32;
        let h = DANCE_H as f32;
        let t = now as f32;
        canvas.fill_vertical_gradient(0.0, 0.0, w, h, (16, 10, 38, 255), (38, 14, 62, 255));

        // Neon dance floor spotlight rings
        let pulse = 1.0 + (t * 4.5).sin() * 0.08;
        canvas.fill_ellipse(w * 0.5, h * 0.68, 270.0 * pulse, 120.0 * pulse, (168, 85, 247, 70));
        canvas.stroke_ellipse(w * 0.5, h * 0.68, 260.0, 112.0, 4.0, (CYAN_255.0, CYAN_255.1, CYAN_255.2, 210));
        canvas.stroke_ellipse(w * 0.5, h * 0.68, 140.0, 62.0, 3.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 220));

        // Header
        canvas.fill_rounded_rect(18.0, 18.0, w - 36.0, 72.0, 14.0, (14, 14, 30, 220));
        canvas.stroke_rounded_rect(18.0, 18.0, w - 36.0, 72.0, 14.0, 2.0, (236, 72, 153, 230));
        canvas.draw_centered_text(fonts, "VIP CLUB PLAZA 3D", w * 0.5, 28.0, 22.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 255), (0, 0, 0, 220), 1.5, true);
        let goal_s = format!("LIVE {} • GOAL {}/{} • HYPE {}%", self.live_viewers, self.goal_coins, self.goal_target, self.hype as u32);
        canvas.draw_centered_text(fonts, &goal_s, w * 0.5, 58.0, 14.0, (240, 246, 255, 255), (0, 0, 0, 200), 1.0, false);

        // King on Throne
        if let Some(king) = &self.king {
            let bounce = (t * 6.0).sin().abs() * 14.0;
            canvas.fill_circle(w * 0.5, h * 0.62 - bounce, 44.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 245));
            if now < self.king_shield_until {
                canvas.stroke_circle(w * 0.5, h * 0.62 - bounce, 58.0, 3.5, (CYAN_255.0, CYAN_255.1, CYAN_255.2, 220));
            }
            canvas.draw_centered_text(fonts, &format!("KING {}", king.user), w * 0.5, h * 0.53 - bounce, 18.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 255), (0, 0, 0, 230), 1.5, true);
        }

        // DJ Booth
        if let Some(dj) = &self.dj {
            canvas.fill_rounded_rect(w * 0.5 + 110.0, 410.0, 180.0, 62.0, 12.0, (22, 26, 48, 230));
            canvas.stroke_rounded_rect(w * 0.5 + 110.0, 410.0, 180.0, 62.0, 12.0, 2.0, (CYAN_255.0, CYAN_255.1, CYAN_255.2, 230));
            canvas.draw_centered_text(fonts, &format!("DJ {}", dj.user), w * 0.5 + 200.0, 430.0, 15.0, (CYAN_255.0, CYAN_255.1, CYAN_255.2, 255), (0, 0, 0, 200), 1.0, true);
        }

        // Ring dancers
        for (i, d) in self.ring_dancers.iter().enumerate() {
            let ang = (i as f32 / self.ring_dancers.len().max(1) as f32) * TAU + t * 0.6;
            let dx = w * 0.5 + ang.cos() * 210.0;
            let dy = h * 0.68 + ang.sin() * 88.0 - (t * 7.0 + i as f32).sin().abs() * 10.0;
            canvas.fill_circle(dx, dy, 22.0, (d.color.0, d.color.1, d.color.2, 240));
            canvas.draw_centered_text(fonts, &d.user, dx, dy - 38.0, 13.0, (255, 255, 255, 255), (0, 0, 0, 220), 1.0, true);
        }

        // Custom ticker bar
        if !self.custom_ticker.is_empty() {
            canvas.fill_rounded_rect(18.0, h - 70.0, w - 36.0, 44.0, 12.0, (14, 16, 28, 220));
            canvas.draw_centered_text(fonts, &self.custom_ticker, w * 0.5, h - 58.0, 16.0, (GREEN_255.0, GREEN_255.1, GREEN_255.2, 255), (0, 0, 0, 200), 1.0, true);
        }
    }
}

/// Preview render request matching `stream_engine.js::renderDancePreviewPng`.
#[derive(Debug, Clone, Default)]
pub struct DancePreviewOptions {
    pub style: String,
    pub lang: String,
    pub team_a: String,
    pub team_b: String,
    pub gift_hud_mode: String,
    pub gift_hud_pos: String,
    pub gift_hud_title: String,
    pub gift_labels: HashMap<String, String>,
    pub vtuber_profile: String,
}

/// Render a single 720x1280 PNG preview frame in-process (zero Python subprocess).
pub fn render_dance_preview_png(opts: &DancePreviewOptions) -> anyhow::Result<Vec<u8>> {
    let style = resolve_dance_style(&opts.style, DanceStyle::FactionWar);
    let cfg = DanceConfig {
        style,
        lang: if opts.lang.eq_ignore_ascii_case("en") { "en".into() } else { "es".into() },
        team_a: opts.team_a.clone(),
        team_b: opts.team_b.clone(),
        gift_hud_mode: normalize_gift_hud_mode(&opts.gift_hud_mode),
        gift_hud_pos: normalize_gift_hud_pos(&opts.gift_hud_pos),
        gift_hud_title: opts.gift_hud_title.clone(),
        gift_labels: sanitize_gift_labels(&opts.gift_labels),
        vtuber_profile: if opts.vtuber_profile.is_empty() { "default".into() } else { opts.vtuber_profile.clone() },
        ..Default::default()
    };

    let mut t_sim = 100.0f64;
    let mut state = DanceWorldState::new(&cfg, t_sim);
    state.apply_event(DanceEvent::Viewers { count: 482 }, t_sim);
    match style {
        DanceStyle::VtuberFlow => {
            state.apply_event(DanceEvent::Member { user: "@carlos_rd".into() }, t_sim);
            state.apply_event(
                DanceEvent::VtuberSpeech {
                    user: "@sofia_pr".into(),
                    text: "¡Hola Sofia! Todo increíble por aquí, ¿desde dónde nos ves?".into(),
                    duration: 4.5,
                    mood: "chat".into(),
                },
                t_sim,
            );
        }
        DanceStyle::GokuLive => {
            state.apply_event(DanceEvent::Member { user: "@carlos_rd".into() }, t_sim);
            state.apply_event(
                DanceEvent::Gift {
                    user: "@carlos_rd".into(),
                    gift_name: "Finger Heart".into(),
                    coins: 5,
                    repeat_count: 1,
                },
                t_sim,
            );
        }
        DanceStyle::FactionWar => {
            let ta = state.war3d.team_a_name.clone();
            let tb = state.war3d.team_b_name.clone();
            state.apply_event(DanceEvent::Chat { user: "@carlos_rd".into(), text: ta }, t_sim);
            state.apply_event(DanceEvent::Chat { user: "@sofia_pr".into(), text: tb }, t_sim);
            state.apply_event(
                DanceEvent::Gift {
                    user: "@carlos_rd".into(),
                    gift_name: "Doughnut".into(),
                    coins: 30,
                    repeat_count: 1,
                },
                t_sim,
            );
        }
        _ => {
            state.apply_event(
                DanceEvent::Gift {
                    user: "@carlos_rd".into(),
                    gift_name: "Doughnut".into(),
                    coins: 30,
                    repeat_count: 1,
                },
                t_sim,
            );
        }
    }

    let renderer = WarRenderer3D::default();
    let fonts = shared_fonts();
    let mut canvas = Canvas::new(DANCE_W, DANCE_H);
    for _ in 0..18 {
        t_sim += 1.0 / 24.0;
        state.step(1.0 / 24.0, t_sim);
    }
    state.render_frame(&mut canvas, &renderer, fonts, t_sim);
    state.vtuber.close();
    canvas.encode_png()
}

/// Handle to control a running real-time `p9x-dance` frame-pumping worker task.
pub struct DanceWorkerHandle {
    pub event_tx: mpsc::UnboundedSender<DanceEvent>,
    stop_flag: Arc<AtomicBool>,
    pub join_handle: tokio::task::JoinHandle<anyhow::Result<u64>>,
}

impl DanceWorkerHandle {
    pub fn send_event(&self, event: DanceEvent) -> bool {
        self.event_tx.send(event).is_ok()
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

/// Spawn an in-process real-time frame loop piping raw `720x1280` RGBA frames into `sink`
/// (typically FFmpeg's `ChildStdin`) and emitting SFX/TTS signals to `signal_tx`.
///
/// CPU rendering, physics simulation, and VTuber clip decoding execute on a dedicated OS thread
/// (`p9x-dance-render`) outside Tokio's async worker pool, reusing 2 pre-allocated RGBA buffers
/// across a bounded double-buffered channel so Tokio HTTP/SSE tasks are never blocked.
pub fn spawn_dance_worker<W>(
    cfg: DanceConfig,
    mut sink: W,
    signal_tx: Option<mpsc::UnboundedSender<DanceSignal>>,
) -> DanceWorkerHandle
where
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<DanceEvent>();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_render = stop_flag.clone();
    let stop_writer = stop_flag.clone();

    // Bounded double-buffered channel between dedicated render thread and async sink writer.
    let (frame_tx, mut frame_rx) = mpsc::channel::<Vec<u8>>(2);
    let (recycle_tx, recycle_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let _ = recycle_tx.send(vec![0u8; DANCE_FRAME_BYTES]);
    let _ = recycle_tx.send(vec![0u8; DANCE_FRAME_BYTES]);

    let render_thread = std::thread::Builder::new()
        .name("p9x-dance-render".to_string())
        .spawn(move || {
            let fps = cfg.fps.clamp(10, 30);
            let frame_period = Duration::from_secs_f64(1.0 / (fps as f64));
            let start = Instant::now();
            let mut state = DanceWorldState::new(&cfg, 0.0);
            let renderer = WarRenderer3D::default();
            let fonts = shared_fonts();
            let mut canvas = Canvas::new(DANCE_W, DANCE_H);
            let mut last_now = 0.0f64;

            while !stop_render.load(Ordering::Relaxed) {
                let tick_start = Instant::now();
                let now = start.elapsed().as_secs_f64();
                let dt = (now - last_now).clamp(0.001, 0.12) as f32;
                last_now = now;

                while let Ok(ev) = event_rx.try_recv() {
                    state.apply_event(ev, now);
                }
                state.step(dt, now);
                state.render_frame(&mut canvas, &renderer, fonts, now);

                let mut rgba_buf = recycle_rx
                    .try_recv()
                    .unwrap_or_else(|_| vec![0u8; DANCE_FRAME_BYTES]);
                if rgba_buf.len() != DANCE_FRAME_BYTES {
                    rgba_buf.resize(DANCE_FRAME_BYTES, 0);
                }
                canvas.write_rgba_into(&mut rgba_buf);

                if let Some(tx) = &signal_tx {
                    for sig in state.drain_signals() {
                        let _ = tx.send(sig);
                    }
                } else {
                    let _ = state.drain_signals();
                }

                if frame_tx.blocking_send(rgba_buf).is_err() {
                    break;
                }

                let elapsed = tick_start.elapsed();
                if elapsed < frame_period && !stop_render.load(Ordering::Relaxed) {
                    std::thread::sleep(frame_period - elapsed);
                }
            }
            state.vtuber.close();
        });

    let join_handle = tokio::spawn(async move {
        let mut frames_written: u64 = 0;
        while let Some(rgba_buf) = frame_rx.recv().await {
            if stop_writer.load(Ordering::Relaxed) {
                break;
            }
            if sink.write_all(&rgba_buf).await.is_err() {
                stop_writer.store(true, Ordering::Relaxed);
                break;
            }
            frames_written += 1;
            let _ = recycle_tx.send(rgba_buf);
        }
        // Drop receiver first so any blocked `frame_tx.blocking_send` exits immediately.
        drop(frame_rx);
        stop_writer.store(true, Ordering::Relaxed);
        let _ = sink.flush().await;

        if let Ok(th) = render_thread {
            let _ = tokio::task::spawn_blocking(move || th.join()).await;
        }
        Ok(frames_written)
    });

    DanceWorkerHandle {
        event_tx,
        stop_flag,
        join_handle,
    }
}

#[cfg(test)]
mod worker_perf_tests {
    use super::*;

    #[tokio::test]
    async fn dance_preview_spawn_blocking_latency_and_tokio_responsiveness() {
        // Warm cached FontBank once
        let _ = shared_fonts();

        let opts = DancePreviewOptions {
            style: "arena_royale".into(),
            lang: "es".into(),
            ..Default::default()
        };
        let t0 = Instant::now();
        let preview_task = tokio::task::spawn_blocking(move || render_dance_preview_png(&opts));

        // Tokio timer task must tick freely while preview renders in blocking pool.
        let ping_start = Instant::now();
        tokio::time::sleep(Duration::from_millis(15)).await;
        let ping_elapsed = ping_start.elapsed();

        let png = preview_task
            .await
            .expect("join blocking")
            .expect("render png");
        let render_elapsed = t0.elapsed();

        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 4_000);
        // Debug build on i5-8250U (1.6GHz): bounded sanity threshold (<10s) and responsive Tokio timer (<250ms).
        assert!(
            ping_elapsed < Duration::from_millis(250),
            "Tokio executor blocked during dance_preview: {ping_elapsed:?}"
        );
        assert!(
            render_elapsed < Duration::from_secs(10),
            "dance_preview exceeded bounded latency: {render_elapsed:?}"
        );
    }
}
