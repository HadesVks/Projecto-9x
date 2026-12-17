//! Interactive engines for Projecto-9x:
//! - [`alerts`]: Real-time alert queue, GIF/sound media store, rule matcher, FFmpeg burn-in RGBA feeder, and SSE/event hub.
//! - [`roblox`]: Roblox live bridge, lossless config/links stores, 4-tier gift-to-action engine, VIP/chat queues, long-polling, avatar RGBA cache, and Streamlabs Socket.IO client.
//! - [`tts_cohost`]: AI TTS co-host engine with local LLM reply generation, Kokoro/Qwen3 TTS synthesis, priority queue, and stream audio mixing hooks.
//! - [`warmup`]: TikTok account warmup scheduler/orchestrator with active hours, daily quotas, captcha/auth cooldowns, and VPN/direct runner dispatch.

pub mod alerts;
pub mod roblox;
pub mod tts_cohost;
pub mod warmup;

pub use alerts::{
    ActiveAlert, AlertChatItem, AlertEngine, AlertFeeder, AlertGif, AlertGifRef, AlertListenerInfo,
    AlertRule, AlertStatusSnapshot, AlertTriggerOutcome, BurnInSpec, IncomingChatMessage,
    OnlineGifResult, OverlayPublicConfig, RgbaFrameBundle, SoundAsset, TikTokLiveEvent,
    detect_image_extension, extract_user_avatar_url, format_alert_caption, match_rule,
    sanitize_basename,
};
pub use p9x_core;
pub use roblox::{
    AvatarRgbaResponse, DANCE_MUSIC_STYLES, DanceMusicStyle, EXPULSION_EFFECTS, GiftDonationInput,
    LIKE_MILESTONE_STEP, RobloxBridge, RobloxBridgeConfig, RobloxChatDispatcher,
    RobloxChatMetricsSnapshot, RobloxChatSessionTelemetry, RobloxDonorState, RobloxIdentity,
    RobloxLinkEntry, RobloxVerifyResult, SkinRatingSummary, StatueOwner, TrackAudioMeta,
    convert_image_to_rgba64, normalize_camera_preset, normalize_chat_trigger_mode,
    normalize_music_style, normalize_roblox_sound_id, normalize_roblox_username,
    normalize_stage_mode, parse_roblox_link_command, parse_skin_vote, sanitize_fallback_roblox_name,
    track_audio_meta,
};
pub use tts_cohost::{
    LiveTtsCoHost, StreamContextProvider, TtsHealthCache, TtsSpeakJob, TtsSpeakRecord,
    TtsStateSnapshot, TtsSynthResult, clean_ai_output, clean_spoken_text, has_blocked_word,
    render_tts_template,
};
pub use warmup::{
    ActiveWarmupSession, IntensityPreset, WarmupAccountState, WarmupBusyChecker,
    WarmupCommandOutput, WarmupEngine, WarmupLogEntry, WarmupRunResult, WarmupRunner,
    WarmupStateFile, intensity_preset, is_valid_intensity, is_valid_niche, is_within_active_hours,
    jitter_count, local_date_key_at, normalize_niche, parse_last_json_line, randomize_duration_sec,
};
