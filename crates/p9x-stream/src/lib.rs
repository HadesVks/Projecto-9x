//! Multi-slot FFmpeg/VAAPI restreamer, real-time PCM16 audio mixer, 24/7 channel monitor,
//! and native Rust YouTube/Dailymotion scrapers & analytics store.

pub mod audio_mixer;
pub mod channel_monitor;
pub mod dailymotion;
pub mod engine;
pub mod youtube_analytics;
pub mod youtube_scraper;

pub use audio_mixer::{
    BYTES_PER_TICK, LiveAudioMixer, SAMPLE_RATE, mix_pcm16_frame, read_wav_pcm16, sfx_duck_gain,
    soft_clip_i16,
};
pub use channel_monitor::{ChannelMonitor, MonitorRuntime, MonitorWithRuntime};
pub use dailymotion::{
    DM_API_V2_BASE, DailymotionScraper, DailymotionSearchReport, DailymotionSearchStatus,
    DailymotionVideo, extract_dailymotion_id,
};
pub use engine::{
    DANCE_PARTY_STYLES, DanceFeedControl, DirectRtmpHooks, PolicyCheckResult, StreamConfig,
    StreamManager, StreamPlatformHooks, StreamStats, StreamSummary, build_ffmpeg_args,
    resolve_dance_style, validate_tiktok_policy_compliance,
};
pub use youtube_analytics::{
    YouTubeAnalyticsConfig, YouTubeAnalyticsSnapshot, YouTubeAnalyticsStore,
    YouTubeAnalyticsTotals, YouTubeChannelMetrics, compute_and_save_auto_tune, detect_franchise,
    detect_template,
};
pub use youtube_scraper::{
    ChannelProbeOutcome, DiscoveryResponse, YouTubeDiscoveryMetricsSnapshot,
    YouTubeDiscoveryService, YouTubeLiveItem, extract_channel_id_from_html,
    extract_channel_id_from_target, extract_youtube_target, parse_youtube_atom_entries,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_extract_youtube_target_variants() {
        assert_eq!(
            extract_youtube_target("@ibai").as_deref(),
            Some("https://www.youtube.com/@ibai/live")
        );
        assert_eq!(
            extract_youtube_target("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_youtube_target("https://www.youtube.com/live/dQw4w9WgXcQ").as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_youtube_target("UC_x5XG1OV2P6uZZ5FSM9Ttw").as_deref(),
            Some("https://www.youtube.com/channel/UC_x5XG1OV2P6uZZ5FSM9Ttw/live")
        );
        assert!(extract_youtube_target("https://evil.example/watch?v=dQw4w9WgXcQ").is_none());
    }

    #[test]
    fn test_extract_dailymotion_id() {
        assert_eq!(
            extract_dailymotion_id("https://www.dailymotion.com/video/xbeu9mm").as_deref(),
            Some("xbeu9mm")
        );
        assert_eq!(
            extract_dailymotion_id("https://dai.ly/xc0xrt2").as_deref(),
            Some("xc0xrt2")
        );
        assert_eq!(extract_dailymotion_id("xbeu9mm").as_deref(), Some("xbeu9mm"));
        assert!(extract_dailymotion_id("not-an-id").is_none());
    }

    #[test]
    fn test_audio_mixer_soft_clip_and_mix() {
        assert_eq!(soft_clip_i16(10_000.0), 10_000);
        assert!(soft_clip_i16(100_000.0) > 26_214);
        assert!(soft_clip_i16(-100_000.0) < -26_214);

        let bgm = 1000i16.to_le_bytes().repeat(4);
        let sfx = 2000i16.to_le_bytes().repeat(4);
        let mut out = vec![0u8; 8];
        mix_pcm16_frame(&bgm, 0.5, &[(&sfx, 1.0)], &mut out);
        let s0 = i16::from_le_bytes([out[0], out[1]]);
        assert_eq!(s0, 2500);
    }

    #[test]
    fn test_ffmpeg_builder_vaapi_and_software() {
        let vaapi_args = build_ffmpeg_args(
            "pipe:0",
            "rtmp://127.0.0.1:19350/stage/key",
            "vertical_blur",
            "1080p30",
            true,
            None,
        );
        assert!(vaapi_args.contains(&"h264_vaapi".to_string()));
        assert!(vaapi_args.contains(&"/dev/dri/renderD128".to_string()));

        let sw_args = build_ffmpeg_args(
            "pipe:0",
            "rtmp://a.rtmp.youtube.com/live2/key",
            "vertical_crop",
            "720p30",
            false,
            None,
        );
        assert!(sw_args.contains(&"libx264".to_string()));
        assert!(sw_args.contains(&"2500k".to_string()));
    }

    #[test]
    fn test_policy_compliance() {
        assert!(validate_tiktok_policy_compliance("Directo Gaming en Vivo", "dance_party").allowed);
        assert!(!validate_tiktok_policy_compliance("Free Money Casino 18+", "restream").allowed);
    }

    #[test]
    fn test_load_real_youtube_analytics_cache() {
        let p = PathBuf::from("/home/hades/Proyectos/Projecto-9x/data/youtube_analytics_cache.json");
        if !p.exists() {
            return;
        }
        let store = YouTubeAnalyticsStore::new(p, 3600.0);
        let snap = store.load_cached().expect("load youtube_analytics_cache.json");
        assert!(snap.ok);
        assert!(!snap.channels.is_empty());
    }
}
