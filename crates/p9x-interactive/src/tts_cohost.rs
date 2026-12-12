use crate::alerts::{AlertChatItem, AlertEngine, TikTokLiveEvent};
use chrono::Utc;
use p9x_core::{
    AccountStore, ChatMessage, EventBus, LlmClient, P9xError, P9xResult, TtsClient, TtsConfig,
    VtuberProfile, VtuberStore, short_id,
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rand::Rng;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

pub const MAX_TTS_FILES: usize = 24;
pub const MAX_RECENT_SPEAKS: usize = 25;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Strip URLs, supplementary-plane emojis, markdown/special punctuation, collapse whitespace, max 220 chars.
pub fn clean_spoken_text(raw: &str) -> String {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let no_urls = URL_RE
        .get_or_init(|| Regex::new(r"(?i)https?://\S+").expect("valid regex"))
        .replace_all(raw, "");
    let filtered: String = no_urls
        .chars()
        .filter(|&c| (c as u32) <= 0xFFFF)
        .map(|c| {
            if matches!(c, '#' | '*' | '_' | '`' | '~' | '<' | '>' | '|' | '\\') {
                ' '
            } else {
                c
            }
        })
        .collect();
    filtered
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(220)
        .collect()
}

/// Strip `<think>...</think>` reasoning traces and surrounding quotes from local LLM output.
pub fn clean_ai_output(raw: &str) -> String {
    let mut out = raw.to_string();
    if let Some(end_tag) = out.find("</think>")
        && !out[..end_tag].contains("<think>")
    {
        out = out[end_tag + 8..].to_string();
    }
    static THINK_PAIR: OnceLock<Regex> = OnceLock::new();
    static THINK_OPEN: OnceLock<Regex> = OnceLock::new();
    let stripped = THINK_PAIR
        .get_or_init(|| Regex::new(r"(?is)<think>.*?</think>").expect("valid regex"))
        .replace_all(&out, "");
    let stripped = THINK_OPEN
        .get_or_init(|| Regex::new(r"(?is)<think>.*$").expect("valid regex"))
        .replace_all(&stripped, "");
    let trimmed = stripped.trim().trim_matches(|c| matches!(c, '"' | '\'' | '«' | '»'));
    clean_spoken_text(trimmed)
}

pub fn render_tts_template(
    template: &str,
    user: &str,
    gift: &str,
    coins: u64,
    text: &str,
) -> String {
    let user_str: String = if user.is_empty() {
        "amigo".to_string()
    } else {
        user.chars().take(28).collect()
    };
    let gift_str: String = if gift.is_empty() {
        "un regalo".to_string()
    } else {
        gift.chars().take(40).collect()
    };
    let coins_str = coins.max(1).to_string();
    let text_str: String = text.chars().take(140).collect();

    static RE_USER: OnceLock<Regex> = OnceLock::new();
    static RE_GIFT: OnceLock<Regex> = OnceLock::new();
    static RE_COINS: OnceLock<Regex> = OnceLock::new();
    static RE_TEXT: OnceLock<Regex> = OnceLock::new();

    let s = RE_USER
        .get_or_init(|| Regex::new(r"(?i)\{user\}").unwrap())
        .replace_all(template, user_str.as_str());
    let s = RE_GIFT
        .get_or_init(|| Regex::new(r"(?i)\{gift\}").unwrap())
        .replace_all(&s, gift_str.as_str());
    let s = RE_COINS
        .get_or_init(|| Regex::new(r"(?i)\{coins\}").unwrap())
        .replace_all(&s, coins_str.as_str());
    let s = RE_TEXT
        .get_or_init(|| Regex::new(r"(?i)\{text\}").unwrap())
        .replace_all(&s, text_str.as_str());
    clean_spoken_text(&s)
}

pub fn has_blocked_word(text: &str, blocked_words: &[String]) -> bool {
    if blocked_words.is_empty() {
        return false;
    }
    let low = text.to_lowercase();
    blocked_words
        .iter()
        .any(|w| !w.is_empty() && low.contains(&w.to_lowercase()))
}

/// Optional integration hook for `StreamManager` (implemented in `p9x-server`).
pub trait StreamContextProvider: Send + Sync {
    fn resolve_stream_lang(&self, stream_id: &str) -> Option<String>;
    fn is_goku_live_stream(&self, stream_id: &str) -> bool;
    fn vtuber_profile_id(&self, stream_id: &str) -> Option<String>;
    fn play_tts_on_stream(
        &self,
        stream_id: &str,
        file_path: &Path,
        volume_pct: u32,
        duck_music_pct: u32,
    ) -> usize;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsSpeakJob {
    pub id: String,
    pub stream_id: String,
    #[serde(rename = "type")]
    pub job_type: String,
    pub user: String,
    pub text: String,
    #[serde(default)]
    pub context_hint: String,
    #[serde(default)]
    pub voice_override: String,
    #[serde(default)]
    pub persona_override: String,
    pub use_ai: bool,
    pub bypass_cooldown: bool,
    pub priority: i32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsSpeakRecord {
    pub id: String,
    pub stream_id: String,
    #[serde(rename = "type")]
    pub record_type: String,
    pub user: String,
    pub text: String,
    #[serde(default)]
    pub ai_used: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_pct: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixed_count: Option<usize>,
    pub ts: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsHealthCache {
    pub ok: bool,
    #[serde(rename = "qwen3_tts")]
    pub qwen3_tts: bool,
    pub checked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsSynthResult {
    pub filename: String,
    pub file_path: PathBuf,
    pub audio_url: String,
    pub engine: String,
    pub voice: String,
    pub duration: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsStateSnapshot {
    pub config: TtsConfig,
    pub health: TtsHealthCache,
    pub voices: Vec<serde_json::Value>,
    pub queue_size: usize,
    pub recent_speaks: Vec<TtsSpeakRecord>,
}

struct CoHostState {
    queue: Vec<TtsSpeakJob>,
    recent_speaks: VecDeque<TtsSpeakRecord>,
    voices_cache: Vec<serde_json::Value>,
    health_cache: TtsHealthCache,
    muted_gifts_by_stream: HashMap<String, i64>,
    recent_greets: HashMap<String, i64>,
    recent_greets_order: VecDeque<String>,
    processing: bool,
    last_spoke_at: i64,
    wired_tasks: Vec<JoinHandle<()>>,
}

/// AI TTS Co-Host engine: chat/gift/member prompt aggregation, local LLM reply generation,
/// Kokoro/Qwen3 TTS synthesis to WAV cache, priority queue with cooldown, and audio mixing hook.
pub struct LiveTtsCoHost {
    store: Arc<AccountStore>,
    vtuber_store: Option<Arc<VtuberStore>>,
    stream_ctx: Option<Arc<dyn StreamContextProvider>>,
    bus: EventBus,
    llm: LlmClient,
    tts_client: TtsClient,
    voice_server_url: String,
    tts_cache_dir: PathBuf,
    http: reqwest::Client,
    state: Mutex<CoHostState>,
    interrupt_notify: Notify,
    destroyed: AtomicBool,
}

impl LiveTtsCoHost {
    pub fn new(
        store: Arc<AccountStore>,
        bus: EventBus,
        llm: LlmClient,
        tts_client: TtsClient,
        vtuber_store: Option<Arc<VtuberStore>>,
        stream_ctx: Option<Arc<dyn StreamContextProvider>>,
    ) -> Arc<Self> {
        let tts_cache_dir = store.paths().alerts_tts_dir.clone();
        let _ = fs::create_dir_all(&tts_cache_dir);
        let voice_server_url = std::env::var("P9X_VOICE_SERVER_URL")
            .or_else(|_| std::env::var("P9X_TTS_URL"))
            .unwrap_or_else(|_| "http://127.0.0.1:5002".to_string())
            .trim_end_matches('/')
            .to_string();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_default();

        Arc::new(Self {
            store,
            vtuber_store,
            stream_ctx,
            bus,
            llm,
            tts_client,
            voice_server_url,
            tts_cache_dir,
            http,
            state: Mutex::new(CoHostState {
                queue: Vec::new(),
                recent_speaks: VecDeque::with_capacity(MAX_RECENT_SPEAKS + 1),
                voices_cache: Vec::new(),
                health_cache: TtsHealthCache::default(),
                muted_gifts_by_stream: HashMap::new(),
                recent_greets: HashMap::new(),
                recent_greets_order: VecDeque::new(),
                processing: false,
                last_spoke_at: 0,
                wired_tasks: Vec::new(),
            }),
            interrupt_notify: Notify::new(),
            destroyed: AtomicBool::new(false),
        })
    }

    /// Subscribe to `AlertEngine` live events and chat messages automatically.
    pub fn wire_alert_engine(self: &Arc<Self>, alerts: &Arc<AlertEngine>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut live_rx = alerts.subscribe_live_events();
        let mut chat_rx = alerts.subscribe_chat_messages();

        let cohost1 = Arc::clone(self);
        let t1 = handle.spawn(async move {
            while let Ok(ev) = live_rx.recv().await {
                if cohost1.destroyed.load(Ordering::Relaxed) {
                    break;
                }
                cohost1.handle_live_event(&ev);
            }
        });
        let cohost2 = Arc::clone(self);
        let t2 = handle.spawn(async move {
            while let Ok(msg) = chat_rx.recv().await {
                if cohost2.destroyed.load(Ordering::Relaxed) {
                    break;
                }
                cohost2.handle_chat_message(&msg);
            }
        });

        if let Ok(mut st) = self.state.lock() {
            st.wired_tasks.push(t1);
            st.wired_tasks.push(t2);
        }
    }

    pub fn mute_gifts_for_stream(&self, stream_id: &str, duration_ms: u64) {
        let key = if stream_id.is_empty() {
            "all".to_string()
        } else {
            stream_id.to_string()
        };
        let ms = duration_ms.max(60_000) as i64;
        if let Ok(mut st) = self.state.lock() {
            st.muted_gifts_by_stream.insert(key, now_ms() + ms);
        }
    }

    pub fn is_gift_speech_muted(&self, stream_id: &str) -> bool {
        let now = now_ms();
        let key = if stream_id.is_empty() {
            "all"
        } else {
            stream_id
        };
        let Ok(mut st) = self.state.lock() else {
            return false;
        };
        for k in [key, "all"] {
            if let Some(&until) = st.muted_gifts_by_stream.get(k) {
                if until > now {
                    return true;
                }
                st.muted_gifts_by_stream.remove(k);
            }
        }
        false
    }

    fn resolve_stream_lang(&self, stream_id: &str, cfg: &TtsConfig) -> String {
        if let Some(ctx) = &self.stream_ctx
            && let Some(lang) = ctx.resolve_stream_lang(stream_id)
        {
            let low = lang.trim().to_ascii_lowercase();
            if low == "en" || low == "es" {
                return low;
            }
        }
        if let Some(lang) = cfg.extra.get("language").and_then(|v| v.as_str())
            && lang.trim().eq_ignore_ascii_case("en")
        {
            return "en".to_string();
        }
        "es".to_string()
    }

    fn is_goku_live_stream(&self, stream_id: &str) -> bool {
        self.stream_ctx
            .as_ref()
            .map(|c| c.is_goku_live_stream(stream_id))
            .unwrap_or(false)
    }

    fn get_vtuber_flow_profile(&self, stream_id: &str) -> Option<VtuberProfile> {
        let ctx = self.stream_ctx.as_ref()?;
        let pid = ctx.vtuber_profile_id(stream_id)?;
        let store = self.vtuber_store.as_ref()?;
        store.get_profile(&pid).ok()
    }

    pub fn handle_live_event(self: &Arc<Self>, ev: &TikTokLiveEvent) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        let cfg = self.store.snapshot().tts_config;
        if !cfg.enabled {
            return;
        }
        let user = if !ev.user.trim().is_empty() {
            ev.user.trim().trim_start_matches('@').to_string()
        } else if !ev.nickname.trim().is_empty() {
            ev.nickname.trim().trim_start_matches('@').to_string()
        } else {
            "amigo".to_string()
        };
        let stream_id = if ev.stream_id.is_empty() {
            "all"
        } else {
            &ev.stream_id
        };
        let is_goku = self.is_goku_live_stream(stream_id);
        let vtuber = if is_goku {
            None
        } else {
            self.get_vtuber_flow_profile(stream_id)
        };

        if ev.event_type == "member" && (is_goku || vtuber.is_some()) {
            let now = now_ms();
            let key = format!("{stream_id}:{}", user.to_lowercase());
            {
                let mut st = self.state.lock().expect("tts state lock");
                let last = st.recent_greets.get(&key).copied().unwrap_or(0);
                if now - last < 60_000 {
                    return;
                }
                if !st.recent_greets.contains_key(&key) {
                    st.recent_greets_order.push_back(key.clone());
                }
                st.recent_greets.insert(key, now);
                if st.recent_greets.len() > 400
                    && let Some(old) = st.recent_greets_order.pop_front()
                {
                    st.recent_greets.remove(&old);
                }
            }

            let lang = vtuber
                .as_ref()
                .map(|p| p.lang.clone())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| self.resolve_stream_lang(stream_id, &cfg));
            let pool: Vec<String> = match (lang == "en", is_goku) {
                (true, true) => vec![
                    format!("Hey {user}, awesome to see you in the live training."),
                    format!("Hi {user}, welcome to the stream, let's power up together."),
                    format!("Yo {user}, come hang out and chat with me."),
                ],
                (true, false) => vec![
                    format!("Hey {user}, so happy you joined the live, welcome!"),
                    format!("Hi {user}, glad you're here, drop a message in the chat!"),
                    format!("Welcome {user}, where are you watching from today?"),
                ],
                (false, true) => vec![
                    format!("Hola {user}, qué gusto verte por aquí en el entrenamiento."),
                    format!("Hey {user}, bienvenido al directo, siente este Ki."),
                    format!("Qué tal {user}, quédate a platicar conmigo en el chat."),
                ],
                (false, false) => vec![
                    format!("Hola {user}, qué alegría verte por aquí, bienvenido al directo."),
                    format!("Hey {user}, gracias por pasar, ponte cómodo y escríbeme en el chat."),
                    format!("Qué tal {user}, qué bueno que llegaste, cuéntame desde dónde nos ves."),
                ],
            };
            let idx = rand::thread_rng().gen_range(0..pool.len());
            self.enqueue_speak(
                stream_id,
                "member",
                &user,
                &pool[idx],
                "",
                vtuber.as_ref().map(|p| p.voice.as_str()).unwrap_or(""),
                if is_goku {
                    "goku"
                } else {
                    vtuber.as_ref().map(|p| p.persona.as_str()).unwrap_or("")
                },
                Some(false),
                false,
                1,
            );
            return;
        }

        if ev.event_type == "gift" && cfg.speak_gifts {
            if self.is_gift_speech_muted(stream_id) {
                return;
            }
            let coins = ev.coins.max(1).saturating_mul(ev.repeat_count.max(1));
            if coins < cfg.min_gift_coins.max(1) as u64 {
                return;
            }
            let gift_name = if ev.gift_name.trim().is_empty() {
                "un regalo"
            } else {
                ev.gift_name.trim()
            };
            let base_text = render_tts_template(&cfg.gift_template, &user, gift_name, coins, "");
            let hint = format!(
                "{user} acaba de enviar el regalo \"{gift_name}\" ({coins} monedas) en el LIVE."
            );
            self.enqueue_speak(
                stream_id,
                "gift",
                &user,
                &base_text,
                &hint,
                "",
                "",
                None,
                false,
                if coins >= 50 { 2 } else { 1 },
            );
        } else if ev.event_type == "follow" && cfg.speak_follows {
            let base_text = render_tts_template(&cfg.follow_template, &user, "", 1, "");
            let hint = format!("{user} acaba de seguir la cuenta durante el LIVE.");
            self.enqueue_speak(stream_id, "follow", &user, &base_text, &hint, "", "", None, false, 0);
        }
    }

    pub fn handle_chat_message(self: &Arc<Self>, msg: &AlertChatItem) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        let cfg = self.store.snapshot().tts_config;
        if !cfg.enabled {
            return;
        }
        let raw_text = msg.text.trim();
        if raw_text.is_empty() {
            return;
        }
        let user = if !msg.user.trim().is_empty() {
            msg.user.trim().trim_start_matches('@').to_string()
        } else if !msg.nickname.trim().is_empty() {
            msg.nickname.trim().trim_start_matches('@').to_string()
        } else {
            "viewer".to_string()
        };
        let stream_id = if msg.stream_id.is_empty() {
            "all"
        } else {
            &msg.stream_id
        };
        let is_goku = self.is_goku_live_stream(stream_id);
        let vtuber = if is_goku {
            None
        } else {
            self.get_vtuber_flow_profile(stream_id)
        };
        let cmd = cfg.speak_chat_command.trim();

        let spoken_part = if is_goku || vtuber.is_some() {
            raw_text.to_string()
        } else if !cmd.is_empty() && raw_text.to_lowercase().starts_with(&cmd.to_lowercase()) {
            raw_text[cmd.len()..].trim().to_string()
        } else if cfg.speak_all_chat {
            raw_text.to_string()
        } else {
            return;
        };

        if spoken_part.chars().count() < 2 {
            return;
        }
        if has_blocked_word(&spoken_part, &cfg.blocked_words) {
            return;
        }

        let base_text = if is_goku {
            format!("Oye {user}, qué buena onda verte en el chat.")
        } else if vtuber.is_some() {
            format!("Hola {user}, qué gusto leerte en el chat.")
        } else {
            render_tts_template(&cfg.chat_template, &user, "", 1, &spoken_part)
        };
        let hint = format!("{user} escribió en el chat del LIVE: \"{spoken_part}\"");
        self.enqueue_speak(
            stream_id,
            "chat",
            &user,
            &base_text,
            &hint,
            vtuber.as_ref().map(|p| p.voice.as_str()).unwrap_or(""),
            if is_goku {
                "goku"
            } else {
                vtuber.as_ref().map(|p| p.persona.as_str()).unwrap_or("")
            },
            if is_goku || vtuber.is_some() {
                Some(true)
            } else {
                None
            },
            false,
            1,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_speak(
        self: &Arc<Self>,
        stream_id: &str,
        job_type: &str,
        user: &str,
        text: &str,
        context_hint: &str,
        voice_override: &str,
        persona_override: &str,
        use_ai: Option<bool>,
        bypass_cooldown: bool,
        priority: i32,
    ) -> bool {
        let cleaned = clean_spoken_text(text);
        if self.destroyed.load(Ordering::Relaxed) || cleaned.is_empty() {
            return false;
        }
        let cfg = self.store.snapshot().tts_config;
        let max_q = cfg.max_queue.max(1);

        let should_spawn = {
            let mut st = self.state.lock().expect("tts state lock");
            if st.queue.len() >= max_q {
                if priority > 0 {
                    let mut lowest_idx = 0usize;
                    for i in 1..st.queue.len() {
                        if st.queue[i].priority < st.queue[lowest_idx].priority {
                            lowest_idx = i;
                        }
                    }
                    if st.queue[lowest_idx].priority < priority {
                        st.queue.remove(lowest_idx);
                    } else {
                        return false;
                    }
                } else {
                    return false;
                }
            }
            st.queue.push(TtsSpeakJob {
                id: short_id("tts"),
                stream_id: if stream_id.is_empty() {
                    "all".to_string()
                } else {
                    stream_id.to_string()
                },
                job_type: if job_type.is_empty() {
                    "manual".to_string()
                } else {
                    job_type.to_string()
                },
                user: if user.is_empty() {
                    "Host".to_string()
                } else {
                    user.to_string()
                },
                text: cleaned,
                context_hint: context_hint.to_string(),
                voice_override: voice_override.to_string(),
                persona_override: persona_override.to_string(),
                use_ai: use_ai.unwrap_or(cfg.ai_co_host_enabled),
                bypass_cooldown,
                priority,
                created_at: Utc::now().to_rfc3339(),
            });
            st.queue.sort_by_key(|a| std::cmp::Reverse(a.priority));
            if !st.processing {
                st.processing = true;
                true
            } else {
                false
            }
        };

        if should_spawn
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            let cohost = Arc::clone(self);
            handle.spawn(async move {
                cohost.pump_queue().await;
            });
        }
        true
    }

    /// Generate a short 1-sentence AI co-host reply using `p9x_core::LlmClient`,
    /// falling back to `fallback_text` on timeout or error.
    pub async fn generate_ai_reply(
        &self,
        context_hint: &str,
        fallback_text: &str,
        persona: &str,
        lang: &str,
        persona_override: &str,
    ) -> String {
        let is_en = lang.eq_ignore_ascii_case("en");
        let is_goku = persona_override == "goku";
        let custom_persona = if !is_goku && !persona_override.is_empty() {
            persona_override
        } else if !persona.is_empty() {
            persona
        } else if is_en {
            "energetic and concise gaming host"
        } else {
            "animador gamer energético y breve"
        };

        let system_prompt = if is_goku {
            if is_en {
                "You are Son Goku from Dragon Ball hosting a live stream. You are cheerful, energetic, friendly, love training, fighting strong opponents, and eating lots of food. Reply directly to the viewer in 1 short natural English sentence (max 18 words, no emojis, no hashtags). Never ask for gifts.".to_string()
            } else {
                "Eres Son Goku de Dragon Ball presentando un directo en vivo. Eres alegre, entusiasta, amigable, te encanta entrenar, comer mucho y saludar a tus amigos del chat. Responde directamente al espectador en 1 sola frase corta y natural en español (máximo 18 palabras, sin emojis ni hashtags). Nunca pidas regalos.".to_string()
            }
        } else if is_en {
            format!(
                "You are a live stream voice co-host: {custom_persona}. Reply in 1 short natural English sentence (max 18 words, no emojis, no hashtags). Never ask viewers to send gifts or make promises in exchange for gifts."
            )
        } else {
            format!(
                "Eres un co-host de voz en vivo: {custom_persona}. Responde en 1 sola frase corta natural en español (máximo 18 palabras, sin emojis ni hashtags). Nunca pidas regalos ni hagas promesas a cambio de regalos."
            )
        };

        let messages = vec![
            ChatMessage::system(system_prompt),
            ChatMessage::user(context_hint),
        ];

        let res = tokio::time::timeout(
            Duration::from_millis(7500),
            self.llm.chat(messages, Some("local-model"), 0.82, 48),
        )
        .await;

        match res {
            Ok(Ok(raw)) => {
                let ai_text = clean_ai_output(&raw);
                if ai_text.chars().count() >= 4 {
                    ai_text
                } else {
                    fallback_text.to_string()
                }
            }
            _ => fallback_text.to_string(),
        }
    }

    fn prune_tts_cache(&self) {
        let Ok(entries) = fs::read_dir(&self.tts_cache_dir) else {
            return;
        };
        let mut files: Vec<(String, SystemTime)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".wav") || name.ends_with(".mp3") {
                    let mtime = e
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(UNIX_EPOCH);
                    Some((name, mtime))
                } else {
                    None
                }
            })
            .collect();
        files.sort_by_key(|a| std::cmp::Reverse(a.1));
        for (old_name, _) in files.into_iter().skip(MAX_TTS_FILES) {
            let _ = fs::remove_file(self.tts_cache_dir.join(&old_name));
            let _ = fs::remove_file(self.tts_cache_dir.join(format!("{old_name}.json")));
        }
    }

    pub async fn synthesize_to_file(
        &self,
        text: &str,
        voice: Option<&str>,
        rate: Option<&str>,
    ) -> P9xResult<TtsSynthResult> {
        let clean = clean_spoken_text(text);
        if clean.is_empty() {
            return Err(P9xError::BadRequest("Texto vacío para TTS.".into()));
        }
        let filename = format!("{}.wav", short_id("tts"));
        let out_path = self.tts_cache_dir.join(&filename);
        let chosen_voice = voice
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("qwen3:ryan");
        let chosen_rate = rate.filter(|r| !r.trim().is_empty()).unwrap_or("+4%");

        let resp = self
            .http
            .post(format!("{}/synthesize", self.voice_server_url))
            .timeout(Duration::from_secs(20))
            .json(&serde_json::json!({
                "text": clean,
                "voice": chosen_voice,
                "rate": chosen_rate,
                "split_segments": false,
                "output_path": out_path.to_string_lossy(),
            }))
            .send()
            .await
            .map_err(|e| {
                P9xError::ServiceUnavailable(format!("Error en Voice Server (:5002): {e}"))
            })?;

        let status = resp.status();
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        let (engine, out_voice, duration) = if ct.contains("audio/") || ct.contains("octet-stream") {
            if !status.is_success() {
                return Err(P9xError::ServiceUnavailable(format!(
                    "Error HTTP {status} en Voice Server (:5002)"
                )));
            }
            let bytes = resp.bytes().await?;
            fs::write(&out_path, &bytes)?;
            ("tts".to_string(), chosen_voice.to_string(), 2.5)
        } else {
            let json: serde_json::Value = resp.json().await.unwrap_or_default();
            if !status.is_success()
                || json.get("status").and_then(|v| v.as_str()) != Some("ok")
                || !out_path.exists()
            {
                let msg = json
                    .get("message")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| format!("Error HTTP {status} en Voice Server (:5002)"));
                return Err(P9xError::ServiceUnavailable(msg));
            }
            (
                json.get("engine")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tts")
                    .to_string(),
                json.get("voice")
                    .and_then(|v| v.as_str())
                    .unwrap_or(chosen_voice)
                    .to_string(),
                json.get("duration").and_then(|v| v.as_f64()).unwrap_or(2.5),
            )
        };

        self.prune_tts_cache();
        let encoded_name = utf8_percent_encode(&filename, NON_ALPHANUMERIC).to_string();
        Ok(TtsSynthResult {
            filename,
            file_path: out_path,
            audio_url: format!("/alerts-assets/tts/{encoded_name}"),
            engine,
            voice: out_voice,
            duration,
        })
    }

    async fn deliver_speak(&self, job: TtsSpeakJob) -> P9xResult<TtsSpeakRecord> {
        let cfg = self.store.snapshot().tts_config;
        let mut final_text = job.text.clone();
        let mut ai_used = false;
        if job.use_ai && !job.context_hint.is_empty() {
            let lang = self.resolve_stream_lang(&job.stream_id, &cfg);
            let ai_text = self
                .generate_ai_reply(
                    &job.context_hint,
                    &job.text,
                    &cfg.ai_persona,
                    &lang,
                    &job.persona_override,
                )
                .await;
            if !ai_text.is_empty() && ai_text != job.text {
                final_text = ai_text;
                ai_used = true;
            }
        }

        let voice = if !job.voice_override.is_empty() {
            job.voice_override.as_str()
        } else if !cfg.voice.is_empty() {
            cfg.voice.as_str()
        } else {
            "qwen3:ryan"
        };
        let rate = if !cfg.rate.is_empty() {
            cfg.rate.as_str()
        } else {
            "+4%"
        };
        let synth = self
            .synthesize_to_file(&final_text, Some(voice), Some(rate))
            .await?;

        let volume_pct = cfg.volume_pct.clamp(5, 150);
        let duck_music_pct = cfg.duck_music_pct.min(100);
        let mixed_count = self
            .stream_ctx
            .as_ref()
            .map(|c| c.play_tts_on_stream(&job.stream_id, &synth.file_path, volume_pct, duck_music_pct))
            .unwrap_or(0);

        let record = TtsSpeakRecord {
            id: job.id,
            stream_id: job.stream_id,
            record_type: job.job_type,
            user: job.user,
            text: final_text,
            ai_used,
            audio_url: Some(synth.audio_url),
            voice: Some(synth.voice),
            engine: Some(synth.engine),
            duration: Some((synth.duration * 100.0).round() / 100.0),
            volume_pct: Some(volume_pct),
            mixed_count: Some(mixed_count),
            ts: Utc::now().to_rfc3339(),
        };

        if let Ok(mut st) = self.state.lock() {
            st.recent_speaks.push_front(record.clone());
            while st.recent_speaks.len() > MAX_RECENT_SPEAKS {
                st.recent_speaks.pop_back();
            }
            st.last_spoke_at = now_ms();
        }
        if !self.destroyed.load(Ordering::Relaxed)
            && let Ok(val) = serde_json::to_value(&record)
        {
            self.bus.emit_both("tts_speak", val);
        }
        Ok(record)
    }

    async fn pump_queue(self: Arc<Self>) {
        loop {
            let job_opt = {
                let mut st = self.state.lock().expect("tts state lock");
                if self.destroyed.load(Ordering::Relaxed) || st.queue.is_empty() {
                    st.processing = false;
                    return;
                }
                Some(st.queue.remove(0))
            };
            let Some(job) = job_opt else { return };

            if !job.bypass_cooldown {
                let cd_ms = (self.store.snapshot().tts_config.cooldown_sec.max(1) as i64) * 1000;
                let last_at = self.state.lock().map(|s| s.last_spoke_at).unwrap_or(0);
                let elapsed = now_ms() - last_at;
                if elapsed < cd_ms {
                    let wait = (cd_ms - elapsed) as u64;
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(wait)) => {}
                        _ = self.interrupt_notify.notified() => {}
                    }
                    if self.destroyed.load(Ordering::Relaxed) {
                        if let Ok(mut st) = self.state.lock() {
                            st.processing = false;
                        }
                        return;
                    }
                }
            }

            if let Err(err) = self.deliver_speak(job.clone()).await
                && let Ok(mut st) = self.state.lock()
            {
                st.recent_speaks.push_front(TtsSpeakRecord {
                    id: job.id,
                    stream_id: job.stream_id,
                    record_type: "error".to_string(),
                    user: job.user,
                    text: format!("Error TTS: {err}"),
                    ai_used: false,
                    audio_url: None,
                    voice: None,
                    engine: None,
                    duration: None,
                    volume_pct: None,
                    mixed_count: None,
                    ts: Utc::now().to_rfc3339(),
                });
                while st.recent_speaks.len() > MAX_RECENT_SPEAKS {
                    st.recent_speaks.pop_back();
                }
            }
        }
    }

    pub async fn speak_manual(
        &self,
        text: &str,
        stream_id: Option<&str>,
        voice: Option<&str>,
        use_ai: bool,
    ) -> P9xResult<TtsSpeakRecord> {
        let clean = clean_spoken_text(text);
        if clean.is_empty() {
            return Err(P9xError::BadRequest(
                "Escribe un mensaje para que lo lea la voz TTS.".into(),
            ));
        }
        let job = TtsSpeakJob {
            id: short_id("tts"),
            stream_id: stream_id.unwrap_or("all").to_string(),
            job_type: "manual".to_string(),
            user: "Panel".to_string(),
            context_hint: if use_ai {
                format!("Reformula y anuncia con energía en el directo: \"{clean}\"")
            } else {
                String::new()
            },
            text: clean,
            voice_override: voice.unwrap_or("").to_string(),
            persona_override: String::new(),
            use_ai,
            bypass_cooldown: true,
            priority: 10,
            created_at: Utc::now().to_rfc3339(),
        };
        self.deliver_speak(job).await
    }

    pub async fn refresh_health_and_voices(&self) -> (TtsHealthCache, Vec<serde_json::Value>) {
        let ok = self.tts_client.health().await;
        let health_json = self
            .http
            .get(format!("{}/health", self.voice_server_url))
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .ok();
        let mut qwen3 = false;
        let mut status_ok = ok;
        if let Some(resp) = health_json
            && resp.status().is_success()
            && let Ok(j) = resp.json::<serde_json::Value>().await
        {
            status_ok = j.get("status").and_then(|v| v.as_str()) == Some("ok") || ok;
            qwen3 = j
                .get("qwen3_tts")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        }

        let voices = self
            .tts_client
            .list_voices()
            .await
            .ok()
            .and_then(|v| v.get("voices").and_then(|a| a.as_array()).cloned())
            .unwrap_or_default();

        let health = TtsHealthCache {
            ok: status_ok,
            qwen3_tts: qwen3,
            checked_at: Some(Utc::now().to_rfc3339()),
        };

        let mut st = self.state.lock().expect("tts state lock");
        st.health_cache = health.clone();
        if !voices.is_empty() {
            st.voices_cache = voices;
        }
        (health, st.voices_cache.clone())
    }

    pub fn get_state_snapshot(&self) -> TtsStateSnapshot {
        let st = self.state.lock().expect("tts state lock");
        TtsStateSnapshot {
            config: self.store.snapshot().tts_config,
            health: st.health_cache.clone(),
            voices: st.voices_cache.clone(),
            queue_size: st.queue.len(),
            recent_speaks: st.recent_speaks.iter().take(15).cloned().collect(),
        }
    }

    pub fn emit_state(&self) {
        if !self.destroyed.load(Ordering::Relaxed)
            && let Ok(val) = serde_json::to_value(self.get_state_snapshot())
        {
            self.bus.emit("tts_state", val);
        }
    }

    pub fn destroy(&self) {
        self.destroyed.store(true, Ordering::Relaxed);
        self.interrupt_notify.notify_waiters();
        if let Ok(mut st) = self.state.lock() {
            for t in st.wired_tasks.drain(..) {
                t.abort();
            }
            st.muted_gifts_by_stream.clear();
            st.queue.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p9x_core::AppPaths;

    #[test]
    fn test_clean_spoken_text_and_ai_think_stripping() {
        assert_eq!(
            clean_spoken_text("Hola https://example.com/foo 🔥 #hype *test*   ok"),
            "Hola hype test ok"
        );
        assert_eq!(
            clean_ai_output("<think>razonamiento interno</think> \"¡Qué gran jugada amigo!\""),
            "¡Qué gran jugada amigo!"
        );
        assert_eq!(
            clean_ai_output("pensamiento sin apertura</think>«Hola crack»"),
            "Hola crack"
        );
    }

    #[test]
    fn test_render_template_and_blocked_words() {
        let rendered = render_tts_template(
            "Gracias {user} por {gift} ({coins} monedas): {text}",
            "Hades",
            "Rosa",
            5,
            "vamos!",
        );
        assert_eq!(rendered, "Gracias Hades por Rosa (5 monedas): vamos!");
        let blocked = vec!["spam".to_string(), "scam".to_string()];
        assert!(has_blocked_word("esto es SPAM puro", &blocked));
        assert!(!has_blocked_word("hola amigos", &blocked));
    }

    #[test]
    fn test_queue_priority_eviction_and_gift_mute() {
        let dir = std::env::temp_dir().join(format!("p9x_tts_test_{}", short_id("t")));
        let _ = fs::create_dir_all(&dir);
        let store = Arc::new(AccountStore::load(AppPaths::new(&dir)).unwrap());
        store
            .update_config(|cfg| {
                cfg.tts_config.enabled = true;
                cfg.tts_config.max_queue = 2;
                Ok(())
            })
            .unwrap();
        let cohost = LiveTtsCoHost::new(
            store,
            EventBus::new(32),
            LlmClient::default(),
            TtsClient::default(),
            None,
            None,
        );

        // Enqueue without Tokio runtime so items stay queued for inspection
        assert!(cohost.enqueue_speak("s1", "follow", "u1", "follow 1", "", "", "", Some(false), false, 0));
        assert!(cohost.enqueue_speak("s1", "follow", "u2", "follow 2", "", "", "", Some(false), false, 0));
        // Queue full (2): another priority 0 item is rejected
        assert!(!cohost.enqueue_speak("s1", "follow", "u3", "follow 3", "", "", "", Some(false), false, 0));
        // Higher priority 2 gift evicts lowest priority 0 item
        assert!(cohost.enqueue_speak("s1", "gift", "vip", "big gift", "", "", "", Some(false), false, 2));
        assert_eq!(cohost.get_state_snapshot().queue_size, 2);

        // Gift mute window
        assert!(!cohost.is_gift_speech_muted("live-1"));
        cohost.mute_gifts_for_stream("live-1", 120_000);
        assert!(cohost.is_gift_speech_muted("live-1"));
        assert!(!cohost.is_gift_speech_muted("live-2"));

        cohost.destroy();
        let _ = fs::remove_dir_all(&dir);
    }
}
