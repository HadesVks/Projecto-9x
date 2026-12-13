//! Tactical Valley Siege War Engine, Counter Matrix, Outposts, Jet Airstrikes,
//! Open-Loop Retention Countdowns, and 9:16 Military Broadcast HUD.
//! Faithful Rust port of `dance_party/war_engine.py`.

use crate::canvas::{Canvas, FRAME_H, FRAME_W, FontBank, Rgb};
use crate::war_renderer_3d::{DrawInstance, InstanceKind, Vec3, WarRenderer3D};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::f32::consts::{PI, TAU};

pub const WAR_STYLES: &[&str] = &["faction_war", "arena_royale", "king_duel", "spinner_clash"];
pub const VALID_GIFT_HUD_MODES: &[&str] = &["floating", "hidden"];
pub const VALID_GIFT_HUD_POSITIONS: &[&str] = &["top_left", "top_right", "bottom_left", "bottom_right"];
pub const GIFT_KEYS: &[&str] = &["rose", "finger_heart", "headphones", "doughnut", "hand_hearts"];

pub const RED_255: Rgb = (225, 42, 54);
pub const BLUE_255: Rgb = (37, 118, 246);
pub const GOLD_255: Rgb = (242, 186, 36);
pub const CYAN_255: Rgb = (56, 189, 248);
pub const GREEN_255: Rgb = (34, 197, 94);
pub const ORANGE_255: Rgb = (249, 115, 22);

pub const LANE_XS: [f32; 2] = [-2.65, 2.65];
pub const BASE_Z_BLUE: f32 = -7.8;
pub const BASE_Z_RED: f32 = 7.8;
pub const OUTPOST_MAX_HP: f32 = 820.0;
pub const BASE_MAX_HP: f32 = 3600.0;

pub const BEYBLADE_PALETTE_255: &[Rgb] = &[
    (244, 42, 65),
    (14, 212, 255),
    (250, 196, 24),
    (168, 72, 255),
    (22, 219, 114),
    (255, 108, 22),
    (246, 55, 178),
    (46, 125, 255),
    (154, 238, 34),
    (255, 68, 112),
    (56, 232, 212),
    (196, 118, 255),
];

/// Outbound signals emitted by the simulation to `p9x-stream` (audio mixer & TTS co-host).
#[derive(Debug, Clone, PartialEq)]
pub enum DanceSignal {
    Sfx { name: String, gain: f32 },
    Tts { priority: u8, text: String },
    MusicIntensity(f32),
}

