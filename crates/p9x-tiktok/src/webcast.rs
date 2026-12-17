//! Native Rust TikTok Webcast Live Listener (replaces Node `tiktok-live-connector`).
//!
//! Fetches room info + Webcast IM push URL, connects over `tokio-tungstenite`,
//! decompresses gzipped `PushFrame` payloads, decodes TikTok Protobuf frames
//! (chat, gift, like, follow, share, room user count, join, stream end),
//! sends Webcast ACK frames, and broadcasts structured `WebcastEvent` items.

use flate2::read::GzDecoder;
use futures_util::{SinkExt, StreamExt};
use p9x_core::{RapidApiBudgetPolicy, RapidApiQuotaStore, SignerOperation, SignerPriority};
use prost::Message as ProstMessage;
use regex::Regex;
use reqwest::header::{COOKIE, HeaderMap, HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, watch};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const WEBCAST_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";

// ---------------------------------------------------------------------------
// TikTok Webcast Protobuf Wire Types (`prost`)
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, ProstMessage)]
pub struct PushHeader {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(string, tag = "2")]
    pub value: String,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct PushFrame {
    #[prost(uint64, tag = "1")]
    pub seq_id: u64,
    #[prost(uint64, tag = "2")]
    pub log_id: u64,
    #[prost(uint64, tag = "3")]
    pub service: u64,
    #[prost(uint64, tag = "4")]
    pub method: u64,
    #[prost(message, repeated, tag = "5")]
    pub headers: Vec<PushHeader>,
    #[prost(string, tag = "6")]
    pub payload_encoding: String,
    #[prost(string, tag = "7")]
    pub payload_type: String,
    #[prost(bytes = "vec", tag = "8")]
    pub payload: Vec<u8>,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct WebcastEnvelopeMessage {
    #[prost(string, tag = "1")]
    pub method: String,
    #[prost(bytes = "vec", tag = "2")]
    pub payload: Vec<u8>,
    #[prost(int64, tag = "3")]
    pub msg_id: i64,
    #[prost(int32, tag = "4")]
    pub msg_type: i32,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct WebcastResponse {
    #[prost(message, repeated, tag = "1")]
    pub messages: Vec<WebcastEnvelopeMessage>,
    #[prost(string, tag = "2")]
    pub cursor: String,
    #[prost(int64, tag = "3")]
    pub fetch_interval: i64,
    #[prost(int64, tag = "4")]
    pub now: i64,
    #[prost(string, tag = "5")]
    pub internal_ext: String,
    #[prost(int32, tag = "6")]
    pub fetch_type: i32,
    #[prost(map = "string, string", tag = "7")]
    pub route_params: std::collections::HashMap<String, String>,
    #[prost(int64, tag = "8")]
    pub heartbeat_duration: i64,
    #[prost(bool, tag = "9")]
    pub need_ack: bool,
    #[prost(string, tag = "10")]
    pub push_server: String,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoCommon {
    #[prost(string, tag = "1")]
    pub method: String,
    #[prost(int64, tag = "2")]
    pub msg_id: i64,
    #[prost(int64, tag = "3")]
    pub room_id: i64,
    #[prost(int64, tag = "4")]
    pub create_time: i64,
    #[prost(string, tag = "8")]
    pub display_text: String,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoImage {
    #[prost(string, repeated, tag = "1")]
    pub url_list: Vec<String>,
    #[prost(string, tag = "2")]
    pub uri: String,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoUser {
    #[prost(int64, tag = "1")]
    pub user_id: i64,
    #[prost(string, tag = "3")]
    pub nickname: String,
    #[prost(message, optional, tag = "9")]
    pub avatar_thumb: Option<ProtoImage>,
    #[prost(string, tag = "38")]
    pub unique_id: String,
    #[prost(string, tag = "46")]
    pub sec_uid: String,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoChatMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<ProtoCommon>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<ProtoUser>,
    #[prost(string, tag = "3")]
    pub content: String,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoGiftStruct {
    #[prost(message, optional, tag = "2")]
    pub image: Option<ProtoImage>,
    #[prost(string, tag = "3")]
    pub describe: String,
    #[prost(int64, tag = "5")]
    pub id: i64,
    #[prost(int32, tag = "12")]
    pub diamond_count: i32,
    #[prost(string, tag = "16")]
    pub name: String,
    #[prost(int32, tag = "22")]
    pub gift_type: i32,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoGiftMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<ProtoCommon>,
    #[prost(int64, tag = "2")]
    pub gift_id: i64,
    #[prost(int32, tag = "5")]
    pub repeat_count: i32,
    #[prost(int32, tag = "6")]
    pub combo_count: i32,
    #[prost(message, optional, tag = "7")]
    pub user: Option<ProtoUser>,
    #[prost(int32, tag = "9")]
    pub repeat_end: i32,
    #[prost(int64, tag = "11")]
    pub group_id: i64,
    #[prost(message, optional, tag = "15")]
    pub gift: Option<ProtoGiftStruct>,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoLikeMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<ProtoCommon>,
    #[prost(int64, tag = "2")]
    pub count: i64,
    #[prost(int64, tag = "3")]
    pub total: i64,
    #[prost(message, optional, tag = "5")]
    pub user: Option<ProtoUser>,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoSocialMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<ProtoCommon>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<ProtoUser>,
    #[prost(int64, tag = "3")]
    pub share_type: i64,
    #[prost(int64, tag = "4")]
    pub action: i64,
    #[prost(int64, tag = "6")]
    pub follow_count: i64,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoMemberMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<ProtoCommon>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<ProtoUser>,
    #[prost(int64, tag = "3")]
    pub member_count: i64,
    #[prost(int64, tag = "10")]
    pub action_id: i64,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoRoomUserSeqMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<ProtoCommon>,
    #[prost(int64, tag = "3")]
    pub total: i64,
    #[prost(int64, tag = "7")]
    pub total_user: i64,
}

#[derive(Clone, PartialEq, ProstMessage)]
pub struct ProtoControlMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<ProtoCommon>,
    #[prost(int32, tag = "2")]
    pub action: i32,
}

// ---------------------------------------------------------------------------
// High-level Structured Webcast Events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebcastUser {
    pub user_id: String,
    pub unique_id: String,
    pub nickname: String,
    pub sec_uid: String,
    pub profile_picture_url: String,
}

impl From<ProtoUser> for WebcastUser {
    fn from(u: ProtoUser) -> Self {
        let pic = u
            .avatar_thumb
            .and_then(|img| img.url_list.into_iter().next())
            .unwrap_or_default();
        Self {
            user_id: u.user_id.to_string(),
            unique_id: u.unique_id,
            nickname: u.nickname,
            sec_uid: u.sec_uid,
            profile_picture_url: pic,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WebcastEvent {
    Connected {
        room_id: String,
    },
    Reconnecting {
        attempt: u32,
        reason: String,
    },
    Disconnected {
        reason: String,
    },
    Error {
        message: String,
    },
    StreamEnd {
        room_id: String,
    },
    RoomUser {
        viewer_count: i64,
        total_user: i64,
    },
    Member {
        #[serde(default)]
        msg_id: String,
        user: WebcastUser,
        member_count: i64,
    },
    Like {
        #[serde(default)]
        msg_id: String,
        user: WebcastUser,
        like_count: i64,
        total_like_count: i64,
    },
    Follow {
        #[serde(default)]
        msg_id: String,
        user: WebcastUser,
        follow_count: i64,
    },
    Share {
        #[serde(default)]
        msg_id: String,
        user: WebcastUser,
    },
    Gift {
        #[serde(default)]
        msg_id: String,
        #[serde(default)]
        group_id: String,
        user: WebcastUser,
        gift_id: i64,
        gift_name: String,
        diamond_count: i32,
        repeat_count: i32,
        repeat_end: bool,
        gift_type: i32,
        gift_picture_url: String,
    },
    Chat {
        msg_id: String,
        user: WebcastUser,
        comment: String,
    },
}

// ---------------------------------------------------------------------------
// Decoding helpers
// ---------------------------------------------------------------------------

pub fn decompress_push_payload(frame: &PushFrame) -> Result<Vec<u8>, String> {
    let is_gzip_header = frame.headers.iter().any(|h| {
        h.key.eq_ignore_ascii_case("compress_type") && h.value.eq_ignore_ascii_case("gzip")
    });
    let has_gzip_magic = frame.payload.len() >= 2 && frame.payload[0] == 0x1F && frame.payload[1] == 0x8B;
    if is_gzip_header || has_gzip_magic {
        let mut decoder = GzDecoder::new(&frame.payload[..]);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip decompress failed: {e}"))?;
        Ok(out)
    } else {
        Ok(frame.payload.clone())
    }
}

pub fn build_ack_frame(log_id: u64, internal_ext: &str) -> Vec<u8> {
    let ack = PushFrame {
        seq_id: 0,
        log_id,
        service: 0,
        method: 0,
        headers: Vec::new(),
        payload_encoding: String::new(),
        payload_type: "ack".to_string(),
        payload: internal_ext.as_bytes().to_vec(),
    };
    ack.encode_to_vec()
}

/// Encode a `WebcastResponse` into Protobuf bytes (helper for offline fixtures/tests).
pub fn encode_webcast_response(resp: &WebcastResponse) -> Vec<u8> {
    resp.encode_to_vec()
}

/// Encode a `WebcastEnvelopeMessage` payload from any `prost::Message` (helper for offline fixtures/tests).
pub fn encode_proto_envelope(method: &str, msg_id: i64, payload: Vec<u8>) -> WebcastEnvelopeMessage {
    WebcastEnvelopeMessage {
        method: method.to_string(),
        payload,
        msg_id,
        msg_type: 1,
    }
}

/// Build an encoded Chat/Gift/RoomUser/PushFrame fixture without requiring `prost`/`flate2` in downstream tests.
pub fn encode_gzip_push_frame(messages: Vec<WebcastEnvelopeMessage>, log_id: u64, need_ack: bool) -> Vec<u8> {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;
    let resp = WebcastResponse {
        messages,
        cursor: "c1".into(),
        fetch_interval: 1000,
        now: 1700000000,
        internal_ext: "ext".into(),
        fetch_type: 1,
        route_params: Default::default(),
        heartbeat_duration: 10,
        need_ack,
        push_server: String::new(),
    };
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    let _ = gz.write_all(&resp.encode_to_vec());
    let compressed = gz.finish().unwrap_or_default();
    PushFrame {
        seq_id: 1,
        log_id,
        service: 0,
        method: 0,
        headers: vec![PushHeader {
            key: "compress_type".into(),
            value: "gzip".into(),
        }],
        payload_encoding: "pb".into(),
        payload_type: "msg".into(),
        payload: compressed,
    }
    .encode_to_vec()
}

/// Encode a `ProtoChatMessage`, `ProtoGiftMessage`, or `ProtoRoomUserSeqMessage` to bytes.
pub fn encode_proto_chat(msg: &ProtoChatMessage) -> Vec<u8> {
    msg.encode_to_vec()
}

pub fn encode_proto_gift(msg: &ProtoGiftMessage) -> Vec<u8> {
    msg.encode_to_vec()
}

pub fn encode_proto_room_user(msg: &ProtoRoomUserSeqMessage) -> Vec<u8> {
    msg.encode_to_vec()
}

/// Accept a single WebSocket client on `stream`, send `frame`, and hold open until client closes.
pub async fn serve_mock_ws_session(stream: tokio::net::TcpStream, frame: Vec<u8>) {
    if let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await {
        let _ = ws.send(WsMessage::Binary(frame.into())).await;
        while let Some(Ok(msg)) = ws.next().await {
            if matches!(msg, WsMessage::Close(_)) {
                break;
            }
        }
    }
}

fn extract_msg_id(common: Option<&ProtoCommon>, envelope_msg_id: i64) -> String {
    if let Some(c) = common
        && c.msg_id > 0
    {
        return c.msg_id.to_string();
    }
    if envelope_msg_id > 0 {
        envelope_msg_id.to_string()
    } else {
        String::new()
    }
}

pub fn decode_webcast_message(msg: &WebcastEnvelopeMessage, room_id: &str) -> Option<WebcastEvent> {
    match msg.method.as_str() {
        "WebcastChatMessage" => {
            let m = ProtoChatMessage::decode(&msg.payload[..]).ok()?;
            let msg_id = extract_msg_id(m.common.as_ref(), msg.msg_id);
            Some(WebcastEvent::Chat {
                msg_id,
                user: m.user.map(Into::into).unwrap_or_default(),
                comment: m.content,
            })
        }
        "WebcastGiftMessage" => {
            let m = ProtoGiftMessage::decode(&msg.payload[..]).ok()?;
            let msg_id = extract_msg_id(m.common.as_ref(), msg.msg_id);
            let (gift_struct_id, gift_name, diamond_count, gift_type, gift_pic) = match m.gift {
                Some(g) => (
                    g.id,
                    g.name,
                    g.diamond_count,
                    g.gift_type,
                    g.image
                        .and_then(|i| i.url_list.into_iter().next())
                        .unwrap_or_default(),
                ),
                None => (0, String::new(), 0, 0, String::new()),
            };
            let gift_id = if m.gift_id > 0 { m.gift_id } else { gift_struct_id };
            let repeat_count = if m.repeat_count > 0 {
                m.repeat_count
            } else {
                m.combo_count.max(1)
            };
            let group_id = if m.group_id > 0 {
                m.group_id.to_string()
            } else {
                "streak".to_string()
            };
            Some(WebcastEvent::Gift {
                msg_id,
                group_id,
                user: m.user.map(Into::into).unwrap_or_default(),
                gift_id,
                gift_name,
                diamond_count,
                repeat_count,
                repeat_end: m.repeat_end != 0,
                gift_type,
                gift_picture_url: gift_pic,
            })
        }
        "WebcastLikeMessage" => {
            let m = ProtoLikeMessage::decode(&msg.payload[..]).ok()?;
            let msg_id = extract_msg_id(m.common.as_ref(), msg.msg_id);
            Some(WebcastEvent::Like {
                msg_id,
                user: m.user.map(Into::into).unwrap_or_default(),
                like_count: m.count,
                total_like_count: m.total,
            })
        }
        "WebcastSocialMessage" => {
            let m = ProtoSocialMessage::decode(&msg.payload[..]).ok()?;
            let msg_id = extract_msg_id(m.common.as_ref(), msg.msg_id);
            let user: WebcastUser = m.user.map(Into::into).unwrap_or_default();
            let display = m
                .common
                .as_ref()
                .map(|c| c.display_text.to_ascii_lowercase())
                .unwrap_or_default();
            if m.action == 3 || display.contains("share") {
                Some(WebcastEvent::Share { msg_id, user })
            } else {
                Some(WebcastEvent::Follow {
                    msg_id,
                    user,
                    follow_count: m.follow_count,
                })
            }
        }
        "WebcastMemberMessage" => {
            let m = ProtoMemberMessage::decode(&msg.payload[..]).ok()?;
            let msg_id = extract_msg_id(m.common.as_ref(), msg.msg_id);
            Some(WebcastEvent::Member {
                msg_id,
                user: m.user.map(Into::into).unwrap_or_default(),
                member_count: m.member_count,
            })
        }
        "WebcastRoomUserSeqMessage" => {
            let m = ProtoRoomUserSeqMessage::decode(&msg.payload[..]).ok()?;
            Some(WebcastEvent::RoomUser {
                viewer_count: m.total,
                total_user: m.total_user,
            })
        }
        "WebcastControlMessage" => {
            let m = ProtoControlMessage::decode(&msg.payload[..]).ok()?;
            if m.action == 3 || m.action == 4 {
                Some(WebcastEvent::StreamEnd {
                    room_id: room_id.to_string(),
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn decode_push_frame(raw: &[u8], room_id: &str) -> Result<(Vec<WebcastEvent>, Option<Vec<u8>>), String> {
    let frame = PushFrame::decode(raw).map_err(|e| format!("PushFrame decode: {e}"))?;
    let payload = decompress_push_payload(&frame)?;
    let resp = WebcastResponse::decode(&payload[..])
        .map_err(|e| format!("WebcastResponse decode: {e}"))?;

    let mut events = Vec::new();
    for msg in &resp.messages {
        if let Some(ev) = decode_webcast_message(msg, room_id) {
            events.push(ev);
        }
    }
    let ack = if resp.need_ack {
        Some(build_ack_frame(frame.log_id, &resp.internal_ext))
    } else {
        None
    };
    Ok((events, ack))
}

// ---------------------------------------------------------------------------
// Live Connection Client
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct WebcastConnectOptions {
    pub unique_id: String,
    pub room_id: Option<String>,
    pub cookie_header: Option<String>,
    pub sign_server_url: Option<String>,
    pub sign_api_key: Option<String>,
    pub max_reconnects: u32,
    pub reconnect_delay_ms: u64,
    pub quota_store: Option<Arc<RapidApiQuotaStore>>,
    pub room_info_url_override: Option<String>,
}

impl std::fmt::Debug for WebcastConnectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebcastConnectOptions")
            .field("unique_id", &self.unique_id)
            .field("room_id", &self.room_id)
            .field("cookie_header", &self.cookie_header.as_ref().map(|_| "<redacted>"))
            .field("sign_server_url", &self.sign_server_url)
            .field("sign_api_key", &self.sign_api_key.as_ref().map(|_| "<redacted>"))
            .field("max_reconnects", &self.max_reconnects)
            .field("reconnect_delay_ms", &self.reconnect_delay_ms)
            .field("has_quota_store", &self.quota_store.is_some())
            .field("room_info_url_override", &self.room_info_url_override)
            .finish()
    }
}

impl Default for WebcastConnectOptions {
    fn default() -> Self {
        Self {
            unique_id: String::new(),
            room_id: None,
            cookie_header: None,
            sign_server_url: None,
            sign_api_key: None,
            max_reconnects: 0,
            reconnect_delay_ms: 1500,
            quota_store: None,
            room_info_url_override: None,
        }
    }
}

pub struct WebcastConnection {
    stop_tx: watch::Sender<bool>,
    closed_rx: watch::Receiver<bool>,
    connected: Arc<AtomicBool>,
    events_tx: broadcast::Sender<WebcastEvent>,
    pub room_id: String,
}

impl WebcastConnection {
    pub fn subscribe(&self) -> broadcast::Receiver<WebcastEvent> {
        self.events_tx.subscribe()
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn disconnect(&self) {
        let _ = self.stop_tx.send(true);
    }

    pub async fn wait_closed(&self) {
        let mut rx = self.closed_rx.clone();
        if *rx.borrow() {
            return;
        }
        let _ = rx.wait_for(|closed| *closed).await;
    }
}

/// Fetch live `room_id` from `https://www.tiktok.com/@<unique_id>/live` HTML or override URL.
pub async fn fetch_room_id(
    unique_id: &str,
    cookie_header: Option<&str>,
) -> Result<String, String> {
    fetch_room_id_with_override(unique_id, cookie_header, None).await
}

async fn fetch_room_id_with_override(
    unique_id: &str,
    cookie_header: Option<&str>,
    url_override: Option<&str>,
) -> Result<String, String> {
    let clean = unique_id.trim().trim_start_matches('@');
    if clean.is_empty() && url_override.is_none() {
        return Err("unique_id vacío".to_string());
    }
    let client = reqwest::Client::new();
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(WEBCAST_USER_AGENT));
    if let Some(ck) = cookie_header
        && !ck.trim().is_empty()
        && let Ok(v) = HeaderValue::from_str(ck.trim())
    {
        headers.insert(COOKIE, v);
    }

    let url = url_override
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("https://www.tiktok.com/@{clean}/live"));
    let html = client
        .get(&url)
        .headers(headers)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("fetch_room_id HTTP error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("fetch_room_id read error: {e}"))?;

    let re = Regex::new(r#""roomId"\s*:\s*"(\d+)""#).unwrap();
    if let Some(cap) = re.captures(&html) {
        return Ok(cap[1].to_string());
    }
    let re2 = Regex::new(r#"room_id=(\d+)"#).unwrap();
    if let Some(cap) = re2.captures(&html) {
        return Ok(cap[1].to_string());
    }
    Err(format!("No se encontró room_id activo para @{clean}"))
}

/// Fetch initial Webcast IM response (`/webcast/im/fetch/`) to obtain `push_server` + `route_params`.
pub async fn fetch_im_initial(
    room_id: &str,
    cookie_header: Option<&str>,
    sign_server_url: Option<&str>,
) -> Result<(WebcastResponse, String), String> {
    fetch_im_initial_with_quota(
        room_id,
        cookie_header,
        sign_server_url,
        None,
        None,
        SignerPriority::NewRoom,
        SignerOperation::Start,
    )
    .await
}

async fn fetch_im_initial_with_quota(
    room_id: &str,
    cookie_header: Option<&str>,
    sign_server_url: Option<&str>,
    sign_api_key: Option<&str>,
    quota_store: Option<&RapidApiQuotaStore>,
    priority: SignerPriority,
    operation: SignerOperation,
) -> Result<(WebcastResponse, String), String> {
    let uses_sign_server = sign_server_url.is_some_and(|s| !s.trim().is_empty());
    let policy = RapidApiBudgetPolicy::default();
    if uses_sign_server
        && let Some(quota) = quota_store
    {
        quota
            .check_admission(priority, &policy)
            .map_err(|denied| denied.to_string())?;
    }

    let client = reqwest::Client::new();
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(WEBCAST_USER_AGENT));
    if let Some(ck) = cookie_header
        && !ck.trim().is_empty()
        && let Ok(v) = HeaderValue::from_str(ck.trim())
    {
        headers.insert(COOKIE, v);
    }
    if uses_sign_server
        && let Some(key) = sign_api_key.map(str::trim).filter(|k| !k.is_empty())
        && let Ok(v) = HeaderValue::from_str(key)
    {
        headers.insert("x-api-key", v);
    }

    let url = if let Some(sign_url) = sign_server_url.filter(|s| !s.trim().is_empty()) {
        format!(
            "{}?room_id={room_id}&client=ttlive-rust",
            sign_url.trim_end_matches('/')
        )
    } else {
        format!(
            "https://webcast.tiktok.com/webcast/im/fetch/?aid=1988&app_language=en-US&app_name=tiktok_web&browser_language=en-US&browser_name=Mozilla&browser_online=true&browser_platform=Win32&cookie_enabled=true&cursor=&internal_ext=&device_platform=web&focus_state=true&from_page=user&history_len=4&is_fullscreen=false&is_page_visible=true&did_rule=3&fetch_rule=1&last_rtt=0&live_id=12&resp_content_type=protobuf&room_id={room_id}&screen_height=1080&screen_width=1920&tz_name=America/Santo_Domingo&version_code=180800"
        )
    };

    let started = Instant::now();
    let resp = match client
        .get(&url)
        .headers(headers)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            if uses_sign_server && let Some(quota) = quota_store {
                quota.record_operation(operation, started.elapsed().as_millis() as u64, false);
            }
            return Err(format!("im/fetch HTTP error: {e}"));
        }
    };

    let elapsed_ms = started.elapsed().as_millis() as u64;
    if uses_sign_server && let Some(quota) = quota_store {
        quota.update_from_headers(resp.headers(), "webcast_sign");
    }

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<f64>().ok());
        if uses_sign_server && let Some(quota) = quota_store {
            if code == 429 {
                let _ = quota.note_rate_limited_backoff(retry_after, &policy);
            }
            quota.record_operation(operation, elapsed_ms, false);
        }
        let detail = resp.text().await.unwrap_or_default();
        let snippet: String = detail.trim().chars().take(180).collect();
        return Err(format!(
            "im/fetch HTTP {code}{}",
            if snippet.is_empty() {
                String::new()
            } else {
                format!(": {snippet}")
            }
        ));
    }

    if uses_sign_server && let Some(quota) = quota_store {
        quota.clear_rate_limit();
        quota.record_operation(operation, elapsed_ms, true);
    }

    let set_cookies: Vec<String> = resp
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|s| s.split(';').next())
        .map(ToString::to_string)
        .collect();
    let merged_cookie = match cookie_header {
        Some(existing) if !existing.is_empty() && !set_cookies.is_empty() => {
            format!("{existing}; {}", set_cookies.join("; "))
        }
        Some(existing) if !existing.is_empty() => existing.to_string(),
        _ => set_cookies.join("; "),
    };

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("im/fetch bytes error: {e}"))?;
    let decoded = WebcastResponse::decode(&bytes[..])
        .map_err(|e| format!("im/fetch protobuf decode error: {e}"))?;
    Ok((decoded, merged_cookie))
}

/// Build the Webcast WebSocket URL from an initial `WebcastResponse`.
pub fn build_webcast_ws_url(resp: &WebcastResponse, room_id: &str) -> Result<String, String> {
    if resp.push_server.is_empty() {
        return Err("WebcastResponse missing push_server URL".to_string());
    }
    let mut url = url::Url::parse(&resp.push_server)
        .map_err(|e| format!("invalid push_server URL: {e}"))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("aid", "1988");
        pairs.append_pair("app_name", "tiktok_web");
        pairs.append_pair("device_platform", "web");
        pairs.append_pair("room_id", room_id);
        if !resp.cursor.is_empty() {
            pairs.append_pair("cursor", &resp.cursor);
        }
        if !resp.internal_ext.is_empty() {
            pairs.append_pair("internal_ext", &resp.internal_ext);
        }
        for (k, v) in &resp.route_params {
            pairs.append_pair(k, v);
        }
    }
    Ok(url.to_string())
}

async fn open_webcast_ws(
    ws_url: &str,
    ws_cookie: &str,
) -> Result<
    tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    String,
> {
    let mut req = ws_url
        .into_client_request()
        .map_err(|e| format!("WS request build error: {e}"))?;
    req.headers_mut()
        .insert("User-Agent", HeaderValue::from_static(WEBCAST_USER_AGENT));
    if !ws_cookie.is_empty()
        && let Ok(val) = HeaderValue::from_str(ws_cookie)
    {
        req.headers_mut().insert("Cookie", val);
    }

    let (ws_stream, _) = tokio_tungstenite::connect_async(req)
        .await
        .map_err(|e| format!("Webcast WS connect failed: {e}"))?;
    Ok(ws_stream)
}

/// Connect to a TikTok Live room's Webcast WebSocket and stream decoded `WebcastEvent`s.
/// Supports bounded automatic reconnection (respecting `RapidApiQuotaStore`) and clean shutdown.
pub async fn connect_webcast(opts: WebcastConnectOptions) -> Result<WebcastConnection, String> {
    let room_id = match opts.room_id.clone().filter(|s| !s.trim().is_empty()) {
        Some(id) => id,
        None => {
            fetch_room_id_with_override(
                &opts.unique_id,
                opts.cookie_header.as_deref(),
                opts.room_info_url_override.as_deref(),
            )
            .await?
        }
    };

    let (initial, ws_cookie) = fetch_im_initial_with_quota(
        &room_id,
        opts.cookie_header.as_deref(),
        opts.sign_server_url.as_deref(),
        opts.sign_api_key.as_deref(),
        opts.quota_store.as_deref(),
        SignerPriority::NewRoom,
        SignerOperation::Start,
    )
    .await?;
    let ws_url = build_webcast_ws_url(&initial, &room_id)?;
    let initial_ws = open_webcast_ws(&ws_url, &ws_cookie).await?;

    let (events_tx, _) = broadcast::channel(512);
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let (closed_tx, closed_rx) = watch::channel(false);
    let connected = Arc::new(AtomicBool::new(true));

    let _ = events_tx.send(WebcastEvent::Connected {
        room_id: room_id.clone(),
    });
    for msg in &initial.messages {
        if let Some(ev) = decode_webcast_message(msg, &room_id) {
            let _ = events_tx.send(ev);
        }
    }

    let tx_clone = events_tx.clone();
    let conn_flag = Arc::clone(&connected);
    let rid = room_id.clone();
    let reconnect_opts = opts.clone();
    let max_reconnects = opts.max_reconnects;
    let reconnect_delay = Duration::from_millis(opts.reconnect_delay_ms.max(20));

    tokio::spawn(async move {
        let mut current_ws = Some(initial_ws);
        let mut reconnect_attempts: u32 = 0;
        let mut final_reason = "closed".to_string();

        'outer: while let Some(ws_stream) = current_ws.take() {
            let (mut write, mut read) = ws_stream.split();
            let mut ping_interval = tokio::time::interval(std::time::Duration::from_secs(10));
            let mut saw_stream_end = false;
            let mut manual_stop = false;
            let mut drop_reason = "disconnected".to_string();

            loop {
                tokio::select! {
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            manual_stop = true;
                            final_reason = "manual".to_string();
                            let _ = write.close().await;
                            break;
                        }
                    }
                    _ = ping_interval.tick() => {
                        // TikTok Webcast heartbeat ping payload: hex 3a026862 (":\x02hb")
                        if write.send(WsMessage::Binary(vec![0x3A, 0x02, 0x68, 0x62].into())).await.is_err() {
                            drop_reason = "ping_failed".to_string();
                            break;
                        }
                    }
                    next_msg = read.next() => {
                        match next_msg {
                            Some(Ok(WsMessage::Binary(data))) => {
                                match decode_push_frame(&data, &rid) {
                                    Ok((events, ack_opt)) => {
                                        if let Some(ack_bytes) = ack_opt {
                                            let _ = write.send(WsMessage::Binary(ack_bytes.into())).await;
                                        }
                                        for ev in events {
                                            let is_end = matches!(ev, WebcastEvent::StreamEnd { .. });
                                            let _ = tx_clone.send(ev);
                                            if is_end {
                                                saw_stream_end = true;
                                                final_reason = "stream_end".to_string();
                                                break;
                                            }
                                        }
                                        if saw_stream_end {
                                            let _ = write.close().await;
                                            break;
                                        }
                                    }
                                    Err(err) => {
                                        let _ = tx_clone.send(WebcastEvent::Error { message: err });
                                    }
                                }
                            }
                            Some(Ok(WsMessage::Close(_))) | None => {
                                drop_reason = "disconnected".to_string();
                                break;
                            }
                            Some(Err(err)) => {
                                drop_reason = format!("ws_read_error: {err}");
                                let _ = tx_clone.send(WebcastEvent::Error {
                                    message: format!("WS read error: {err}"),
                                });
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }

            if manual_stop || saw_stream_end || *stop_rx.borrow() {
                break 'outer;
            }

            if reconnect_attempts >= max_reconnects {
                final_reason = drop_reason;
                break 'outer;
            }

            reconnect_attempts = reconnect_attempts.saturating_add(1);
            conn_flag.store(false, Ordering::Relaxed);
            let _ = tx_clone.send(WebcastEvent::Reconnecting {
                attempt: reconnect_attempts,
                reason: drop_reason.clone(),
            });

            // Bounded backoff delay with immediate cancellation on stop_rx.
            tokio::select! {
                _ = stop_rx.changed() => {
                    if *stop_rx.borrow() {
                        final_reason = "manual".to_string();
                        break 'outer;
                    }
                }
                _ = tokio::time::sleep(reconnect_delay) => {}
            }

            if *stop_rx.borrow() {
                final_reason = "manual".to_string();
                break 'outer;
            }

            match fetch_im_initial_with_quota(
                &rid,
                reconnect_opts.cookie_header.as_deref(),
                reconnect_opts.sign_server_url.as_deref(),
                reconnect_opts.sign_api_key.as_deref(),
                reconnect_opts.quota_store.as_deref(),
                SignerPriority::ActiveRoom,
                SignerOperation::Reconnect,
            )
            .await
            {
                Ok((re_initial, re_cookie)) => match build_webcast_ws_url(&re_initial, &rid) {
                    Ok(re_ws_url) => match open_webcast_ws(&re_ws_url, &re_cookie).await {
                        Ok(new_ws) => {
                            conn_flag.store(true, Ordering::Relaxed);
                            reconnect_attempts = 0;
                            let _ = tx_clone.send(WebcastEvent::Connected {
                                room_id: rid.clone(),
                            });
                            for msg in &re_initial.messages {
                                if let Some(ev) = decode_webcast_message(msg, &rid) {
                                    let _ = tx_clone.send(ev);
                                }
                            }
                            current_ws = Some(new_ws);
                        }
                        Err(err) => {
                            let _ = tx_clone.send(WebcastEvent::Error { message: err });
                            final_reason = "reconnect_failed".to_string();
                            break 'outer;
                        }
                    },
                    Err(err) => {
                        let _ = tx_clone.send(WebcastEvent::Error { message: err });
                        final_reason = "reconnect_failed".to_string();
                        break 'outer;
                    }
                },
                Err(err) => {
                    let _ = tx_clone.send(WebcastEvent::Error { message: err });
                    final_reason = "reconnect_failed".to_string();
                    break 'outer;
                }
            }
        }

        conn_flag.store(false, Ordering::Relaxed);
        let _ = tx_clone.send(WebcastEvent::Disconnected {
            reason: final_reason,
        });
        let _ = closed_tx.send(true);
    });

    Ok(WebcastConnection {
        stop_tx,
        closed_rx,
        connected,
        events_tx,
        room_id,
    })
}

/// Bounded TTL + ring-buffer deduplicator for per-room Webcast chat/gift events.
/// Prevents duplicate delivery across reconnects without losing distinct gifts or leaking memory.
pub struct RoomEventDeduplicator {
    max_entries: usize,
    ttl: Duration,
    seen: HashMap<String, Instant>,
    order: VecDeque<String>,
}

impl Default for RoomEventDeduplicator {
    fn default() -> Self {
        Self::new(2000, Duration::from_secs(120))
    }
}

impl RoomEventDeduplicator {
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            max_entries: max_entries.max(16),
            ttl: ttl.max(Duration::from_secs(1)),
            seen: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn accept_key(&mut self, key: String) -> bool {
        if key.is_empty() {
            return true;
        }
        let now = Instant::now();
        if let Some(&ts) = self.seen.get(&key)
            && now.duration_since(ts) < self.ttl
        {
            return false;
        }
        self.seen.insert(key.clone(), now);
        self.order.push_back(key);
        while self.seen.len() > self.max_entries {
            if let Some(oldest) = self.order.pop_front() {
                if let Some(&ts) = self.seen.get(&oldest)
                    && (now.duration_since(ts) >= self.ttl || self.seen.len() > self.max_entries)
                {
                    self.seen.remove(&oldest);
                }
            } else {
                break;
            }
        }
        true
    }

    pub fn accept_event(&mut self, event: &WebcastEvent) -> bool {
        let key = match event {
            WebcastEvent::Chat { msg_id, .. } if !msg_id.is_empty() => format!("chat:{msg_id}"),
            WebcastEvent::Like {
                msg_id,
                user,
                like_count,
                total_like_count,
            } => {
                if !msg_id.is_empty() {
                    format!("like:{msg_id}")
                } else {
                    format!("like:{}:{}:{}", user.unique_id, like_count, total_like_count)
                }
            }
            WebcastEvent::Follow { msg_id, user, .. } => {
                if !msg_id.is_empty() {
                    format!("follow:{msg_id}")
                } else {
                    format!("follow:{}", user.unique_id)
                }
            }
            WebcastEvent::Member { msg_id, user, .. } => {
                if !msg_id.is_empty() {
                    format!("member:{msg_id}")
                } else {
                    format!("member:{}", user.unique_id)
                }
            }
            WebcastEvent::Share { msg_id, user } => {
                if !msg_id.is_empty() {
                    format!("share:{msg_id}")
                } else {
                    format!("share:{}", user.unique_id)
                }
            }
            WebcastEvent::Gift {
                msg_id,
                group_id,
                user,
                gift_id,
                repeat_count,
                repeat_end,
                ..
            } => {
                if !msg_id.is_empty() {
                    format!("gift:msg:{msg_id}")
                } else {
                    let user_key = if !user.unique_id.is_empty() {
                        user.unique_id.as_str()
                    } else {
                        user.nickname.as_str()
                    };
                    let grp = if group_id.is_empty() {
                        "streak"
                    } else {
                        group_id.as_str()
                    };
                    format!(
                        "gift:{}:{}:{}:{}:{}",
                        user_key,
                        gift_id,
                        grp,
                        repeat_count,
                        if *repeat_end { "end" } else { "step" }
                    )
                }
            }
            _ => return true,
        };
        self.accept_key(key)
    }

    pub fn clear(&mut self) {
        self.seen.clear();
        self.order.clear();
    }

    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }
}

/// Outcome of processing a single `WebcastEvent` through deduplication and gift combo tracking.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum RoomEventOutcome {
    Accepted(WebcastEvent),
    DroppedDuplicate,
    DroppedStaleCombo,
}

#[derive(Debug, Clone, Copy)]
struct ActiveComboState {
    count: i32,
    updated_at: Instant,
}

/// Parity processor matching `roblox_chat_listener.js`:
/// - Bounded TTL + ring-buffer deduplication (`RoomEventDeduplicator`)
/// - Incremental gift combo tracking by `(user, giftId, groupId)` with `repeatEnd` closure
/// - Out-of-order / post-reconnect stale combo suppression and TTL expiry for orphaned combos
/// - Deterministic state clearing on session close
pub struct RoomEventProcessor {
    dedup: RoomEventDeduplicator,
    combos: HashMap<String, ActiveComboState>,
    combo_order: VecDeque<String>,
    max_combos: usize,
    combo_ttl: Duration,
    pub processed: u64,
    pub dropped_duplicates: u64,
    pub dropped_stale_combos: u64,
}

impl Default for RoomEventProcessor {
    fn default() -> Self {
        Self::new(2000, Duration::from_secs(120), 400, Duration::from_secs(120))
    }
}

impl RoomEventProcessor {
    pub fn new(
        dedup_max_entries: usize,
        dedup_ttl: Duration,
        max_combos: usize,
        combo_ttl: Duration,
    ) -> Self {
        Self {
            dedup: RoomEventDeduplicator::new(dedup_max_entries, dedup_ttl),
            combos: HashMap::new(),
            combo_order: VecDeque::new(),
            max_combos: max_combos.max(16),
            combo_ttl: combo_ttl.max(Duration::from_secs(5)),
            processed: 0,
            dropped_duplicates: 0,
            dropped_stale_combos: 0,
        }
    }

    fn prune_expired_combos(&mut self, now: Instant) {
        self.combos
            .retain(|_, state| now.duration_since(state.updated_at) < self.combo_ttl);
        while let Some(front) = self.combo_order.front() {
            if !self.combos.contains_key(front) {
                self.combo_order.pop_front();
            } else {
                break;
            }
        }
    }

    fn set_combo(&mut self, combo_key: String, count: i32, now: Instant) {
        let is_new = !self.combos.contains_key(&combo_key);
        self.combos.insert(
            combo_key.clone(),
            ActiveComboState {
                count,
                updated_at: now,
            },
        );
        if is_new {
            self.combo_order.push_back(combo_key);
        }
        while self.combos.len() > self.max_combos {
            if let Some(oldest) = self.combo_order.pop_front() {
                self.combos.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn process(&mut self, event: WebcastEvent) -> RoomEventOutcome {
        if !self.dedup.accept_event(&event) {
            self.dropped_duplicates = self.dropped_duplicates.saturating_add(1);
            return RoomEventOutcome::DroppedDuplicate;
        }

        match event {
            WebcastEvent::Gift {
                msg_id,
                group_id,
                user,
                gift_id,
                gift_name,
                diamond_count,
                repeat_count,
                repeat_end,
                gift_type,
                gift_picture_url,
            } => {
                let now = Instant::now();
                self.prune_expired_combos(now);

                let user_key = if !user.unique_id.is_empty() {
                    user.unique_id.as_str()
                } else {
                    user.nickname.as_str()
                };
                let grp = if group_id.is_empty() {
                    "streak".to_string()
                } else {
                    group_id
                };
                let combo_key = format!("{user_key}:{gift_id}:{grp}");
                let is_combo = gift_type == 1;
                let count = repeat_count.max(1);

                let previous = self
                    .combos
                    .get(&combo_key)
                    .filter(|st| now.duration_since(st.updated_at) < self.combo_ttl)
                    .map(|st| st.count)
                    .unwrap_or(0);

                let delta = if is_combo {
                    if count < previous {
                        self.dropped_stale_combos = self.dropped_stale_combos.saturating_add(1);
                        return RoomEventOutcome::DroppedStaleCombo;
                    }
                    count - previous
                } else {
                    count
                };

                if is_combo && !repeat_end {
                    self.set_combo(combo_key, count, now);
                } else {
                    self.combos.remove(&combo_key);
                }

                if delta <= 0 {
                    // Combo closed with same count already delivered; state cleared without duplicate emit.
                    self.dropped_stale_combos = self.dropped_stale_combos.saturating_add(1);
                    return RoomEventOutcome::DroppedStaleCombo;
                }

                self.processed = self.processed.saturating_add(1);
                RoomEventOutcome::Accepted(WebcastEvent::Gift {
                    msg_id,
                    group_id: grp,
                    user,
                    gift_id,
                    gift_name,
                    diamond_count,
                    repeat_count: delta,
                    repeat_end,
                    gift_type,
                    gift_picture_url,
                })
            }
            other => {
                self.processed = self.processed.saturating_add(1);
                RoomEventOutcome::Accepted(other)
            }
        }
    }

    pub fn active_combos(&self) -> usize {
        self.combos.len()
    }

    pub fn dedup_len(&self) -> usize {
        self.dedup.len()
    }

    pub fn clear(&mut self) {
        self.dedup.clear();
        self.combos.clear();
        self.combo_order.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    #[test]
    fn test_decode_gzipped_push_frame_all_event_types() {
        let user = ProtoUser {
            user_id: 999,
            nickname: "Hades".into(),
            avatar_thumb: Some(ProtoImage {
                url_list: vec!["https://cdn.tiktok.com/a.jpg".into()],
                uri: "a".into(),
            }),
            unique_id: "hades_live".into(),
            sec_uid: "sec_123".into(),
        };

        let chat = ProtoChatMessage {
            common: Some(ProtoCommon {
                method: "WebcastChatMessage".into(),
                msg_id: 101,
                room_id: 555,
                create_time: 1700000000,
                display_text: String::new(),
            }),
            user: Some(user.clone()),
            content: "Hola desde Rust!".into(),
        };

        let gift = ProtoGiftMessage {
            common: None,
            gift_id: 5655,
            repeat_count: 5,
            combo_count: 5,
            user: Some(user.clone()),
            repeat_end: 1,
            group_id: 9001,
            gift: Some(ProtoGiftStruct {
                image: None,
                describe: "Rose".into(),
                id: 5655,
                diamond_count: 1,
                name: "Rose".into(),
                gift_type: 1,
            }),
        };

        let like = ProtoLikeMessage {
            common: None,
            count: 15,
            total: 1200,
            user: Some(user.clone()),
        };

        let room_user = ProtoRoomUserSeqMessage {
            common: None,
            total: 42,
            total_user: 300,
        };

        let resp = WebcastResponse {
            messages: vec![
                WebcastEnvelopeMessage {
                    method: "WebcastChatMessage".into(),
                    payload: chat.encode_to_vec(),
                    msg_id: 101,
                    msg_type: 1,
                },
                WebcastEnvelopeMessage {
                    method: "WebcastGiftMessage".into(),
                    payload: gift.encode_to_vec(),
                    msg_id: 102,
                    msg_type: 1,
                },
                WebcastEnvelopeMessage {
                    method: "WebcastLikeMessage".into(),
                    payload: like.encode_to_vec(),
                    msg_id: 103,
                    msg_type: 1,
                },
                WebcastEnvelopeMessage {
                    method: "WebcastRoomUserSeqMessage".into(),
                    payload: room_user.encode_to_vec(),
                    msg_id: 104,
                    msg_type: 1,
                },
            ],
            cursor: "c1".into(),
            fetch_interval: 1000,
            now: 1700000000,
            internal_ext: "ext_token".into(),
            fetch_type: 1,
            route_params: Default::default(),
            heartbeat_duration: 10,
            need_ack: true,
            push_server: "wss://webcast-ws.tiktok.com/webcast/im/push/".into(),
        };

        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&resp.encode_to_vec()).unwrap();
        let compressed = gz.finish().unwrap();

        let push = PushFrame {
            seq_id: 1,
            log_id: 777,
            service: 0,
            method: 0,
            headers: vec![PushHeader {
                key: "compress_type".into(),
                value: "gzip".into(),
            }],
            payload_encoding: "pb".into(),
            payload_type: "msg".into(),
            payload: compressed,
        };

        let (events, ack) = decode_push_frame(&push.encode_to_vec(), "555").expect("decode");
        assert_eq!(events.len(), 4);
        assert!(ack.is_some());

        match &events[0] {
            WebcastEvent::Chat { msg_id, user, comment } => {
                assert_eq!(msg_id, "101");
                assert_eq!(user.unique_id, "hades_live");
                assert_eq!(comment, "Hola desde Rust!");
            }
            other => panic!("unexpected event[0]: {other:?}"),
        }
        match &events[1] {
            WebcastEvent::Gift { gift_id, gift_name, repeat_count, repeat_end, .. } => {
                assert_eq!(*gift_id, 5655);
                assert_eq!(gift_name, "Rose");
                assert_eq!(*repeat_count, 5);
                assert!(*repeat_end);
            }
            other => panic!("unexpected event[1]: {other:?}"),
        }
        match &events[2] {
            WebcastEvent::Like { like_count, total_like_count, .. } => {
                assert_eq!(*like_count, 15);
                assert_eq!(*total_like_count, 1200);
            }
            other => panic!("unexpected event[2]: {other:?}"),
        }
        match &events[3] {
            WebcastEvent::RoomUser { viewer_count, total_user } => {
                assert_eq!(*viewer_count, 42);
                assert_eq!(*total_user, 300);
            }
            other => panic!("unexpected event[3]: {other:?}"),
        }
    }

    #[test]
    fn room_event_deduplicator_blocks_reconnect_duplicates_and_preserves_distinct_gifts() {
        let mut dedup = RoomEventDeduplicator::new(64, Duration::from_secs(60));
        let user = WebcastUser {
            user_id: "7".into(),
            unique_id: "alice".into(),
            nickname: "Alice".into(),
            profile_picture_url: String::new(),
            sec_uid: String::new(),
        };

        let chat1 = WebcastEvent::Chat {
            msg_id: "m-100".into(),
            user: user.clone(),
            comment: "hola".into(),
        };
        assert!(dedup.accept_event(&chat1));
        assert!(!dedup.accept_event(&chat1), "duplicate chat after reconnect must be dropped");

        let gift_step1 = WebcastEvent::Gift {
            msg_id: String::new(),
            group_id: "grp-1".into(),
            user: user.clone(),
            gift_id: 5655,
            gift_name: "Rose".into(),
            gift_picture_url: String::new(),
            diamond_count: 1,
            repeat_count: 2,
            repeat_end: false,
            gift_type: 1,
        };
        let gift_step2 = WebcastEvent::Gift {
            msg_id: String::new(),
            group_id: "grp-1".into(),
            user,
            gift_id: 5655,
            gift_name: "Rose".into(),
            gift_picture_url: String::new(),
            diamond_count: 1,
            repeat_count: 5,
            repeat_end: true,
            gift_type: 1,
        };
        assert!(dedup.accept_event(&gift_step1));
        assert!(!dedup.accept_event(&gift_step1), "duplicate gift step must be dropped");
        assert!(dedup.accept_event(&gift_step2), "higher combo repeat_count must pass");
        assert!(!dedup.accept_event(&gift_step2), "replayed final gift must be dropped");
    }

    #[tokio::test]
    async fn fetch_im_initial_surfaces_explicit_http_429_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock webcast sign");
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf).await;
                let body = r#"{"error":"sign rate limited"}"#;
                let resp = format!(
                    "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });

        let sign_url = format!("http://{addr}/webcast/sign");
        let err = fetch_im_initial("777777", None, Some(&sign_url))
            .await
            .unwrap_err();
        assert!(err.contains("HTTP 429"), "expected explicit HTTP 429 error, got: {err}");
        srv.abort();
    }

    #[test]
    fn room_event_processor_matches_js_listener_combos_dedup_and_clear() {
        let mut proc = RoomEventProcessor::default();
        let user = WebcastUser {
            user_id: "42".into(),
            unique_id: "gifter1".into(),
            nickname: "Gifter".into(),
            profile_picture_url: String::new(),
            sec_uid: String::new(),
        };

        // Chat + duplicate
        let chat = WebcastEvent::Chat {
            msg_id: "chat-42".into(),
            user: user.clone(),
            comment: "hola mundo".into(),
        };
        assert!(matches!(proc.process(chat.clone()), RoomEventOutcome::Accepted(_)));
        assert!(matches!(proc.process(chat), RoomEventOutcome::DroppedDuplicate));

        // Combo step 2 -> dup 2 -> stale 1 -> reconnect continuation 5 (end) -> dup 5 (end)
        let gift = |count: i32, end: bool, msg_id: &str| WebcastEvent::Gift {
            msg_id: msg_id.into(),
            group_id: "grp-1".into(),
            user: user.clone(),
            gift_id: 5655,
            gift_name: "Rose".into(),
            diamond_count: 1,
            repeat_count: count,
            repeat_end: end,
            gift_type: 1,
            gift_picture_url: String::new(),
        };

        match proc.process(gift(2, false, "")) {
            RoomEventOutcome::Accepted(WebcastEvent::Gift { repeat_count, .. }) => {
                assert_eq!(repeat_count, 2);
            }
            other => panic!("expected delta 2, got {other:?}"),
        }
        assert!(matches!(proc.process(gift(2, false, "")), RoomEventOutcome::DroppedDuplicate));
        assert!(matches!(proc.process(gift(1, false, "m-stale")), RoomEventOutcome::DroppedStaleCombo));

        match proc.process(gift(5, true, "")) {
            RoomEventOutcome::Accepted(WebcastEvent::Gift { repeat_count, repeat_end, .. }) => {
                assert_eq!(repeat_count, 3, "delta after reconnect must be 5 - 2 = 3");
                assert!(repeat_end);
            }
            other => panic!("expected delta 3, got {other:?}"),
        }
        assert_eq!(proc.active_combos(), 0, "repeatEnd must clear combo entry");
        assert!(matches!(proc.process(gift(5, true, "")), RoomEventOutcome::DroppedDuplicate));

        // RepeatEnd with same count as previously delivered clears combo without emitting delta 0
        let _ = proc.process(WebcastEvent::Gift {
            msg_id: "m-open".into(),
            group_id: "grp-2".into(),
            user: user.clone(),
            gift_id: 5655,
            gift_name: "Rose".into(),
            diamond_count: 1,
            repeat_count: 4,
            repeat_end: false,
            gift_type: 1,
            gift_picture_url: String::new(),
        });
        assert_eq!(proc.active_combos(), 1);
        assert!(matches!(
            proc.process(WebcastEvent::Gift {
                msg_id: "m-close-same".into(),
                group_id: "grp-2".into(),
                user,
                gift_id: 5655,
                gift_name: "Rose".into(),
                diamond_count: 1,
                repeat_count: 4,
                repeat_end: true,
                gift_type: 1,
                gift_picture_url: String::new(),
            }),
            RoomEventOutcome::DroppedStaleCombo
        ));
        assert_eq!(proc.active_combos(), 0);

        proc.clear();
        assert_eq!(proc.dedup_len(), 0);
        assert_eq!(proc.active_combos(), 0);
    }

    fn encode_test_push_frame(messages: Vec<WebcastEnvelopeMessage>) -> Vec<u8> {
        let resp = WebcastResponse {
            messages,
            cursor: "c1".into(),
            fetch_interval: 1000,
            now: 1700000000,
            internal_ext: "ext".into(),
            fetch_type: 1,
            route_params: Default::default(),
            heartbeat_duration: 10,
            need_ack: true,
            push_server: String::new(),
        };
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&resp.encode_to_vec()).unwrap();
        let compressed = gz.finish().unwrap();
        let push = PushFrame {
            seq_id: 1,
            log_id: 10,
            service: 0,
            method: 0,
            headers: vec![PushHeader {
                key: "compress_type".into(),
                value: "gzip".into(),
            }],
            payload_encoding: "pb".into(),
            payload_type: "msg".into(),
            payload: compressed,
        };
        push.encode_to_vec()
    }

    #[tokio::test]
    async fn connect_webcast_reconnects_over_mock_ws_without_duplicates_and_respects_quota() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let tmp = std::env::temp_dir().join(format!(
            "p9x-webcast-reconnect-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        let quota_path = tmp.join("rapidapi_quota.json");
        let _ = std::fs::remove_file(&quota_path);
        let quota = Arc::new(RapidApiQuotaStore::new(quota_path));

        // 1. Mock WebSocket server accepting 2 sequential connections (drop + reconnect)
        let ws_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_addr = ws_listener.local_addr().unwrap();

        let user = ProtoUser {
            user_id: 77,
            nickname: "Gifter".into(),
            avatar_thumb: None,
            unique_id: "gifter1".into(),
            sec_uid: String::new(),
        };
        let chat_env = WebcastEnvelopeMessage {
            method: "WebcastChatMessage".into(),
            payload: ProtoChatMessage {
                common: Some(ProtoCommon {
                    method: "WebcastChatMessage".into(),
                    msg_id: 4201,
                    room_id: 880011,
                    create_time: 1700000000,
                    display_text: String::new(),
                }),
                user: Some(user.clone()),
                content: "hola offline".into(),
            }
            .encode_to_vec(),
            msg_id: 4201,
            msg_type: 1,
        };
        let gift_step2 = WebcastEnvelopeMessage {
            method: "WebcastGiftMessage".into(),
            payload: ProtoGiftMessage {
                common: None,
                gift_id: 5655,
                repeat_count: 2,
                combo_count: 2,
                user: Some(user.clone()),
                repeat_end: 0,
                group_id: 901,
                gift: Some(ProtoGiftStruct {
                    image: None,
                    describe: "Rose".into(),
                    id: 5655,
                    diamond_count: 1,
                    name: "Rose".into(),
                    gift_type: 1,
                }),
            }
            .encode_to_vec(),
            msg_id: 0,
            msg_type: 1,
        };
        let gift_step5_end = WebcastEnvelopeMessage {
            method: "WebcastGiftMessage".into(),
            payload: ProtoGiftMessage {
                common: None,
                gift_id: 5655,
                repeat_count: 5,
                combo_count: 5,
                user: Some(user),
                repeat_end: 1,
                group_id: 901,
                gift: Some(ProtoGiftStruct {
                    image: None,
                    describe: "Rose".into(),
                    id: 5655,
                    diamond_count: 1,
                    name: "Rose".into(),
                    gift_type: 1,
                }),
            }
            .encode_to_vec(),
            msg_id: 0,
            msg_type: 1,
        };

        let frame1 = encode_test_push_frame(vec![chat_env.clone(), gift_step2.clone()]);
        let frame2 = encode_test_push_frame(vec![chat_env, gift_step2, gift_step5_end]);

        let ws_srv = tokio::spawn(async move {
            // Connection 1: send frame1 and drop socket abruptly
            if let Ok((stream, _)) = ws_listener.accept().await
                && let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await
            {
                let _ = ws.send(WsMessage::Binary(frame1.into())).await;
                let _ = ws.close(None).await;
            }
            // Connection 2: send replayed chat+gift2 plus final gift5
            if let Ok((stream, _)) = ws_listener.accept().await
                && let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await
            {
                let _ = ws.send(WsMessage::Binary(frame2.into())).await;
                // Keep socket open until client disconnects
                while let Some(Ok(msg)) = ws.next().await {
                    if matches!(msg, WsMessage::Close(_)) {
                        break;
                    }
                }
            }
        });

        // 2. Mock HTTP sign server returning WebcastResponse pointing to ws_addr
        let http_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_addr = http_listener.local_addr().unwrap();
        let ws_url_str = format!("ws://{ws_addr}/webcast/im/push/");
        let http_srv = tokio::spawn(async move {
            for _ in 0..2 {
                if let Ok((mut stream, _)) = http_listener.accept().await {
                    let mut buf = [0_u8; 2048];
                    let _ = stream.read(&mut buf).await;
                    let body = WebcastResponse {
                        messages: Vec::new(),
                        cursor: "c0".into(),
                        fetch_interval: 1000,
                        now: 1700000000,
                        internal_ext: "ext".into(),
                        fetch_type: 1,
                        route_params: Default::default(),
                        heartbeat_duration: 10,
                        need_ack: false,
                        push_server: ws_url_str.clone(),
                    }
                    .encode_to_vec();
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                    let _ = stream.shutdown().await;
                }
            }
        });

        let conn = connect_webcast(WebcastConnectOptions {
            unique_id: "sala_mock".into(),
            room_id: Some("880011".into()),
            sign_server_url: Some(format!("http://{http_addr}/sign")),
            max_reconnects: 1,
            reconnect_delay_ms: 40,
            quota_store: Some(Arc::clone(&quota)),
            ..Default::default()
        })
        .await
        .expect("connect_webcast mock");

        let mut rx = conn.subscribe();
        let mut proc = RoomEventProcessor::default();
        let mut chats = 0usize;
        let mut gift_deltas = Vec::new();
        let mut reconnects = 0usize;

        let deadline = tokio::time::sleep(Duration::from_secs(3));
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = &mut deadline => break,
                ev = rx.recv() => {
                    let Ok(ev) = ev else { break };
                    if let RoomEventOutcome::Accepted(ev) = proc.process(ev) {
                        match ev {
                            WebcastEvent::Chat { .. } => chats += 1,
                            WebcastEvent::Gift { repeat_count, repeat_end, .. } => {
                                gift_deltas.push((repeat_count, repeat_end));
                                if repeat_end {
                                    break;
                                }
                            }
                            WebcastEvent::Reconnecting { .. } => reconnects += 1,
                            _ => {}
                        }
                    }
                }
            }
        }

        conn.disconnect();
        conn.wait_closed().await;
        assert!(!conn.is_connected());
        assert_eq!(chats, 1, "replayed chat after reconnect must be deduplicated");
        assert_eq!(reconnects, 1, "must emit Reconnecting once");
        assert_eq!(gift_deltas, vec![(2, false), (3, true)]);
        assert_eq!(proc.active_combos(), 0);

        let snap = quota.snapshot();
        assert_eq!(snap.operations.get("start").map(|s| s.count), Some(1));
        assert_eq!(snap.operations.get("reconnect").map(|s| s.count), Some(1));

        ws_srv.abort();
        http_srv.abort();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn connect_webcast_refuses_new_room_when_rapidapi_reserve_active() {
        let tmp = std::env::temp_dir().join(format!(
            "p9x-webcast-reserve-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        let quota_path = tmp.join("rapidapi_quota.json");
        std::fs::write(
            &quota_path,
            r#"{"limit":100,"remaining":5,"reset":9999999999}"#,
        )
        .unwrap();
        let quota = Arc::new(RapidApiQuotaStore::new(quota_path));

        let err = connect_webcast(WebcastConnectOptions {
            unique_id: "sala_blocked".into(),
            room_id: Some("880022".into()),
            sign_server_url: Some("http://127.0.0.1:9/sign".into()),
            quota_store: Some(quota),
            ..Default::default()
        })
        .await
        .err()
        .expect("reserve must block new room before HTTP");
        assert!(
            err.contains("reserve") || err.contains("quota"),
            "expected explicit reserve error, got: {err}"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
