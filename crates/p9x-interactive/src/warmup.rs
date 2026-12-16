use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Timelike, Utc};
use chrono_tz::America::Santo_Domingo;
use p9x_core::{
    Account, AccountStore, EventBus, GrowthTarget, P9xError, P9xResult, VpnManager,
    atomic_write_json, clean_handle, short_id,
};
use rand::Rng;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::process::Command;
use tokio::task::JoinHandle;
use tracing::{error, warn};

pub const MAX_LOGS: usize = 50;
pub const SCHEDULER_TICK_MS: u64 = 60_000;
pub const BOOT_DELAY_MS: u64 = 45_000;

pub const COOLDOWN_CAPTCHA_MS: i64 = 12 * 60 * 60 * 1000;
pub const COOLDOWN_CAPTCHA_SECOND_MS: i64 = 24 * 60 * 60 * 1000;
pub const CAPTCHA_CIRCUIT_BREAKER_THRESHOLD: u32 = 3;
pub const COOLDOWN_AUTH_EXPIRED_MS: i64 = 24 * 60 * 60 * 1000;
pub const COOLDOWN_ERROR_MS: i64 = 60 * 60 * 1000;
pub const DEFAULT_ROUTE_COOLDOWN_MIN: u32 = 45;

/// Compute CAPTCHA backoff duration in ms based on consecutive errors.
/// Returns `Some(12h)` on 1st CAPTCHA, `Some(24h)` on 2nd, and `None` on 3rd+ (circuit breaker).
pub fn compute_captcha_backoff_ms(consecutive_errors: u32) -> Option<i64> {
    match consecutive_errors {
        0 | 1 => Some(COOLDOWN_CAPTCHA_MS),
        2 => Some(COOLDOWN_CAPTCHA_SECOND_MS),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct IntensityPreset {
    pub enabled: bool,
    pub intensity: &'static str,
    pub sessions_per_day: u32,
    pub duration_sec: u32,
    pub max_likes: u32,
    pub max_comments: u32,
    pub max_searches: u32,
    pub max_bookmarks: u32,
    pub max_follows: u32,
}

pub fn intensity_preset(name: &str) -> IntensityPreset {
    match name {
        "revive" => IntensityPreset {
            enabled: true,
            intensity: "revive",
            sessions_per_day: 3,
            duration_sec: 420,
            max_likes: 6,
            max_comments: 2,
            max_searches: 2,
            max_bookmarks: 2,
            max_follows: 1,
        },
        "normal" => IntensityPreset {
            enabled: true,
            intensity: "normal",
            sessions_per_day: 2,
            duration_sec: 300,
            max_likes: 4,
            max_comments: 1,
            max_searches: 2,
            max_bookmarks: 1,
            max_follows: 1,
        },
        _ => IntensityPreset {
            enabled: true,
            intensity: "light",
            sessions_per_day: 2,
            duration_sec: 210,
            max_likes: 3,
            max_comments: 1,
            max_searches: 1,
            max_bookmarks: 1,
            max_follows: 0,
        },
    }
}

pub fn is_valid_intensity(s: &str) -> bool {
    matches!(s, "light" | "normal" | "revive")
}

pub fn is_valid_niche(s: &str) -> bool {
    matches!(s, "cdrama" | "gaming" | "general")
}

pub fn local_date_key_at(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Santo_Domingo).format("%Y-%m-%d").to_string()
}

pub fn is_within_active_hours(start_hour: u32, end_hour: u32, dt: DateTime<Utc>) -> bool {
    let s = start_hour.min(23);
    let e = end_hour.min(23);
    let h = dt.with_timezone(&Santo_Domingo).hour();
    if s <= e {
        h >= s && h <= e
    } else {
        h >= s || h <= e
    }
}

pub fn normalize_niche(raw_niche: &str, source_mode: &str) -> String {
    let sm = source_mode.trim().to_ascii_lowercase();
    let n = raw_niche.trim().to_ascii_lowercase();
    static CDRAMA_RE: OnceLock<Regex> = OnceLock::new();
    static GAMING_RE: OnceLock<Regex> = OnceLock::new();
    if sm == "cdrama_narrated"
        || CDRAMA_RE
            .get_or_init(|| Regex::new(r"(?i)cdrama|novela|drama|serie").unwrap())
            .is_match(&n)
    {
        return "cdrama".to_string();
    }
    if GAMING_RE
        .get_or_init(|| {
            Regex::new(r"(?i)gaming|game|roblox|gta|minecraft|freefire|valorant|fortnite").unwrap()
        })
        .is_match(&n)
    {
        return "gaming".to_string();
    }
    if is_valid_niche(&n) {
        n
    } else {
        "general".to_string()
    }
}

pub fn parse_last_json_line(stdout: &str) -> Option<serde_json::Value> {
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if trimmed.starts_with('{')
            && trimmed.ends_with('}')
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
            && val.is_object()
        {
            return Some(val);
        }
    }
    None
}

pub fn jitter_count(base: u32, min: u32, max: u32) -> u32 {
    let b = base.clamp(min, max);
    let delta: i32 = rand::thread_rng().gen_range(-1..=1);
    let low = if b > 0 { min.max(1) } else { min };
    ((b as i32) + delta).clamp(low as i32, max as i32) as u32
}

pub fn randomize_duration_sec(base_sec: u32) -> u32 {
    let b = base_sec.clamp(15, 1200);
    let factor: f64 = 0.75 + rand::thread_rng().gen_range(0.0..0.5);
    let raw = ((b as f64) * factor).round() as u32;
    let min_bound = if b < 120 {
        ((b as f64) * 0.75).round().max(15.0) as u32
    } else {
        120
    };
    let max_bound = if b > 900 {
        ((b as f64) * 1.25).round().min(1200.0) as u32
    } else {
        900
    };
    raw.clamp(min_bound, max_bound)
}

/// Output of a warmup runner invocation (VPN daemon or direct runner).
#[derive(Debug, Clone, Default)]
pub struct WarmupCommandOutput {
    pub stdout: String,
    pub stderr: String,
}

/// Pluggable runner trait for direct (non-VPN) warmup execution (or test mocking).
pub trait WarmupRunner: Send + Sync {
    fn run(
        &self,
        args: Vec<String>,
        timeout_sec: u64,
    ) -> Pin<Box<dyn Future<Output = P9xResult<WarmupCommandOutput>> + Send + '_>>;
}

/// Optional busy/live state provider (wired from `GrowthStudio` and `StreamManager` in `p9x-server`).
pub trait WarmupBusyChecker: Send + Sync {
    fn check_growth_busy(&self) -> Option<String>;
    fn is_account_streaming_live(&self, account_id: &str) -> bool;
}

/// Lossless schema for `data/warmup_state.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WarmupStateFile {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_8")]
    pub active_hours_start: u32,
    #[serde(default = "default_23")]
    pub active_hours_end: u32,
    #[serde(default = "default_180")]
    pub min_interval_min: u32,
    #[serde(default = "default_45")]
    pub jitter_min: u32,
    #[serde(default = "default_route_cooldown_min")]
    pub route_cooldown_min: u32,
    #[serde(default)]
    pub last_route_run_at: HashMap<String, String>,
    #[serde(default)]
    pub accounts: HashMap<String, WarmupAccountState>,
    #[serde(default)]
    pub logs: VecDeque<WarmupLogEntry>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_true() -> bool {
    true
}
fn default_8() -> u32 {
    8
}
fn default_23() -> u32 {
    23
}
fn default_180() -> u32 {
    180
}
fn default_45() -> u32 {
    45
}
fn default_route_cooldown_min() -> u32 {
    DEFAULT_ROUTE_COOLDOWN_MIN
}
fn default_light() -> String {
    "light".to_string()
}
fn default_general() -> String {
    "general".to_string()
}
fn default_idle() -> String {
    "idle".to_string()
}

