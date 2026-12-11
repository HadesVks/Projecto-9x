//! Interactive 2D/2.5D Anime Son Goku Live Host for Projecto 9x.
//! Faithful Rust port of `dance_party/goku_host.py`.

use crate::canvas::{Canvas, FRAME_H, FRAME_W, FontBank, Rgb, lerp_rgb};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const W: f32 = FRAME_W as f32;
const H: f32 = FRAME_H as f32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GokuForm {
    Base,
    Ssj,
    Ssb,
    Ui,
}

impl GokuForm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Ssj => "ssj",
            Self::Ssb => "ssb",
            Self::Ui => "ui",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Base => Self::Ssj,
            Self::Ssj => Self::Ssb,
            Self::Ssb => Self::Ui,
            Self::Ui => Self::Ssj,
        }
    }

    pub fn meta(self) -> FormMeta {
        match self {
            Self::Base => FormMeta {
                name_es: "GOKU BASE",
                name_en: "BASE GOKU",
                hair: (22, 24, 34),
                hair_hi: (66, 74, 98),
                eye: (20, 22, 30),
                aura_outer: (96, 195, 255),
                aura_inner: (225, 246, 255),
                accent: (56, 189, 248),
                sky_top: (18, 44, 96),
                sky_mid: (58, 134, 214),
                sky_bot: (244, 174, 98),
                lightning: false,
                spiky_up: false,
            },
            Self::Ssj => FormMeta {
                name_es: "SUPER SAIYAJIN",
                name_en: "SUPER SAIYAN",
                hair: (252, 212, 42),
                hair_hi: (255, 249, 182),
                eye: (36, 194, 136),
                aura_outer: (250, 184, 22),
                aura_inner: (255, 246, 170),
                accent: (250, 204, 21),
                sky_top: (34, 22, 54),
                sky_mid: (122, 64, 32),
                sky_bot: (245, 168, 48),
                lightning: true,
                spiky_up: true,
            },
            Self::Ssb => FormMeta {
                name_es: "SUPER SAIYAJIN BLUE",
                name_en: "SUPER SAIYAN BLUE",
                hair: (34, 198, 252),
                hair_hi: (188, 244, 255),
                eye: (32, 210, 255),
                aura_outer: (18, 136, 255),
                aura_inner: (175, 244, 255),
                accent: (38, 212, 255),
                sky_top: (8, 22, 58),
                sky_mid: (18, 72, 146),
                sky_bot: (54, 178, 232),
                lightning: true,
                spiky_up: true,
            },
            Self::Ui => FormMeta {
                name_es: "ULTRA INSTINTO",
                name_en: "ULTRA INSTINCT",
                hair: (222, 230, 245),
                hair_hi: (255, 255, 255),
                eye: (205, 218, 236),
                aura_outer: (164, 182, 255),
                aura_inner: (248, 252, 255),
                accent: (212, 224, 255),
                sky_top: (12, 10, 32),
                sky_mid: (48, 28, 86),
                sky_bot: (118, 96, 178),
                lightning: true,
                spiky_up: true,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FormMeta {
    pub name_es: &'static str,
    pub name_en: &'static str,
    pub hair: Rgb,
    pub hair_hi: Rgb,
    pub eye: Rgb,
    pub aura_outer: Rgb,
    pub aura_inner: Rgb,
    pub accent: Rgb,
    pub sky_top: Rgb,
    pub sky_mid: Rgb,
    pub sky_bot: Rgb,
    pub lightning: bool,
    pub spiky_up: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GokuPose {
    Idle,
    Wave,
    Talk,
    ThumbsUp,
    Powerup,
    Kamehameha,
    Genkidama,
}

#[derive(Debug, Clone)]
pub struct GokuChatItem {
    pub kind: String,
    pub user: String,
    pub text: String,
    pub ts: f64,
}

#[derive(Debug, Clone)]
pub struct GokuGiftBanner {
    pub user: String,
    pub gift: String,
    pub coins: u32,
    pub action: String,
    pub until: f64,
}

#[derive(Debug, Clone)]
pub struct KiParticle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub r: f32,
    pub life: f32,
}

#[derive(Debug, Clone)]
pub struct FloatingRock {
    pub x: f32,
    pub y: f32,
    pub s: f32,
    pub ph: f32,
}

const GREET_LINES_ES: &[&str] = &[
    "¡Hola {u}! ¡Qué gusto verte por aquí!",
    "¡Hey {u}! ¡Bienvenido al entrenamiento!",
    "¡Oye {u}! ¡Siento un Ki genial en ti!",
    "¡Qué tal {u}! ¡Quédate a charlar conmigo!",
    "¡Hola {u}! ¡Listo para elevar nuestro Ki!",
];

const GREET_LINES_EN: &[&str] = &[
    "Hey {u}! Awesome to see you here!",
    "Hi {u}! Welcome to the training live!",
    "Yo {u}! I can sense your strong Ki!",
    "Hey {u}! Come hang out and chat with me!",
];

const IDLE_CHAT_ES: &[&str] = &[
    "¡Hola a todos! Escriban en el chat, ¡los estoy leyendo!",
    "¿Alguien tiene hambre? ¡Después de entrenar comeré diez platos!",
    "¡Toquen la pantalla para cargar mi Ki al máximo!",
    "¿Qué técnica quieren ver? ¡Puedo hacer el Kamehameha!",
    "¡Pregúntenme lo que quieran en el chat, amigos!",
];

const IDLE_CHAT_EN: &[&str] = &[
    "Hey everyone! Drop a message in chat, I'm reading you!",
    "Man, training makes me hungry! What are you guys up to?",
    "Tap the screen to power up my Ki to the max!",
    "Ask me anything in the chat! Let's train together!",
];

/// State machine for the interactive Son Goku Live Host.
pub struct GokuHostState {
    pub lang: String,
    pub form: GokuForm,
    pub form_until: f64,
    pub ki_pct: f32,
    pub power_level: u64,

    pub pose: GokuPose,
    pub pose_started: f64,
    pub pose_until: f64,

    pub speech_text: String,
    pub speech_user: String,
    pub speech_started: f64,
    pub speech_until: f64,
    pub talking: bool,

    pub greet_queue: VecDeque<String>,
    pub recent_greeted: VecDeque<String>,
    pub greeted_total: u64,
    pub chat_feed: VecDeque<GokuChatItem>,
    pub last_greet_at: f64,
    pub last_idle_talk: f64,

    pub shake_until: f64,
    pub shake_amp: f32,
    pub flash_until: f64,
    pub flash_col: Rgb,
    pub beam_until: f64,
    pub beam_start: f64,

    pub gift_banner: Option<GokuGiftBanner>,
    pub particles: Vec<KiParticle>,
    pub rocks: Vec<FloatingRock>,
    pub pending_sfx: Vec<(String, f32)>,
    rng: StdRng,
}

impl GokuHostState {
    pub fn new(lang: &str) -> Self {
        let is_en = lang.eq_ignore_ascii_case("en");
        let rocks = (0..6)
            .map(|i| FloatingRock {
                x: 115.0 + (i as f32) * 98.0,
                y: 840.0 + ((i % 3) as f32) * 35.0,
                s: 9.0 + ((i % 4) as f32) * 4.0,
                ph: (i as f32) * 1.1,
            })
            .collect();
        Self {
            lang: if is_en { "en".to_string() } else { "es".to_string() },
            form: GokuForm::Base,
            form_until: 0.0,
            ki_pct: 24.0,
            power_level: 9001,
            pose: GokuPose::Idle,
            pose_started: 0.0,
            pose_until: 0.0,
            speech_text: if is_en {
                "Hey! I'm Goku! Join in and chat with me!".to_string()
            } else {
                "¡Hola! Soy Goku. ¡Entra y escríbeme en el chat!".to_string()
            },
            speech_user: String::new(),
            speech_started: 0.0,
            speech_until: 4.0,
            talking: false,
            greet_queue: VecDeque::with_capacity(20),
            recent_greeted: VecDeque::with_capacity(6),
            greeted_total: 0,
            chat_feed: VecDeque::with_capacity(5),
            last_greet_at: 0.0,
            last_idle_talk: 0.0,
            shake_until: 0.0,
            shake_amp: 0.0,
            flash_until: 0.0,
            flash_col: (255, 255, 255),
            beam_until: 0.0,
            beam_start: 0.0,
            gift_banner: None,
            particles: Vec::with_capacity(32),
            rocks,
            pending_sfx: Vec::new(),
            rng: StdRng::seed_from_u64(9001),
        }
    }

    pub fn drain_sfx(&mut self) -> Vec<(String, f32)> {
        std::mem::take(&mut self.pending_sfx)
    }

    fn emit_sfx(&mut self, name: &str, gain: f32) {
        self.pending_sfx.push((name.to_string(), gain));
    }

    fn is_en(&self) -> bool {
        self.lang == "en"
    }

    fn push_chat_item(&mut self, kind: &str, user: &str, text: String, now: f64) {
        if self.chat_feed.len() >= 5 {
            self.chat_feed.pop_back();
        }
        self.chat_feed.push_front(GokuChatItem {
            kind: kind.to_string(),
            user: user.to_string(),
            text,
            ts: now,
        });
    }

    fn quick_reply_for_chat(&self, user: &str, text: &str) -> String {
        let low = text.to_lowercase();
        let en = self.is_en();
        if ["hola", "buenas", "saludo", "hey", "hello", "hi", "wenas"]
            .iter()
            .any(|k| low.contains(k))
        {
            return if en {
                format!("Hey {user}! So glad to see you in the LIVE!")
            } else {
                format!("¡Hola {user}! ¡Qué alegría saludarte en el LIVE!")
            };
        }
        if ["kame", "ataque", "poder", "pelea", "fight", "battle"]
            .iter()
            .any(|k| low.contains(k))
        {
            return if en {
                format!("Yo {user}! I love a good fight! Kamehameha!")
            } else {
                format!("¡Oye {user}! ¡Me encantan los combates! ¡Kamehameha!")
            };
        }
        if ["vegeta", "gohan", "piccolo", "freezer", "broly", "krilin"]
            .iter()
            .any(|k| low.contains(k))
        {
            return if en {
                format!("Haha {user}! My rivals always push me to get stronger!")
            } else {
                format!("¡Jaja {user}! ¡Mis amigos siempre me ayudan a ser más fuerte!")
            };
        }
        if ["hambre", "comer", "comida", "food", "eat", "ramen"]
            .iter()
            .any(|k| low.contains(k))
        {
            return if en {
                format!("Whoa {user}! Now I'm starving just thinking about food!")
            } else {
                format!("¡Uf {user}! ¡Me dio hambre solo de escucharte! ¡Vamos a comer!")
            };
        }
        if ["ssj", "super", "blue", "instinto", "transform", "ki"]
            .iter()
            .any(|k| low.contains(k))
        {
            return if en {
                format!("Watch this {user}! Let's break past our limits!")
            } else {
                format!("¡Mira esto {user}! ¡Vamos a superar nuestros límites!")
            };
        }
        if low.contains('?') || low.contains('¿') {
            return if en {
                format!("Great question {user}! With training, anything is possible!")
            } else {
                format!("¡Buena pregunta {user}! ¡Con entrenamiento todo es posible!")
            };
        }
        if en {
            format!("Awesome {user}! Love chatting with you, let's keep training!")
        } else {
            format!("¡Genial {user}! ¡Me encanta platicar contigo, sigamos entrenando!")
        }
    }

    pub fn handle_member(&mut self, user: &str, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "amigo".to_string() } else { clean_u };
        self.greeted_total += 1;
        if self.recent_greeted.len() >= 6 {
            self.recent_greeted.pop_back();
        }
        self.recent_greeted.push_front(clean_u.clone());
        let txt = if self.is_en() { "Joined the LIVE!" } else { "¡Entró al LIVE!" }.to_string();
        self.push_chat_item("join", &clean_u, txt, now);
        self.ki_pct = (self.ki_pct + 4.0).min(100.0);
        self.power_level += 120;
        if self.greet_queue.len() >= 20 {
            self.greet_queue.pop_front();
        }
        self.greet_queue.push_back(clean_u);
        self.emit_sfx("member_join", 0.45);
    }

    pub fn handle_chat(&mut self, user: &str, text: &str, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "viewer".to_string() } else { clean_u };
        let clean_t: String = text.trim().chars().take(76).collect();
        if clean_t.is_empty() {
            return;
        }
        self.push_chat_item("chat", &clean_u, clean_t.clone(), now);
        self.ki_pct = (self.ki_pct + 6.0).min(100.0);
        self.power_level += 250;

        let low = clean_t.to_lowercase();
        if low.contains("kame") {
            self.trigger_kamehameha(&clean_u, now);
        } else if low.contains("ssj") || low.contains("saiyajin") || low.contains("saiyan") {
            self.set_form(GokuForm::Ssj, now, 28.0);
        } else if low.contains("blue") {
            self.set_form(GokuForm::Ssb, now, 28.0);
        } else if low.contains("instinto") || low.contains("instinct") {
            self.set_form(GokuForm::Ui, now, 28.0);
        }

        let reply = self.quick_reply_for_chat(&clean_u, &clean_t);
        self.set_speech(&clean_u, &reply, now, 4.2, GokuPose::Talk);
    }

    pub fn handle_speech(&mut self, user: &str, text: &str, duration: f64, mood: &str, now: f64) {
        let clean_t: String = text.trim().chars().take(140).collect();
        if clean_t.is_empty() {
            return;
        }
        let dur = duration.clamp(1.8, 11.0);
        let pose = match mood {
            "member" => GokuPose::Wave,
            "follow" => GokuPose::ThumbsUp,
            _ => GokuPose::Talk,
        };
        self.set_speech(user, &clean_t, now, dur, pose);
    }

    pub fn handle_like(&mut self, user: &str, count: u32, now: f64) {
        let cnt = count.clamp(1, 100);
        self.ki_pct += (cnt as f32) * 1.4;
        self.power_level += (cnt as u64) * 35;
        if self.ki_pct >= 100.0 {
            self.ki_pct = 12.0;
            let nxt = self.form.next();
            self.set_form(nxt, now, 35.0);
            let meta = nxt.meta();
            let lbl = if self.is_en() { meta.name_en } else { meta.name_es };
            let msg = if self.is_en() {
                format!("THANKS FOR THE LIKES! {lbl} UNLOCKED!")
            } else {
                format!("¡GRACIAS POR LOS LIKES! ¡{lbl} ACTIVADO!")
            };
            self.set_speech(user, &msg, now, 4.5, GokuPose::Powerup);
        }
    }

    pub fn handle_follow(&mut self, user: &str, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "amigo".to_string() } else { clean_u };
        let txt = if self.is_en() { "New Z-Fighter!" } else { "¡Nuevo Guerrero Z!" }.to_string();
        self.push_chat_item("follow", &clean_u, txt, now);
        self.power_level += 600;
        self.ki_pct = (self.ki_pct + 15.0).min(100.0);
        let msg = if self.is_en() {
            format!("Awesome {clean_u}! You're officially a Z-Fighter!")
        } else {
            format!("¡Genial {clean_u}! ¡Ya eres parte de los Guerreros Z!")
        };
        self.set_speech(&clean_u, &msg, now, 4.2, GokuPose::ThumbsUp);
        self.emit_sfx("victory", 0.55);
    }

    pub fn handle_gift(&mut self, user: &str, gift_name: &str, coins: u32, repeat_count: u32, now: f64) {
        let clean_u: String = user.trim().trim_start_matches('@').chars().take(18).collect();
        let clean_u = if clean_u.is_empty() { "Guerrero".to_string() } else { clean_u };
        let total_coins = coins.max(1).saturating_mul(repeat_count.max(1));
        self.power_level += (total_coins as u64) * 350;
        self.ki_pct = (self.ki_pct + (total_coins as f32) * 3.5).min(100.0);

        let en = self.is_en();
        let action = if total_coins >= 100 {
            self.set_form(GokuForm::Ui, now, 55.0);
            self.trigger_genkidama(&clean_u, now);
            if en { "ULTRA INSTINCT SPIRIT BOMB" } else { "GENKIDAMA ULTRA INSTINTO" }
        } else if total_coins >= 30 {
            self.set_form(GokuForm::Ssb, now, 45.0);
            let msg = if en {
                format!("INCREDIBLE {clean_u}! Super Saiyan Blue activated!")
            } else {
                format!("¡INCREÍBLE {clean_u}! ¡Activaste el Super Saiyajin Blue!")
            };
            self.set_speech(&clean_u, &msg, now, 5.0, GokuPose::Powerup);
            if en { "SUPER SAIYAN BLUE" } else { "SUPER SAIYAJIN BLUE" }
        } else if total_coins >= 20 {
            if self.form == GokuForm::Base {
                self.set_form(GokuForm::Ssj, now, 35.0);
            }
            self.trigger_kamehameha(&clean_u, now);
            "KAMEHAMEHA x10"
        } else if total_coins >= 5 {
            self.set_form(GokuForm::Ssj, now, 38.0);
            let msg = if en {
                format!("THANKS {clean_u}! Feel the Super Saiyan power!")
            } else {
                format!("¡GRACIAS {clean_u}! ¡Siente el poder del Super Saiyajin!")
            };
            self.set_speech(&clean_u, &msg, now, 4.6, GokuPose::Powerup);
            if en { "SUPER SAIYAN" } else { "SUPER SAIYAJIN" }
        } else {
            let msg = if en {
                format!("Thank you {clean_u} for the energy! Let's train!")
            } else {
                format!("¡Muchas gracias {clean_u} por esa energía! ¡A entrenar!")
            };
            self.set_speech(&clean_u, &msg, now, 4.0, GokuPose::Wave);
            self.emit_sfx("like_boost", 0.65);
            if en { "GREET + KI" } else { "SALUDO + KI" }
        };

        self.gift_banner = Some(GokuGiftBanner {
            user: clean_u.clone(),
            gift: gift_name.chars().take(20).collect(),
            coins: total_coins,
            action: action.to_string(),
            until: now + 4.8,
        });
        self.push_chat_item(
            "gift",
            &clean_u,
            format!("REGALO: {action} ({total_coins})"),
            now,
        );
    }

    pub fn set_form(&mut self, form: GokuForm, now: f64, dur: f64) {
        self.form = form;
        self.form_until = now + dur;
        self.pose = GokuPose::Powerup;
        self.pose_started = now;
        self.pose_until = now + 2.6;
        self.shake_until = now + 1.2;
        self.shake_amp = 9.0;
        self.flash_until = now + 0.45;
        self.flash_col = form.meta().aura_inner;
        let sfx = if form == GokuForm::Ui { "nuke_boom" } else { "missile" };
        self.emit_sfx(sfx, 0.72);
    }

    fn trigger_kamehameha(&mut self, user: &str, now: f64) {
        self.pose = GokuPose::Kamehameha;
        self.pose_started = now;
        self.pose_until = now + 4.2;
        self.beam_start = now + 1.25;
        self.beam_until = now + 4.1;
        self.shake_until = now + 3.8;
        self.shake_amp = 7.5;
        let msg = if self.is_en() {
            format!("KA... ME... HA... ME... HAAA! For you {user}!")
        } else {
            format!("¡KA... ME... HA... ME... HAAA! ¡Para ti {user}!")
        };
        self.set_speech(user, &msg, now, 4.2, GokuPose::Kamehameha);
        self.emit_sfx("laser", 0.80);
    }

    fn trigger_genkidama(&mut self, user: &str, now: f64) {
        self.pose = GokuPose::Genkidama;
        self.pose_started = now;
        self.pose_until = now + 5.5;
        self.shake_until = now + 4.8;
        self.shake_amp = 10.0;
        let msg = if self.is_en() {
            format!("EVERYONE LEND ME YOUR ENERGY! SPIRIT BOMB FOR {user}!")
        } else {
            format!("¡TODOS DENME SU ENERGÍA! ¡GENKIDAMA POR {user}!")
        };
        self.set_speech(user, &msg, now, 5.5, GokuPose::Genkidama);
        self.emit_sfx("nuke_boom", 0.85);
    }

    pub fn set_speech(&mut self, user: &str, text: &str, now: f64, duration: f64, pose: GokuPose) {
        self.speech_user = user.trim().trim_start_matches('@').chars().take(20).collect();
        self.speech_text = text.trim().chars().take(140).collect();
        self.speech_started = now;
        self.speech_until = now + duration.max(1.5);
        self.talking = true;
        if matches!(
            self.pose,
            GokuPose::Kamehameha | GokuPose::Genkidama | GokuPose::Powerup
        ) && now < self.pose_until
            && matches!(pose, GokuPose::Talk | GokuPose::Wave)
        {
            return;
        }
        self.pose = pose;
        self.pose_started = now;
        let next_until = now + duration.max(2.2);
        self.pose_until = if pose == self.pose {
            self.pose_until.max(next_until)
        } else {
            next_until
        };
    }

    pub fn tick(&mut self, now: f64) {
        if self.form != GokuForm::Base && self.form_until > 0.0 && now > self.form_until {
            self.form = GokuForm::Base;
            self.form_until = 0.0;
        }
        if self.pose != GokuPose::Idle && now > self.pose_until {
            self.pose = GokuPose::Idle;
        }
        self.talking = now < self.speech_until;

        if !self.greet_queue.is_empty()
            && (now - self.last_greet_at) >= 2.2
            && !matches!(
                self.pose,
                GokuPose::Kamehameha | GokuPose::Genkidama | GokuPose::Powerup
            )
            && let Some(uname) = self.greet_queue.pop_front()
        {
            self.last_greet_at = now;
            let pool = if self.is_en() { GREET_LINES_EN } else { GREET_LINES_ES };
            let tpl = pool[self.rng.gen_range(0..pool.len())];
            let line = tpl.replace("{u}", &uname);
            self.set_speech(&uname, &line, now, 3.2, GokuPose::Wave);
        }

        if !self.talking
            && self.greet_queue.is_empty()
            && (now - self.last_idle_talk) > 14.0
            && (now - self.speech_until) > 9.0
        {
            self.last_idle_talk = now;
            let pool = if self.is_en() { IDLE_CHAT_EN } else { IDLE_CHAT_ES };
            let line = pool[self.rng.gen_range(0..pool.len())];
            self.set_speech("", line, now, 4.8, GokuPose::Talk);
        }

        let target_p = if self.form != GokuForm::Base
            || matches!(
                self.pose,
                GokuPose::Powerup | GokuPose::Kamehameha | GokuPose::Genkidama
            ) {
            28
        } else {
            12
        };
        while self.particles.len() < target_p {
            self.particles.push(KiParticle {
                x: W * 0.5 + self.rng.gen_range(-175.0..175.0),
                y: self.rng.gen_range(540.0..950.0),
                vx: self.rng.gen_range(-14.0..14.0),
                vy: self.rng.gen_range(45.0..130.0),
                r: self.rng.gen_range(2.5..6.5),
                life: self.rng.gen_range(0.4..1.0),
            });
        }
        for p in &mut self.particles {
            p.y -= p.vy * 0.042;
            p.x += p.vx * 0.042;
            p.life -= 0.028;
        }
        self.particles.retain(|p| p.life > 0.0 && p.y > 180.0);
    }
}

