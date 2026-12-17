//! Foundation crate for Projecto-9x: shared types, lossless JSON stores,
//! atomic I/O, security/auth helpers, SSE EventBus, VPN Unix-socket client,
//! and local LLM/TTS HTTP clients.

pub mod account_store;
pub mod error;
pub mod event_bus;
pub mod live_analytics;
pub mod live_scheduler;
pub mod llm_client;
pub mod paths;
pub mod publication;
pub mod rapidapi_quota;
pub mod resource_budget;
pub mod safety_monitor;
pub mod toolchain;
pub mod tts_client;
pub mod util;
pub mod vpn_manager;
pub mod vtuber_store;
pub mod windows_launcher;

pub use account_store::{
    Account, AccountSafe, AccountStore, AlertsConfig, AppConfig, AutoMonitor, DonationDefaults,
    GrowthFunnel, GrowthTarget, LiveSchedule, RadarCreator, SavedPreset, SecurityConfig, TtsConfig,
    VpnWatchdogConfig,
};
pub use error::{P9xError, P9xResult};
pub use event_bus::{EventBus, SseEvent};
pub use live_analytics::{LiveAnalyticsStore, LiveSession, MonetizationUpdate, TopGifter};
pub use live_scheduler::{is_within_schedule_window, parse_time_to_minutes};
pub use llm_client::{ChatMessage, LlmClient};
pub use paths::AppPaths;
pub use publication::{PublicationLedger, PublicationLedgerFile, PublicationRecord, PublicationState};
pub use rapidapi_quota::{
    DEFAULT_ACTIVE_ROOM_RESERVE, RapidApiBudgetPolicy, RapidApiQuotaData, RapidApiQuotaStore,
    SignerAdmissionDenied, SignerOpStats, SignerOperation, SignerPriority,
};
pub use resource_budget::{
    FailureReason, HeavyRenderPermit, IsolatedCommandResult, IsolatedCommandSpec, IsolationMode,
    ProcessGroupSample, ProcessGroupSampler, ProcessGroupSamplerState, ProcessGroupSummary,
    ProcessTreeGuard, RenderQueueSnapshot, ResourceBudgetConfig, ResourceBudgetManager,
    ResourceBudgetSnapshot, StageAggregate, StageMetricRecord, StageOutcome, StageRuntimeAggregate,
    WorkerRuntime, WorkerStage, apply_worker_thread_env, build_isolated_command,
    detect_user_systemd_scope_available, dir_size_bytes, global_resource_budget, is_pid_alive,
    run_isolated_command, run_isolated_command_with_manager, sample_pgroup_resources,
    sample_pgroup_rss_kb, terminate_process_group,
};
pub use safety_monitor::{AccountSafetyEntry, SafetyMonitor, SafetyStateFile};
pub use toolchain::{
    MediaToolchain, YtDlpRuntime, resolve_chrome_bin, resolve_ffmpeg_bin, resolve_ffprobe_bin,
    resolve_node_bin, resolve_python_bin, resolve_ytdlp_bin,
};
pub use tts_client::{TtsClient, TtsSynthesizeRequest};
pub use util::{
    BrowserCookie, CookiesMeta, assert_safe_media_source_url, atomic_write_bytes,
    atomic_write_json, clean_handle, hash_pin_scrypt, local_date_key, mask_secret,
    parse_cookies_input, short_id, sign_session_token, summarize_cookies_meta, verify_pin_scrypt,
    verify_session_token, wrap_text,
};
pub use vpn_manager::{VpnManager, VpnWatchdogState, WatchdogEvent};
pub use vtuber_store::{
    VTUBER_CLIP_STATES, VTUBER_CORE_CLIP_STATES, VtuberProfile, VtuberStore,
    sanitize_vtuber_profile_id,
};
pub use windows_launcher::{
    DEFAULT_LAUNCHER_HOST, DEFAULT_LAUNCHER_PLACE_ID, DEFAULT_LAUNCHER_PORT, LauncherQuality,
    WindowsLauncherOptions, build_windows_launcher_bat, render_windows_launcher_bat,
    validate_batch_host, validate_place_id,
};

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn test_clean_handle_and_wrap_text() {
        assert_eq!(clean_handle("  @@hades_live/video/123?foo=1 "), "hades_live");
        assert_eq!(clean_handle(""), "");
        let wrapped = wrap_text("Hola mundo desde Projecto 9x en Rust", 15, true, 0);
        assert_eq!(wrapped, "Hola mundo\ndesde Projecto\n9x en Rust");
        let capped = wrap_text("uno dos tres cuatro cinco seis", 8, true, 2);
        assert_eq!(capped.lines().count(), 2);
    }

    #[test]
    fn test_scrypt_pin_and_hmac_session() {
        let (salt, hash) = hash_pin_scrypt("9876", None).expect("hash");
        assert!(verify_pin_scrypt("9876", &salt, &hash));
        assert!(!verify_pin_scrypt("0000", &salt, &hash));

        let tok = sign_session_token("supersecret", "admin:12345").expect("sign");
        assert_eq!(
            verify_session_token("supersecret", &tok).as_deref(),
            Some("admin:12345")
        );
        assert!(verify_session_token("wrong", &tok).is_none());
    }

    #[test]
    fn test_ssrf_guard() {
        assert!(assert_safe_media_source_url("https://media.tenor.com/abc.gif").is_ok());
        assert!(assert_safe_media_source_url("http://127.0.0.1:9090/secret").is_err());
        assert!(assert_safe_media_source_url("http://10.0.0.8/admin").is_err());
        assert!(assert_safe_media_source_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn test_schedule_window_normal_and_midnight() {
        assert_eq!(parse_time_to_minutes("09:30"), Some(570));
        assert_eq!(parse_time_to_minutes("25:00"), None);
        // 2026-06-15T18:00:00Z == 14:00 AST (Monday = 1)
        let dt = chrono::Utc.with_ymd_and_hms(2026, 6, 15, 18, 0, 0).unwrap();
        assert!(is_within_schedule_window("13:00", "16:00", &[1], dt));
        assert!(!is_within_schedule_window("15:00", "16:00", &[1], dt));
        // Midnight crossing: 2026-06-16T05:00:00Z == 01:00 AST Tuesday -> belongs to Monday 22:00-02:00
        let late = chrono::Utc.with_ymd_and_hms(2026, 6, 16, 5, 0, 0).unwrap();
        assert!(is_within_schedule_window("22:00", "02:00", &[1], late));
    }

    #[test]
    fn test_cookie_parser_formats() {
        let json_ck = r#"[{"name":"sessionid","value":"abc","domain":".tiktok.com"}]"#;
        let parsed = parse_cookies_input(json_ck, ".tiktok.com").unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(summarize_cookies_meta(&parsed).has_session_id);

        let hdr = "Cookie: sessionid=xyz; ttwid=12345";
        let parsed2 = parse_cookies_input(hdr, ".tiktok.com").unwrap();
        let meta = summarize_cookies_meta(&parsed2);
        assert!(meta.has_session_id);
        assert!(meta.has_ttwid);
    }

    #[test]
    fn test_load_real_production_configs_losslessly() {
        let root = std::path::PathBuf::from("/home/hades/Proyectos/Projecto-9x");
        if !root.join("config.json").exists() {
            return;
        }
        let paths = AppPaths::new(&root);
        let store = AccountStore::load(paths.clone()).expect("load live config.json");
        let cfg = store.snapshot();
        assert_eq!(cfg.port, 9090);
        assert!(!cfg.accounts.is_empty());

        let analytics = LiveAnalyticsStore::load(paths.live_analytics_json.clone())
            .expect("load live_analytics.json");
        assert!(!analytics.list_sessions().is_empty());

        let safety = SafetyMonitor::load(paths.safety_state_json.clone())
            .expect("load safety_state.json");
        assert!(!safety.snapshot().by_account.is_empty());
    }
}