impl Default for WarmupStateFile {
    fn default() -> Self {
        Self {
            enabled: true,
            active_hours_start: 8,
            active_hours_end: 23,
            min_interval_min: 180,
            jitter_min: 45,
            route_cooldown_min: DEFAULT_ROUTE_COOLDOWN_MIN,
            last_route_run_at: HashMap::new(),
            accounts: HashMap::new(),
            logs: VecDeque::new(),
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WarmupAccountState {
    pub account_id: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub profile_type: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_light")]
    pub intensity: String,
    #[serde(default)]
    pub sessions_per_day: u32,
    #[serde(default)]
    pub duration_sec: u32,
    #[serde(default)]
    pub max_likes: u32,
    #[serde(default)]
    pub max_comments: u32,
    #[serde(default)]
    pub max_searches: u32,
    #[serde(default)]
    pub max_bookmarks: u32,
    #[serde(default)]
    pub max_follows: u32,
    #[serde(default = "default_general")]
    pub niche: String,
    #[serde(default)]
    pub niche_override: bool,
    #[serde(default)]
    pub use_vpn: bool,
    #[serde(default)]
    pub use_vpn_override: bool,
    #[serde(default)]
    pub today_date: String,
    #[serde(default)]
    pub sessions_today: u32,
    #[serde(default)]
    pub videos_watched: u64,
    #[serde(default)]
    pub likes_given: u64,
    #[serde(default)]
    pub comments_posted: u64,
    #[serde(default)]
    pub searches_done: u64,
    #[serde(default)]
    pub profiles_visited: u64,
    #[serde(default)]
    pub bookmarks_given: u64,
    #[serde(default)]
    pub follows_given: u64,
    #[serde(default)]
    pub comments_read: u64,
    #[serde(default)]
    pub avg_watch_sec: f64,
    #[serde(default)]
    pub total_sessions: u64,
    #[serde(default)]
    pub total_videos_watched: u64,
    #[serde(default)]
    pub total_likes_given: u64,
    #[serde(default)]
    pub total_comments_posted: u64,
    #[serde(default)]
    pub total_searches_done: u64,
    #[serde(default)]
    pub total_bookmarks_given: u64,
    #[serde(default)]
    pub total_follows_given: u64,
    #[serde(default)]
    pub total_comments_read: u64,
    #[serde(default)]
    pub last_run_at: Option<String>,
    #[serde(default)]
    pub last_duration_sec: u64,
    #[serde(default = "default_idle")]
    pub last_status: String,
    #[serde(default)]
    pub last_error: String,
    #[serde(default)]
    pub cooldown_until: Option<String>,
    #[serde(default)]
    pub cooldown_reason: String,
    #[serde(default)]
    pub consecutive_errors: u32,
    #[serde(default)]
    pub next_run_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WarmupLogEntry {
    pub id: String,
    pub ts: String,
    pub level: String,
    pub account_id: String,
    pub handle: String,
    pub message: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWarmupSession {
    pub account_id: String,
    pub handle: String,
    pub intensity: String,
    pub niche: String,
    pub use_vpn: bool,
    pub duration_sec: u32,
    pub max_likes: u32,
    pub max_bookmarks: u32,
    pub max_follows: u32,
    pub dry_run: bool,
    pub manual: bool,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmupRunResult {
    pub ok: bool,
    pub code: String,
    pub handle: String,
    pub intensity: String,
    pub niche: String,
    #[serde(rename = "useVpn")]
    pub use_vpn: bool,
    #[serde(rename = "dryRun")]
    pub dry_run: bool,
    pub planned_duration_sec: u32,
    pub duration_sec: u64,
    pub videos_watched: u64,
    pub likes_given: u64,
    pub comments_posted: u64,
    pub searches_done: u64,
    pub profiles_visited: u64,
    pub bookmarks_given: u64,
    pub follows_given: u64,
    pub comments_read: u64,
    pub avg_watch_sec: f64,
    pub phases_completed: Vec<serde_json::Value>,
    pub warnings: Vec<serde_json::Value>,
    pub captcha_hit: bool,
    pub auth_expired: bool,
    pub actions_log: Vec<serde_json::Value>,
    pub error: String,
}

#[derive(Debug, Clone)]
struct DiscoveredAccount {
    account_id: String,
    name: String,
    handle: String,
    cookies_abs_path: PathBuf,
    followers_count: Option<u64>,
    session_valid: bool,
    cookies_health: String,
    target_id: Option<String>,
    target_niche: String,
    target_use_vpn: bool,
    is_new_or_zero_view: bool,
}

struct EngineInner {
    state: WarmupStateFile,
    active_session: Option<ActiveWarmupSession>,
    ticking: bool,
    scheduler_task: Option<JoinHandle<()>>,
}

/// Account warmup scheduler & orchestrator with active-hours window, daily quotas,
/// randomized jitter, captcha/auth cooldowns, VPN/direct runner dispatch, and SSE status events.
pub struct WarmupEngine {
    store: Arc<AccountStore>,
    vpn: Option<Arc<VpnManager>>,
    direct_runner: Option<Arc<dyn WarmupRunner>>,
    busy_checker: Option<Arc<dyn WarmupBusyChecker>>,
    bus: EventBus,
    state_path: PathBuf,
    inner: Mutex<EngineInner>,
    destroyed: AtomicBool,
}

impl WarmupEngine {
    pub fn load(
        store: Arc<AccountStore>,
        vpn: Option<Arc<VpnManager>>,
        direct_runner: Option<Arc<dyn WarmupRunner>>,
        busy_checker: Option<Arc<dyn WarmupBusyChecker>>,
        bus: EventBus,
    ) -> Arc<Self> {
        let state_path = store.paths().warmup_state_json.clone();
        if let Some(parent) = state_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let state = load_state_file(&state_path);
        let engine = Arc::new(Self {
            store,
            vpn,
            direct_runner,
            busy_checker,
            bus,
            state_path,
            inner: Mutex::new(EngineInner {
                state,
                active_session: None,
                ticking: false,
                scheduler_task: None,
            }),
            destroyed: AtomicBool::new(false),
        });
        engine.sync_accounts(true);
        engine
    }

    pub fn start_scheduler(self: &Arc<Self>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut guard = self.inner.lock().expect("warmup lock");
        if guard.scheduler_task.is_some() {
            return;
        }
        let eng = Arc::clone(self);
        guard.scheduler_task = Some(handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(BOOT_DELAY_MS)).await;
            if !eng.destroyed.load(Ordering::Relaxed) {
                eng.tick().await;
            }
            let mut interval = tokio::time::interval(Duration::from_millis(SCHEDULER_TICK_MS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            interval.tick().await;
            while !eng.destroyed.load(Ordering::Relaxed) {
                interval.tick().await;
                eng.tick().await;
            }
        }));
    }

    fn save_state_locked(&self, state: &WarmupStateFile) {
        if let Err(err) = atomic_write_json(&self.state_path, state, Some(0o600)) {
            error!("[WarmupEngine] Error guardando warmup_state.json: {err}");
        }
    }

    fn push_log_locked(
        &self,
        state: &mut WarmupStateFile,
        level: &str,
        account_id: &str,
        handle: &str,
        message: &str,
        extra: HashMap<String, serde_json::Value>,
    ) -> WarmupLogEntry {
        let entry = WarmupLogEntry {
            id: short_id("wu"),
            ts: Utc::now().to_rfc3339(),
            level: level.to_string(),
            account_id: account_id.to_string(),
            handle: clean_handle(handle),
            message: message.chars().take(320).collect(),
            extra,
        };
        state.logs.push_front(entry.clone());
        while state.logs.len() > MAX_LOGS {
            state.logs.pop_back();
        }
        self.save_state_locked(state);
        entry
    }

    fn emit_activity(&self, entry: &WarmupLogEntry) {
        if !self.destroyed.load(Ordering::Relaxed)
            && let Ok(val) = serde_json::to_value(entry)
        {
            self.bus.emit("warmup_activity", val);
        }
    }

    fn emit_state(&self) {
        if !self.destroyed.load(Ordering::Relaxed) {
            self.bus.emit("warmup_state", self.get_status());
        }
    }

    fn discover_tiktok_accounts(&self) -> Vec<DiscoveredAccount> {
        let cfg = self.store.snapshot();
        let mut out = Vec::new();
        for acc in &cfg.accounts {
            if acc.platform != "tiktok" {
                continue;
            }
            let cookies_abs = self.store.account_cookies_abs_path(acc);
            if !cookies_abs.exists() {
                continue;
            }
            let target = find_growth_target_for_account(acc, &cfg.growth_targets);
            let raw_handle = if !acc.username.is_empty() {
                acc.username.as_str()
            } else if let Some(gt) = target {
                gt.handle.as_str()
            } else {
                acc.name.as_str()
            };
            let handle = clean_handle(raw_handle);
            if handle.is_empty() {
                continue;
            }
            let acc_followers = acc.extra.get("followersCount").and_then(|v| v.as_u64());
            let target_followers = target.and_then(|gt| {
                if gt.current_followers > 0 {
                    Some(gt.current_followers)
                } else {
                    None
                }
            });
            let followers_count = acc_followers.or(target_followers);
            let session_valid = acc
                .extra
                .get("sessionValid")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let cookies_health = acc
                .extra
                .get("cookiesMeta")
                .and_then(|v| v.get("health"))
                .and_then(|v| v.as_str())
                .unwrap_or("ok")
                .to_string();

            let target_niche_raw = target
                .and_then(|gt| gt.extra.get("niche").and_then(|v| v.as_str()))
                .unwrap_or("");
            let source_mode = target
                .and_then(|gt| {
                    gt.extra
                        .get("autopilot")
                        .and_then(|v| v.get("sourceMode"))
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("");
            let target_use_vpn = target
                .and_then(|gt| {
                    gt.autopilot
                        .get("useVpn")
                        .and_then(|v| v.as_bool())
                })
                .unwrap_or(false);
            let is_new = is_new_or_zero_view(followers_count, target);

            out.push(DiscoveredAccount {
                account_id: acc.id.clone(),
                name: if acc.name.is_empty() {
                    format!("@{handle}")
                } else {
                    acc.name.clone()
                },
                handle,
                cookies_abs_path: cookies_abs,
                followers_count,
                session_valid,
                cookies_health,
                target_id: target.map(|gt| gt.id.clone()),
                target_niche: normalize_niche(target_niche_raw, source_mode),
                target_use_vpn,
                is_new_or_zero_view: is_new,
            });
        }
        out
    }

    fn compute_next_run_at(
        state: &WarmupStateFile,
        rec: &WarmupAccountState,
        now: DateTime<Utc>,
        initial_stagger_idx: Option<usize>,
    ) -> Option<String> {
        if !state.enabled || !rec.enabled {
            return None;
        }
        let today_key = local_date_key_at(now);
        let sessions_today = if rec.today_date == today_key {
            rec.sessions_today
        } else {
            0
        };
        let sessions_per_day = rec.sessions_per_day.clamp(1, 8);
        let start_h = state.active_hours_start.min(23);
        let end_h = state.active_hours_end.min(23);
        let base_min = state.min_interval_min.clamp(30, 720) as i64;
        let jitter = state.jitter_min.min(120) as i64;

        let mut candidate = now;
        if let Some(cd_str) = &rec.cooldown_until
            && let Ok(cd_dt) = DateTime::parse_from_rfc3339(cd_str)
        {
            let cd_utc = cd_dt.with_timezone(&Utc);
            if cd_utc > candidate {
                candidate = cd_utc;
            }
        }

        let mut rng = rand::thread_rng();
        if let Some(idx) = initial_stagger_idx {
            let offset_min = 12 + (idx as i64) * 35 + rng.gen_range(0..25);
            let staggered = now + ChronoDuration::minutes(offset_min);
            if staggered > candidate {
                candidate = staggered;
            }
        } else if sessions_today >= sessions_per_day {
            let local_now = now.with_timezone(&Santo_Domingo);
            let tomorrow_date = local_now.date_naive().succ_opt().unwrap_or(local_now.date_naive());
            let rand_min = rng.gen_range(5..45);
            if let Some(naive) = tomorrow_date.and_hms_opt(start_h, rand_min, 0)
                && let Some(local_dt) = Santo_Domingo.from_local_datetime(&naive).earliest()
            {
                let tom_utc = local_dt.with_timezone(&Utc);
                if tom_utc > candidate {
                    candidate = tom_utc;
                }
            }
        } else if let Some(last_str) = &rec.last_run_at
            && let Ok(last_dt) = DateTime::parse_from_rfc3339(last_str)
        {
            let jitter_offset = if jitter > 0 {
                rng.gen_range(-jitter..=jitter)
            } else {
                0
            };
            let interval_min = (base_min + jitter_offset).max(30);
            let next_dt = last_dt.with_timezone(&Utc) + ChronoDuration::minutes(interval_min);
            if next_dt > candidate {
                candidate = next_dt;
            }
        } else {
            let rand_delay = 8 + rng.gen_range(0..25);
            let delayed = now + ChronoDuration::minutes(rand_delay);
            if delayed > candidate {
                candidate = delayed;
            }
        }

        if !is_within_active_hours(start_h, end_h, candidate) {
            let local_cand = candidate.with_timezone(&Santo_Domingo);
            let mut target_date = local_cand.date_naive();
            if start_h <= end_h && local_cand.hour() > end_h {
                target_date = target_date.succ_opt().unwrap_or(target_date);
            }
            let rand_min = rng.gen_range(5..40);
            if let Some(naive) = target_date.and_hms_opt(start_h, rand_min, 0)
                && let Some(local_dt) = Santo_Domingo.from_local_datetime(&naive).earliest()
            {
                let win_utc = local_dt.with_timezone(&Utc);
                if win_utc > candidate {
                    candidate = win_utc;
                }
            }
        }

        Some(candidate.to_rfc3339())
    }

    fn ensure_daily_counters(rec: &mut WarmupAccountState, today_key: &str) -> bool {
        if rec.today_date != today_key {
            rec.today_date = today_key.to_string();
            rec.sessions_today = 0;
            rec.videos_watched = 0;
            rec.likes_given = 0;
            rec.comments_posted = 0;
            rec.searches_done = 0;
            rec.profiles_visited = 0;
            rec.bookmarks_given = 0;
            rec.follows_given = 0;
            rec.comments_read = 0;
            true
        } else {
            false
        }
    }

    fn sync_accounts(&self, save_if_changed: bool) -> Vec<DiscoveredAccount> {
        let discovered = self.discover_tiktok_accounts();
        let now = Utc::now();
        let today_key = local_date_key_at(now);
        let mut guard = self.inner.lock().expect("warmup lock");
        let mut changed = false;
        let mut reconciled = false;
        let mut new_idx = 0usize;

        for item in &discovered {
            if !guard.state.accounts.contains_key(&item.account_id) {
                let preset = if item.is_new_or_zero_view {
                    intensity_preset("revive")
                } else {
                    intensity_preset("light")
                };
                let mut rec = WarmupAccountState {
                    account_id: item.account_id.clone(),
                    handle: item.handle.clone(),
                    name: item.name.clone(),
                    profile_type: if item.is_new_or_zero_view {
                        "revive_new".to_string()
                    } else {
                        "aged_maintenance".to_string()
                    },
                    enabled: preset.enabled,
                    intensity: preset.intensity.to_string(),
                    sessions_per_day: preset.sessions_per_day,
                    duration_sec: preset.duration_sec,
                    max_likes: preset.max_likes,
                    max_comments: preset.max_comments,
                    max_searches: preset.max_searches,
                    max_bookmarks: preset.max_bookmarks,
                    max_follows: preset.max_follows,
                    niche: item.target_niche.clone(),
                    niche_override: false,
                    use_vpn: item.target_use_vpn,
                    use_vpn_override: false,
                    today_date: today_key.clone(),
                    sessions_today: 0,
                    videos_watched: 0,
                    likes_given: 0,
                    comments_posted: 0,
                    searches_done: 0,
                    profiles_visited: 0,
                    bookmarks_given: 0,
                    follows_given: 0,
                    comments_read: 0,
                    avg_watch_sec: 0.0,
                    total_sessions: 0,
                    total_videos_watched: 0,
                    total_likes_given: 0,
                    total_comments_posted: 0,
                    total_searches_done: 0,
                    total_bookmarks_given: 0,
                    total_follows_given: 0,
                    total_comments_read: 0,
                    last_run_at: None,
                    last_duration_sec: 0,
                    last_status: "idle".to_string(),
                    last_error: String::new(),
                    cooldown_until: None,
                    cooldown_reason: String::new(),
                    consecutive_errors: 0,
                    next_run_at: None,
                    extra: HashMap::new(),
                };
                rec.next_run_at = Self::compute_next_run_at(&guard.state, &rec, now, Some(new_idx));
                new_idx += 1;
                guard.state.accounts.insert(item.account_id.clone(), rec);
                changed = true;
            } else {
                let global_enabled = guard.state.enabled;
                let state_snapshot_for_next = WarmupStateFile {
                    enabled: guard.state.enabled,
                    active_hours_start: guard.state.active_hours_start,
                    active_hours_end: guard.state.active_hours_end,
                    min_interval_min: guard.state.min_interval_min,
                    jitter_min: guard.state.jitter_min,
                    route_cooldown_min: guard.state.route_cooldown_min,
                    last_route_run_at: HashMap::new(),
                    accounts: HashMap::new(),
                    logs: VecDeque::new(),
                    extra: HashMap::new(),
                };
                if let Some(existing) = guard.state.accounts.get_mut(&item.account_id) {
                    if existing.enabled
                        && existing.consecutive_errors >= CAPTCHA_CIRCUIT_BREAKER_THRESHOLD
                    {
                        existing.enabled = false;
                        existing.use_vpn_override = true;
                        existing.last_status = "needs_manual_review".into();
                        existing.cooldown_reason = "needs_manual_review".into();
                        existing.last_error = "Estado heredado reconciliado: se alcanzó el umbral de errores consecutivos. Requiere revisión manual.".into();
                        existing.cooldown_until = None;
                        existing.next_run_at = None;
                        reconciled = true;
                    }
                    if existing.handle != item.handle {
                        existing.handle = item.handle.clone();
                        changed = true;
                    }
                    if existing.name != item.name {
                        existing.name = item.name.clone();
                        changed = true;
                    }
                    if !existing.niche_override && existing.niche != item.target_niche {
                        existing.niche = item.target_niche.clone();
                        changed = true;
                    }
                    if !existing.use_vpn_override && existing.use_vpn != item.target_use_vpn {
                        existing.use_vpn = item.target_use_vpn;
                        changed = true;
                    }
                    if Self::ensure_daily_counters(existing, &today_key) {
                        changed = true;
                    }
                    if global_enabled && existing.enabled && existing.next_run_at.is_none() {
                        existing.next_run_at =
                            Self::compute_next_run_at(&state_snapshot_for_next, existing, now, None);
                        changed = true;
                    }
                }
            }
        }

        let discovered_ids: std::collections::HashSet<&str> =
            discovered.iter().map(|d| d.account_id.as_str()).collect();
        let before_len = guard.state.accounts.len();
        guard
            .state
            .accounts
            .retain(|id, _| discovered_ids.contains(id.as_str()));
        if guard.state.accounts.len() != before_len {
            changed = true;
        }

        if reconciled || (changed && save_if_changed) {
            self.save_state_locked(&guard.state);
        }
        discovered
    }

    fn check_growth_busy(&self) -> Option<String> {
        self.busy_checker
            .as_ref()
            .and_then(|c| c.check_growth_busy())
    }

    fn is_account_streaming_live(&self, account_id: &str) -> bool {
        self.busy_checker
            .as_ref()
            .map(|c| c.is_account_streaming_live(account_id))
            .unwrap_or(false)
    }

    pub async fn tick(&self) {
        if self.destroyed.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut guard = self.inner.lock().expect("warmup lock");
            if guard.ticking || guard.active_session.is_some() || !guard.state.enabled {
                return;
            }
            guard.ticking = true;
        }

        let chosen = {
            let discovered = self.sync_accounts(true);
            let now = Utc::now();
            let guard = self.inner.lock().expect("warmup lock");
            let within = is_within_active_hours(
                guard.state.active_hours_start,
                guard.state.active_hours_end,
                now,
            );
            if !within || self.check_growth_busy().is_some() {
                None
            } else {
                let mut due: Vec<(DiscoveredAccount, DateTime<Utc>)> = Vec::new();
                for item in discovered {
                    let Some(rec) = guard.state.accounts.get(&item.account_id) else {
                        continue;
                    };
                    if !rec.enabled || rec.consecutive_errors >= CAPTCHA_CIRCUIT_BREAKER_THRESHOLD {
                        continue;
                    }
                    if rec.sessions_today >= rec.sessions_per_day.clamp(1, 8) {
                        continue;
                    }
                    if item.cookies_health == "expired" {
                        continue;
                    }
                    if let Some(cd) = &rec.cooldown_until
                        && let Ok(cd_dt) = DateTime::parse_from_rfc3339(cd)
                        && cd_dt.with_timezone(&Utc) > now
                    {
                        continue;
                    }
                    if self.is_account_streaming_live(&item.account_id) {
                        continue;
                    }
                    if route_cooldown_remaining(&guard.state, rec.use_vpn, now).is_some() {
                        continue;
                    }
                    let next_dt = rec
                        .next_run_at
                        .as_deref()
                        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
                    if next_dt > now {
                        continue;
                    }
                    due.push((item, next_dt));
                }
                due.sort_by_key(|(_, dt)| *dt);
                due.into_iter().next().map(|(item, _)| item)
            }
        };

        if let Some(item) = chosen
            && let Err(err) = self.execute_session(&item, false, false).await
        {
            warn!("[WarmupEngine] Error en tick scheduler: {err}");
        }

        if let Ok(mut guard) = self.inner.lock() {
            guard.ticking = false;
        }
    }

    async fn run_command_dispatch(
        &self,
        use_vpn: bool,
        cli_args: Vec<String>,
        timeout_sec: u64,
    ) -> P9xResult<WarmupCommandOutput> {
        if use_vpn {
            let vpn = self.vpn.as_ref().ok_or_else(|| {
                P9xError::ServiceUnavailable("Runner VPN de warm-up no configurado.".into())
            })?;
            let resp = vpn.run_warmup(cli_args, timeout_sec).await?;
            return Ok(WarmupCommandOutput {
                stdout: resp
                    .get("stdout")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                stderr: resp
                    .get("stderr")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }

        if let Some(runner) = &self.direct_runner {
            return runner.run(cli_args, timeout_sec).await;
        }

        // Default local fallback invoking tiktok/tiktok_warmup.py
        let script_path = self.store.paths().tiktok_dir.join("tiktok_warmup.py");
        let out = tokio::time::timeout(
            Duration::from_secs(timeout_sec.max(60)),
            Command::new("python3")
                .kill_on_drop(true)
                .stdin(std::process::Stdio::null())
                .arg(&script_path)
                .args(&cli_args)
                .output(),
        )
        .await
        .map_err(|_| P9xError::ServiceUnavailable("Timeout ejecutando warmup local".into()))?
        .map_err(|e| P9xError::Internal(format!("Error lanzando warmup local: {e}")))?;

        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        if !out.status.success() && parse_last_json_line(&stdout).is_none() {
            return Err(P9xError::Internal(format!(
                "Warmup salió con código {:?}: {}",
                out.status.code(),
                stderr.trim()
            )));
        }
        Ok(WarmupCommandOutput { stdout, stderr })
    }

    async fn execute_session(
        &self,
        item: &DiscoveredAccount,
        dry_run: bool,
        manual: bool,
    ) -> P9xResult<WarmupRunResult> {
        let cookies = item.cookies_abs_path.canonicalize().map_err(|_| {
            P9xError::FailedDependency("Archivo de sesión no disponible.".into())
        })?;
        if self.store.snapshot().accounts.iter().any(|account| {
            account.platform == "tiktok" && account.id != item.account_id
                && self.store.account_cookies_abs_path(account).canonicalize().is_ok_and(|path| path == cookies)
        }) {
            return Err(P9xError::Conflict("Dos cuentas apuntan al mismo archivo de sesión.".into()));
        }
        let (use_vpn, intensity, niche, eff_dur, cli_args) = {
            let mut guard = self.inner.lock().expect("warmup lock");
            if let Some(active) = &guard.active_session {
                return Err(P9xError::Conflict(format!(
                    "Ya hay una sesión de warm-up activa (@{}).",
                    active.handle
                )));
            }
            let rec = guard
                .state
                .accounts
                .get_mut(&item.account_id)
                .ok_or_else(|| {
                    P9xError::NotFound(format!(
                        "Estado de warm-up no inicializado para: {}",
                        item.account_id
                    ))
                })?;

            if rec.cooldown_reason == "needs_manual_review" {
                return Err(P9xError::Conflict("Desbloquea la cuenta tras revisión manual.".into()));
            }
            if captcha_cooldown_active(rec) {
                return Err(P9xError::Conflict("La cuenta está en cooldown por CAPTCHA. Requiere revisión manual.".into()));
            }

            if !dry_run {
                Self::ensure_daily_counters(rec, &local_date_key_at(Utc::now()));
                if rec.sessions_today >= rec.sessions_per_day.clamp(1, 8) {
                    return Err(P9xError::Conflict("Límite diario de Warmup alcanzado.".into()));
                }
            }

            let intensity = if is_valid_intensity(&rec.intensity) {
                rec.intensity.clone()
            } else {
                "light".to_string()
            };
            let preset = intensity_preset(&intensity);
            let niche = if is_valid_niche(&rec.niche) {
                rec.niche.clone()
            } else {
                "general".to_string()
            };
            let base_dur = if rec.duration_sec > 0 {
                rec.duration_sec.clamp(15, 1200)
            } else {
                preset.duration_sec
            };
            let base_likes = rec.max_likes.min(20);
            let max_comments = rec.max_comments.min(10);
            let max_searches = rec.max_searches.min(10);
            let base_bookmarks = rec.max_bookmarks.min(10);
            let max_follows = rec.max_follows.min(5);

            let eff_dur = if dry_run {
                base_dur
            } else {
                randomize_duration_sec(base_dur)
            };
            let eff_likes = if dry_run {
                base_likes
            } else {
                jitter_count(base_likes, 0, base_likes)
            };
            let eff_bookmarks = if dry_run {
                base_bookmarks
            } else {
                jitter_count(base_bookmarks, 0, base_bookmarks)
            };

            let mut args = vec![
                "--cookies".to_string(),
                item.cookies_abs_path.to_string_lossy().to_string(),
                "--handle".to_string(),
                item.handle.clone(),
                "--niche".to_string(),
                niche.clone(),
                "--intensity".to_string(),
                intensity.clone(),
                "--duration-sec".to_string(),
                eff_dur.to_string(),
                "--max-likes".to_string(),
                eff_likes.to_string(),
                "--max-comments".to_string(),
                max_comments.to_string(),
                "--max-searches".to_string(),
                max_searches.to_string(),
                "--max-bookmarks".to_string(),
                eff_bookmarks.to_string(),
                "--max-follows".to_string(),
                max_follows.to_string(),
            ];
            if dry_run {
                args.push("--dry-run".to_string());
            }

            let use_vpn = rec.use_vpn;
            rec.last_status = if dry_run {
                "running_dry".to_string()
            } else {
                "running".to_string()
            };
            guard.active_session = Some(ActiveWarmupSession {
                account_id: item.account_id.clone(),
                handle: item.handle.clone(),
                intensity: intensity.clone(),
                niche: niche.clone(),
                use_vpn,
                duration_sec: eff_dur,
                max_likes: eff_likes,
                max_bookmarks: eff_bookmarks,
                max_follows,
                dry_run,
                manual,
                started_at: Utc::now().to_rfc3339(),
            });
            self.save_state_locked(&guard.state);
            (use_vpn, intensity, niche, eff_dur, args)
        };
        self.emit_state();

        let timeout_sec = ((eff_dur as u64) + 180).max(960);
        let run_res = self.run_command_dispatch(use_vpn, cli_args, timeout_sec).await;

        let (parsed, exec_err_msg) = match run_res {
            Ok(out) => match parse_last_json_line(&out.stdout) {
                Some(p) => (Some(p), None),
                None => (
                    None,
                    Some("tiktok_warmup no devolvió JSON estructurado válido.".to_string()),
                ),
            },
            Err(err) => (None, Some(err.to_string())),
        };

        let parsed_err = parsed
            .as_ref()
            .and_then(|p| p.get("error").and_then(|v| v.as_str()))
            .unwrap_or("");
        let combined_err = format!(
            "{} {}",
            parsed_err,
            exec_err_msg.as_deref().unwrap_or("")
        )
        .to_ascii_lowercase();
        let captcha_hit = parsed
            .as_ref()
            .and_then(|p| p.get("captcha_hit").and_then(|v| v.as_bool()))
            .unwrap_or(false)
            || combined_err.contains("captcha");
        let auth_expired = parsed
            .as_ref()
            .and_then(|p| p.get("auth_expired").and_then(|v| v.as_bool()))
            .unwrap_or(false)
            || combined_err.contains("auth_expired")
            || combined_err.contains("login_required")
            || combined_err.contains("session_expired");
        let ok = parsed
            .as_ref()
            .and_then(|p| p.get("ok").and_then(|v| v.as_bool()))
            .unwrap_or(false)
            && exec_err_msg.is_none()
            && !captcha_hit
            && !auth_expired;

        let get_u64 = |k: &str| {
            parsed
                .as_ref()
                .and_then(|p| p.get(k).and_then(|v| v.as_u64()))
                .unwrap_or(0)
        };
        let get_f64 = |k: &str| {
            parsed
                .as_ref()
                .and_then(|p| p.get(k).and_then(|v| v.as_f64()))
                .unwrap_or(0.0)
        };
        let get_vec = |k: &str, max_tail: usize| -> Vec<serde_json::Value> {
            let v = parsed
                .as_ref()
                .and_then(|p| p.get(k).and_then(|a| a.as_array()))
                .cloned()
                .unwrap_or_default();
            if v.len() > max_tail {
                v[v.len() - max_tail..].to_vec()
            } else {
                v
            }
        };

        let result = WarmupRunResult {
            ok,
            code: parsed
                .as_ref()
                .and_then(|p| p.get("code").and_then(|v| v.as_str()))
                .map(String::from)
                .unwrap_or_else(|| {
                    if ok {
                        "ok".into()
                    } else if captcha_hit {
                        "captcha_required".into()
                    } else if auth_expired {
                        "auth_expired".into()
                    } else {
                        "runtime_error".into()
                    }
                }),
            handle: item.handle.clone(),
            intensity: intensity.clone(),
            niche: niche.clone(),
            use_vpn,
            dry_run,
            planned_duration_sec: eff_dur,
            duration_sec: get_u64("duration_sec"),
            videos_watched: get_u64("videos_watched"),
            likes_given: get_u64("likes_given"),
            comments_posted: get_u64("comments_posted"),
            searches_done: get_u64("searches_done"),
            profiles_visited: get_u64("profiles_visited"),
            bookmarks_given: get_u64("bookmarks_given"),
            follows_given: get_u64("follows_given"),
            comments_read: get_u64("comments_read"),
            avg_watch_sec: get_f64("avg_watch_sec"),
            phases_completed: get_vec("phases_completed", 20),
            warnings: get_vec("warnings", 15),
            captcha_hit,
            auth_expired,
            actions_log: get_vec("actions_log", 25),
            error: if !parsed_err.is_empty() {
                parsed_err.chars().take(320).collect()
            } else {
                exec_err_msg
                    .unwrap_or_default()
                    .chars()
                    .take(320)
                    .collect()
            },
        };

        let log_entry = {
            let mut guard = self.inner.lock().expect("warmup lock");
            guard.active_session = None;
            let now = Utc::now();
            let now_iso = now.to_rfc3339();
            let today_key = local_date_key_at(now);
            let mode_label = if use_vpn { "VPN" } else { "Directo" };

            let state_meta = WarmupStateFile {
                enabled: guard.state.enabled,
                active_hours_start: guard.state.active_hours_start,
                active_hours_end: guard.state.active_hours_end,
                min_interval_min: guard.state.min_interval_min,
                jitter_min: guard.state.jitter_min,
                route_cooldown_min: guard.state.route_cooldown_min,
                last_route_run_at: HashMap::new(),
                accounts: HashMap::new(),
                logs: VecDeque::new(),
                extra: HashMap::new(),
            };

            let route_key = if use_vpn { "vpn" } else { "direct" };
            let session_started_work = ok
                || captcha_hit
                || result.videos_watched > 0
                || (!matches!(
                    result.code.as_str(),
                    "egress_unavailable" | "cookies_error" | "profile_locked" | "browser_error"
                ) && result.duration_sec >= 15);
            if !dry_run && session_started_work {
                guard
                    .state
                    .last_route_run_at
                    .insert(route_key.to_string(), now_iso.clone());
            }

            let (level, msg, extra) = if let Some(rec) = guard.state.accounts.get_mut(&item.account_id) {
                let route = route_key;
                let wire = parsed.as_ref();
                let effective = wire.and_then(|p| p["effective_route"].as_str())
                    .filter(|r| matches!(*r, "vpn" | "direct"));
                let run_id = wire.and_then(|p| p["run_id"].as_str()).filter(|id| id.len() == 32
                    && id.bytes().all(|b| b.is_ascii_hexdigit()));
                let captcha_reason = wire
                    .and_then(|p| p.get("captcha_reason").and_then(|v| v.as_str()))
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let diagnostic_screenshot = wire
                    .and_then(|p| p.get("diagnostic_screenshot").and_then(|v| v.as_str()))
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let metric = |key: &str| wire.and_then(|p| p["interactions"][key].as_u64()).unwrap_or(0);
                let mut metrics_obj = serde_json::json!({
                    "runId": run_id,
                    "requestedRoute": route,
                    "effectiveRoute": effective,
                    "durationSec": result.duration_sec,
                    "found": metric("found"),
                    "attempted": metric("attempted"),
                    "confirmed": metric("confirmed"),
                    "code": result.code,
                });
                if let Some(obj) = metrics_obj.as_object_mut() {
                    if let Some(reason) = captcha_reason {
                        obj.insert("captchaReason".into(), serde_json::json!(reason));
                    }
                    if let Some(shot) = diagnostic_screenshot {
                        obj.insert("diagnosticScreenshot".into(), serde_json::json!(shot));
                    }
                }
                rec.extra.insert("lastRunMetrics".into(), metrics_obj);
                Self::ensure_daily_counters(rec, &today_key);
                if !dry_run && session_started_work {
                    rec.sessions_today += 1;
                }
                if dry_run && !captcha_hit {
                    rec.last_status = if ok {
                        "dry_run_ok".into()
                    } else {
                        "dry_run_error".into()
                    };
                    if !ok {
                        rec.last_error = result.error.clone();
                    }
                    let mut ex = HashMap::new();
                    ex.insert("dryRun".into(), serde_json::json!(true));
                    ex.insert("useVpn".into(), serde_json::json!(use_vpn));
                    ex.insert("intensity".into(), serde_json::json!(intensity));
                    (
                        if ok { "info" } else { "warn" },
                        if ok {
                            format!(
                                "Dry-run OK ({mode_label}, {intensity}, {}s)",
                                result.duration_sec
                            )
                        } else {
                            format!("Dry-run falló: {}", result.error)
                        },
                        ex,
                    )
                } else {
                    rec.last_run_at = Some(now_iso);
                    rec.last_duration_sec = result.duration_sec;
                    if ok {
                        rec.videos_watched += result.videos_watched;
                        rec.likes_given += result.likes_given;
                        rec.comments_posted += result.comments_posted;
                        rec.searches_done += result.searches_done;
                        rec.profiles_visited += result.profiles_visited;
                        rec.bookmarks_given += result.bookmarks_given;
                        rec.follows_given += result.follows_given;
                        rec.comments_read += result.comments_read;
                        rec.avg_watch_sec = result.avg_watch_sec;

                        rec.total_sessions += 1;
                        rec.total_videos_watched += result.videos_watched;
                        rec.total_likes_given += result.likes_given;
                        rec.total_comments_posted += result.comments_posted;
                        rec.total_searches_done += result.searches_done;
                        rec.total_bookmarks_given += result.bookmarks_given;
                        rec.total_follows_given += result.follows_given;
                        rec.total_comments_read += result.comments_read;

                        rec.consecutive_errors = 0;
                        rec.last_status = "ok".into();
                        rec.last_error.clear();
                        rec.cooldown_until = None;
                        rec.cooldown_reason.clear();
                        rec.next_run_at = Self::compute_next_run_at(&state_meta, rec, now, None);

                        let mut ex = HashMap::new();
                        ex.insert("useVpn".into(), serde_json::json!(use_vpn));
                        ex.insert("intensity".into(), serde_json::json!(intensity));
                        ex.insert("videosWatched".into(), serde_json::json!(result.videos_watched));
                        ex.insert("likesGiven".into(), serde_json::json!(result.likes_given));
                        ex.insert("durationSec".into(), serde_json::json!(result.duration_sec));
                        (
                            "success",
                            format!(
                                "Warm-up OK ({mode_label}, {intensity}): {} videos (avg {}s), {} likes, {} favs, {} coms, {} búsquedas ({}s).",
                                result.videos_watched,
                                result.avg_watch_sec,
                                result.likes_given,
                                result.bookmarks_given,
                                result.comments_posted,
                                result.searches_done,
                                result.duration_sec
                            ),
                            ex,
                        )
                    } else if captcha_hit {
                        rec.consecutive_errors += 1;
                        rec.last_error = if result.error.is_empty() {
                            "captcha_required".into()
                        } else {
                            result.error.clone()
                        };
                        let mut ex = HashMap::new();
                        ex.insert("useVpn".into(), serde_json::json!(use_vpn));
                        ex.insert(
                            "consecutiveErrors".into(),
                            serde_json::json!(rec.consecutive_errors),
                        );
                        if let Some(backoff_ms) = compute_captcha_backoff_ms(rec.consecutive_errors) {
                            let hours = backoff_ms / (60 * 60 * 1000);
                            rec.last_status = "captcha_cooldown".into();
                            let cd = (now + ChronoDuration::milliseconds(backoff_ms)).to_rfc3339();
                            rec.cooldown_until = Some(cd.clone());
                            rec.cooldown_reason = "captcha_required".into();
                            rec.next_run_at = Self::compute_next_run_at(&state_meta, rec, now, None);
                            ex.insert("cooldownReason".into(), serde_json::json!("captcha_required"));
                            ex.insert("cooldownUntil".into(), serde_json::json!(cd));
                            (
                                "warn",
                                format!(
                                    "CAPTCHA detectado ({mode_label}, intento #{}): pausa automática de {hours}h hasta {cd}.",
                                    rec.consecutive_errors
                                ),
                                ex,
                            )
                        } else {
                            rec.enabled = false;
                            rec.last_status = "needs_manual_review".into();
                            rec.cooldown_until = None;
                            rec.cooldown_reason = "needs_manual_review".into();
                            rec.next_run_at = None;
                            ex.insert("cooldownReason".into(), serde_json::json!("needs_manual_review"));
                            ex.insert("autoPaused".into(), serde_json::json!(true));
                            (
                                "error",
                                format!(
                                    "Circuit breaker activado ({mode_label}): {} CAPTCHAs consecutivos. Cuenta pausada automáticamente para revisión manual.",
                                    rec.consecutive_errors
                                ),
                                ex,
                            )
                        }
                    } else if auth_expired {
                        rec.consecutive_errors += 1;
                        rec.last_status = "auth_expired".into();
                        rec.last_error = if result.error.is_empty() {
                            "auth_expired".into()
                        } else {
                            result.error.clone()
                        };
                        let cd =
                            (now + ChronoDuration::milliseconds(COOLDOWN_AUTH_EXPIRED_MS)).to_rfc3339();
                        rec.cooldown_until = Some(cd.clone());
                        rec.cooldown_reason = "auth_expired".into();
                        rec.next_run_at = Self::compute_next_run_at(&state_meta, rec, now, None);
                        let mut ex = HashMap::new();
                        ex.insert("useVpn".into(), serde_json::json!(use_vpn));
                        ex.insert("cooldownReason".into(), serde_json::json!("auth_expired"));
                        ex.insert("cooldownUntil".into(), serde_json::json!(cd));
                        (
                            "error",
                            format!(
                                "Sesión/cookies expiradas ({mode_label}): pausa automática de 24h hasta {cd}."
                            ),
                            ex,
                        )
                    } else {
                        rec.consecutive_errors += 1;
                        rec.last_status = "error".into();
                        rec.last_error = if result.error.is_empty() {
                            "Error ejecutando warm-up".into()
                        } else {
                            result.error.clone()
                        };
                        let cd = (now + ChronoDuration::milliseconds(COOLDOWN_ERROR_MS)).to_rfc3339();
                        rec.cooldown_until = Some(cd.clone());
                        rec.cooldown_reason = "error_backoff".into();
                        rec.next_run_at = Self::compute_next_run_at(&state_meta, rec, now, None);
                        let mut ex = HashMap::new();
                        ex.insert("useVpn".into(), serde_json::json!(use_vpn));
                        ex.insert("cooldownReason".into(), serde_json::json!("error_backoff"));
                        ex.insert("cooldownUntil".into(), serde_json::json!(cd));
                        (
                            "error",
                            format!(
                                "Error en warm-up ({mode_label}): {}. Backoff 1h.",
                                rec.last_error
                            ),
                            ex,
                        )
                    }
                }
            } else {
                ("info", "Sesión finalizada.".to_string(), HashMap::new())
            };

            self.push_log_locked(&mut guard.state, level, &item.account_id, &item.handle, &msg, extra)
        };

        self.emit_activity(&log_entry);
        self.emit_state();
        Ok(result)
    }

    pub fn get_status(&self) -> serde_json::Value {
        let discovered = self.sync_accounts(true);
        let growth_busy = self.check_growth_busy();
        let now = Utc::now();
        let today_key = local_date_key_at(now);

        let mut guard = self.inner.lock().expect("warmup lock");
        let mut accounts_json = Vec::with_capacity(discovered.len());
        for item in &discovered {
            if let Some(rec) = guard.state.accounts.get_mut(&item.account_id) {
                Self::ensure_daily_counters(rec, &today_key);
                let in_cooldown = rec
                    .cooldown_until
                    .as_deref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| d.with_timezone(&Utc) > now)
                    .unwrap_or(false);
                let mut val = serde_json::to_value(&*rec).unwrap_or_default();
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("followersCount".into(), serde_json::json!(item.followers_count));
                    obj.insert("cookiesHealth".into(), serde_json::json!(item.cookies_health));
                    obj.insert("sessionValid".into(), serde_json::json!(item.session_valid));
                    obj.insert(
                        "isStreamingLive".into(),
                        serde_json::json!(self.is_account_streaming_live(&item.account_id)),
                    );
                    obj.insert("inCooldown".into(), serde_json::json!(in_cooldown));
                    obj.insert(
                        "hasGrowthTarget".into(),
                        serde_json::json!(item.target_id.is_some()),
                    );
                    obj.insert("growthTargetId".into(), serde_json::json!(item.target_id));
                }
                accounts_json.push(val);
            }
        }

        let logs: Vec<&WarmupLogEntry> = guard.state.logs.iter().take(MAX_LOGS).collect();
        serde_json::json!({
            "enabled": guard.state.enabled,
            "activeHoursStart": guard.state.active_hours_start,
            "activeHoursEnd": guard.state.active_hours_end,
            "withinActiveHours": is_within_active_hours(guard.state.active_hours_start, guard.state.active_hours_end, now),
            "minIntervalMin": guard.state.min_interval_min,
            "jitterMin": guard.state.jitter_min,
            "routeCooldownMin": guard.state.route_cooldown_min,
            "lastRouteRunAt": guard.state.last_route_run_at,
            "activeSession": guard.active_session,
            "growthBusy": growth_busy.is_some(),
            "growthBusyReason": growth_busy.unwrap_or_default(),
            "discoveredCount": discovered.len(),
            "accounts": accounts_json,
            "logs": logs,
        })
    }

    pub fn update_config(&self, payload: &serde_json::Value) -> P9xResult<serde_json::Value> {
        let obj = payload
            .as_object()
            .ok_or_else(|| P9xError::BadRequest("Payload de configuración inválido.".into()))?;
        self.sync_accounts(false);

        {
            let mut guard = self.inner.lock().expect("warmup lock");
            let now = Utc::now();
            if let Some(account_id) = obj
                .get("accountId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let state_meta = WarmupStateFile {
                    enabled: guard.state.enabled,
                    active_hours_start: guard.state.active_hours_start,
                    active_hours_end: guard.state.active_hours_end,
                    min_interval_min: guard.state.min_interval_min,
                    jitter_min: guard.state.jitter_min,
                    route_cooldown_min: guard.state.route_cooldown_min,
                    last_route_run_at: HashMap::new(),
                    accounts: HashMap::new(),
                    logs: VecDeque::new(),
                    extra: HashMap::new(),
                };
                let rec = guard
                    .state
                    .accounts
                    .get_mut(account_id)
                    .ok_or_else(|| {
                        P9xError::NotFound(format!(
                            "Cuenta TikTok no encontrada en Warm-Up: {account_id}"
                        ))
                    })?;
                if let Some(v) = obj.get("enabled").and_then(|v| v.as_bool()) {
                    if v && rec.cooldown_reason == "needs_manual_review" {
                        return Err(P9xError::Conflict("Desbloquea la cuenta tras revisión manual.".into()));
                    }
                    rec.enabled = v;
                }
                if let Some(v) = obj.get("intensity").and_then(|v| v.as_str()) {
                    let low = v.trim().to_ascii_lowercase();
                    if !is_valid_intensity(&low) {
                        return Err(P9xError::BadRequest(
                            "intensity inválida (usa light, normal o revive).".into(),
                        ));
                    }
                    rec.intensity = low;
                }
                if let Some(v) = obj.get("sessionsPerDay").and_then(|v| v.as_u64()) {
                    rec.sessions_per_day = (v as u32).clamp(1, 8);
                }
                if let Some(v) = obj.get("durationSec").and_then(|v| v.as_u64()) {
                    rec.duration_sec = (v as u32).clamp(15, 1200);
                }
                if let Some(v) = obj.get("maxLikes").and_then(|v| v.as_u64()) {
                    rec.max_likes = (v as u32).min(20);
                }
                if let Some(v) = obj.get("maxComments").and_then(|v| v.as_u64()) {
                    rec.max_comments = (v as u32).min(10);
                }
                if let Some(v) = obj.get("maxSearches").and_then(|v| v.as_u64()) {
                    rec.max_searches = (v as u32).min(10);
                }
                if let Some(v) = obj.get("maxBookmarks").and_then(|v| v.as_u64()) {
                    rec.max_bookmarks = (v as u32).min(10);
                }
                if let Some(v) = obj.get("maxFollows").and_then(|v| v.as_u64()) {
                    rec.max_follows = (v as u32).min(5);
                }
                if let Some(v) = obj.get("niche").and_then(|v| v.as_str()) {
                    let low = v.trim().to_ascii_lowercase();
                    if !is_valid_niche(&low) {
                        return Err(P9xError::BadRequest(
                            "niche inválido (usa cdrama, gaming o general).".into(),
                        ));
                    }
                    rec.niche = low;
                    rec.niche_override = true;
                }
                if let Some(v) = obj.get("useVpn").and_then(|v| v.as_bool()) {
                    rec.use_vpn = v;
                    rec.use_vpn_override = true;
                }
                rec.next_run_at = if state_meta.enabled && rec.enabled {
                    Self::compute_next_run_at(&state_meta, rec, now, None)
                } else {
                    None
                };
            } else {
                if let Some(v) = obj.get("enabled").and_then(|v| v.as_bool()) {
                    guard.state.enabled = v;
                }
                if let Some(v) = obj.get("activeHoursStart").and_then(|v| v.as_u64()) {
                    guard.state.active_hours_start = (v as u32).min(23);
                }
                if let Some(v) = obj.get("activeHoursEnd").and_then(|v| v.as_u64()) {
                    guard.state.active_hours_end = (v as u32).min(23);
                }
                if let Some(v) = obj.get("minIntervalMin").and_then(|v| v.as_u64()) {
                    guard.state.min_interval_min = (v as u32).clamp(30, 720);
                }
                if let Some(v) = obj.get("jitterMin").and_then(|v| v.as_u64()) {
                    guard.state.jitter_min = (v as u32).min(120);
                }
                if let Some(v) = obj.get("routeCooldownMin").and_then(|v| v.as_u64()) {
                    guard.state.route_cooldown_min = (v as u32).min(240);
                }
                let state_meta = WarmupStateFile {
                    enabled: guard.state.enabled,
                    active_hours_start: guard.state.active_hours_start,
                    active_hours_end: guard.state.active_hours_end,
                    min_interval_min: guard.state.min_interval_min,
                    jitter_min: guard.state.jitter_min,
                    route_cooldown_min: guard.state.route_cooldown_min,
                    last_route_run_at: HashMap::new(),
                    accounts: HashMap::new(),
                    logs: VecDeque::new(),
                    extra: HashMap::new(),
                };
                for rec in guard.state.accounts.values_mut() {
                    rec.next_run_at = if state_meta.enabled && rec.enabled {
                        Self::compute_next_run_at(&state_meta, rec, now, None)
                    } else {
                        None
                    };
                }
            }
            self.save_state_locked(&guard.state);
        }

        let snap = self.get_status();
        self.emit_state();
        Ok(snap)
    }

    pub async fn run_account_now(
        &self,
        account_id: &str,
        dry_run: bool,
    ) -> P9xResult<serde_json::Value> {
        let id = account_id.trim();
        let discovered = self.sync_accounts(true);
        let item = discovered
            .into_iter()
            .find(|d| d.account_id == id)
            .ok_or_else(|| {
                P9xError::NotFound(format!("Cuenta TikTok con cookies válidas no encontrada: {id}"))
            })?;
        if let Some(reason) = self.check_growth_busy() {
            return Err(P9xError::Conflict(format!(
                "Growth Studio está ocupado ({reason}); espera a que termine antes de lanzar warm-up."
            )));
        }
        if self.is_account_streaming_live(id) {
            return Err(P9xError::Conflict(format!(
                "La cuenta @{} está transmitiendo LIVE actualmente.",
                item.handle
            )));
        }
        let result = self.execute_session(&item, dry_run, true).await?;
        Ok(serde_json::json!({
            "ok": result.ok,
            "accountId": id,
            "handle": item.handle,
            "dryRun": dry_run,
            "result": result,
            "status": self.get_status(),
        }))
    }

    pub fn reset_cooldown(&self, account_id: &str) -> P9xResult<serde_json::Value> {
        self.reset_cooldown_with_options(account_id, false)
    }

    pub fn reset_cooldown_with_options(
        &self,
        account_id: &str,
        force: bool,
    ) -> P9xResult<serde_json::Value> {
        let id = account_id.trim();
        self.sync_accounts(false);
        let log_entry = {
            let mut guard = self.inner.lock().expect("warmup lock");
            let state_meta = WarmupStateFile {
                enabled: guard.state.enabled,
                active_hours_start: guard.state.active_hours_start,
                active_hours_end: guard.state.active_hours_end,
                min_interval_min: guard.state.min_interval_min,
                jitter_min: guard.state.jitter_min,
                route_cooldown_min: guard.state.route_cooldown_min,
                last_route_run_at: HashMap::new(),
                accounts: HashMap::new(),
                logs: VecDeque::new(),
                extra: HashMap::new(),
            };
            let rec = guard.state.accounts.get_mut(id).ok_or_else(|| {
                P9xError::NotFound(format!("Cuenta TikTok no encontrada en Warm-Up: {id}"))
            })?;
            let was_captcha_locked = captcha_cooldown_active(rec);
            if !force && was_captcha_locked {
                return Err(P9xError::Conflict("El cooldown por CAPTCHA sigue vigente.".into()));
            }
            let was_auto_paused = rec.last_status == "needs_manual_review"
                || rec.cooldown_reason == "needs_manual_review";
            if was_auto_paused && !force {
                return Err(P9xError::Conflict("Desbloquea la cuenta tras revisión manual.".into()));
            }
            rec.cooldown_until = None;
            rec.cooldown_reason.clear();
            rec.consecutive_errors = 0;
            if was_auto_paused && force {
                rec.enabled = true;
            }
            if matches!(
                rec.last_status.as_str(),
                "captcha_cooldown" | "needs_manual_review" | "auth_expired" | "error"
            ) {
                rec.last_status = "idle".to_string();
            }
            rec.last_error.clear();
            rec.next_run_at = if state_meta.enabled && rec.enabled {
                Self::compute_next_run_at(&state_meta, rec, Utc::now(), None)
            } else {
                None
            };
            let handle = rec.handle.clone();
            let msg = if force && (was_captcha_locked || was_auto_paused) {
                "Cooldown/pausa limpiado manualmente (forzado tras revisión)."
            } else {
                "Cooldown limpiado manualmente."
            };
            let mut ex = HashMap::new();
            if force {
                ex.insert("forced".into(), serde_json::json!(true));
            }
            self.push_log_locked(&mut guard.state, "info", id, &handle, msg, ex)
        };
        self.emit_activity(&log_entry);
        let snap = self.get_status();
        self.emit_state();
        Ok(snap)
    }

    pub fn destroy(&self) {
        self.destroyed.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.inner.lock()
            && let Some(t) = guard.scheduler_task.take()
        {
            t.abort();
        }
    }
}

fn find_growth_target_for_account<'a>(
    acc: &Account,
    targets: &'a [GrowthTarget],
) -> Option<&'a GrowthTarget> {
    let acc_handle = clean_handle(&acc.username).to_lowercase();
    targets.iter().find(|gt| {
        (!gt.account_id.is_empty() && gt.account_id == acc.id)
            || (!acc_handle.is_empty() && clean_handle(&gt.handle).to_lowercase() == acc_handle)
    })
}

fn is_new_or_zero_view(followers: Option<u64>, target: Option<&GrowthTarget>) -> bool {
    if let Some(f) = followers
        && f < 20
    {
        return true;
    }
    if let Some(gt) = target
        && gt
            .extra
            .get("autopilot")
            .and_then(|v| v.get("enabled"))
            .and_then(|v| v.as_bool())
            == Some(false)
    {
        let zero_streak = gt
            .extra
            .get("studioAudit")
            .and_then(|v| v.get("zeroViewStreak"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let recent_max = gt
            .extra
            .get("studioAudit")
            .and_then(|v| v.get("recentMaxViews"))
            .and_then(|v| v.as_u64());
        if zero_streak > 0 || recent_max == Some(0) {
            return true;
        }
    }
    false
}

fn route_cooldown_remaining(
    state: &WarmupStateFile,
    use_vpn: bool,
    now: DateTime<Utc>,
) -> Option<ChronoDuration> {
    if state.route_cooldown_min == 0 {
        return None;
    }
    let route_key = if use_vpn { "vpn" } else { "direct" };
    let last_str = state.last_route_run_at.get(route_key)?;
    let last_dt = DateTime::parse_from_rfc3339(last_str)
        .ok()?
        .with_timezone(&Utc);
    let min_gap = ChronoDuration::minutes(state.route_cooldown_min.min(240) as i64);
    let elapsed = now.signed_duration_since(last_dt);
    if elapsed < min_gap {
        Some(min_gap - elapsed)
    } else {
        None
    }
}

fn captcha_cooldown_active(rec: &WarmupAccountState) -> bool {
    rec.cooldown_reason == "captcha_required"
        && rec.cooldown_until.as_deref()
            .and_then(|until| DateTime::parse_from_rfc3339(until).ok())
            .is_some_and(|until| until > Utc::now())
}

fn load_state_file(path: &Path) -> WarmupStateFile {
    if let Ok(text) = fs::read_to_string(path)
        && let Ok(mut parsed) = serde_json::from_str::<WarmupStateFile>(&text)
    {
        parsed.active_hours_start = parsed.active_hours_start.min(23);
        parsed.active_hours_end = parsed.active_hours_end.min(23);
        parsed.min_interval_min = parsed.min_interval_min.clamp(30, 720);
        parsed.jitter_min = parsed.jitter_min.min(120);
        while parsed.logs.len() > MAX_LOGS {
            parsed.logs.pop_back();
        }
        return parsed;
    }
    WarmupStateFile::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use p9x_core::AppPaths;

    struct MockRunner {
        stdout: String,
    }
    impl WarmupRunner for MockRunner {
        fn run(
            &self,
            _args: Vec<String>,
            _timeout_sec: u64,
        ) -> Pin<Box<dyn Future<Output = P9xResult<WarmupCommandOutput>> + Send + '_>> {
            let out = self.stdout.clone();
            Box::pin(async move {
                Ok(WarmupCommandOutput {
                    stdout: out,
                    stderr: String::new(),
                })
            })
        }
    }

    #[test]
    fn test_load_real_warmup_state_losslessly() {
        let real_path = PathBuf::from("/home/hades/Proyectos/Projecto-9x/data/warmup_state.json");
        if !real_path.exists() {
            return;
        }
        let state = load_state_file(&real_path);
        assert!(state.enabled);
        assert!(!state.accounts.is_empty());
        assert!(state.accounts.contains_key("acc-tiktok-principal"));
    }

    #[test]
    fn test_active_hours_and_parse_last_json_line() {
        // 2026-12-07T16:00:00Z == 12:00 AST (Santo_Domingo)
        let noon_ast = Utc.with_ymd_and_hms(2026, 12, 7, 16, 0, 0).unwrap();
        assert!(is_within_active_hours(8, 23, noon_ast));
        assert!(!is_within_active_hours(14, 23, noon_ast));

        // Midnight wrap: 22..4 includes 02:00 AST (06:00 UTC)
        let two_am_ast = Utc.with_ymd_and_hms(2026, 12, 7, 6, 0, 0).unwrap();
        assert!(is_within_active_hours(22, 4, two_am_ast));
        assert!(!is_within_active_hours(22, 4, noon_ast));

        let parsed = parse_last_json_line("log line\n{\"ok\":true,\"videos_watched\":12}\n").unwrap();
        assert_eq!(parsed["videos_watched"], 12);
    }

    #[tokio::test]
    async fn test_warmup_run_ok_and_captcha_cooldown_reset() {
        let dir = std::env::temp_dir().join(format!("p9x_wu_test_{}", short_id("w")));
        let paths = AppPaths::new(&dir);
        paths.ensure_runtime_dirs().unwrap();
        let store = Arc::new(AccountStore::load(paths.clone()).unwrap());
        let ck_path = paths.account_cookies_path("acc-1");
        fs::create_dir_all(ck_path.parent().unwrap()).unwrap();
        fs::write(&ck_path, "[]").unwrap();

        store
            .update_config(|cfg| {
                cfg.accounts.push(Account {
                    id: "acc-1".into(),
                    name: "TestAcc".into(),
                    platform: "tiktok".into(),
                    username: "testuser".into(),
                    ..Default::default()
                });
                cfg.growth_targets.push(p9x_core::GrowthTarget {
                    id: "growth-fixture".into(),
                    account_id: "acc-1".into(),
                    autopilot: serde_json::json!({"useVpn": true}),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap();

        let ok_runner = Arc::new(MockRunner {
            stdout: r#"{"ok":true,"duration_sec":120,"videos_watched":10,"likes_given":3,"avg_watch_sec":12.5}"#.into(),
        });
        let engine = WarmupEngine::load(
            Arc::clone(&store),
            None,
            Some(ok_runner),
            None,
            EventBus::new(32),
        );

        assert_eq!(engine.get_status()["accounts"][0]["useVpn"], true);
        engine.update_config(&serde_json::json!({"accountId":"acc-1","useVpn":false})).unwrap();
        assert_eq!(engine.get_status()["accounts"][0]["useVpn"], false);
        let res = engine.run_account_now("acc-1", false).await.expect("run ok");
        assert_eq!(res["ok"], true);
        let status = engine.get_status();
        assert_eq!(status["accounts"][0]["sessionsToday"], 1);
        assert_eq!(status["accounts"][0]["videosWatched"], 10);

        // Now test captcha cooldown + manual reset
        let cap_runner = Arc::new(MockRunner {
            stdout: r#"{"ok":false,"captcha_hit":true,"error":"captcha_required"}"#.into(),
        });
        let engine2 = WarmupEngine::load(store, None, Some(cap_runner), None, EventBus::new(32));
        let cap_res = engine2.run_account_now("acc-1", true).await.expect("run cap");
        assert_eq!(cap_res["ok"], false);
        assert_eq!(engine2.get_status()["accounts"][0]["lastStatus"], "captcha_cooldown");
        assert_eq!(engine2.get_status()["accounts"][0]["inCooldown"], true);

        assert!(matches!(engine2.run_account_now("acc-1", true).await, Err(P9xError::Conflict(_))));
        assert!(matches!(engine2.reset_cooldown("acc-1"), Err(P9xError::Conflict(_))));
        engine2.inner.lock().unwrap().state.accounts.get_mut("acc-1").unwrap().cooldown_until =
            Some((Utc::now() - ChronoDuration::seconds(2)).to_rfc3339());
        let cleared = engine2.reset_cooldown("acc-1").expect("reset");
        assert_eq!(cleared["accounts"][0]["inCooldown"], false);
        assert_eq!(cleared["accounts"][0]["lastStatus"], "idle");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_captcha_exponential_backoff_circuit_breaker_and_force_reset() {
        let dir = std::env::temp_dir().join(format!("p9x_wu_cb_{}", short_id("c")));
        let paths = AppPaths::new(&dir);
        paths.ensure_runtime_dirs().unwrap();
        let store = Arc::new(AccountStore::load(paths.clone()).unwrap());
        let ck_path = paths.account_cookies_path("acc-cb");
        fs::create_dir_all(ck_path.parent().unwrap()).unwrap();
        fs::write(&ck_path, "[]").unwrap();

        store
            .update_config(|cfg| {
                cfg.accounts.push(Account {
                    id: "acc-cb".into(),
                    name: "CbAcc".into(),
                    platform: "tiktok".into(),
                    username: "cbuser".into(),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap();

        let cap_runner = Arc::new(MockRunner {
            stdout: r#"{"ok":false,"captcha_hit":true,"code":"captcha_required","captcha_reason":"selector:[id*=\"captcha-verify\"]","diagnostic_screenshot":"/tmp/shot.png","error":"CAPTCHA detectado"}"#.into(),
        });
        let engine = WarmupEngine::load(store, None, Some(cap_runner), None, EventBus::new(32));

        // 1st CAPTCHA -> 12h cooldown + diagnostic fields persisted
        let before_1 = Utc::now();
        engine.run_account_now("acc-cb", false).await.expect("cap 1");
        let st1 = engine.get_status();
        let acc1 = &st1["accounts"][0];
        assert_eq!(acc1["consecutiveErrors"], 1);
        assert_eq!(acc1["lastStatus"], "captcha_cooldown");
        assert_eq!(acc1["lastRunMetrics"]["captchaReason"], "selector:[id*=\"captcha-verify\"]");
        assert_eq!(acc1["lastRunMetrics"]["diagnosticScreenshot"], "/tmp/shot.png");
        let cd1 = DateTime::parse_from_rfc3339(acc1["cooldownUntil"].as_str().unwrap())
            .unwrap()
            .with_timezone(&Utc);
        let diff1_h = (cd1 - before_1).num_minutes();
        assert!((715..=725).contains(&diff1_h), "expected ~12h, got {diff1_h}m");

        // Force reset must unlock active CAPTCHA cooldown
        assert!(matches!(engine.reset_cooldown("acc-cb"), Err(P9xError::Conflict(_))));
        let forced = engine.reset_cooldown_with_options("acc-cb", true).expect("force reset");
        assert_eq!(forced["accounts"][0]["inCooldown"], false);
        assert_eq!(forced["accounts"][0]["consecutiveErrors"], 0);

        // Simulate 1st -> expire -> 2nd (24h) -> expire -> 3rd (circuit breaker auto-pause)
        engine.run_account_now("acc-cb", true).await.expect("cap 1b");
        engine.inner.lock().unwrap().state.accounts.get_mut("acc-cb").unwrap().cooldown_until =
            Some((Utc::now() - ChronoDuration::seconds(5)).to_rfc3339());

        let before_2 = Utc::now();
        engine.run_account_now("acc-cb", true).await.expect("cap 2");
        let st2 = engine.get_status();
        let cd2 = DateTime::parse_from_rfc3339(st2["accounts"][0]["cooldownUntil"].as_str().unwrap())
            .unwrap()
            .with_timezone(&Utc);
        let diff2_h = (cd2 - before_2).num_minutes();
        assert!((1435..=1445).contains(&diff2_h), "expected ~24h, got {diff2_h}m");

        engine.inner.lock().unwrap().state.accounts.get_mut("acc-cb").unwrap().cooldown_until =
            Some((Utc::now() - ChronoDuration::seconds(5)).to_rfc3339());
        engine.run_account_now("acc-cb", true).await.expect("cap 3");
        let st3 = engine.get_status();
        assert_eq!(st3["accounts"][0]["consecutiveErrors"], 3);
        assert_eq!(st3["accounts"][0]["lastStatus"], "needs_manual_review");
        assert_eq!(st3["accounts"][0]["cooldownReason"], "needs_manual_review");
        assert_eq!(st3["accounts"][0]["enabled"], false);

        // Force reset re-enables an auto-paused account
        let unlocked = engine.reset_cooldown_with_options("acc-cb", true).expect("unlock paused");
        assert_eq!(unlocked["accounts"][0]["enabled"], true);
        assert_eq!(unlocked["accounts"][0]["lastStatus"], "idle");
        assert_eq!(unlocked["accounts"][0]["consecutiveErrors"], 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn legacy_warmup_state_is_reconciled_before_dispatch() {
        let dir = std::env::temp_dir().join(format!("p9x_wu_legacy_{}", short_id("w")));
        let paths = AppPaths::new(&dir);
        paths.ensure_runtime_dirs().unwrap();
        let store = Arc::new(AccountStore::load(paths.clone()).unwrap());
        store.update_config(|cfg| {
            for id in ["legacy", "backoff"] {
                let cookies = paths.account_cookies_path(id);
                fs::create_dir_all(cookies.parent().unwrap()).unwrap();
                fs::write(cookies, "[]").unwrap();
                cfg.accounts.push(Account {
                    id: id.into(), platform: "tiktok".into(), username: id.into(),
                    ..Default::default()
                });
            }
            Ok(())
        }).unwrap();
        let until = (Utc::now() + ChronoDuration::hours(1)).to_rfc3339();
        atomic_write_json(&paths.warmup_state_json, &serde_json::json!({
            "enabled": true, "activeHoursStart": 0, "activeHoursEnd": 23,
            "lastRouteRunAt": {"direct": "2020-01-01T00:00:00Z"},
            "accounts": {
                "legacy": {"accountId":"legacy", "enabled":true, "useVpn":true, "lastStatus":"captcha_cooldown",
                    "consecutiveErrors":8, "cooldownReason":"captcha_required", "legacyField":true},
                "backoff": {"accountId":"backoff", "enabled":true, "useVpn":false, "lastStatus":"captcha_cooldown",
                    "consecutiveErrors":2, "cooldownReason":"captcha_required", "cooldownUntil":until}
            }
        }), Some(0o600)).unwrap();
        let runner = Arc::new(MockRunner { stdout: r#"{"ok":true,"videos_watched":1}"#.into() });
        let engine = WarmupEngine::load(store, None, Some(runner), None, EventBus::new(32));
        engine.tick().await;
        let saved = load_state_file(&paths.warmup_state_json);
        let legacy = &saved.accounts["legacy"];
        assert!(!legacy.enabled);
        assert!(legacy.use_vpn);
        assert_eq!(legacy.last_status, "needs_manual_review");
        assert_eq!(legacy.total_sessions, 0);
        assert!(legacy.next_run_at.is_none());
        assert_eq!(legacy.extra["legacyField"], true);
        assert_eq!(saved.last_route_run_at["direct"], "2020-01-01T00:00:00Z");
        let backoff = &saved.accounts["backoff"];
        assert!(backoff.enabled);
        assert!(!backoff.use_vpn);
        assert_eq!(backoff.cooldown_until.as_deref(), Some(until.as_str()));
        assert!(engine.reset_cooldown("legacy").is_err());
        assert!(matches!(engine.run_account_now("legacy", true).await, Err(P9xError::Conflict(_))));
        engine.reset_cooldown_with_options("legacy", true).unwrap();
        engine.sync_accounts(true);
        let saved = load_state_file(&paths.warmup_state_json);
        assert!(saved.accounts["legacy"].enabled && saved.accounts["legacy"].use_vpn);
        assert_eq!(saved.accounts["legacy"].consecutive_errors, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn test_route_cooldown_orphan_pruning_and_startup_failure_quota() {
        let dir = std::env::temp_dir().join(format!("p9x_wu_rt_{}", short_id("r")));
        let paths = AppPaths::new(&dir);
        paths.ensure_runtime_dirs().unwrap();
        let store = Arc::new(AccountStore::load(paths.clone()).unwrap());
        let ck_path = paths.account_cookies_path("acc-live");
        fs::create_dir_all(ck_path.parent().unwrap()).unwrap();
        fs::write(&ck_path, "[]").unwrap();

        // Pre-seed an orphan account in warmup_state.json
        fs::write(
            &paths.warmup_state_json,
            r#"{"enabled":true,"accounts":{"acc-orphan":{"accountId":"acc-orphan","handle":"ghost"}}}"#,
        )
        .unwrap();

        store
            .update_config(|cfg| {
                cfg.accounts.push(Account {
                    id: "acc-live".into(),
                    name: "LiveAcc".into(),
                    platform: "tiktok".into(),
                    username: "liveuser".into(),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap();

        // Startup failure (egress_unavailable) must NOT consume sessions_today
        let fail_runner = Arc::new(MockRunner {
            stdout: r#"{"ok":false,"code":"egress_unavailable","duration_sec":1,"error":"egress down"}"#.into(),
        });
        let engine = WarmupEngine::load(store, None, Some(fail_runner), None, EventBus::new(32));
        let st = engine.get_status();
        assert_eq!(st["accounts"].as_array().unwrap().len(), 1);
        assert!(!engine.inner.lock().unwrap().state.accounts.contains_key("acc-orphan"));

        engine.run_account_now("acc-live", false).await.expect("startup fail");
        assert_eq!(engine.get_status()["accounts"][0]["sessionsToday"], 0);

        // Route cooldown blocks same-route execution within route_cooldown_min
        let now = Utc::now();
        let mut st_file = WarmupStateFile {
            route_cooldown_min: 45,
            ..Default::default()
        };
        st_file
            .last_route_run_at
            .insert("direct".into(), (now - ChronoDuration::minutes(10)).to_rfc3339());
        assert!(route_cooldown_remaining(&st_file, false, now).is_some());
        assert!(route_cooldown_remaining(&st_file, true, now).is_none());
        st_file
            .last_route_run_at
            .insert("direct".into(), (now - ChronoDuration::minutes(50)).to_rfc3339());
        assert!(route_cooldown_remaining(&st_file, false, now).is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