/// Render a complete 720x1280 Goku Live Host frame onto `canvas`.
pub fn render_goku_frame(
    canvas: &mut Canvas,
    state: &GokuHostState,
    now: f64,
    fonts: &FontBank,
) {
    let meta = state.form.meta();
    let t = now as f32;
    let shake_x = if now < state.shake_until {
        (t * 53.0).sin() * state.shake_amp
    } else {
        0.0
    };
    let shake_y = if now < state.shake_until {
        (t * 67.0).cos() * state.shake_amp * 0.7
    } else {
        0.0
    };

    // 1. Sky gradient & horizon
    let horizon_y = 760.0f32;
    canvas.fill_vertical_gradient(
        0.0,
        0.0,
        W,
        horizon_y * 0.55,
        (meta.sky_top.0, meta.sky_top.1, meta.sky_top.2, 255),
        (meta.sky_mid.0, meta.sky_mid.1, meta.sky_mid.2, 255),
    );
    canvas.fill_vertical_gradient(
        0.0,
        horizon_y * 0.55,
        W,
        horizon_y * 0.45 + 2.0,
        (meta.sky_mid.0, meta.sky_mid.1, meta.sky_mid.2, 255),
        (meta.sky_bot.0, meta.sky_bot.1, meta.sky_bot.2, 255),
    );

    // Sun / cosmic glow behind Goku
    let sun_cx = W * 0.5 + shake_x * 0.3;
    let sun_cy = 540.0 + shake_y * 0.3;
    for step in 0..8 {
        let r = 260.0 - (step as f32) * 28.0;
        let c = lerp_rgb(meta.sky_mid, meta.aura_inner, (step as f32 / 8.0) * 0.48);
        canvas.fill_circle(sun_cx, sun_cy, r, (c.0, c.1, c.2, 70));
    }

    // Distant Dragon Ball mountains
    let m_far = lerp_rgb(meta.sky_mid, (24, 30, 52), 0.52);
    let m_near = lerp_rgb(meta.sky_mid, (18, 22, 36), 0.72);
    canvas.fill_polygon(
        &[
            (0.0, horizon_y),
            (0.0, 620.0),
            (88.0, 535.0),
            (165.0, 610.0),
            (245.0, 555.0),
            (335.0, 640.0),
            (430.0, 575.0),
            (535.0, 515.0),
            (625.0, 605.0),
            (720.0, 545.0),
            (720.0, horizon_y),
        ],
        (m_far.0, m_far.1, m_far.2, 255),
    );
    canvas.fill_polygon(
        &[
            (0.0, horizon_y),
            (0.0, 680.0),
            (110.0, 600.0),
            (210.0, 665.0),
            (300.0, 635.0),
            (450.0, 650.0),
            (575.0, 590.0),
            (665.0, 655.0),
            (720.0, 620.0),
            (720.0, horizon_y),
        ],
        (m_near.0, m_near.1, m_near.2, 255),
    );

    // Tenkaichi Budokai ground plateau
    let g_top = lerp_rgb(meta.sky_bot, (72, 58, 48), 0.72);
    canvas.fill_vertical_gradient(
        0.0,
        horizon_y,
        W,
        H - horizon_y,
        (g_top.0, g_top.1, g_top.2, 255),
        (22, 20, 28, 255),
    );
    let tile_col = lerp_rgb(g_top, (255, 255, 255), 0.14);
    for i in -6..=6 {
        let x_top = W * 0.5 + (i as f32) * 48.0;
        let x_bot = W * 0.5 + (i as f32) * 168.0;
        canvas.draw_line(x_top, horizon_y + 12.0, x_bot, H, 1.5, (tile_col.0, tile_col.1, tile_col.2, 160));
    }
    for r_idx in 1..9 {
        let frac = (r_idx as f32 / 9.0).powf(1.65);
        let gy = horizon_y + 12.0 + frac * (H - horizon_y - 12.0);
        canvas.draw_line(0.0, gy, W, gy, 1.5, (tile_col.0, tile_col.1, tile_col.2, 140));
    }
    canvas.stroke_ellipse(
        W * 0.5 + shake_x * 0.5,
        920.0 + shake_y * 0.5,
        250.0,
        100.0,
        3.5,
        (meta.accent.0, meta.accent.1, meta.accent.2, 190),
    );

    // 2. Floating rocks during powerup/transformations
    let levitate = if state.form != GokuForm::Base || state.pose == GokuPose::Powerup {
        1.0f32
    } else {
        0.25
    };
    for rock in &state.rocks {
        let ry = rock.y - ((t * 2.4 + rock.ph).sin() * 24.0 + 18.0) * levitate + shake_y;
        let rx = rock.x + shake_x;
        canvas.fill_polygon(
            &[
                (rx - rock.s, ry),
                (rx - rock.s * 0.4, ry - rock.s * 0.8),
                (rx + rock.s * 0.7, ry - rock.s * 0.5),
                (rx + rock.s, ry + rock.s * 0.4),
                (rx, ry + rock.s * 0.8),
            ],
            (72, 68, 78, 220),
        );
    }

    // 3. Ki Aura behind Goku
    let cx = W * 0.5 + shake_x;
    let breath = (t * 3.0).sin() * 5.0;
    let cy = 670.0 + breath + shake_y;
    let aura_boost = if matches!(
        state.pose,
        GokuPose::Powerup | GokuPose::Kamehameha | GokuPose::Genkidama
    ) {
        1.28
    } else if state.form != GokuForm::Base {
        1.08
    } else {
        0.72
    };
    let pulse = 1.0 + (t * 9.0).sin() * 0.08;
    canvas.fill_ellipse(
        cx,
        cy + 20.0,
        148.0 * aura_boost * pulse,
        255.0 * aura_boost * pulse,
        (meta.aura_outer.0, meta.aura_outer.1, meta.aura_outer.2, 95),
    );
    canvas.fill_ellipse(
        cx,
        cy + 30.0,
        102.0 * aura_boost * pulse,
        205.0 * aura_boost * pulse,
        (meta.aura_inner.0, meta.aura_inner.1, meta.aura_inner.2, 120),
    );

    // 4. Articulated Anime Son Goku Character
    draw_goku_character(canvas, state, meta, cx, cy, t);

    // 5. Ki Particles
    for p in &state.particles {
        let alpha = (p.life.clamp(0.0, 1.0) * 210.0) as u8;
        canvas.fill_circle(
            p.x + shake_x,
            p.y + shake_y,
            p.r,
            (meta.aura_inner.0, meta.aura_inner.1, meta.aura_inner.2, alpha),
        );
    }

    // 6. Kamehameha beam / Genkidama orb
    if state.pose == GokuPose::Kamehameha && now >= state.beam_start && now <= state.beam_until {
        let prog = ((now - state.beam_start) / (state.beam_until - state.beam_start).max(0.1)) as f32;
        let beam_r = 44.0 + (t * 24.0).sin() * 8.0 + prog * 18.0;
        canvas.fill_circle(cx, cy + 25.0, beam_r * 1.45, (38, 198, 255, 190));
        canvas.fill_circle(cx, cy + 25.0, beam_r, (235, 250, 255, 245));
        canvas.fill_rect(cx - beam_r * 0.7, cy + 25.0, beam_r * 1.4, H - (cy + 25.0), (56, 189, 248, 185));
        canvas.fill_rect(cx - beam_r * 0.35, cy + 25.0, beam_r * 0.7, H - (cy + 25.0), (245, 252, 255, 240));
    } else if state.pose == GokuPose::Genkidama {
        let orb_r = 88.0 + (t * 6.0).sin() * 10.0;
        canvas.fill_circle(cx, 285.0 + shake_y, orb_r * 1.28, (56, 189, 248, 125));
        canvas.fill_circle(cx, 285.0 + shake_y, orb_r, (190, 242, 255, 235));
        canvas.fill_circle(cx, 285.0 + shake_y, orb_r * 0.62, (255, 255, 255, 245));
    }

    // 7. Transformation flash
    if now < state.flash_until {
        let a = ((state.flash_until - now) / 0.45).clamp(0.0, 1.0) as f32 * 0.55;
        canvas.apply_flash(state.flash_col, a);
    }

    // 8. Top HUD (Form badge, Power Level, Ki bar)
    canvas.fill_rounded_rect(18.0, 18.0, W - 36.0, 86.0, 14.0, (12, 16, 28, 210));
    canvas.stroke_rounded_rect(
        18.0,
        18.0,
        W - 36.0,
        86.0,
        14.0,
        2.5,
        (meta.accent.0, meta.accent.1, meta.accent.2, 235),
    );
    let form_lbl = if state.is_en() { meta.name_en } else { meta.name_es };
    canvas.draw_outlined_text(
        fonts,
        form_lbl,
        34.0,
        28.0,
        22.0,
        (meta.accent.0, meta.accent.1, meta.accent.2, 255),
        (0, 0, 0, 220),
        1.5,
        true,
    );
    let pwr = format!("KI: {}", state.power_level);
    canvas.draw_outlined_text(
        fonts,
        &pwr,
        W - 210.0,
        30.0,
        18.0,
        (250, 204, 21, 255),
        (0, 0, 0, 220),
        1.5,
        true,
    );
    // Ki progress bar
    let bar_x = 34.0;
    let bar_y = 66.0;
    let bar_w = W - 68.0;
    canvas.fill_rounded_rect(bar_x, bar_y, bar_w, 22.0, 8.0, (30, 36, 52, 220));
    let fill_w = (bar_w * (state.ki_pct / 100.0).clamp(0.0, 1.0)).max(6.0);
    canvas.fill_rounded_rect(
        bar_x,
        bar_y,
        fill_w,
        22.0,
        8.0,
        (meta.accent.0, meta.accent.1, meta.accent.2, 240),
    );

    // 9. Speech Bubble
    if state.talking && !state.speech_text.is_empty() {
        let bx = 36.0;
        let by = 122.0;
        let bw = W - 72.0;
        let lines = fonts.wrap_text(&state.speech_text, 21.0, bw - 36.0, 3, true);
        let bh = 36.0 + (lines.len() as f32) * 28.0;
        canvas.fill_rounded_rect(bx, by, bw, bh, 18.0, (255, 255, 255, 242));
        canvas.stroke_rounded_rect(bx, by, bw, bh, 18.0, 3.0, (20, 24, 34, 240));
        for (idx, line) in lines.iter().enumerate() {
            canvas.draw_text(
                fonts,
                line,
                bx + 18.0,
                by + 16.0 + (idx as f32) * 28.0,
                21.0,
                (18, 22, 34, 255),
                true,
            );
        }
    }

    // 10. Gift Banner
    if let Some(gb) = &state.gift_banner
        && now < gb.until
    {
        canvas.fill_rounded_rect(48.0, 260.0, W - 96.0, 68.0, 14.0, (24, 16, 42, 232));
        canvas.stroke_rounded_rect(48.0, 260.0, W - 96.0, 68.0, 14.0, 2.5, (250, 204, 21, 245));
        let headline = format!("{} -> {}", gb.user, gb.action);
        canvas.draw_centered_text(
            fonts,
            &headline,
            W * 0.5,
            274.0,
            20.0,
            (250, 204, 21, 255),
            (0, 0, 0, 220),
            1.5,
            true,
        );
        let sub = format!("{} ({} coins)", gb.gift, gb.coins);
        canvas.draw_centered_text(
            fonts,
            &sub,
            W * 0.5,
            300.0,
            15.0,
            (240, 248, 255, 255),
            (0, 0, 0, 200),
            1.0,
            false,
        );
    }

    // 11. Bottom Chat & Welcome Feed
    let feed_y = H - 220.0;
    for (idx, item) in state.chat_feed.iter().take(4).enumerate() {
        let y = feed_y + (idx as f32) * 38.0;
        canvas.fill_rounded_rect(18.0, y, 420.0, 32.0, 10.0, (12, 16, 26, 185));
        let badge_col = match item.kind.as_str() {
            "gift" => (250, 204, 21, 255),
            "follow" => (168, 85, 247, 255),
            "join" => (56, 189, 248, 255),
            _ => (255, 255, 255, 255),
        };
        let line = format!("@{}: {}", item.user, item.text);
        let clipped: String = line.chars().take(40).collect();
        canvas.draw_text(fonts, &clipped, 28.0, y + 7.0, 15.0, badge_col, true);
    }
}

