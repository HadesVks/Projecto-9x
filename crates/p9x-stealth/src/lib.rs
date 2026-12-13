//! Anti-detect HTTP client + direct Chrome DevTools Protocol (CDP) automation
//! for TikTok Studio, TikTok Warm-Up, YouTube Studio, and Google Flow.

pub use p9x_core;

pub mod cdp;
pub mod google_flow;
pub mod http;
pub mod tiktok_uploader;
pub mod tiktok_warmup;
pub mod youtube_uploader;

pub use cdp::{
    CdpBrowserOptions, CdpCookieParam, CdpError, CdpEvent, CdpIncoming, CdpRequest, CdpTab,
    StealthBrowser, find_chrome_binary, normalize_same_site,
};
pub use google_flow::{
    FlowClipSpec, FlowGenerationSummary, FlowPlan, FlowProbeResult, GoogleFlowCliArgs,
    create_safe_anchor, detect_blocker_from_page, download_batch, download_latest, generate_clips,
    load_flow_cookies, normalize_clip, probe_flow,
};
pub use http::{
    ChromeHttpProfile, StealthHttpClient, StealthHttpConfig, cookies_to_header, http_get,
    http_post_json, random_chrome_profile,
};
pub use tiktok_uploader::{
    TikTokCheckResult, TikTokCookieLoadResult, TikTokInspectResult, TikTokStudioPost,
    TikTokUploadOptions, TikTokUploadResult, TikTokUploaderCliArgs, TikTokVisibility,
    browser_tz_locale_for_cookies, check_upload_session, inspect_studio_posts,
    load_tiktok_cookies, parse_tiktok_cookies_str, sanitize_caption_for_tiktok,
    upload_video_to_tiktok,
};
pub use tiktok_warmup::{
    DwellBucket, IntensityProfile, MouseTracker, WarmupCliArgs, WarmupConfig, WarmupIntensity,
    WarmupResult, compute_bezier_path, compute_wheel_deltas, normalize_niche, run_warmup,
    sample_human_dwell,
};
pub use youtube_uploader::{
    YouTubeCheckResult, YouTubePrivacy, YouTubeUploadOptions, YouTubeUploadResult,
    YouTubeUploaderCliArgs, check_youtube_session, extract_youtube_video_id, load_youtube_cookies,
    parse_youtube_cookies_str, sanitize_youtube_description, sanitize_youtube_title,
    upload_video_to_youtube,
};
