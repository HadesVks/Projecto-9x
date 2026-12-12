use std::path::{Path, PathBuf};

/// Canonical filesystem layout for Projecto-9x.
/// Mirrors `tiktok/Libs/app_paths.py` and root Node.js path constants.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root: PathBuf,
    pub config_json: PathBuf,
    pub live_analytics_json: PathBuf,
    pub roblox_bridge_config_json: PathBuf,
    pub roblox_links_json: PathBuf,
    pub data_dir: PathBuf,
    pub safety_state_json: PathBuf,
    pub warmup_state_json: PathBuf,
    pub cdrama_series_queue_json: PathBuf,
    pub cdrama_history_json: PathBuf,
    pub vtuber_flow_plan_json: PathBuf,
    pub youtube_analytics_cache_json: PathBuf,
    pub voice_studio_out_dir: PathBuf,
    pub tiktok_dir: PathBuf,
    pub tiktok_accounts_dir: PathBuf,
    pub tiktok_legacy_cookies_json: PathBuf,
    pub tiktok_logs_dir: PathBuf,
    pub rapidapi_quota_json: PathBuf,
    pub dance_party_dir: PathBuf,
    pub dance_music_dir: PathBuf,
    pub dance_gifts_dir: PathBuf,
    pub vtuber_profiles_dir: PathBuf,
    pub alerts_dir: PathBuf,
    pub alerts_gifs_dir: PathBuf,
    pub alerts_sounds_dir: PathBuf,
    pub alerts_tts_dir: PathBuf,
    pub alerts_cache_dir: PathBuf,
    pub public_dir: PathBuf,
    pub remotion_studio_dir: PathBuf,
    pub clips_out_dir: PathBuf,
    pub kids_shorts_base_dir: PathBuf,
}

impl AppPaths {
    pub fn new(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        let data_dir = root.join("data");
        let tiktok_dir = root.join("tiktok");
        let tiktok_logs_dir = tiktok_dir.join("logs");
        let dance_party_dir = root.join("dance_party");
        let alerts_dir = root.join("alerts");
        let kids_shorts_base_dir = std::env::var("P9X_KIDS_SHORTS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/home/hades/youtube_shorts_basura"));

        Self {
            config_json: root.join("config.json"),
            live_analytics_json: root.join("live_analytics.json"),
            roblox_bridge_config_json: root.join("roblox_bridge_config.json"),
            roblox_links_json: root.join("roblox_links.json"),
            safety_state_json: data_dir.join("safety_state.json"),
            warmup_state_json: data_dir.join("warmup_state.json"),
            cdrama_series_queue_json: data_dir.join("cdrama_series_queue.json"),
            cdrama_history_json: data_dir.join("cdrama_history.json"),
            vtuber_flow_plan_json: data_dir.join("vtuber_flow_plan.json"),
            youtube_analytics_cache_json: data_dir.join("youtube_analytics_cache.json"),
            voice_studio_out_dir: data_dir.join("voice_studio_out"),
            tiktok_accounts_dir: tiktok_dir.join("accounts"),
            tiktok_legacy_cookies_json: tiktok_dir.join("cookies").join("tiktok_cookies.json"),
            rapidapi_quota_json: tiktok_logs_dir.join("rapidapi_quota.json"),
            dance_music_dir: dance_party_dir.join("music"),
            dance_gifts_dir: dance_party_dir.join("assets").join("gifts"),
            vtuber_profiles_dir: dance_party_dir.join("vtuber_profiles"),
            alerts_gifs_dir: alerts_dir.join("gifs"),
            alerts_sounds_dir: alerts_dir.join("sounds"),
            alerts_tts_dir: alerts_dir.join("tts_cache"),
            alerts_cache_dir: alerts_dir.join("cache"),
            public_dir: root.join("public"),
            remotion_studio_dir: root.join("remotion_studio"),
            clips_out_dir: root.join("clips_out"),
            kids_shorts_base_dir,
            data_dir,
            tiktok_dir,
            tiktok_logs_dir,
            dance_party_dir,
            alerts_dir,
            root,
        }
    }

    /// Resolve project root from `P9X_ROOT`, or current working directory.
    pub fn from_env() -> Self {
        let root = std::env::var("P9X_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            });
        Self::new(root)
    }

    pub fn ensure_runtime_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.data_dir,
            &self.voice_studio_out_dir,
            &self.tiktok_accounts_dir,
            &self.tiktok_logs_dir,
            &self.vtuber_profiles_dir,
            &self.alerts_gifs_dir,
            &self.alerts_sounds_dir,
            &self.alerts_tts_dir,
            &self.alerts_cache_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn account_cookies_path(&self, account_id: &str) -> PathBuf {
        self.tiktok_accounts_dir.join(account_id).join("cookies.json")
    }
}
