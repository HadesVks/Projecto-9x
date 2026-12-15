use crate::error::{P9xError, P9xResult};
use crate::paths::AppPaths;
use crate::util::{
    BrowserCookie, atomic_write_json, clean_handle, hash_pin_scrypt, mask_secret,
    parse_cookies_input, short_id, summarize_cookies_meta, verify_pin_scrypt,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPreset {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub rtmp_server: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityConfig {
    #[serde(default)]
    pub pin_enabled: bool,
    #[serde(default)]
    pub pin_salt: String,
    #[serde(default)]
    pub pin_hash: String,
    #[serde(default)]
    pub session_secret: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DonationDefaults {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_donation_text")]
    pub text: String,
    #[serde(default = "default_position_bottom")]
    pub position: String,
    #[serde(default = "default_display_periodic")]
    pub display_mode: String,
    #[serde(default = "default_style_dark")]
    pub style: String,
    #[serde(default = "default_180")]
    pub interval_sec: u64,
    #[serde(default = "default_25")]
    pub duration_sec: u64,
    #[serde(default = "default_25")]
    pub rotate_sec: u64,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Default for DonationDefaults {
    fn default() -> Self {
        Self {
            enabled: true,
            text: default_donation_text(),
            position: default_position_bottom(),
            display_mode: default_display_periodic(),
            style: default_style_dark(),
            interval_sec: 180,
            duration_sec: 25,
            rotate_sec: 25,
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub burn_in: bool,
    #[serde(default = "default_top_center")]
    pub position: String,
    #[serde(default = "default_200")]
    pub size_px: u32,
    #[serde(default = "default_4")]
    pub duration_sec: u32,
    #[serde(default = "default_4")]
    pub cooldown_sec: u32,
    #[serde(default = "default_6")]
    pub per_user_cooldown_sec: u32,
    #[serde(default = "default_12")]
    pub max_queue_size: usize,
    #[serde(default = "default_pool_mode")]
    pub pool_mode: String,
    #[serde(default = "default_true")]
    pub fallback_on_no_match: bool,
    #[serde(default = "default_true")]
    pub show_text: bool,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default)]
    pub default_sound_url: String,
    #[serde(default)]
    pub euler_sign_api_key: String,
    #[serde(default)]
    pub gifs: Vec<serde_json::Value>,
    #[serde(default)]
    pub rules: Vec<serde_json::Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            burn_in: true,
            position: default_top_center(),
            size_px: 200,
            duration_sec: 4,
            cooldown_sec: 4,
            per_user_cooldown_sec: 6,
            max_queue_size: 12,
            pool_mode: default_pool_mode(),
            fallback_on_no_match: true,
            show_text: true,
            sound_enabled: true,
            default_sound_url: String::new(),
            euler_sign_api_key: String::new(),
            gifs: Vec::new(),
            rules: Vec::new(),
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthFunnel {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_funnel_template")]
    pub template: String,
    #[serde(default = "default_true")]
    pub include_existing_donation: bool,
    #[serde(default = "default_true")]
    pub celebrate_follows: bool,
    #[serde(default = "default_20")]
    pub auto_rotate_sec: u64,
    #[serde(default)]
    pub last_synced_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Default for GrowthFunnel {
    fn default() -> Self {
        Self {
            enabled: false,
            template: default_funnel_template(),
            include_existing_donation: true,
            celebrate_follows: true,
            auto_rotate_sec: 20,
            last_synced_at: None,
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_tts_voice")]
    pub voice: String,
    #[serde(default = "default_tts_rate")]
    pub rate: String,
    #[serde(default = "default_90")]
    pub volume_pct: u32,
    #[serde(default = "default_35")]
    pub duck_music_pct: u32,
    #[serde(default = "default_true")]
    pub speak_gifts: bool,
    #[serde(default = "default_1")]
    pub min_gift_coins: u32,
    #[serde(default = "default_true")]
    pub speak_follows: bool,
    #[serde(default = "default_chat_cmd")]
    pub speak_chat_command: String,
    #[serde(default)]
    pub speak_all_chat: bool,
    #[serde(default)]
    pub ai_co_host_enabled: bool,
    #[serde(default = "default_ai_persona")]
    pub ai_persona: String,
    #[serde(default = "default_5")]
    pub cooldown_sec: u32,
    #[serde(default = "default_8")]
    pub max_queue: usize,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    pub blocked_words: Vec<String>,
    #[serde(default = "default_gift_tpl")]
    pub gift_template: String,
    #[serde(default = "default_follow_tpl")]
    pub follow_template: String,
    #[serde(default = "default_chat_tpl")]
    pub chat_template: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            voice: default_tts_voice(),
            rate: default_tts_rate(),
            volume_pct: 90,
            duck_music_pct: 35,
            speak_gifts: true,
            min_gift_coins: 1,
            speak_follows: true,
            speak_chat_command: default_chat_cmd(),
            speak_all_chat: false,
            ai_co_host_enabled: false,
            ai_persona: default_ai_persona(),
            cooldown_sec: 5,
            max_queue: 8,
            blocked_words: Vec::new(),
            gift_template: default_gift_tpl(),
            follow_template: default_follow_tpl(),
            chat_template: default_chat_tpl(),
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnWatchdogConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_45")]
    pub check_interval_sec: u64,
    #[serde(default = "default_2")]
    pub fail_threshold: u32,
    #[serde(default = "default_120")]
    pub cooldown_sec: u64,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Default for VpnWatchdogConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            check_interval_sec: 45,
            fail_threshold: 2,
            cooldown_sec: 120,
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub auth_type: String,
    #[serde(default)]
    pub cookies_file: String,
    #[serde(default)]
    pub rtmp_server: String,
    #[serde(default)]
    pub stream_key: String,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub topic_id: String,
    #[serde(default)]
    pub streamlabs_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_vpn: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "AutoMonitorWire")]
pub struct AutoMonitor {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub channel_url: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_60")]
    pub check_interval_sec: u64,
    #[serde(default)]
    pub title_template: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub quality: String,
    #[serde(default = "default_true")]
    pub alerts_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_vpn: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AutoMonitorWire {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    channel_url: String,
    #[serde(default)]
    account_id: String,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default = "default_60")]
    check_interval_sec: u64,
    #[serde(default)]
    title_template: Option<String>,
    #[serde(default)]
    tiktok_title: Option<String>,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    quality: String,
    #[serde(default = "default_true")]
    alerts_enabled: bool,
    #[serde(default)]
    use_vpn: Option<bool>,
    #[serde(flatten)]
    extra: HashMap<String, serde_json::Value>,
}

impl From<AutoMonitorWire> for AutoMonitor {
    fn from(mut w: AutoMonitorWire) -> Self {
        let title_template = match (w.title_template, w.tiktok_title) {
            (Some(t), Some(tt)) if !t.is_empty() => {
                w.extra
                    .insert("tiktokTitle".to_string(), serde_json::Value::String(tt));
                t
            }
            (Some(t), None) => t,
            (_, Some(tt)) => tt,
            (None, None) => String::new(),
        };
        Self {
            id: w.id,
            name: w.name,
            channel_url: w.channel_url,
            account_id: w.account_id,
            enabled: w.enabled,
            check_interval_sec: w.check_interval_sec,
            title_template,
            mode: w.mode,
            quality: w.quality,
            alerts_enabled: w.alerts_enabled,
            use_vpn: w.use_vpn,
            extra: w.extra,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RadarCreatorWire")]
pub struct RadarCreator {
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub notes: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RadarCreatorWire {
    #[serde(default)]
    handle: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(flatten)]
    extra: HashMap<String, serde_json::Value>,
}

impl From<RadarCreatorWire> for RadarCreator {
    fn from(mut w: RadarCreatorWire) -> Self {
        let notes = match (w.notes, w.note) {
            (Some(n), Some(alt)) if !n.is_empty() => {
                w.extra
                    .insert("note".to_string(), serde_json::Value::String(alt));
                n
            }
            (Some(n), None) => n,
            (_, Some(alt)) => alt,
            (None, None) => String::new(),
        };
        Self {
            handle: w.handle,
            label: w.label,
            category: w.category,
            notes,
            extra: w.extra,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthTarget {
    pub id: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub niche: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub current_followers: u64,
    #[serde(default = "default_1000")]
    pub goal_followers: u64,
    #[serde(default)]
    pub autopilot: serde_json::Value,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSchedule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub extra_account_ids: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub start_time: String,
    #[serde(default)]
    pub end_time: String,
    #[serde(default = "default_all_days")]
    pub days_of_week: Vec<u32>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub tiktok_title: String,
    #[serde(default)]
    pub topic_id: String,
    #[serde(default)]
    pub dance_style: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_vpn: Option<bool>,
    #[serde(default)]
    pub active_stream_id: Option<String>,
    #[serde(default)]
    pub last_started_at: Option<String>,
    #[serde(default)]
    pub last_stopped_at: Option<String>,
    #[serde(default)]
    pub last_error: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_saved_presets")]
    pub saved_presets: HashMap<String, SavedPreset>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub auto_monitors: Vec<AutoMonitor>,
    #[serde(default)]
    pub radar_creators: Vec<RadarCreator>,
    #[serde(default)]
    pub legacy_migrated: bool,
    #[serde(default)]
    pub security: SecurityConfig,
    #[serde(default)]
    pub donation_defaults: DonationDefaults,
    #[serde(default)]
    pub alerts_config: AlertsConfig,
    #[serde(default)]
    pub growth_targets: Vec<GrowthTarget>,
    #[serde(default)]
    pub growth_funnel: GrowthFunnel,
    #[serde(default)]
    pub tts_config: TtsConfig,
    #[serde(default)]
    pub vpn_watchdog: VpnWatchdogConfig,
    #[serde(default)]
    pub live_schedules: Vec<LiveSchedule>,
    #[serde(default)]
    pub last_config: HashMap<String, serde_json::Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            port: default_port(),
            saved_presets: default_saved_presets(),
            accounts: Vec::new(),
            auto_monitors: Vec::new(),
            radar_creators: Vec::new(),
            legacy_migrated: true,
            security: SecurityConfig::default(),
            donation_defaults: DonationDefaults::default(),
            alerts_config: AlertsConfig::default(),
            growth_targets: Vec::new(),
            growth_funnel: GrowthFunnel::default(),
            tts_config: TtsConfig::default(),
            vpn_watchdog: VpnWatchdogConfig::default(),
            live_schedules: Vec::new(),
            last_config: HashMap::new(),
            extra: HashMap::new(),
        }
    }
}

/// Safe public projection of `Account` (masks `streamKey` and `streamlabsToken`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSafe {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub auth_type: String,
    pub rtmp_server: String,
    pub stream_key_masked: String,
    pub has_stream_key: bool,
    pub has_cookies: bool,
    pub has_streamlabs_token: bool,
    pub verified: bool,
    pub username: String,
    pub topic_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_vpn: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Thread-safe, atomic-write store for `config.json` and per-account cookie files.
pub struct AccountStore {
    paths: AppPaths,
    config: RwLock<AppConfig>,
}

impl AccountStore {
    pub fn load(paths: AppPaths) -> P9xResult<Self> {
        let cfg = if paths.config_json.exists() {
            let text = fs::read_to_string(&paths.config_json)?;
            serde_json::from_str::<AppConfig>(&text)?
        } else {
            AppConfig::default()
        };
        Ok(Self {
            paths,
            config: RwLock::new(cfg),
        })
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn snapshot(&self) -> AppConfig {
        self.config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn persist(&self, cfg: &AppConfig) -> P9xResult<()> {
        atomic_write_json(&self.paths.config_json, cfg, Some(0o600))
    }

    pub fn update_config<F, R>(&self, f: F) -> P9xResult<R>
    where
        F: FnOnce(&mut AppConfig) -> P9xResult<R>,
    {
        let mut guard = self
            .config
            .write()
            .map_err(|_| P9xError::Internal("config lock poisoned".into()))?;
        let mut updated = guard.clone();
        let res = f(&mut updated)?;
        self.persist(&updated)?;
        *guard = updated;
        Ok(res)
    }

    fn validate_account_id(id: &str) -> P9xResult<&str> {
        let trimmed = id.trim();
        if trimmed.is_empty()
            || trimmed.len() > 64
            || trimmed.starts_with('.')
            || trimmed.contains("..")
            || !trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        {
            return Err(P9xError::BadRequest(
                "ID de cuenta inválido (no se permiten rutas ni '..').".into(),
            ));
        }
        Ok(trimmed)
    }

    fn sanitize_id_fallback(id: &str) -> String {
        let s: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            .take(48)
            .collect();
        if s.is_empty() { "invalid".into() } else { s }
    }

    fn resolve_scoped_tiktok_path(&self, raw: &str, label: &str) -> P9xResult<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err(P9xError::BadRequest(format!("Ruta de {label} inválida.")));
        }
        let p = PathBuf::from(trimmed);
        if p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(P9xError::BadRequest(format!(
                "Ruta de {label} inválida: no se permite '..'."
            )));
        }
        let candidate = if p.is_absolute() {
            p
        } else {
            self.paths.root.join(p)
        };
        crate::util::ensure_path_within_for_write(&self.paths.tiktok_dir, &candidate)
    }

    pub fn account_cookies_abs_path(&self, account: &Account) -> PathBuf {
        if !account.cookies_file.trim().is_empty()
            && let Ok(safe) = self.resolve_scoped_tiktok_path(&account.cookies_file, "cookies")
        {
            return safe;
        }
        let safe_id = Self::validate_account_id(&account.id)
            .map(str::to_owned)
            .unwrap_or_else(|_| Self::sanitize_id_fallback(&account.id));
        self.paths.account_cookies_path(&safe_id)
    }

    pub fn account_streamlabs_abs_path(&self, account: &Account) -> PathBuf {
        if let Some(rel) = account
            .extra
            .get("streamlabsFile")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Ok(safe) = self.resolve_scoped_tiktok_path(rel, "streamlabsFile")
        {
            return safe;
        }
        let safe_id = Self::validate_account_id(&account.id)
            .map(str::to_owned)
            .unwrap_or_else(|_| Self::sanitize_id_fallback(&account.id));
        self.paths
            .tiktok_accounts_dir
            .join(safe_id)
            .join("streamlabs.json")
    }

    /// Ensures a `0600` `tiktok/accounts/{id}/streamlabs.json` file exists for `p9x-vpnd`
    /// (`--token-file`) when the account holds a Streamlabs OAuth token.
    pub fn ensure_streamlabs_token_file(&self, account: &Account) -> P9xResult<Option<PathBuf>> {
        let safe_id = Self::validate_account_id(&account.id)?;
        let abs_path = if let Some(rel) = account
            .extra
            .get("streamlabsFile")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.resolve_scoped_tiktok_path(rel, "streamlabsFile")?
        } else {
            let default_path = self
                .paths
                .tiktok_accounts_dir
                .join(safe_id)
                .join("streamlabs.json");
            crate::util::ensure_path_within_for_write(&self.paths.tiktok_dir, &default_path)?
        };
        let token = account.streamlabs_token.trim();
        if !token.is_empty() {
            let payload = serde_json::json!({ "oauth_token": token });
            atomic_write_json(&abs_path, &payload, Some(0o600))?;
            return Ok(Some(abs_path));
        }
        if abs_path.is_file() {
            return Ok(Some(abs_path));
        }
        Ok(None)
    }

    pub fn to_safe(&self, acc: &Account) -> AccountSafe {
        let cookies_path = self.account_cookies_abs_path(acc);
        let streamlabs_path = self.account_streamlabs_abs_path(acc);
        let mut extra = acc.extra.clone();
        if let Some(token) = extra.remove("fbAccessToken").and_then(|value| value.as_str().map(str::to_owned)) {
            extra.insert("hasFbToken".into(), serde_json::json!(!token.trim().is_empty()));
            extra.insert("fbTokenMasked".into(), serde_json::json!(mask_secret(&token)));
        }
        AccountSafe {
            id: acc.id.clone(),
            name: acc.name.clone(),
            platform: acc.platform.clone(),
            auth_type: acc.auth_type.clone(),
            rtmp_server: acc.rtmp_server.clone(),
            stream_key_masked: mask_secret(&acc.stream_key),
            has_stream_key: !acc.stream_key.trim().is_empty(),
            has_cookies: cookies_path.exists(),
            has_streamlabs_token: !acc.streamlabs_token.trim().is_empty() || streamlabs_path.is_file(),
            verified: acc.verified,
            username: acc.username.clone(),
            topic_id: acc.topic_id.clone(),
            use_vpn: acc.use_vpn,
            extra,
        }
    }

    pub fn list_accounts_safe(&self) -> Vec<AccountSafe> {
        let cfg = self.snapshot();
        cfg.accounts.iter().map(|a| self.to_safe(a)).collect()
    }

    pub fn get_account_raw(&self, id: &str) -> Option<Account> {
        let cfg = self.snapshot();
        cfg.accounts.into_iter().find(|a| a.id == id)
    }

    pub fn upsert_account(&self, mut acc: Account, cookies_raw: Option<&str>) -> P9xResult<AccountSafe> {
        if acc.id.trim().is_empty() {
            let plat = if acc.platform.is_empty() {
                "custom"
            } else {
                acc.platform.as_str()
            };
            acc.id = short_id(&format!("acc-{plat}"));
        }
        acc.id = Self::validate_account_id(&acc.id)?.to_string();
        if !acc.cookies_file.trim().is_empty() {
            let _ = self.resolve_scoped_tiktok_path(&acc.cookies_file, "cookiesFile")?;
        }
        if let Some(rel) = acc
            .extra
            .get("streamlabsFile")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let _ = self.resolve_scoped_tiktok_path(rel, "streamlabsFile")?;
        }
        if let Some(raw) = cookies_raw
            && !raw.trim().is_empty()
        {
            let parsed = parse_cookies_input(raw, ".tiktok.com")?;
            let abs_path = crate::util::ensure_path_within_for_write(
                &self.paths.tiktok_dir,
                &self.paths.account_cookies_path(&acc.id),
            )?;
            atomic_write_json(&abs_path, &parsed, Some(0o600))?;
            acc.cookies_file = format!("tiktok/accounts/{}/cookies.json", acc.id);
        }
        if !acc.streamlabs_token.trim().is_empty() {
            let rel = format!("tiktok/accounts/{}/streamlabs.json", acc.id);
            let abs_path = self.resolve_scoped_tiktok_path(&rel, "streamlabsFile")?;
            let payload = serde_json::json!({ "oauth_token": acc.streamlabs_token.trim() });
            atomic_write_json(&abs_path, &payload, Some(0o600))?;
            acc.extra
                .insert("streamlabsFile".into(), serde_json::json!(rel));
        }
        let safe = self.to_safe(&acc);
        self.update_config(|cfg| {
            if let Some(existing) = cfg.accounts.iter_mut().find(|a| a.id == acc.id) {
                *existing = acc;
            } else {
                cfg.accounts.push(acc);
            }
            Ok(())
        })?;
        Ok(safe)
    }

    pub fn delete_account(&self, id: &str) -> P9xResult<bool> {
        let removed = self.update_config(|cfg| {
            let before = cfg.accounts.len();
            cfg.accounts.retain(|a| a.id != id);
            Ok(cfg.accounts.len() < before)
        })?;
        Ok(removed)
    }

    pub fn read_account_cookies(&self, id: &str) -> P9xResult<Vec<BrowserCookie>> {
        let acc = self
            .get_account_raw(id)
            .ok_or_else(|| P9xError::NotFound(format!("Cuenta {id} no encontrada")))?;
        let path = self.account_cookies_abs_path(&acc);
        if !path.exists() {
            return Err(P9xError::NotFound(format!(
                "Archivo de cookies no encontrado para {id}"
            )));
        }
        let raw = fs::read_to_string(&path)?;
        parse_cookies_input(&raw, ".tiktok.com")
    }

    pub fn inspect_cookies_raw(raw: &str) -> P9xResult<(Vec<BrowserCookie>, crate::util::CookiesMeta)> {
        let cookies = parse_cookies_input(raw, ".tiktok.com")?;
        let meta = summarize_cookies_meta(&cookies);
        Ok((cookies, meta))
    }

    // ── Monitors ─────────────────────────────────────────────────────────────
    pub fn list_monitors(&self) -> Vec<AutoMonitor> {
        self.snapshot().auto_monitors
    }

    pub fn upsert_monitor(&self, mut mon: AutoMonitor) -> P9xResult<AutoMonitor> {
        if mon.id.trim().is_empty() {
            mon.id = short_id("mon");
        }
        let ret = mon.clone();
        self.update_config(|cfg| {
            if let Some(m) = cfg.auto_monitors.iter_mut().find(|x| x.id == mon.id) {
                *m = mon;
            } else {
                cfg.auto_monitors.push(mon);
            }
            Ok(())
        })?;
        Ok(ret)
    }

    pub fn delete_monitor(&self, id: &str) -> P9xResult<bool> {
        self.update_config(|cfg| {
            let before = cfg.auto_monitors.len();
            cfg.auto_monitors.retain(|m| m.id != id);
            Ok(cfg.auto_monitors.len() < before)
        })
    }

    // ── Radar Creators ───────────────────────────────────────────────────────
    pub fn list_radar(&self) -> Vec<RadarCreator> {
        self.snapshot().radar_creators
    }

    pub fn upsert_radar(&self, mut item: RadarCreator) -> P9xResult<RadarCreator> {
        item.handle = clean_handle(&item.handle);
        if item.handle.is_empty() {
            return Err(P9xError::BadRequest("Handle de radar inválido".into()));
        }
        let ret = item.clone();
        self.update_config(|cfg| {
            if let Some(r) = cfg
                .radar_creators
                .iter_mut()
                .find(|x| x.handle.eq_ignore_ascii_case(&item.handle))
            {
                *r = item;
            } else {
                cfg.radar_creators.push(item);
            }
            Ok(())
        })?;
        Ok(ret)
    }

    pub fn delete_radar(&self, handle: &str) -> P9xResult<bool> {
        let h = clean_handle(handle);
        self.update_config(|cfg| {
            let before = cfg.radar_creators.len();
            cfg.radar_creators
                .retain(|x| !x.handle.eq_ignore_ascii_case(&h));
            Ok(cfg.radar_creators.len() < before)
        })
    }

    // ── Live Schedules ───────────────────────────────────────────────────────
    pub fn list_live_schedules(&self) -> Vec<LiveSchedule> {
        self.snapshot().live_schedules
    }

    pub fn upsert_live_schedule(&self, mut sched: LiveSchedule) -> P9xResult<LiveSchedule> {
        if sched.id.trim().is_empty() {
            sched.id = short_id("sched");
        }
        let ret = sched.clone();
        self.update_config(|cfg| {
            if let Some(s) = cfg.live_schedules.iter_mut().find(|x| x.id == sched.id) {
                *s = sched;
            } else {
                cfg.live_schedules.push(sched);
            }
            Ok(())
        })?;
        Ok(ret)
    }

    pub fn delete_live_schedule(&self, id: &str) -> P9xResult<bool> {
        self.update_config(|cfg| {
            let before = cfg.live_schedules.len();
            cfg.live_schedules.retain(|s| s.id != id);
            Ok(cfg.live_schedules.len() < before)
        })
    }

    // ── Security / PIN ───────────────────────────────────────────────────────
    pub fn is_pin_enabled(&self) -> bool {
        if let Ok(env_pin) = std::env::var("ADMIN_PIN")
            && !env_pin.trim().is_empty()
        {
            return true;
        }
        let sec = self.snapshot().security;
        !sec.pin_hash.is_empty() && !sec.pin_salt.is_empty()
    }

    pub fn verify_pin(&self, pin: &str) -> bool {
        if let Ok(env_pin) = std::env::var("ADMIN_PIN")
            && !env_pin.trim().is_empty()
        {
            return crate::util::constant_time_eq(pin.as_bytes(), env_pin.trim().as_bytes());
        }
        let sec = self.snapshot().security;
        if sec.pin_hash.is_empty() || sec.pin_salt.is_empty() {
            return true;
        }
        verify_pin_scrypt(pin, &sec.pin_salt, &sec.pin_hash)
    }

    pub fn set_pin(&self, new_pin: Option<&str>) -> P9xResult<()> {
        self.update_config(|cfg| {
            match new_pin {
                Some(p) if !p.trim().is_empty() => {
                    let (salt, hash) = hash_pin_scrypt(p.trim(), None)?;
                    cfg.security.pin_enabled = true;
                    cfg.security.pin_salt = salt;
                    cfg.security.pin_hash = hash;
                }
                _ => {
                    cfg.security.pin_enabled = false;
                    cfg.security.pin_salt.clear();
                    cfg.security.pin_hash.clear();
                }
            }
            Ok(())
        })
    }

    pub fn session_secret(&self) -> P9xResult<String> {
        let current = self.snapshot().security.session_secret;
        if !current.is_empty() {
            return Ok(current);
        }
        let generated = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        self.update_config(|cfg| {
            if cfg.security.session_secret.is_empty() {
                cfg.security.session_secret = generated.clone();
            }
            Ok(cfg.security.session_secret.clone())
        })
    }

    pub fn export_config_json(&self) -> serde_json::Value {
        let mut safe_cfg = self.snapshot();
        safe_cfg.security.pin_salt.clear();
        safe_cfg.security.pin_hash.clear();
        safe_cfg.security.session_secret.clear();
        redact_secret_map(&mut safe_cfg.security.extra);

        safe_cfg.alerts_config.euler_sign_api_key.clear();
        redact_secret_map(&mut safe_cfg.alerts_config.extra);

        for acc in &mut safe_cfg.accounts {
            acc.stream_key.clear();
            acc.streamlabs_token.clear();
            redact_secret_map(&mut acc.extra);
        }
        redact_secret_map(&mut safe_cfg.last_config);
        redact_secret_map(&mut safe_cfg.extra);

        serde_json::json!({
            "exportedAt": Utc::now().to_rfc3339(),
            "redacted": true,
            "config": safe_cfg,
        })
    }

    pub fn import_config(&self, incoming: AppConfig) -> P9xResult<()> {
        self.update_config(|cfg| {
            *cfg = incoming;
            Ok(())
        })
    }
}

fn is_sensitive_export_key(key: &str) -> bool {
    let low = key.to_ascii_lowercase();
    low.contains("secret")
        || low.contains("token")
        || low.contains("password")
        || low.contains("apikey")
        || low.contains("api_key")
        || low.contains("streamkey")
        || low.contains("stream_key")
        || low.contains("pinhash")
        || low.contains("pinsalt")
        || low.contains("cookie")
        || low.contains("authorization")
}

fn redact_secret_value(val: &mut serde_json::Value) {
    match val {
        serde_json::Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_sensitive_export_key(k) {
                    *v = serde_json::Value::String(String::new());
                } else {
                    redact_secret_value(v);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr.iter_mut() {
                redact_secret_value(item);
            }
        }
        _ => {}
    }
}

fn redact_secret_map(map: &mut HashMap<String, serde_json::Value>) {
    for (k, v) in map.iter_mut() {
        if is_sensitive_export_key(k) {
            *v = serde_json::Value::String(String::new());
        } else {
            redact_secret_value(v);
        }
    }
}

fn deserialize_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrVec {
        Vec(Vec<String>),
        Str(String),
    }

    match Option::<StringOrVec>::deserialize(deserializer)? {
        Some(StringOrVec::Vec(list)) => Ok(list
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()),
        Some(StringOrVec::Str(raw)) => Ok(raw
            .split([',', '\n', ';'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()),
        None => Ok(Vec::new()),
    }
}

fn default_true() -> bool {
    true
}
fn default_port() -> u16 {
    9090
}
fn default_1() -> u32 {
    1
}
fn default_2() -> u32 {
    2
}
fn default_4() -> u32 {
    4
}
fn default_5() -> u32 {
    5
}
fn default_6() -> u32 {
    6
}
fn default_8() -> usize {
    8
}
fn default_12() -> usize {
    12
}
fn default_20() -> u64 {
    20
}
fn default_25() -> u64 {
    25
}
fn default_35() -> u32 {
    35
}
fn default_45() -> u64 {
    45
}
fn default_60() -> u64 {
    60
}
fn default_90() -> u32 {
    90
}
fn default_120() -> u64 {
    120
}
fn default_180() -> u64 {
    180
}
fn default_200() -> u32 {
    200
}
fn default_1000() -> u64 {
    1000
}
fn default_all_days() -> Vec<u32> {
    vec![0, 1, 2, 3, 4, 5, 6]
}
fn default_donation_text() -> String {
    "Apoya el directo ★ Donaciones: paypal.me/tuusuario | ¡Dale Tap Tap y Síguenos!".to_string()
}
fn default_position_bottom() -> String {
    "bottom".to_string()
}
fn default_display_periodic() -> String {
    "periodic".to_string()
}
fn default_style_dark() -> String {
    "dark".to_string()
}
fn default_top_center() -> String {
    "top_center".to_string()
}
fn default_pool_mode() -> String {
    "shuffle_no_repeat".to_string()
}
fn default_funnel_template() -> String {
    "🎮 ¡Únete a @{handle}! Nuevos clips gaming todos los días ({current}/{goal})".to_string()
}
fn default_tts_voice() -> String {
    "qwen3:ryan".to_string()
}
fn default_tts_rate() -> String {
    "+4%".to_string()
}
fn default_chat_cmd() -> String {
    "!di".to_string()
}
fn default_ai_persona() -> String {
    "Animador gamer latino energético, breve y divertido en directo de TikTok".to_string()
}
fn default_gift_tpl() -> String {
    "Gracias {user} por enviar {gift}!".to_string()
}
fn default_follow_tpl() -> String {
    "Bienvenido {user}, gracias por seguir el canal!".to_string()
}
fn default_chat_tpl() -> String {
    "{user} dice: {text}".to_string()
}

fn default_saved_presets() -> HashMap<String, SavedPreset> {
    let mut m = HashMap::new();
    let entries = [
        ("tiktok", "TikTok Live", "rtmp://push-rtmp-l9.tiktokcdn.com/stage/"),
        ("kick", "Kick", "rtmps://fa723794b6f2.global-contribute.live-video.net:443/app/"),
        ("youtube", "YouTube Live", "rtmp://a.rtmp.youtube.com/live2/"),
        ("twitch", "Twitch", "rtmp://live.twitch.tv/app/"),
        ("facebook", "Facebook Live", "rtmps://live-api-s.facebook.com:443/rtmp/"),
        ("custom", "Personalizado (RTMP/RTMPS)", ""),
    ];
    for (k, name, server) in entries {
        m.insert(
            k.to_string(),
            SavedPreset {
                name: name.to_string(),
                rtmp_server: server.to_string(),
                extra: HashMap::new(),
            },
        );
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn streamlabs_account_writes_0600_json_and_preserves_use_vpn() {
        let root = std::env::temp_dir().join(crate::short_id("p9x-acc-test"));
        let paths = AppPaths::new(&root);
        let store = AccountStore::load(paths.clone()).unwrap();

        let mut extra = HashMap::new();
        extra.insert("customFlag".to_string(), json!("keep-me"));
        let acc = Account {
            id: "sl_acc".into(),
            name: "TikTok SL".into(),
            platform: "tiktok".into(),
            auth_type: "streamlabs".into(),
            streamlabs_token: "fixture-oauth-token".into(),
            use_vpn: Some(false),
            extra,
            ..Default::default()
        };
        let saved_safe = store.upsert_account(acc, None).unwrap();
        assert!(saved_safe.has_streamlabs_token);
        assert_eq!(saved_safe.use_vpn, Some(false));

        let raw = store.get_account_raw("sl_acc").unwrap();
        assert_eq!(raw.use_vpn, Some(false));
        assert_eq!(
            raw.extra.get("customFlag").and_then(|v| v.as_str()),
            Some("keep-me")
        );

        let token_path = store.account_streamlabs_abs_path(&raw);
        assert!(token_path.is_file(), "streamlabs.json debe existir");
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&token_path).unwrap()).unwrap();
        assert_eq!(parsed["oauth_token"], "fixture-oauth-token");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&token_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let safe = store.to_safe(&raw);
        assert!(safe.has_streamlabs_token);
        assert_eq!(safe.use_vpn, Some(false));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deserializes_ui_payloads_for_monitors_schedules_radar_and_tts() {
        let mon: AutoMonitor = serde_json::from_value(json!({
            "name": "Mon 1",
            "accountId": "acc1",
            "tiktokTitle": "Titulo desde UI",
            "useVpn": true
        }))
        .unwrap();
        assert!(mon.id.is_empty());
        assert_eq!(mon.title_template, "Titulo desde UI");
        assert_eq!(mon.use_vpn, Some(true));

        let mon_both: AutoMonitor = serde_json::from_value(json!({
            "titleTemplate": "Canonico",
            "tiktokTitle": "Legacy"
        }))
        .unwrap();
        assert_eq!(mon_both.title_template, "Canonico");
        assert_eq!(
            mon_both.extra.get("tiktokTitle").and_then(|v| v.as_str()),
            Some("Legacy")
        );

        let sched: LiveSchedule = serde_json::from_value(json!({
            "name": "Noche",
            "accountId": "acc1",
            "startTime": "20:00",
            "endTime": "22:00",
            "useVpn": false
        }))
        .unwrap();
        assert!(sched.id.is_empty());
        assert!(sched.enabled);
        assert_eq!(sched.use_vpn, Some(false));

        let radar: RadarCreator = serde_json::from_value(json!({
            "note": "creador top"
        }))
        .unwrap();
        assert!(radar.handle.is_empty());
        assert_eq!(radar.notes, "creador top");

        let tts_str: TtsConfig = serde_json::from_value(json!({
            "blockedWords": "spam, link\nhttp"
        }))
        .unwrap();
        assert_eq!(tts_str.blocked_words, vec!["spam", "link", "http"]);

        let tts_vec: TtsConfig = serde_json::from_value(json!({
            "blockedWords": ["uno", "dos"]
        }))
        .unwrap();
        assert_eq!(tts_vec.blocked_words, vec!["uno", "dos"]);
    }

    #[test]
    fn account_store_blocks_path_traversal_and_redacts_config_export() {
        let root = std::env::temp_dir().join(short_id("p9x-acc-sec"));
        let paths = AppPaths::new(&root);
        let store = AccountStore::load(paths).unwrap();

        // 1. Traversal in id
        let bad_id = Account {
            id: "../outside".into(),
            name: "Bad".into(),
            platform: "tiktok".into(),
            ..Default::default()
        };
        assert!(store.upsert_account(bad_id, None).is_err());

        // 2. Traversal in cookiesFile
        let bad_cookies = Account {
            id: "acc-ok-1".into(),
            cookies_file: "../../etc/passwd".into(),
            ..Default::default()
        };
        assert!(store.upsert_account(bad_cookies, None).is_err());

        // 3. External absolute path in streamlabsFile
        let mut bad_sl = Account {
            id: "acc-ok-2".into(),
            streamlabs_token: "tok-secret".into(),
            ..Default::default()
        };
        bad_sl
            .extra
            .insert("streamlabsFile".into(), json!("/tmp/evil_streamlabs.json"));
        assert!(store.upsert_account(bad_sl.clone(), None).is_err());
        assert!(store.ensure_streamlabs_token_file(&bad_sl).is_err());
        assert!(!std::path::Path::new("/tmp/evil_streamlabs.json").exists());

        // 4. Redaction in export_config_json
        store.set_pin(Some("9876")).unwrap();
        let _ = store.session_secret().unwrap();
        let mut acc = Account {
            id: "acc-safe".into(),
            name: "Safe".into(),
            platform: "tiktok".into(),
            stream_key: "live_super_secret_key".into(),
            streamlabs_token: "sl_oauth_secret".into(),
            ..Default::default()
        };
        acc.extra
            .insert("fbAccessToken".into(), json!("fb_token_secret"));
        store.upsert_account(acc, None).unwrap();
        store
            .update_config(|cfg| {
                cfg.alerts_config.euler_sign_api_key = "euler_secret_key".into();
                Ok(())
            })
            .unwrap();

        let exported = store.export_config_json();
        let dumped = exported.to_string();
        for leaked in [
            "live_super_secret_key",
            "sl_oauth_secret",
            "fb_token_secret",
            "euler_secret_key",
        ] {
            assert!(!dumped.contains(leaked), "export leaked secret: {leaked}");
        }
        assert_eq!(exported["config"]["security"]["pinHash"], "");
        assert_eq!(exported["config"]["security"]["pinSalt"], "");
        assert_eq!(exported["config"]["security"]["sessionSecret"], "");

        let _ = std::fs::remove_dir_all(root);
    }
}