impl DanceSignal {
    /// Format identically to `dance_worker.py` stderr lines (`SFX:`, `TTS:`, `MUSIC_INTENSITY:`).
    pub fn to_wire_line(&self) -> String {
        match self {
            Self::Sfx { name, gain } => format!("SFX:{name}:{gain:.2}"),
            Self::Tts { priority, text } => {
                let clean: String = text.replace(['\n', '\r'], " ").trim().chars().take(200).collect();
                format!("TTS:{priority}:{clean}")
            }
            Self::MusicIntensity(lvl) => format!("MUSIC_INTENSITY:{lvl:.2}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Team {
    Red,
    Blue,
}

impl Team {
    pub fn enemy(self) -> Self {
        match self {
            Self::Red => Self::Blue,
            Self::Blue => Self::Red,
        }
    }

    pub fn color_255(self) -> Rgb {
        match self {
            Self::Red => RED_255,
            Self::Blue => BLUE_255,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitType {
    Trooper,
    Tank,
    Heli,
    Artillery,
    Titan,
}

#[derive(Debug, Clone, Copy)]
pub struct UnitSpec {
    pub hp: f32,
    pub atk: f32,
    pub range: f32,
    pub speed: f32,
    pub cd: f32,
    pub scale: f32,
    pub y: f32,
    pub radius: f32,
    pub capture_power: f32,
}

impl UnitType {
    pub fn spec(self) -> UnitSpec {
        match self {
            Self::Trooper => UnitSpec {
                hp: 145.0,
                atk: 22.0,
                range: 3.2,
                speed: 3.10,
                cd: 0.44,
                scale: 1.0,
                y: 0.05,
                radius: 0.48,
                capture_power: 2.2,
            },
            Self::Tank => UnitSpec {
                hp: 360.0,
                atk: 44.0,
                range: 4.3,
                speed: 2.45,
                cd: 0.62,
                scale: 1.0,
                y: 0.05,
                radius: 0.80,
                capture_power: 1.35,
            },
            Self::Heli => UnitSpec {
                hp: 340.0,
                atk: 50.0,
                range: 5.2,
                speed: 3.45,
                cd: 0.50,
                scale: 1.0,
                y: 2.55,
                radius: 0.90,
                capture_power: 0.65,
            },
            Self::Artillery => UnitSpec {
                hp: 320.0,
                atk: 62.0,
                range: 7.6,
                speed: 1.75,
                cd: 0.96,
                scale: 1.02,
                y: 0.05,
                radius: 0.82,
                capture_power: 0.75,
            },
            Self::Titan => UnitSpec {
                hp: 1050.0,
                atk: 92.0,
                range: 5.4,
                speed: 2.05,
                cd: 0.52,
                scale: 1.22,
                y: 0.05,
                radius: 1.04,
                capture_power: 2.4,
            },
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trooper => "TROOPER",
            Self::Tank => "TANK",
            Self::Heli => "HELI",
            Self::Artillery => "ARTILLERY",
            Self::Titan => "COLOSO",
        }
    }

    /// Rock-Paper-Scissors Tactical Counter Multiplier against another unit type.
    pub fn counter_vs_unit(self, target: UnitType) -> f32 {
        match (self, target) {
            (Self::Trooper, Self::Tank) => 1.40,
            (Self::Trooper, Self::Heli) => 0.40,
            (Self::Trooper, Self::Artillery) => 1.15,
            (Self::Trooper, Self::Titan) => 0.72,
            (Self::Tank, Self::Trooper) => 1.15,
            (Self::Tank, Self::Heli) => 0.55,
            (Self::Tank, Self::Artillery) => 1.30,
            (Self::Tank, Self::Titan) => 0.90,
            (Self::Heli, Self::Trooper) => 1.25,
            (Self::Heli, Self::Tank) => 1.50,
            (Self::Heli, Self::Artillery) => 1.40,
            (Self::Heli, Self::Titan) => 1.05,
            (Self::Artillery, Self::Trooper) => 1.30,
            (Self::Artillery, Self::Tank) => 0.95,
            (Self::Artillery, Self::Heli) => 0.45,
            (Self::Artillery, Self::Titan) => 0.95,
            (Self::Titan, Self::Trooper | Self::Tank) => 1.30,
            (Self::Titan, Self::Heli | Self::Artillery) => 1.35,
            _ => 1.00,
        }
    }

    pub fn counter_vs_outpost(self) -> f32 {
        match self {
            Self::Trooper => 0.82,
            Self::Tank => 1.45,
            Self::Heli => 1.05,
            Self::Artillery => 1.55,
            Self::Titan => 1.40,
        }
    }

    pub fn counter_vs_base(self) -> f32 {
        match self {
            Self::Trooper => 0.85,
            Self::Tank => 1.35,
            Self::Heli => 0.95,
            Self::Artillery => 1.45,
            Self::Titan => 1.30,
        }
    }
}

pub fn normalize_gift_hud_mode(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("hidden") {
        "hidden".to_string()
    } else {
        "floating".to_string()
    }
}

pub fn normalize_gift_hud_pos(raw: &str) -> String {
    let k = raw.trim().to_lowercase();
    if VALID_GIFT_HUD_POSITIONS.contains(&k.as_str()) {
        k
    } else {
        "bottom_right".to_string()
    }
}

pub fn sanitize_gift_labels(raw: &HashMap<String, String>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for &k in GIFT_KEYS {
        if let Some(v) = raw.get(k) {
            let trimmed: String = v.trim().chars().take(20).collect();
            if !trimmed.is_empty() {
                out.insert(k.to_string(), trimmed);
            }
        }
    }
    out
}

pub fn clean_team_label(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | '-'))
        .take(12)
        .collect();
    if clean.is_empty() {
        fallback.to_string()
    } else {
        clean
    }
}

pub fn resolve_circle_aabb(cx: f32, cz: f32, r: f32, bx: f32, bz: f32, hx: f32, hz: f32) -> (f32, f32) {
    let nearest_x = cx.clamp(bx - hx, bx + hx);
    let nearest_z = cz.clamp(bz - hz, bz + hz);
    let dx = cx - nearest_x;
    let dz = cz - nearest_z;
    let dist_sq = dx * dx + dz * dz;
    if dist_sq >= r * r {
        return (cx, cz);
    }
    if dist_sq > 1e-6 {
        let d = dist_sq.sqrt();
        let push = r - d;
        (cx + (dx / d) * push, cz + (dz / d) * push)
    } else {
        let ox = hx - (cx - bx).abs();
        let oz = hz - (cz - bz).abs();
        if ox < oz {
            (if cx < bx { bx - hx - r } else { bx + hx + r }, cz)
        } else {
            (cx, if cz < bz { bz - hz - r } else { bz + hz + r })
        }
    }
}

fn angle_diff(a: f32, b: f32) -> f32 {
    let mut d = (b - a) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

#[derive(Debug, Clone)]
pub struct Outpost {
    pub id: String,
    pub team: Team,
    pub lane: usize,
    pub x: f32,
    pub z: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub alive: bool,
    pub yaw: f32,
    pub cd: f32,
    pub hit_until: f64,
}

#[derive(Debug, Clone)]
pub struct WarUnit {
    pub id: u64,
    pub team: Team,
    pub unit_type: UnitType,
    pub user: String,
    pub lane: usize,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub turret_yaw: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub atk: f32,
    pub range: f32,
    pub speed: f32,
    pub cd: f32,
    pub cd_max: f32,
    pub scale: f32,
    pub radius: f32,
    pub alive: bool,
    pub is_bot: bool,
    pub vip: bool,
    pub gold: bool,
    pub shield_until: f64,
    pub hit_until: f64,
}

#[derive(Debug, Clone)]
pub enum ProjectileTarget {
    Unit(u64),
    Outpost(String),
    Base(Team),
    Ground,
}

#[derive(Debug, Clone)]
pub struct Projectile {
    pub kind: String,
    pub team: Team,
    pub user: String,
    pub target: ProjectileTarget,
    pub sx: f32,
    pub sy: f32,
    pub sz: f32,
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
    pub t0: f64,
    pub dur: f64,
    pub dmg: f32,
    pub color: Rgb,
}

#[derive(Debug, Clone)]
pub struct JetAirstrike {
    pub team: Team,
    pub user: String,
    pub x: f32,
    pub t0: f64,
    pub dur: f64,
}

#[derive(Debug, Clone)]
pub struct Vfx3D {
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub color: Rgb,
    pub t0: f64,
    pub t1: f64,
    pub max_r: f32,
}

#[derive(Debug, Clone)]
pub struct Crater {
    pub x: f32,
    pub z: f32,
    pub scale: f32,
    pub t1: f64,
}

#[derive(Debug, Clone)]
pub struct KillFeedItem {
    pub text: String,
    pub color: Rgb,
    pub t1: f64,
}

#[derive(Debug, Clone)]
pub struct TacticalBanner {
    pub title: String,
    pub sub: String,
    pub color: Rgb,
    pub t0: f64,
    pub t1: f64,
}

#[derive(Debug, Clone)]
pub struct VictoryBanner {
    pub winner: Team,
    pub title: String,
    pub mvp_user: String,
    pub mvp_dmg: u64,
    pub color: Rgb,
    pub t0: f64,
    pub t1: f64,
}

/// Complete Tactical Valley Siege War Engine state machine.
pub struct WarBattlefield3D {
    pub lang: String,
    pub team_a_name: String,
    pub team_b_name: String,
    pub ambient_bots: bool,

    pub team_a_wins: u32,
    pub team_b_wins: u32,
    pub round_num: u32,
    pub round_duration: f64,
    pub round_start: f64,

    pub base_max_hp: f32,
    pub base_a_hp: f32,
    pub base_b_hp: f32,
    pub base_a_yaw: f32,
    pub base_b_yaw: f32,
    pub base_a_cd: f32,
    pub base_b_cd: f32,
    pub base_a_hit_until: f64,
    pub base_b_hit_until: f64,

    pub outposts: Vec<Outpost>,
    pub sector_control: f32,
    pub supply_red: f32,
    pub supply_blue: f32,
    pub airstrikes: Vec<JetAirstrike>,
    pub supreme_commander: Option<(String, Team, u32)>,

    pub units: Vec<WarUnit>,
    pub projectiles: Vec<Projectile>,
    pub vfx3d: Vec<Vfx3D>,
    pub craters: Vec<Crater>,
    pub kill_feed: VecDeque<KillFeedItem>,

    pub user_teams: HashMap<String, Team>,
    pub explicit_team_users: HashSet<String>,
    pub user_chat_cd: HashMap<String, f64>,
    pub mvp_damage: HashMap<String, u64>,
    pub mvp_damage_red: HashMap<String, u64>,
    pub mvp_damage_blue: HashMap<String, u64>,

    pub open_loop_interval: f64,
    pub next_open_loop_t: f64,
    pub open_loop_idx: usize,
    pub open_loop_likes_red: u32,
    pub open_loop_likes_blue: u32,

    pub next_uid: u64,
    pub last_wave_t: f64,
    pub shake_until: f64,
    pub shake_power: f32,
    pub nuke_flash_until: f64,
    pub banner: Option<TacticalBanner>,
    pub welcome_banner: Option<TacticalBanner>,
    pub victory: Option<VictoryBanner>,
    pub frontline_z: f32,

    sfx_cd: HashMap<String, f64>,
    tts_cd: HashMap<String, f64>,
    last_any_tts_t: f64,
    pub signals: Vec<DanceSignal>,
    rng: StdRng,
}

impl WarBattlefield3D {
    pub fn new(lang: &str, team_a: &str, team_b: &str, ambient_bots: bool, now: f64) -> Self {
        let is_en = lang.eq_ignore_ascii_case("en");
        let def_a = if is_en { "USA" } else { "MEXICO" };
        let def_b = if is_en { "BRAZIL" } else { "COLOMBIA" };
        let mut s = Self {
            lang: if is_en { "en".to_string() } else { "es".to_string() },
            team_a_name: clean_team_label(team_a, def_a),
            team_b_name: clean_team_label(team_b, def_b),
            ambient_bots,
            team_a_wins: 0,
            team_b_wins: 0,
            round_num: 1,
            round_duration: 105.0,
            round_start: now,
            base_max_hp: BASE_MAX_HP,
            base_a_hp: BASE_MAX_HP,
            base_b_hp: BASE_MAX_HP,
            base_a_yaw: PI,
            base_b_yaw: 0.0,
            base_a_cd: 0.0,
            base_b_cd: 0.0,
            base_a_hit_until: -999.0,
            base_b_hit_until: -999.0,
            outposts: Self::build_initial_outposts(),
            sector_control: 0.0,
            supply_red: 20.0,
            supply_blue: 20.0,
            airstrikes: Vec::new(),
            supreme_commander: None,
            units: Vec::with_capacity(64),
            projectiles: Vec::with_capacity(64),
            vfx3d: Vec::with_capacity(96),
            craters: Vec::with_capacity(12),
            kill_feed: VecDeque::with_capacity(4),
            user_teams: HashMap::new(),
            explicit_team_users: HashSet::new(),
            user_chat_cd: HashMap::new(),
            mvp_damage: HashMap::new(),
            mvp_damage_red: HashMap::new(),
            mvp_damage_blue: HashMap::new(),
            open_loop_interval: 26.0,
            next_open_loop_t: now + 22.0,
            open_loop_idx: 0,
            open_loop_likes_red: 0,
            open_loop_likes_blue: 0,
            next_uid: 1,
            last_wave_t: now - 0.8,
            shake_until: -999.0,
            shake_power: 0.0,
            nuke_flash_until: -999.0,
            banner: None,
            welcome_banner: None,
            victory: None,
            frontline_z: 0.0,
            sfx_cd: HashMap::new(),
            tts_cd: HashMap::new(),
            last_any_tts_t: now - 10.0,
            signals: Vec::new(),
            rng: StdRng::seed_from_u64(4242),
        };
        if ambient_bots {
            s.seed_initial_skirmish(now);
        }
        s
    }

    fn build_initial_outposts() -> Vec<Outpost> {
        vec![
            Outpost {
                id: "red_left".into(),
                team: Team::Red,
                lane: 0,
                x: -4.05,
                z: 2.55,
                hp: OUTPOST_MAX_HP,
                max_hp: OUTPOST_MAX_HP,
                alive: true,
                yaw: PI,
                cd: 0.3,
                hit_until: -999.0,
            },
            Outpost {
                id: "red_right".into(),
                team: Team::Red,
                lane: 1,
                x: 4.05,
                z: 2.55,
                hp: OUTPOST_MAX_HP,
                max_hp: OUTPOST_MAX_HP,
                alive: true,
                yaw: PI,
                cd: 0.5,
                hit_until: -999.0,
            },
            Outpost {
                id: "blue_left".into(),
                team: Team::Blue,
                lane: 0,
                x: -4.05,
                z: -2.55,
                hp: OUTPOST_MAX_HP,
                max_hp: OUTPOST_MAX_HP,
                alive: true,
                yaw: 0.0,
                cd: 0.4,
                hit_until: -999.0,
            },
            Outpost {
                id: "blue_right".into(),
                team: Team::Blue,
                lane: 1,
                x: 4.05,
                z: -2.55,
                hp: OUTPOST_MAX_HP,
                max_hp: OUTPOST_MAX_HP,
                alive: true,
                yaw: 0.0,
                cd: 0.6,
                hit_until: -999.0,
            },
        ]
    }

    pub fn drain_signals(&mut self) -> Vec<DanceSignal> {
        std::mem::take(&mut self.signals)
    }

    pub fn emit_sfx(&mut self, name: &str, now: f64, gain: f32, min_gap: f64) {
        let last = self.sfx_cd.get(name).copied().unwrap_or(-999.0);
        if (now - last) < min_gap {
            return;
        }
        self.sfx_cd.insert(name.to_string(), now);
        self.signals.push(DanceSignal::Sfx {
            name: name.to_string(),
            gain,
        });
    }

    pub fn emit_tts(&mut self, key: &str, text: String, now: f64, priority: u8, min_gap: f64) {
        let global_gap = if priority >= 2 { 4.5 } else { 7.5 };
        if (now - self.last_any_tts_t) < global_gap {
            return;
        }
        let last = self.tts_cd.get(key).copied().unwrap_or(-999.0);
        if (now - last) < min_gap {
            return;
        }
        self.tts_cd.insert(key.to_string(), now);
        self.last_any_tts_t = now;
        self.signals.push(DanceSignal::Tts { priority, text });
    }

    pub fn is_en(&self) -> bool {
        self.lang == "en"
    }

    pub fn team_name(&self, team: Team) -> &str {
        match team {
            Team::Red => &self.team_a_name,
            Team::Blue => &self.team_b_name,
        }
    }

    pub fn set_teams(&mut self, team_a: Option<&str>, team_b: Option<&str>) {
        let def_a = if self.is_en() { "USA" } else { "MEXICO" };
        let def_b = if self.is_en() { "BRAZIL" } else { "COLOMBIA" };
        if let Some(a) = team_a {
            self.team_a_name = clean_team_label(a, def_a);
        }
        if let Some(b) = team_b {
            self.team_b_name = clean_team_label(b, def_b);
        }
    }

    /// Returns `(phase_num, label, dmg_mult, wave_mult)` for 3-phase tactical escalation.
    pub fn get_match_phase(&self, now: f64) -> (u8, &'static str, f32, f32) {
        let elapsed = (now - self.round_start).max(0.0);
        let en = self.is_en();
        if elapsed < 35.0 {
            (1, if en { "P1 CONTACT" } else { "F1 CONTACTO" }, 1.00, 1.00)
        } else if elapsed < 75.0 {
            (2, if en { "P2 ASSAULT" } else { "F2 OFENSIVA" }, 1.18, 0.86)
        } else {
            (3, if en { "P3 FINAL" } else { "F3 FINAL" }, 1.38, 0.72)
        }
    }

    pub fn alive_outpost_count(&self, team: Team) -> usize {
        self.outposts.iter().filter(|o| o.alive && o.team == team).count()
    }

    /// Each surviving forward outpost grants 12.5% HQ armor mitigation (up to 25%).
    pub fn get_base_shield_mult(&self, team: Team) -> f32 {
        let cnt = self.alive_outpost_count(team) as f32;
        (1.0 - cnt * 0.125).max(0.75)
    }

    pub fn pick_team_for_user(&mut self, uname: &str, explicit: Option<Team>) -> Team {
        let key = uname.trim().to_lowercase();
        if let Some(t) = explicit {
            self.user_teams.insert(key.clone(), t);
            self.explicit_team_users.insert(key);
            return t;
        }
        if let Some(&t) = self.user_teams.get(&key) {
            return t;
        }
        let red_cnt = self.user_teams.values().filter(|&&t| t == Team::Red).count();
        let blue_cnt = self.user_teams.values().filter(|&&t| t == Team::Blue).count();
        let chosen = if red_cnt <= blue_cnt { Team::Red } else { Team::Blue };
        self.user_teams.insert(key, chosen);
        chosen
    }

    pub fn parse_chat_team_command(&self, text: &str) -> (Option<Team>, Option<&'static str>) {
        let low = text.trim().to_lowercase();
        let a_low = self.team_a_name.to_lowercase();
        let b_low = self.team_b_name.to_lowercase();

        let explicit = if low.contains(&a_low) || low.contains("rojo") || low.contains("red") || low == "a" || low == "1" {
            Some(Team::Red)
        } else if low.contains(&b_low) || low.contains("azul") || low.contains("blue") || low == "b" || low == "2" {
            Some(Team::Blue)
        } else {
            None
        };

        let action = if low.contains("cura") || low.contains("heal") || low.contains("escudo") || low.contains("shield") {
            Some("shield")
        } else if low.contains("izq") || low.contains("left") {
            Some("lane_0")
        } else if low.contains("der") || low.contains("right") {
            Some("lane_1")
        } else {
            None
        };

        (explicit, action)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_unit(
        &mut self,
        team: Team,
        unit_type: UnitType,
        uname: &str,
        lane: Option<usize>,
        now: f64,
        is_bot: bool,
        vip: bool,
        shield_sec: f64,
        scale_bonus: f32,
        hp_bonus: f32,
        z_override: Option<f32>,
    ) -> u64 {
        if self.units.len() >= 58 {
            if let Some(pos) = self.units.iter().position(|u| u.is_bot && !u.vip) {
                self.units.remove(pos);
            } else {
                self.units.remove(0);
            }
        }
        let spec = unit_type.spec();
        let chosen_lane = lane.unwrap_or((self.next_uid as usize) % 2);
        let id = self.next_uid;
        self.next_uid += 1;
        let x = LANE_XS[chosen_lane % 2] + self.rng.gen_range(-0.45..0.45);
        let z = z_override.unwrap_or(match team {
            Team::Red => BASE_Z_RED - 1.5,
            Team::Blue => BASE_Z_BLUE + 1.5,
        });
        let yaw = match team {
            Team::Red => PI,
            Team::Blue => 0.0,
        };
        let max_hp = spec.hp * hp_bonus;
        self.units.push(WarUnit {
            id,
            team,
            unit_type,
            user: uname.chars().take(16).collect(),
            lane: chosen_lane % 2,
            x,
            y: spec.y,
            z,
            yaw,
            turret_yaw: yaw,
            hp: max_hp,
            max_hp,
            atk: spec.atk,
            range: spec.range,
            speed: spec.speed,
            cd: 0.15,
            cd_max: spec.cd,
            scale: spec.scale * scale_bonus,
            radius: spec.radius,
            alive: true,
            is_bot,
            vip,
            gold: vip && hp_bonus > 1.15,
            shield_until: if shield_sec > 0.0 { now + shield_sec } else { -999.0 },
            hit_until: -999.0,
        });
        id
    }

    fn seed_initial_skirmish(&mut self, now: f64) {
        let a_low = self.team_a_name.to_lowercase();
        let b_low = self.team_b_name.to_lowercase();
        self.spawn_unit(Team::Red, UnitType::Tank, &format!("@{a_low}_mbt"), Some(0), now, true, false, 0.0, 1.0, 1.0, Some(2.9));
        self.spawn_unit(Team::Red, UnitType::Trooper, &format!("@{a_low}_sqd"), Some(1), now, true, false, 0.0, 1.0, 1.0, Some(1.8));
        self.spawn_unit(Team::Red, UnitType::Artillery, &format!("@{a_low}_mlrs"), Some(0), now, true, false, 0.0, 1.0, 1.0, Some(5.0));
        self.spawn_unit(Team::Blue, UnitType::Tank, &format!("@{b_low}_mbt"), Some(1), now, true, false, 0.0, 1.0, 1.0, Some(-2.9));
        self.spawn_unit(Team::Blue, UnitType::Trooper, &format!("@{b_low}_sqd"), Some(0), now, true, false, 0.0, 1.0, 1.0, Some(-1.8));
        self.spawn_unit(Team::Blue, UnitType::Artillery, &format!("@{b_low}_mlrs"), Some(1), now, true, false, 0.0, 1.0, 1.0, Some(-5.0));
    }

    pub fn push_kill_feed(&mut self, text: String, color: Rgb, now: f64) {
        if self.kill_feed.len() >= 4 {
            self.kill_feed.pop_back();
        }
        self.kill_feed.push_front(KillFeedItem {
            text: text.chars().take(36).collect(),
            color,
            t1: now + 4.4,
        });
    }

    pub fn push_banner(&mut self, title: String, sub: String, color: Rgb, now: f64, dur: f64) {
        self.banner = Some(TacticalBanner {
            title,
            sub,
            color,
            t0: now,
            t1: now + dur,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_vfx(&mut self, kind: &str, x: f32, y: f32, z: f32, color: Rgb, now: f64, dur: f64, max_r: f32) {
        if self.vfx3d.len() >= 150 {
            self.vfx3d.remove(0);
        }
        self.vfx3d.push(Vfx3D {
            kind: kind.to_string(),
            x,
            y,
            z,
            color,
            t0: now,
            t1: now + dur,
            max_r,
        });
    }

    fn push_crater(&mut self, x: f32, z: f32, scale: f32, now: f64, dur: f64) {
        if z.abs() < 1.55 {
            return;
        }
        if self.craters.len() >= 10 {
            self.craters.remove(0);
        }
        self.craters.push(Crater {
            x,
            z,
            scale: scale.clamp(0.55, 1.35),
            t1: now + dur,
        });
    }

    pub fn trigger_shake(&mut self, power: f32, now: f64, dur: f64) {
        if power >= self.shake_power || now > self.shake_until {
            self.shake_power = power;
            self.shake_until = now + dur;
        }
    }

    fn repair_team_structures(&mut self, team: Team, hq_heal: f32, op_heal: f32, now: f64) {
        match team {
            Team::Red => self.base_a_hp = (self.base_a_hp + hq_heal).min(self.base_max_hp),
            Team::Blue => self.base_b_hp = (self.base_b_hp + hq_heal).min(self.base_max_hp),
        }
        for op in &mut self.outposts {
            if op.alive && op.team == team {
                op.hp = (op.hp + op_heal).min(op.max_hp);
            }
        }
        let bz = if team == Team::Red { BASE_Z_RED } else { BASE_Z_BLUE };
        self.push_vfx("ring", 0.0, 0.25, bz, GREEN_255, now, 0.7, 2.8);
    }

    pub fn launch_jet_airstrike(&mut self, team: Team, user: &str, now: f64, lane: Option<usize>, bombs: usize, dmg_per_bomb: f32) {
        let chosen_lane = lane.unwrap_or((self.next_uid as usize) % 2);
        let x = LANE_XS[chosen_lane % 2];
        self.airstrikes.push(JetAirstrike {
            team,
            user: user.to_string(),
            x,
            t0: now,
            dur: 1.45,
        });
        let enemy_bz = if team == Team::Red { BASE_Z_BLUE } else { BASE_Z_RED };
        for b in 0..bombs {
            let tz = if team == Team::Red {
                -1.8 - (b as f32) * 2.1
            } else {
                1.8 + (b as f32) * 2.1
            }
            .clamp(-7.2, 7.2);
            let tz = if b + 1 == bombs { enemy_bz + if team == Team::Red { 1.0 } else { -1.0 } } else { tz };
            self.projectiles.push(Projectile {
                kind: "bomb".into(),
                team,
                user: user.to_string(),
                target: ProjectileTarget::Ground,
                sx: x,
                sy: 5.4,
                sz: tz,
                tx: x,
                ty: 0.2,
                tz,
                t0: now + 0.35 + (b as f64) * 0.16,
                dur: 0.42,
                dmg: dmg_per_bomb,
                color: team.color_255(),
            });
        }
        self.emit_sfx("missile", now, 0.80, 0.25);
    }

    fn record_mvp(&mut self, team: Team, user: &str, dmg: f32) {
        let val = dmg.max(0.0).round() as u64;
        if val == 0 {
            return;
        }
        *self.mvp_damage.entry(user.to_string()).or_insert(0) += val;
        match team {
            Team::Red => *self.mvp_damage_red.entry(user.to_string()).or_insert(0) += val,
            Team::Blue => *self.mvp_damage_blue.entry(user.to_string()).or_insert(0) += val,
        }
    }

    pub fn handle_chat(&mut self, uname: &str, text: &str, now: f64) -> Team {
        let (explicit, action) = self.parse_chat_team_command(text);
        let team = self.pick_team_for_user(uname, explicit);
        let t_name = self.team_name(team).to_string();
        let t_col = team.color_255();
        let low = uname.to_lowercase();
        let last_t = self.user_chat_cd.get(&low).copied().unwrap_or(-999.0);

        if action == Some("shield") && (now - last_t) >= 7.0 {
            self.user_chat_cd.insert(low, now);
            self.repair_team_structures(team, 180.0, 140.0, now);
            self.push_kill_feed(format!("[OK] {} HQ REPAIR ({t_name})", &uname[..uname.len().min(11)]), GREEN_255, now);
            self.emit_sfx("shield_up", now, 0.72, 0.45);
            return team;
        }

        let lane_req = match action {
            Some("lane_0") => Some(0),
            Some("lane_1") => Some(1),
            _ => None,
        };
        if (now - last_t) >= 2.0 || explicit.is_some() || lane_req.is_some() {
            self.user_chat_cd.insert(low, now);
            match team {
                Team::Red => self.open_loop_likes_red += 3,
                Team::Blue => self.open_loop_likes_blue += 3,
            }
            let is_crit = self.rng.gen_bool(0.18);
            self.spawn_unit(
                team,
                if is_crit { UnitType::Tank } else { UnitType::Trooper },
                uname,
                lane_req,
                now,
                false,
                is_crit,
                if is_crit { 4.0 } else { 0.0 },
                if is_crit { 1.12 } else { 1.0 },
                if is_crit { 1.50 } else { 1.0 },
                None,
            );
            if is_crit {
                self.push_kill_feed(format!("CRIT! {} -> [{t_name}] GOLD MBT", &uname[..uname.len().min(10)]), GOLD_255, now);
                self.emit_sfx("combo_chime", now, 0.80, 0.35);
            } else {
                self.push_kill_feed(format!("{} -> [{t_name}] +AT", &uname[..uname.len().min(11)]), t_col, now);
            }
        }
        team
    }

    fn add_team_supply(&mut self, team: Team, amount: f32, uname: &str, now: f64) {
        match team {
            Team::Red => {
                self.supply_red += amount;
                if self.supply_red >= 100.0 {
                    self.supply_red -= 100.0;
                    self.spawn_unit(Team::Red, UnitType::Tank, uname, Some(0), now, false, false, 3.0, 1.0, 1.0, None);
                    let tn = self.team_a_name.clone();
                    self.push_kill_feed(format!("SUPPLY 100% [{tn}] -> +MBT!"), GOLD_255, now);
                    self.emit_sfx("cannon", now, 0.70, 0.25);
                }
            }
            Team::Blue => {
                self.supply_blue += amount;
                if self.supply_blue >= 100.0 {
                    self.supply_blue -= 100.0;
                    self.spawn_unit(Team::Blue, UnitType::Tank, uname, Some(1), now, false, false, 3.0, 1.0, 1.0, None);
                    let tn = self.team_b_name.clone();
                    self.push_kill_feed(format!("SUPPLY 100% [{tn}] -> +MBT!"), GOLD_255, now);
                    self.emit_sfx("cannon", now, 0.70, 0.25);
                }
            }
        }
    }

    pub fn handle_like(&mut self, uname: &str, count: u32, tot_likes: u32, now: f64) -> Team {
        let team = self.pick_team_for_user(uname, None);
        let t_name = self.team_name(team).to_string();
        let t_col = team.color_255();
        let add_sup = (5.5 + (count as f32) * 2.5).min(35.0);
        self.add_team_supply(team, add_sup, uname, now);
        match team {
            Team::Red => self.open_loop_likes_red += count.max(1),
            Team::Blue => self.open_loop_likes_blue += count.max(1),
        }
        if tot_likes.is_multiple_of(5) || count >= 5 {
            self.spawn_unit(team, UnitType::Tank, uname, None, now, false, false, 2.5, 1.0, 1.0, None);
            self.emit_sfx("like_boost", now, 0.66, 0.20);
            self.emit_sfx("cannon", now, 0.58, 0.25);
            self.push_kill_feed(format!("LIKE {} -> +MBT [{t_name}]", &uname[..uname.len().min(10)]), t_col, now);
        } else {
            self.spawn_unit(team, UnitType::Trooper, uname, None, now, false, false, 0.0, 1.0, 1.0, None);
            self.emit_sfx("like_boost", now, 0.56, 0.22);
            self.push_kill_feed(format!("LIKE {} -> +AT [{t_name}]", &uname[..uname.len().min(10)]), t_col, now);
        }
        team
    }

    pub fn handle_follow(&mut self, uname: &str, now: f64) -> Team {
        let team = self.pick_team_for_user(uname, None);
        let t_name = self.team_name(team).to_string();
        let t_col = team.color_255();
        self.spawn_unit(team, UnitType::Tank, uname, None, now, false, true, 7.0, 1.0, 1.0, None);
        self.emit_sfx("shield_up", now, 0.76, 0.45);
        self.push_kill_feed(format!("FOLLOW {} -> MBT [{t_name}]", &uname[..uname.len().min(11)]), GOLD_255, now);
        self.push_banner(format!("ALLIED COMMANDER: {uname}"), format!("+Armored Tank ({t_name})"), t_col, now, 2.2);
        team
    }

    /// Fearless guaranteed gift execution across 5 coin tiers (1, 5, 20, 30, 100+).
    pub fn handle_gift(&mut self, uname: &str, total_coins: u32, _gift_name: &str, now: f64) -> (Team, &'static str, String) {
        let team = self.pick_team_for_user(uname, None);
        let t_name = self.team_name(team).to_string();
        let t_col = team.color_255();

        if total_coins >= 100 {
            self.supreme_commander = Some((uname.to_string(), team, total_coins));
            self.spawn_unit(team, UnitType::Titan, uname, Some(0), now, false, true, 16.0, 1.18, 1.60, None);
            self.launch_jet_airstrike(team, uname, now, Some(0), 3, 130.0);
            self.launch_jet_airstrike(team, uname, now + 0.25, Some(1), 3, 130.0);
            let tz = if team == Team::Red { BASE_Z_BLUE + 1.2 } else { BASE_Z_RED - 1.2 };
            self.projectiles.push(Projectile {
                kind: "nuke".into(),
                team,
                user: uname.to_string(),
                target: ProjectileTarget::Base(team.enemy()),
                sx: 0.0,
                sy: 15.0,
                sz: tz,
                tx: 0.0,
                ty: 0.2,
                tz,
                t0: now,
                dur: 0.85,
                dmg: 700.0,
                color: ORANGE_255,
            });
            self.push_vfx("ring", 0.0, 0.16, tz, RED_255, now, 0.85, 4.6);
            self.push_vfx("beam", 0.0, 0.12, tz, RED_255, now, 0.85, 0.25);
            self.emit_sfx("nuke_siren", now, 0.92, 0.8);
            self.push_kill_feed(format!(">> NUKE! {} [{t_name}] ({total_coins})", &uname[..uname.len().min(10)]), GOLD_255, now);
            let msg = format!("Nuke + Twin F-35 + Coloso for {t_name}!");
            self.push_banner(format!("NUKE STRIKE: {uname}"), msg.clone(), GOLD_255, now, 3.2);
            (team, "hand_hearts", msg)
        } else if total_coins >= 30 {
            self.spawn_unit(team, UnitType::Titan, uname, None, now, false, true, 12.0, 1.10, 1.20, None);
            self.repair_team_structures(team, 300.0, 200.0, now);
            self.trigger_shake(0.55, now, 0.45);
            self.emit_sfx("titan", now, 0.88, 0.4);
            self.push_kill_feed(format!(">> COLOSO 2X {} [{t_name}]", &uname[..uname.len().min(10)]), GOLD_255, now);
            let msg = format!("2X Armored Coloso + HQ Repair for {t_name}!");
            self.push_banner(format!("2X COLOSO: {uname}"), msg.clone(), t_col, now, 2.6);
            (team, "doughnut", msg)
        } else if total_coins >= 20 {
            self.spawn_unit(team, UnitType::Artillery, uname, None, now, false, true, 8.0, 1.0, 1.0, None);
            self.launch_jet_airstrike(team, uname, now, None, 3, 135.0);
            let src_z = if team == Team::Red { BASE_Z_RED - 1.2 } else { BASE_Z_BLUE + 1.2 };
            let enemy_bz = if team == Team::Red { BASE_Z_BLUE } else { BASE_Z_RED };
            for k in 0..6 {
                let tx = LANE_XS[k % 2] + self.rng.gen_range(-0.6..0.6);
                let tz = enemy_bz + if team == Team::Red { 1.0 } else { -1.0 };
                self.projectiles.push(Projectile {
                    kind: "missile".into(),
                    team,
                    user: uname.to_string(),
                    target: ProjectileTarget::Ground,
                    sx: LANE_XS[k % 2],
                    sy: 1.15,
                    sz: src_z,
                    tx,
                    ty: 0.35,
                    tz,
                    t0: now + (k as f64) * 0.08,
                    dur: 0.62,
                    dmg: 135.0,
                    color: t_col,
                });
            }
            self.emit_sfx("missile", now, 0.84, 0.28);
            self.push_kill_feed(format!(">> JET+MLRS {} [{t_name}]", &uname[..uname.len().min(10)]), t_col, now);
            let msg = format!("F-35 Airstrike + 6 Missiles + MLRS for {t_name}!");
            self.push_banner(format!("AIRSTRIKE + MLRS: {uname}"), msg.clone(), t_col, now, 2.5);
            (team, "headphones", msg)
        } else if total_coins >= 5 {
            self.spawn_unit(team, UnitType::Heli, uname, None, now, false, true, 8.0, 1.0, 1.0, None);
            self.repair_team_structures(team, 220.0, 160.0, now);
            self.emit_sfx("heli_deploy", now, 0.84, 0.35);
            self.push_kill_feed(format!(">> APACHE {} [{t_name}]", &uname[..uname.len().min(10)]), t_col, now);
            let msg = format!("Anti-Tank Apache + HQ Repair for {t_name}!");
            self.push_banner(format!("APACHE + REPAIR: {uname}"), msg.clone(), t_col, now, 2.3);
            (team, "finger_heart", msg)
        } else {
            self.spawn_unit(team, UnitType::Tank, uname, Some(0), now, false, true, 4.0, 1.0, 1.0, None);
            self.spawn_unit(team, UnitType::Tank, uname, Some(1), now, false, true, 4.0, 1.0, 1.0, None);
            self.emit_sfx("cannon", now, 0.74, 0.24);
            self.push_kill_feed(format!(">> +2 MBT {} [{t_name}]", &uname[..uname.len().min(10)]), t_col, now);
            let msg = format!("+2 Shielded MBT Tanks for {t_name}!");
            self.push_banner(format!("2x MBT TANKS: {uname}"), msg.clone(), t_col, now, 1.9);
            (team, "rose", msg)
        }
    }

    fn damage_outpost(&mut self, op_idx: usize, raw_dmg: f32, attacker_team: Team, attacker_user: &str, now: f64) {
        if self.victory.is_some() || !self.outposts[op_idx].alive {
            return;
        }
        self.outposts[op_idx].hp = (self.outposts[op_idx].hp - raw_dmg).max(0.0);
        self.outposts[op_idx].hit_until = now + 0.14;
        self.record_mvp(attacker_team, attacker_user, raw_dmg);
        if self.outposts[op_idx].hp <= 0.0 {
            self.outposts[op_idx].alive = false;
            let ox = self.outposts[op_idx].x;
            let oz = self.outposts[op_idx].z;
            let def_team = self.outposts[op_idx].team;
            let def_name = self.team_name(def_team).to_string();
            self.trigger_shake(0.75, now, 0.55);
            self.emit_sfx("explosion", now, 0.92, 0.18);
            self.push_crater(ox, oz, 1.15, now, 18.0);
            self.push_vfx("explosion", ox, 0.85, oz, ORANGE_255, now, 0.85, 2.5);
            self.push_vfx("ring", ox, 0.18, oz, GOLD_255, now, 0.70, 3.2);
            self.push_kill_feed(format!("BUNKER {def_name} DESTROYED!"), attacker_team.color_255(), now);
            self.emit_sfx("alarm_comeback", now, 0.72, 1.0);
            let msg = if self.is_en() {
                format!("{def_name} bunker just went down! Their base is wide open!")
            } else {
                format!("¡Cayó un búnker de {def_name}! ¡Su base queda expuesta!")
            };
            self.emit_tts("outpost_down", msg, now, 2, 10.0);
            let delta = if attacker_team == Team::Red { 28.0 } else { -28.0 };
            self.sector_control = (self.sector_control + delta).clamp(-100.0, 100.0);
        }
    }

    pub fn damage_base(&mut self, target_team: Team, dmg: f32, attacker_user: &str, now: f64, bypass_shield: bool) {
        if self.victory.is_some() {
            return;
        }
        let atk_team = target_team.enemy();
        let eff_dmg = if bypass_shield {
            dmg
        } else {
            dmg * self.get_base_shield_mult(target_team)
        };
        self.record_mvp(atk_team, attacker_user, eff_dmg);
        match target_team {
            Team::Blue => {
                self.base_b_hp = (self.base_b_hp - eff_dmg).max(0.0);
                self.base_b_hit_until = now + 0.14;
                if self.base_b_hp <= 0.0 {
                    self.declare_victory(Team::Red, now);
                }
            }
            Team::Red => {
                self.base_a_hp = (self.base_a_hp - eff_dmg).max(0.0);
                self.base_a_hit_until = now + 0.14;
                if self.base_a_hp <= 0.0 {
                    self.declare_victory(Team::Blue, now);
                }
            }
        }
    }

    fn declare_victory(&mut self, winner: Team, now: f64) {
        match winner {
            Team::Red => self.team_a_wins += 1,
            Team::Blue => self.team_b_wins += 1,
        }
        let win_name = self.team_name(winner).to_string();
        let mvp_map = match winner {
            Team::Red => &self.mvp_damage_red,
            Team::Blue => &self.mvp_damage_blue,
        };
        let (mvp_user, mvp_dmg) = mvp_map
            .iter()
            .max_by_key(|(_, v)| **v)
            .map(|(k, v)| (k.clone(), *v))
            .unwrap_or_else(|| ("@commander".to_string(), 0));

        let title = if self.is_en() {
            format!("{win_name} VICTORY!")
        } else {
            format!("¡VICTORIA {win_name}!")
        };
        self.victory = Some(VictoryBanner {
            winner,
            title,
            mvp_user,
            mvp_dmg,
            color: winner.color_255(),
            t0: now,
            t1: now + 4.2,
        });
        self.trigger_shake(1.15, now, 0.95);
        self.nuke_flash_until = now + 0.35;
        self.emit_sfx("nuke_boom", now, 0.95, 0.4);
        self.emit_sfx("victory", now, 0.92, 1.0);
        let tts = if self.is_en() {
            format!("Victory for {win_name}! Rematch starts in five seconds!")
        } else {
            format!("¡Victoria para {win_name}! ¡La revancha empieza en cinco segundos!")
        };
        self.emit_tts("victory", tts, now, 2, 6.0);
    }

    pub fn reset_round(&mut self, now: f64) {
        self.round_num += 1;
        self.round_start = now;
        self.base_a_hp = self.base_max_hp;
        self.base_b_hp = self.base_max_hp;
        self.outposts = Self::build_initial_outposts();
        self.sector_control = 0.0;
        self.supply_red = 20.0;
        self.supply_blue = 20.0;
        self.airstrikes.clear();
        self.supreme_commander = None;
        self.units.clear();
        self.projectiles.clear();
        self.vfx3d.clear();
        self.craters.clear();
        self.mvp_damage.clear();
        self.mvp_damage_red.clear();
        self.mvp_damage_blue.clear();
        self.victory = None;
        self.last_wave_t = now - 1.2;
        self.next_open_loop_t = now + 22.0;
        self.open_loop_likes_red = 0;
        self.open_loop_likes_blue = 0;
        if self.ambient_bots {
            self.seed_initial_skirmish(now);
        }
    }

    pub fn get_open_loop_state(&self, now: f64) -> (u32, &'static str, &'static str, u32) {
        let loops: &[(&str, &str)] = if self.is_en() {
            &[
                ("TACTICAL MISSILE", "3X JET AIRSTRIKE"),
                ("ARMORED SURGE", "+2 TANKS + APACHE"),
                ("MLRS BARRAGE", "+MLRS + HQ REPAIR"),
            ]
        } else {
            &[
                ("MISIL TACTICO", "ATAQUE JET X3"),
                ("OLEADA BLINDADA", "+2 TANQUES + APACHE"),
                ("BOMBARDEO MLRS", "+MLRS + CURA HQ"),
            ]
        };
        let (title, sub) = loops[self.open_loop_idx % loops.len()];
        let rem = (self.next_open_loop_t - now).ceil().max(0.0) as u32;
        let rl = self.open_loop_likes_red as f32;
        let bl = self.open_loop_likes_blue as f32;
        let share = if rl + bl > 0.0 {
            rl / (rl + bl)
        } else {
            0.5 + (self.sector_control / 260.0).clamp(-0.18, 0.18)
        };
        let red_pct = (share * 100.0).clamp(12.0, 88.0).round() as u32;
        (rem, title, sub, red_pct)
    }

    fn trigger_open_loop_event(&mut self, now: f64) {
        let (_, title, sub, red_pct) = self.get_open_loop_state(now);
        let winner = if red_pct >= 50 { Team::Red } else { Team::Blue };
        let wname = self.team_name(winner).to_string();
        match self.open_loop_idx % 3 {
            0 => self.launch_jet_airstrike(winner, &format!("EVENT_{wname}"), now, None, 3, 130.0),
            1 => {
                self.spawn_unit(winner, UnitType::Tank, &format!("@{}_elite", wname.to_lowercase()), Some(0), now, false, true, 4.0, 1.0, 1.0, None);
                self.spawn_unit(winner, UnitType::Heli, &format!("@{}_air", wname.to_lowercase()), Some(1), now, false, true, 4.0, 1.0, 1.0, None);
            }
            _ => {
                self.spawn_unit(winner, UnitType::Artillery, &format!("@{}_mlrs", wname.to_lowercase()), None, now, false, true, 4.0, 1.0, 1.0, None);
                self.repair_team_structures(winner, 260.0, 180.0, now);
            }
        }
        self.push_banner(format!("{title}!"), format!("{wname} • {sub}"), winner.color_255(), now, 2.5);
        self.emit_sfx("combo_chime", now, 0.85, 0.4);
        self.open_loop_idx += 1;
        self.open_loop_likes_red = 0;
        self.open_loop_likes_blue = 0;
        self.next_open_loop_t = now + self.open_loop_interval;
    }

    /// Advance the war simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32, now: f64, is_fever: bool) {
        let dt = dt.clamp(0.001, 0.12);

        // Expire VFX, craters, airstrikes, kill feed
        self.vfx3d.retain(|v| now <= v.t1);
        self.craters.retain(|c| now <= c.t1);
        self.airstrikes.retain(|j| now <= j.t0 + j.dur);
        while let Some(back) = self.kill_feed.back() {
            if now > back.t1 {
                self.kill_feed.pop_back();
            } else {
                break;
            }
        }

        if let Some(vic) = &self.victory {
            if now >= vic.t1 {
                self.reset_round(now);
            }
            return;
        }

        // Round timer expiration
        if (now - self.round_start) >= self.round_duration {
            let winner = if self.base_a_hp >= self.base_b_hp {
                Team::Red
            } else {
                Team::Blue
            };
            self.declare_victory(winner, now);
            return;
        }

        let (phase_num, _, phase_dmg_mult, wave_mult) = self.get_match_phase(now);

        // Ambient bot waves
        let wave_interval = 4.6 * (wave_mult as f64);
        if self.ambient_bots && (now - self.last_wave_t) >= wave_interval {
            self.last_wave_t = now;
            let lane = ((self.next_uid / 2) % 2) as usize;
            let utype = match self.next_uid % 5 {
                0 => UnitType::Tank,
                3 if phase_num >= 2 => UnitType::Artillery,
                _ => UnitType::Trooper,
            };
            let a_tag = format!("@{}_{}", self.team_a_name.to_lowercase(), self.next_uid % 99);
            let b_tag = format!("@{}_{}", self.team_b_name.to_lowercase(), (self.next_uid + 1) % 99);
            self.spawn_unit(Team::Red, utype, &a_tag, Some(lane), now, true, false, 0.0, 1.0, 1.0, None);
            self.spawn_unit(Team::Blue, utype, &b_tag, Some(lane), now, true, false, 0.0, 1.0, 1.0, None);
        }

        // Passive supply generation from alive outposts
        self.supply_red = (self.supply_red + dt * (1.2 + self.alive_outpost_count(Team::Red) as f32 * 0.9)).min(99.0);
        self.supply_blue = (self.supply_blue + dt * (1.2 + self.alive_outpost_count(Team::Blue) as f32 * 0.9)).min(99.0);

        // Resolve projectiles
        let projs = std::mem::take(&mut self.projectiles);
        let mut next_projs = Vec::with_capacity(projs.len());
        for p in projs {
            if now < p.t0 {
                next_projs.push(p);
                continue;
            }
            let prog = (now - p.t0) / p.dur.max(0.05);
            if prog < 1.0 {
                next_projs.push(p);
                continue;
            }
            let enemy_team = p.team.enemy();
            if p.kind == "nuke" {
                self.trigger_shake(1.45, now, 0.95);
                self.nuke_flash_until = now + 0.45;
                self.emit_sfx("nuke_boom", now, 0.98, 0.4);
                self.push_crater(p.tx, p.tz, 1.35, now, 16.0);
                self.push_vfx("mushroom", p.tx, 0.25, p.tz, ORANGE_255, now, 1.65, 4.2);
                self.push_vfx("ring", p.tx, 0.22, p.tz, GOLD_255, now, 1.20, 6.4);
                for u in &mut self.units {
                    if u.alive && u.team == enemy_team && (u.x - p.tx).hypot(u.z - p.tz) <= 7.0 {
                        u.hp -= 480.0;
                        u.hit_until = now + 0.16;
                        if u.hp <= 0.0 {
                            u.alive = false;
                        }
                    }
                }
                for op_i in 0..self.outposts.len() {
                    if self.outposts[op_i].alive
                        && self.outposts[op_i].team == enemy_team
                        && (self.outposts[op_i].x - p.tx).hypot(self.outposts[op_i].z - p.tz) <= 6.8
                    {
                        self.damage_outpost(op_i, 420.0, p.team, &p.user, now);
                    }
                }
                self.damage_base(enemy_team, p.dmg, &p.user, now, true);
            } else if p.kind == "missile" || p.kind == "bomb" {
                self.trigger_shake(0.32, now, 0.22);
                self.emit_sfx("explosion", now, 0.74, 0.20);
                self.push_crater(p.tx, p.tz, 0.85, now, 9.5);
                self.push_vfx("explosion", p.tx, 0.55, p.tz, ORANGE_255, now, 0.58, 1.85);
                let splash_r = if p.kind == "bomb" { 2.6 } else { 2.35 };
                for u in &mut self.units {
                    if u.alive && u.team == enemy_team && (u.x - p.tx).hypot(u.z - p.tz) <= splash_r {
                        let mult = UnitType::Artillery.counter_vs_unit(u.unit_type);
                        let shield_m = if now < u.shield_until { 0.35 } else { 1.0 };
                        u.hp -= p.dmg * mult * shield_m;
                        u.hit_until = now + 0.14;
                        if u.hp <= 0.0 {
                            u.alive = false;
                        }
                    }
                }
                for op_i in 0..self.outposts.len() {
                    if self.outposts[op_i].alive
                        && self.outposts[op_i].team == enemy_team
                        && (self.outposts[op_i].x - p.tx).hypot(self.outposts[op_i].z - p.tz) <= 2.3
                    {
                        self.damage_outpost(op_i, p.dmg * 1.25, p.team, &p.user, now);
                    }
                }
                let bz = if enemy_team == Team::Blue { BASE_Z_BLUE } else { BASE_Z_RED };
                if (p.tz - bz).abs() <= 3.1 {
                    self.damage_base(enemy_team, p.dmg * 0.90, &p.user, now, false);
                }
            } else {
                self.push_vfx("explosion", p.tx, p.ty, p.tz, ORANGE_255, now, 0.30, 0.95);
                match p.target {
                    ProjectileTarget::Base(bt) => self.damage_base(bt, p.dmg, &p.user, now, false),
                    ProjectileTarget::Outpost(ref oid) => {
                        if let Some(op_i) = self.outposts.iter().position(|o| o.id == *oid) {
                            self.damage_outpost(op_i, p.dmg, p.team, &p.user, now);
                        }
                    }
                    ProjectileTarget::Unit(uid) => {
                        if let Some(tgt) = self.units.iter_mut().find(|u| u.alive && u.id == uid) {
                            let shield_m = if now < tgt.shield_until { 0.35 } else { 1.0 };
                            let dmg = p.dmg * shield_m;
                            tgt.hp -= dmg;
                            tgt.hit_until = now + 0.12;
                            let killed = tgt.hp <= 0.0;
                            if killed {
                                tgt.alive = false;
                            }
                            self.record_mvp(p.team, &p.user, dmg);
                            if killed {
                                self.emit_sfx("explosion", now, 0.65, 0.22);
                            }
                        }
                    }
                    ProjectileTarget::Ground => {}
                }
            }
        }
        self.projectiles = next_projs;

        // Unit AI, targeting, firing, movement, and central sector capture
        let mut red_cap = 0.0f32;
        let mut blue_cap = 0.0f32;
        let mut red_z_sum = 0.0f32;
        let mut red_cnt = 0usize;
        let mut blue_z_sum = 0.0f32;
        let mut blue_cnt = 0usize;

        let snapshot: Vec<(u64, Team, UnitType, f32, f32, f32, bool)> = self
            .units
            .iter()
            .filter(|u| u.alive)
            .map(|u| (u.id, u.team, u.unit_type, u.x, u.y, u.z, u.unit_type == UnitType::Titan))
            .collect();

        let mut spawned_projs: Vec<Projectile> = Vec::new();
        let mut fired_cannon = false;
        let mut fired_missile = false;

        for u in &mut self.units {
            if !u.alive {
                continue;
            }
            match u.team {
                Team::Red => {
                    red_z_sum += u.z;
                    red_cnt += 1;
                }
                Team::Blue => {
                    blue_z_sum += u.z;
                    blue_cnt += 1;
                }
            }
            if u.z.abs() <= 2.35 {
                let cp = u.unit_type.spec().capture_power;
                if u.team == Team::Red {
                    red_cap += cp;
                } else {
                    blue_cap += cp;
                }
            }
            u.cd = (u.cd - dt).max(0.0);

            let enemy_team = u.team.enemy();
            let enemy_bz = if u.team == Team::Red { BASE_Z_BLUE } else { BASE_Z_RED };

            // Find best enemy unit or outpost
            let mut best_score = -1.0f32;
            let mut best_target: Option<(ProjectileTarget, f32, f32, f32, f32)> = None;

            for &(oid, oteam, otype, ox, oy, oz, _) in &snapshot {
                if oteam == u.team {
                    continue;
                }
                if u.unit_type == UnitType::Trooper && otype == UnitType::Heli {
                    continue;
                }
                let d = (ox - u.x).hypot(oz - u.z);
                if d <= u.range {
                    let cm = u.unit_type.counter_vs_unit(otype);
                    let sc = 2.0 * cm / d.max(0.9);
                    if sc > best_score {
                        best_score = sc;
                        best_target = Some((ProjectileTarget::Unit(oid), ox, oy + 0.5, oz, cm));
                    }
                }
            }

            for op in &self.outposts {
                if !op.alive || op.team != enemy_team {
                    continue;
                }
                let d = (op.x - u.x).hypot(op.z - u.z);
                if d <= u.range + 0.8 {
                    let cm = u.unit_type.counter_vs_outpost();
                    let sc = 2.15 * cm / d.max(1.0);
                    if sc > best_score {
                        best_score = sc;
                        best_target = Some((ProjectileTarget::Outpost(op.id.clone()), op.x, 0.72, op.z, cm));
                    }
                }
            }

            let dist_base = u.x.hypot(enemy_bz - u.z);
            if best_target.is_none() && dist_base <= u.range + 1.8 {
                best_target = Some((
                    ProjectileTarget::Base(enemy_team),
                    0.0,
                    1.25,
                    enemy_bz,
                    u.unit_type.counter_vs_base(),
                ));
            }

            if let Some((target, tx, ty, tz, cm)) = best_target {
                let aim_yaw = (tx - u.x).atan2(tz - u.z);
                u.turret_yaw += angle_diff(u.turret_yaw, aim_yaw) * (dt * 8.5).min(1.0);
                if u.unit_type != UnitType::Tank {
                    u.yaw = u.turret_yaw;
                }
                if u.cd <= 0.0 {
                    let has_aura = snapshot.iter().any(|&(tid, tt, _, tx2, _, tz2, is_titan)| {
                        is_titan && tt == u.team && tid != u.id && (tx2 - u.x).hypot(tz2 - u.z) <= 3.6
                    });
                    u.cd = u.cd_max * if is_fever { 0.78 } else { 1.0 } * if has_aura { 0.80 } else { 1.0 };
                    let is_missile = matches!(u.unit_type, UnitType::Artillery | UnitType::Heli);
                    if is_missile {
                        fired_missile = true;
                    } else {
                        fired_cannon = true;
                    }
                    spawned_projs.push(Projectile {
                        kind: if is_missile { "missile" } else { "shell" }.into(),
                        team: u.team,
                        user: u.user.clone(),
                        target,
                        sx: u.x,
                        sy: u.y + 0.55,
                        sz: u.z,
                        tx,
                        ty,
                        tz,
                        t0: now,
                        dur: if is_missile { 0.44 } else { 0.21 },
                        dmg: u.atk * cm * phase_dmg_mult,
                        color: if u.gold { GOLD_255 } else { u.team.color_255() },
                    });
                }
            } else {
                // Advance along lane across bridge toward enemy HQ
                let lane_x = LANE_XS[u.lane % 2];
                let want_x = if u.unit_type != UnitType::Heli && u.z.abs() < 3.6 {
                    lane_x
                } else if (u.team == Team::Red && u.z < -4.2) || (u.team == Team::Blue && u.z > 4.2) {
                    0.0
                } else {
                    lane_x
                };
                let dx = want_x - u.x;
                let dz = enemy_bz - u.z;
                let dlen = dx.hypot(dz).max(1e-4);
                let spd = u.speed * if is_fever { 1.20 } else { 1.0 };
                u.x += (dx / dlen) * spd * dt;
                u.z += (dz / dlen) * spd * dt;
                let move_yaw = (dx / dlen).atan2(dz / dlen);
                u.yaw += angle_diff(u.yaw, move_yaw) * (dt * 7.5).min(1.0);
                u.turret_yaw += angle_diff(u.turret_yaw, u.yaw) * (dt * 6.5).min(1.0);
            }

            // Clamp to valley & steel bridge guardrails
            if u.unit_type == UnitType::Heli {
                u.x = u.x.clamp(-4.9, 4.9);
                u.z = u.z.clamp(-6.9, 6.9);
            } else {
                u.x = u.x.clamp(-4.85 + u.radius * 0.4, 4.85 - u.radius * 0.4);
                u.z = u.z.clamp(-6.35, 6.35);
                if u.z.abs() < 1.38 {
                    if u.x < 0.0 {
                        u.x = u.x.clamp(-3.45 + u.radius * 0.25, -1.85 - u.radius * 0.25);
                    } else {
                        u.x = u.x.clamp(1.85 + u.radius * 0.25, 3.45 - u.radius * 0.25);
                    }
                }
            }
        }

        self.projectiles.extend(spawned_projs);
        if fired_missile {
            self.emit_sfx("missile", now, 0.44, 0.24);
        } else if fired_cannon {
            self.emit_sfx("cannon", now, 0.42, 0.22);
        }
        self.units.retain(|u| u.alive);

        if red_cnt > 0 && blue_cnt > 0 {
            let avg_r = red_z_sum / (red_cnt as f32);
            let avg_b = blue_z_sum / (blue_cnt as f32);
            self.frontline_z = self.frontline_z * 0.92 + ((avg_r + avg_b) * 0.5) * 0.08;
        }

        // Central sector dominance -> automatic Jet Airstrike at ±100!
        let cap_delta = (red_cap - blue_cap) * 5.2 * dt;
        if cap_delta.abs() > 1e-4 {
            self.sector_control = (self.sector_control + cap_delta).clamp(-100.0, 100.0);
            if self.sector_control >= 100.0 {
                self.sector_control = 32.0;
                let tn = self.team_a_name.clone();
                self.launch_jet_airstrike(Team::Red, &format!("SECTOR_{tn}"), now, None, 3, 120.0);
                self.push_kill_feed(format!("CENTER {tn} -> JET STRIKE!"), RED_255, now);
            } else if self.sector_control <= -100.0 {
                self.sector_control = -32.0;
                let tn = self.team_b_name.clone();
                self.launch_jet_airstrike(Team::Blue, &format!("SECTOR_{tn}"), now, None, 3, 120.0);
                self.push_kill_feed(format!("CENTER {tn} -> JET STRIKE!"), BLUE_255, now);
            }
        }

        if self.victory.is_none() && now >= self.next_open_loop_t {
            self.trigger_open_loop_event(now);
        }
    }

    /// Build 3D draw instances for `WarRenderer3D`.
    pub fn build_draw_instances(&self, now: f64) -> Vec<DrawInstance> {
        let mut out = Vec::with_capacity(self.units.len() + self.projectiles.len() + self.vfx3d.len() + 16);

        for c in &self.craters {
            out.push(DrawInstance {
                kind: InstanceKind::Crater,
                pos: Vec3::new(c.x, 0.02, c.z),
                yaw: 0.0,
                turret_yaw: 0.0,
                scale: c.scale,
                color: (30, 26, 24),
                accent: (60, 52, 44),
                hp_ratio: None,
                shield: false,
                hit_flash: false,
                label: None,
            });
        }

        // Main HQs
        out.push(DrawInstance {
            kind: InstanceKind::BaseCitadel,
            pos: Vec3::new(0.0, 0.2, BASE_Z_RED),
            yaw: self.base_a_yaw,
            turret_yaw: self.base_a_yaw,
            scale: 1.0,
            color: RED_255,
            accent: GOLD_255,
            hp_ratio: Some(self.base_a_hp / self.base_max_hp),
            shield: self.alive_outpost_count(Team::Red) > 0,
            hit_flash: now < self.base_a_hit_until,
            label: Some(self.team_a_name.clone()),
        });
        out.push(DrawInstance {
            kind: InstanceKind::BaseCitadel,
            pos: Vec3::new(0.0, 0.2, BASE_Z_BLUE),
            yaw: self.base_b_yaw,
            turret_yaw: self.base_b_yaw,
            scale: 1.0,
            color: BLUE_255,
            accent: CYAN_255,
            hp_ratio: Some(self.base_b_hp / self.base_max_hp),
            shield: self.alive_outpost_count(Team::Blue) > 0,
            hit_flash: now < self.base_b_hit_until,
            label: Some(self.team_b_name.clone()),
        });

        // 4 Forward Outposts
        for op in &self.outposts {
            out.push(DrawInstance {
                kind: if op.alive { InstanceKind::Outpost } else { InstanceKind::OutpostRuins },
                pos: Vec3::new(op.x, 0.1, op.z),
                yaw: op.yaw,
                turret_yaw: op.yaw,
                scale: 0.95,
                color: op.team.color_255(),
                accent: GOLD_255,
                hp_ratio: if op.alive { Some(op.hp / op.max_hp) } else { None },
                shield: false,
                hit_flash: now < op.hit_until,
                label: None,
            });
        }

        // Active Units
        for u in &self.units {
            if !u.alive {
                continue;
            }
            let kind = match u.unit_type {
                UnitType::Trooper => InstanceKind::Trooper,
                UnitType::Tank => InstanceKind::Tank,
                UnitType::Heli => InstanceKind::Heli,
                UnitType::Artillery => InstanceKind::Artillery,
                UnitType::Titan => InstanceKind::Titan,
            };
            out.push(DrawInstance {
                kind,
                pos: Vec3::new(u.x, u.y, u.z),
                yaw: u.yaw,
                turret_yaw: u.turret_yaw,
                scale: u.scale,
                color: if u.gold { GOLD_255 } else { u.team.color_255() },
                accent: if u.vip { GOLD_255 } else { (230, 236, 245) },
                hp_ratio: Some(u.hp / u.max_hp),
                shield: now < u.shield_until,
                hit_flash: now < u.hit_until,
                label: if !u.is_bot { Some(u.user.clone()) } else { None },
            });
        }

        // Supersonic Fighter Jets
        for j in &self.airstrikes {
            let p = ((now - j.t0) / j.dur).clamp(0.0, 1.0) as f32;
            let z = if j.team == Team::Red {
                9.5 - p * 19.0
            } else {
                -9.5 + p * 19.0
            };
            out.push(DrawInstance {
                kind: InstanceKind::FighterJet,
                pos: Vec3::new(j.x, 4.8, z),
                yaw: if j.team == Team::Red { PI } else { 0.0 },
                turret_yaw: 0.0,
                scale: 1.15,
                color: j.team.color_255(),
                accent: GOLD_255,
                hp_ratio: None,
                shield: false,
                hit_flash: false,
                label: None,
            });
        }

        // Projectiles
        for p in &self.projectiles {
            if now < p.t0 {
                continue;
            }
            let f = ((now - p.t0) / p.dur.max(0.05)).clamp(0.0, 1.0) as f32;
            let x = p.sx + (p.tx - p.sx) * f;
            let z = p.sz + (p.tz - p.sz) * f;
            let arc = if p.kind == "missile" { (f * PI).sin() * 2.4 } else { 0.0 };
            let y = p.sy + (p.ty - p.sy) * f + arc;
            let kind = match p.kind.as_str() {
                "nuke" => InstanceKind::ProjectileNuke,
                "missile" | "bomb" => InstanceKind::ProjectileMissile,
                _ => InstanceKind::ProjectileShell,
            };
            out.push(DrawInstance {
                kind,
                pos: Vec3::new(x, y, z),
                yaw: 0.0,
                turret_yaw: 0.0,
                scale: 1.0,
                color: p.color,
                accent: GOLD_255,
                hp_ratio: None,
                shield: false,
                hit_flash: false,
                label: None,
            });
        }

        // VFX
        for v in &self.vfx3d {
            let f = ((now - v.t0) / (v.t1 - v.t0).max(0.05)).clamp(0.0, 1.0) as f32;
            let kind = match v.kind.as_str() {
                "mushroom" => InstanceKind::VfxMushroom,
                "ring" => InstanceKind::VfxRing,
                "smoke" => InstanceKind::VfxSmoke,
                "beam" => InstanceKind::VfxBeam,
                _ => InstanceKind::VfxExplosion,
            };
            out.push(DrawInstance {
                kind,
                pos: Vec3::new(v.x, v.y, v.z),
                yaw: 0.0,
                turret_yaw: 0.0,
                scale: v.max_r * (0.35 + f * 0.85),
                color: v.color,
                accent: GOLD_255,
                hp_ratio: None,
                shield: false,
                hit_flash: false,
                label: None,
            });
        }

        out
    }

    /// Render the complete 3D battlefield + 9:16 military broadcast HUD onto `canvas`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &self,
        canvas: &mut Canvas,
        renderer: &WarRenderer3D,
        fonts: &FontBank,
        now: f64,
        viewers: u32,
        gift_hud_mode: &str,
        gift_hud_pos: &str,
        gift_hud_title: &str,
        gift_labels: &HashMap<String, String>,
    ) {
        let shake = if now < self.shake_until { self.shake_power } else { 0.0 };
        let vp = renderer.compute_camera("faction_war", now, shake, self.frontline_z);
        let instances = self.build_draw_instances(now);
        let flash = if now < self.nuke_flash_until {
            ((self.nuke_flash_until - now) / 0.45).clamp(0.0, 1.0) as f32 * 0.65
        } else {
            0.0
        };
        renderer.render_scene(canvas, "faction_war", now, &vp, &instances, 6.5, self.sector_control, flash);
        draw_war_hud_overlay(
            canvas,
            self,
            fonts,
            now,
            viewers,
            gift_hud_mode,
            gift_hud_pos,
            gift_hud_title,
            gift_labels,
        );
    }
}

/// Draw the 9:16 Tactical Military Broadcast HUD over the 3D War scene.
#[allow(clippy::too_many_arguments)]
pub fn draw_war_hud_overlay(
    canvas: &mut Canvas,
    war: &WarBattlefield3D,
    fonts: &FontBank,
    now: f64,
    viewers: u32,
    gift_hud_mode: &str,
    gift_hud_pos: &str,
    gift_hud_title: &str,
    gift_labels: &HashMap<String, String>,
) {
    let w = FRAME_W as f32;
    let h = FRAME_H as f32;

    // 1. Top Compact Team Score & HQ HP Header
    canvas.fill_rounded_rect(14.0, 14.0, w - 28.0, 102.0, 14.0, (12, 16, 24, 218));
    canvas.stroke_rounded_rect(14.0, 14.0, w - 28.0, 102.0, 14.0, 2.0, (255, 255, 255, 55));

    // Team A (Red) left bar
    let red_hdr = format!("{} ({})", war.team_a_name, war.team_a_wins);
    canvas.draw_outlined_text(fonts, &red_hdr, 28.0, 22.0, 19.0, (RED_255.0, RED_255.1, RED_255.2, 255), (0, 0, 0, 220), 1.5, true);
    let bar_w = 240.0;
    canvas.fill_rounded_rect(28.0, 50.0, bar_w, 18.0, 6.0, (36, 20, 24, 230));
    canvas.fill_rounded_rect(28.0, 50.0, bar_w * (war.base_a_hp / war.base_max_hp).clamp(0.0, 1.0), 18.0, 6.0, (RED_255.0, RED_255.1, RED_255.2, 255));

    // Team B (Blue) right bar
    let blue_hdr = format!("({}) {}", war.team_b_wins, war.team_b_name);
    let bw = fonts.measure_width(&blue_hdr, 19.0, true);
    canvas.draw_outlined_text(fonts, &blue_hdr, w - 28.0 - bw, 22.0, 19.0, (BLUE_255.0, BLUE_255.1, BLUE_255.2, 255), (0, 0, 0, 220), 1.5, true);
    let rx = w - 28.0 - bar_w;
    canvas.fill_rounded_rect(rx, 50.0, bar_w, 18.0, 6.0, (18, 26, 44, 230));
    let bfill = bar_w * (war.base_b_hp / war.base_max_hp).clamp(0.0, 1.0);
    canvas.fill_rounded_rect(rx + (bar_w - bfill), 50.0, bfill, 18.0, 6.0, (BLUE_255.0, BLUE_255.1, BLUE_255.2, 255));

    // Center Phase & Round Timer
    let (_, phase_lbl, _, _) = war.get_match_phase(now);
    let rem_s = (war.round_duration - (now - war.round_start)).max(0.0) as u32;
    let center_txt = format!("R{} • {}s", war.round_num, rem_s);
    canvas.draw_centered_text(fonts, &center_txt, w * 0.5, 22.0, 17.0, (255, 255, 255, 255), (0, 0, 0, 220), 1.2, true);
    canvas.draw_centered_text(fonts, phase_lbl, w * 0.5, 48.0, 13.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 255), (0, 0, 0, 200), 1.0, true);

    // Central Sector Dominance Mini-Bar + Viewers
    let sec_y = 82.0;
    let sec_w = 340.0;
    let sec_x = (w - sec_w) * 0.5;
    canvas.fill_rounded_rect(sec_x, sec_y, sec_w, 14.0, 5.0, (28, 34, 46, 230));
    let red_share = ((war.sector_control + 100.0) / 200.0).clamp(0.05, 0.95);
    canvas.fill_rounded_rect(sec_x, sec_y, sec_w * red_share, 14.0, 5.0, (RED_255.0, RED_255.1, RED_255.2, 220));
    canvas.fill_rounded_rect(sec_x + sec_w * red_share, sec_y, sec_w * (1.0 - red_share), 14.0, 5.0, (BLUE_255.0, BLUE_255.1, BLUE_255.2, 220));

    let v_txt = format!("LIVE {viewers}");
    canvas.draw_text(fonts, &v_txt, 28.0, 80.0, 14.0, (230, 236, 245, 240), true);

    // 2. Open-Loop Countdown Pill
    let (ol_rem, ol_title, _, ol_red_pct) = war.get_open_loop_state(now);
    let ol_txt = format!("{ol_title} • {ol_rem}s ({ol_red_pct}% / {}%)", 100 - ol_red_pct);
    canvas.fill_rounded_rect(w * 0.5 - 190.0, 126.0, 380.0, 34.0, 12.0, (18, 22, 34, 210));
    canvas.stroke_rounded_rect(w * 0.5 - 190.0, 126.0, 380.0, 34.0, 12.0, 1.5, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 220));
    canvas.draw_centered_text(fonts, &ol_txt, w * 0.5, 134.0, 14.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 255), (0, 0, 0, 200), 1.0, true);

    // 3. Tactical Event Banner
    if let Some(b) = &war.banner
        && now <= b.t1
    {
        canvas.fill_rounded_rect(42.0, 174.0, w - 84.0, 66.0, 14.0, (14, 18, 28, 230));
        canvas.stroke_rounded_rect(42.0, 174.0, w - 84.0, 66.0, 14.0, 2.5, (b.color.0, b.color.1, b.color.2, 245));
        canvas.draw_centered_text(fonts, &b.title, w * 0.5, 184.0, 20.0, (b.color.0, b.color.1, b.color.2, 255), (0, 0, 0, 220), 1.5, true);
        canvas.draw_centered_text(fonts, &b.sub, w * 0.5, 212.0, 14.0, (240, 246, 255, 255), (0, 0, 0, 200), 1.0, false);
    }

    // 4. Kill Feed (bottom-left)
    let kf_y = h - 245.0;
    for (idx, item) in war.kill_feed.iter().take(4).enumerate() {
        let y = kf_y + (idx as f32) * 32.0;
        canvas.fill_rounded_rect(16.0, y, 360.0, 26.0, 8.0, (12, 16, 24, 185));
        canvas.draw_text(fonts, &item.text, 24.0, y + 5.0, 13.0, (item.color.0, item.color.1, item.color.2, 255), true);
    }

    // 5. Floating 5-Tier Gift Window (if enabled)
    if gift_hud_mode != "hidden" {
        let card_w = 236.0;
        let card_h = 206.0;
        let (gx, gy) = match gift_hud_pos {
            "top_left" => (16.0, 170.0),
            "top_right" => (w - card_w - 16.0, 170.0),
            "bottom_left" => (16.0, h - card_h - 90.0),
            _ => (w - card_w - 16.0, h - card_h - 90.0),
        };
        canvas.fill_rounded_rect(gx, gy, card_w, card_h, 14.0, (14, 18, 28, 222));
        canvas.stroke_rounded_rect(gx, gy, card_w, card_h, 14.0, 2.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 220));
        let hdr = if !gift_hud_title.is_empty() {
            gift_hud_title
        } else if war.is_en() {
            "TACTICAL SUPPORT"
        } else {
            "APOYO TACTICO"
        };
        canvas.draw_centered_text(fonts, hdr, gx + card_w * 0.5, gy + 10.0, 14.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 255), (0, 0, 0, 200), 1.0, true);

        let default_rows: &[(&str, &str, &str)] = if war.is_en() {
            &[
                ("rose", "1", "2x MBT Tanks"),
                ("finger_heart", "5", "Apache + Heal"),
                ("headphones", "20", "Jet + 6 Rockets"),
                ("doughnut", "30", "2X Coloso"),
                ("hand_hearts", "100", "Nuke Strike"),
            ]
        } else {
            &[
                ("rose", "1", "2x Tanques MBT"),
                ("finger_heart", "5", "Apache + Cura"),
                ("headphones", "20", "Jet + 6 Misiles"),
                ("doughnut", "30", "Coloso 2X"),
                ("hand_hearts", "100", "Nuke Total"),
            ]
        };
        for (i, &(key, coins, def_lbl)) in default_rows.iter().enumerate() {
            let ry = gy + 36.0 + (i as f32) * 32.0;
            let lbl = gift_labels.get(key).map(|s| s.as_str()).unwrap_or(def_lbl);
            let row_txt = format!("[{coins}] {lbl}");
            canvas.fill_rounded_rect(gx + 10.0, ry, card_w - 20.0, 26.0, 7.0, (26, 34, 52, 205));
            canvas.draw_text(fonts, &row_txt, gx + 18.0, ry + 5.0, 13.0, (245, 248, 255, 255), true);
        }
    }

    // 6. Victory & MVP Overlay
    if let Some(vic) = &war.victory {
        canvas.fill_rounded_rect(70.0, h * 0.36, w - 140.0, 180.0, 20.0, (12, 16, 26, 240));
        canvas.stroke_rounded_rect(70.0, h * 0.36, w - 140.0, 180.0, 20.0, 4.0, (vic.color.0, vic.color.1, vic.color.2, 255));
        canvas.draw_centered_text(fonts, &vic.title, w * 0.5, h * 0.39, 34.0, (vic.color.0, vic.color.1, vic.color.2, 255), (0, 0, 0, 240), 2.0, true);
        let mvp = format!("MVP: {} ({} DMG)", vic.mvp_user, vic.mvp_dmg);
        canvas.draw_centered_text(fonts, &mvp, w * 0.5, h * 0.45, 20.0, (GOLD_255.0, GOLD_255.1, GOLD_255.2, 255), (0, 0, 0, 220), 1.5, true);
        let next_s = (vic.t1 - now).ceil().max(0.0) as u32;
        let sub = if war.is_en() {
            format!("Next round in {next_s}s...")
        } else {
            format!("Siguiente ronda en {next_s}s...")
        };
        canvas.draw_centered_text(fonts, &sub, w * 0.5, h * 0.49, 16.0, (220, 230, 245, 255), (0, 0, 0, 200), 1.0, false);
    }
}