fn draw_goku_character(
    canvas: &mut Canvas,
    state: &GokuHostState,
    meta: FormMeta,
    cx: f32,
    cy: f32,
    t: f32,
) {
    let gi_orange = (238, 108, 24, 255);
    let gi_dark = (182, 72, 14, 255);
    let undershirt_blue = (24, 58, 138, 255);
    let skin = (248, 204, 168, 255);
    let outline = (22, 20, 26, 255);

    // Shadow on arena floor
    canvas.fill_ellipse(cx, cy + 258.0, 96.0, 24.0, (10, 10, 18, 150));

    // Legs & boots
    canvas.fill_rounded_rect(cx - 56.0, cy + 120.0, 46.0, 128.0, 14.0, gi_orange);
    canvas.fill_rounded_rect(cx + 10.0, cy + 120.0, 46.0, 128.0, 14.0, gi_orange);
    canvas.fill_rounded_rect(cx - 60.0, cy + 210.0, 52.0, 44.0, 10.0, undershirt_blue);
    canvas.fill_rounded_rect(cx + 8.0, cy + 210.0, 52.0, 44.0, 10.0, undershirt_blue);

    // Torso (Gi + Blue undershirt + Sash)
    canvas.fill_polygon(
        &[
            (cx - 68.0, cy - 16.0),
            (cx + 68.0, cy - 16.0),
            (cx + 54.0, cy + 125.0),
            (cx - 54.0, cy + 125.0),
        ],
        gi_orange,
    );
    canvas.fill_polygon(
        &[
            (cx - 28.0, cy - 18.0),
            (cx + 28.0, cy - 18.0),
            (cx, cy + 36.0),
        ],
        undershirt_blue,
    );
    canvas.fill_rounded_rect(cx - 58.0, cy + 96.0, 116.0, 24.0, 6.0, undershirt_blue);
    canvas.stroke_rounded_rect(cx - 58.0, cy + 96.0, 116.0, 24.0, 6.0, 2.0, gi_dark);

    // Animated Arms
    let wave_ang = if state.pose == GokuPose::Wave {
        (t * 10.0).sin() * 24.0
    } else {
        0.0
    };
    let left_hand = match state.pose {
        GokuPose::Genkidama => (cx - 102.0, cy - 135.0),
        GokuPose::Kamehameha => (cx - 26.0, cy + 34.0),
        _ => (cx - 94.0, cy + 68.0),
    };
    let right_hand = match state.pose {
        GokuPose::Wave => (cx + 114.0 + wave_ang, cy - 92.0),
        GokuPose::Genkidama => (cx + 102.0, cy - 135.0),
        GokuPose::Kamehameha => (cx + 26.0, cy + 34.0),
        GokuPose::ThumbsUp => (cx + 104.0, cy - 30.0),
        _ => (cx + 94.0, cy + 68.0),
    };
    canvas.draw_line(cx - 60.0, cy + 2.0, left_hand.0, left_hand.1, 28.0, skin);
    canvas.draw_line(cx + 60.0, cy + 2.0, right_hand.0, right_hand.1, 28.0, skin);
    canvas.fill_circle(left_hand.0, left_hand.1, 16.0, skin);
    canvas.fill_circle(right_hand.0, right_hand.1, 16.0, skin);

    // Neck & Head
    canvas.fill_rounded_rect(cx - 18.0, cy - 42.0, 36.0, 34.0, 8.0, skin);
    let head_cy = cy - 88.0;
    canvas.fill_ellipse(cx, head_cy, 52.0, 58.0, skin);
    canvas.stroke_ellipse(cx, head_cy, 52.0, 58.0, 2.5, outline);

    // Spiky Saiyan Hair
    let hair = (meta.hair.0, meta.hair.1, meta.hair.2, 255);
    let spikes: &[(f32, f32)] = if meta.spiky_up {
        &[
            (cx - 66.0, head_cy - 18.0),
            (cx - 98.0, head_cy - 86.0),
            (cx - 46.0, head_cy - 68.0),
            (cx - 54.0, head_cy - 142.0),
            (cx - 10.0, head_cy - 98.0),
            (cx + 6.0, head_cy - 158.0),
            (cx + 28.0, head_cy - 98.0),
            (cx + 68.0, head_cy - 138.0),
            (cx + 54.0, head_cy - 68.0),
            (cx + 102.0, head_cy - 80.0),
            (cx + 64.0, head_cy - 16.0),
            (cx + 42.0, head_cy - 34.0),
            (cx - 42.0, head_cy - 34.0),
        ]
    } else {
        &[
            (cx - 62.0, head_cy - 10.0),
            (cx - 114.0, head_cy - 22.0),
            (cx - 72.0, head_cy - 48.0),
            (cx - 104.0, head_cy - 92.0),
            (cx - 38.0, head_cy - 76.0),
            (cx, head_cy - 132.0),
            (cx + 38.0, head_cy - 78.0),
            (cx + 98.0, head_cy - 94.0),
            (cx + 68.0, head_cy - 46.0),
            (cx + 112.0, head_cy - 18.0),
            (cx + 62.0, head_cy - 10.0),
            (cx + 40.0, head_cy - 34.0),
            (cx - 40.0, head_cy - 34.0),
        ]
    };
    canvas.fill_polygon(spikes, hair);

    // Eyes & Eyebrows
    let eye_c = (meta.eye.0, meta.eye.1, meta.eye.2, 255);
    canvas.fill_ellipse(cx - 20.0, head_cy - 4.0, 12.0, 8.0, (255, 255, 255, 255));
    canvas.fill_ellipse(cx + 20.0, head_cy - 4.0, 12.0, 8.0, (255, 255, 255, 255));
    canvas.fill_circle(cx - 18.0, head_cy - 4.0, 5.0, eye_c);
    canvas.fill_circle(cx + 18.0, head_cy - 4.0, 5.0, eye_c);
    canvas.draw_line(cx - 34.0, head_cy - 18.0, cx - 8.0, head_cy - 14.0, 4.0, hair);
    canvas.draw_line(cx + 34.0, head_cy - 18.0, cx + 8.0, head_cy - 14.0, 4.0, hair);

    // Lip-sync animated mouth
    if state.talking {
        let open_h = 4.0 + ((t * 16.0).sin().abs()) * 9.0;
        canvas.fill_ellipse(cx, head_cy + 24.0, 14.0, open_h, (165, 42, 54, 255));
    } else {
        canvas.draw_line(cx - 12.0, head_cy + 24.0, cx + 12.0, head_cy + 22.0, 3.0, outline);
    }
}
