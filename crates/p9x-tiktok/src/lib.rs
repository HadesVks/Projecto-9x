//! Native Rust TikTok LIVE engine for Projecto-9x:
//! - `log_encrypt`: Byte-accurate SBOX0/SBOX1 + rotl32 + XOR + pako-gzip desktop log cipher
//! - `domain_routing`: TNC domain discovery, IDC host routing, and Webcast NTP sync
//! - `device_gen`: Desktop LIVE Studio fingerprint & `/service/2/desktop/device_register/`
//! - `signers`: RapidAPI `x-khronos`/`x-ladon`/`x-argus` signers + Passport MD5/XOR5 + `x-ss-stub`
//! - `xframe_sign`: `XFrameSign` SEI batch signer with shared in-memory + disk cache
//! - `streamlabs`: Headless Streamlabs PKCE OAuth & Go-Live REST client
//! - `sei_proxy`: Pure-Rust FLV demux/mux + H.264/HEVC SEI NALU 100 injection proxy (`bytes::BytesMut`)
//! - `headless`: Headless TikTok LIVE Studio Webcast API client (`TikTokStreamClient`)
//! - `manager`: Multi-account room/proxy/heartbeat/safety manager + `p9x-vpnd` CLI dispatcher
//! - `webcast`: Native Rust TikTok Webcast Live Listener (WebSocket + `prost` Protobuf decoders)

pub mod device_gen;
pub mod domain_routing;
pub mod headless;
pub mod log_encrypt;
pub mod manager;
pub mod sei_proxy;
pub mod signers;
pub mod streamlabs;
pub mod webcast;
pub mod xframe_sign;

pub use device_gen::{
    DesktopFingerprint, MIN_LIVE_STUDIO_VERSION, build_live_studio_browser_version,
    fetch_live_studio_latest_version, generate_desktop_fingerprint,
    generate_private_pc_identifiers, generate_random_mac, register_desktop_device_identifiers,
};
pub use domain_routing::{
    attach_webcast_ntp_t0, build_common_headers, build_endpoint, canonicalize_tiktok_host,
    get_synced_unix_seconds, resolve_api_host_candidates, resolve_host, resolve_webcast_base_url,
    resolve_webcast_host_candidates, update_ntp_from_headers,
};
pub use headless::{CreateStreamParams, RoomInfoState, TikTokStreamClient, WebcastError};
pub use log_encrypt::{
    BLOCK_SIZE, DEFAULT_LOG_ENCRYPT_KEY, log_decrypt, log_encrypt, log_encrypt_default,
};
pub use manager::{
    CreateRoomRequest, DaemonSessionParams, LiveGoalSubgoal, PublicProfileStats, TikTokManager,
    compute_heartbeat_interval_sec, fetch_public_profile_stats, get_or_register_device_identity,
};
pub use sei_proxy::{
    FlvDemuxer, FlvTag, LocalSeiSigner, SeiKind, SeiProxyConfig, SeiProxyHandle, SeiSignerParams,
    SeiStreamStats, StudioSeiPacer, bind_tcp_flv_sei_proxy, build_h264_sei100, build_hevc_sei100,
    escape_rbsp, inject_flv_stream, inject_sei_into_tag, spawn_sei_proxy,
};
pub use signers::{
    SignatureHeaders, SignerConfig, TikTokSigners, apply_passport_sdk_signature, make_x_ss_stub,
    passport_sdk_signature, passport_xor5_qs,
};
pub use streamlabs::{
    PkcePair, StreamlabsCategory, StreamlabsClient, StreamlabsEndResult, StreamlabsError,
    StreamlabsStartResult, StreamlabsVerifyResult, exchange_code_for_token,
    extract_code_from_input, generate_pkce_pair, load_token_from_file,
};
pub use webcast::{
    PushFrame, RoomEventDeduplicator, RoomEventOutcome, RoomEventProcessor, WebcastConnectOptions,
    WebcastConnection, WebcastEvent, WebcastResponse, WebcastUser, connect_webcast,
    decode_push_frame, decode_webcast_message, fetch_im_initial, fetch_room_id,
};
pub use xframe_sign::{FrameSignBatchItem, FrameSignResult, XFrameSign};
