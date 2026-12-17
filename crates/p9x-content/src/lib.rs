//! Content production & distribution engines for Projecto-9x:
//! - `suspense`: multi-signal acoustic/pacing/narrative suspense & epic-moment analyzer
//! - `clip_dub_sfx`: Spanish neural auto-dubbing, procedural SFX pack, loudness normalization & dynamic ASS
//! - `story`: exclusive TikTok gaming stories/mysteries video generator
//! - `cdrama`: C-Drama / series queue, subtitle parsing, FFmpeg vertical assembly & hybrid Remotion overlays
//! - `remotion_ai_engine` & `remotion_bridge`: Rust-orchestrated Remotion AI Studio Shorts pipeline
//! - `facebook`: Meta Graph API v25.0 Facebook Reels publishing & autopilot scheduler
//! - `kids_shorts`: YouTube Kids Shorts OAuth2 PKCE, Zendriver fallback cookies, gallery & scheduler
//! - `growth`: Growth Studio 9:16 clip factory, AI viral copy, funnel sync & state persistence

pub mod cdrama;
pub mod clip_dub_sfx;
pub mod facebook;
pub mod growth;
pub mod kids_shorts;
pub mod remotion_ai_engine;
pub mod remotion_bridge;
pub mod story;
pub mod suspense;
pub mod youtube_publisher;

pub use cdrama::{
    CdramaEngine, CdramaHistoryFile, CdramaIngestRequest, CdramaQueueFile, CdramaRenderOptions,
    CdramaRenderResult, CdramaSeries,
};
pub use clip_dub_sfx::{
    ClipDubSfxOptions, ClipDubSfxResult, DEFAULT_DUB_VOICE, SfxPack, TranscriptSegment,
    build_dub_mix_filtergraph, build_dynamic_ass, build_final_audio_mix_filtergraph,
    detect_impact_moments, ensure_sfx_pack, normalize_dub_voice, process_clip,
};
pub use facebook::{
    FacebookCampaign, FacebookPageInfo, FacebookPublishRecord, FacebookPublishResult,
    FacebookReelsStateFile, FacebookReelsStudio, FacebookTokenInfo, MetaAppSummary,
    discover_facebook_pages, exchange_for_long_lived_user_token, inspect_facebook_token,
    publish_facebook_reel, verify_facebook_page,
};
pub use growth::{
    ClipRenderJob, ClipRenderRequest, ClipSearchProvider, GrowthActivityLog, GrowthClip,
    GrowthStudio, PublishHistoryEntry, StorageStatus, TikTokClipPack, TikTokUploadProvider,
    build_clean_tiktok_upload_payload, build_fallback_tiktok_pack, build_vertical_clip_filtergraph,
    compute_growth_analytics, compute_next_run_at, extract_youtube_video_id,
    format_funnel_banner_text, generate_tiktok_clip_pack_ai, is_within_active_hours,
    looks_corrupted_or_spanglish, niche_default_topics, sanitize_tiktok_caption_text,
    sanitize_tiktok_hashtags, scrub_bot_tells, strip_non_bmp_for_drawtext,
};
pub use kids_shorts::{
    KIDS_SHORTS_CHANNELS, KIDS_SHORTS_DEFAULT_BASE_DIR, KIDS_SHORTS_TEMPLATES, KidsShortsBridge,
    KidsShortsSettings, KidsVideoItem, ScheduleSlot, YouTubeZendriverHook, default_kids_schedule,
};
pub use youtube_publisher::{
    YouTubePublishRequest, YouTubePublisherConfig, publish_video_resumable,
};
pub use p9x_core;
pub use remotion_ai_engine::{
    RemotionAiEngine, RemotionJobSpec, RemotionProductionRequest, RemotionProductionResult,
    RemotionProgress, RemotionQaAudit, WhisperWord, align_script_words_to_whisper,
    build_bgm_ducking_filtergraph, evaluate_tts_quality, generate_procedural_bgm_wav,
    parse_json_robust, render_suspense_pack_overlays, sanitize_spanish,
};
pub use remotion_bridge::{
    RemotionBridgeState, RemotionJobState, RemotionSkillInfo, RemotionStudioBridge,
};
pub use story::{
    StoryHistoryEntry, StoryItem, StoryPalette, StoryRenderResult, SubtitleChunk, SubtitleWord,
    build_story_audio_mix_filtergraph, build_subtitle_chunks, curated_story_bank,
    load_story_history, palette_for_game, pick_story, render_story_video, save_story_history,
};
pub use suspense::{
    AudioDramaPoint, NarrativeScore, PacingAnalysis, SubtitleEntry, SuspensePart, WindowScore,
    analyze_audio_drama_curve, analyze_speech_pacing, clean_quote, compute_audio_drama_from_pcm,
    compute_avg_suspense_score, enrich_moments_with_llm, extract_epic_moments,
    extract_power_words, is_clean_human_copy, normalize_mode, normalize_moment_type,
    normalize_render_engine, normalize_suspense_level, score_cliffhanger_line,
    score_narrative_text, score_window, segment_story_arc, select_climax_window,
};
