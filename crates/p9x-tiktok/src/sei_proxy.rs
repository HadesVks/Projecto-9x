//! Pure-Rust in-process FLV demux/mux + H.264/HEVC SEI NALU 100 injection proxy.
//! Faithful, zero-copy (`bytes::BytesMut`) port of `tiktok/Libs/ffmpeg_sei_proxy.py`.

use crate::xframe_sign::{FrameSignResult, XFrameSign};
use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::sync::{Mutex, watch};

pub const MAX_PUSH_RECOVERIES: usize = 6;
pub const PUSH_RECOVERY_COOLDOWN_SECS: f64 = 60.0;
pub const PUSH_RECOVERY_BACKOFF_SECS: [u64; 6] = [1, 2, 3, 5, 8, 12];
pub const DEFAULT_SEI_PORT_MIN: u16 = 19350;
pub const DEFAULT_SEI_PORT_MAX: u16 = 19449;

#[inline]
pub fn read_u24_be(data: &[u8]) -> u32 {
    ((data[0] as u32) << 16) | ((data[1] as u32) << 8) | (data[2] as u32)
}

#[inline]
pub fn write_u24_be(value: u32) -> [u8; 3] {
    [
        ((value >> 16) & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        (value & 0xFF) as u8,
    ]
}

#[inline]
pub fn pack_flv_ts(ts_ms: u32) -> [u8; 4] {
    [
        ((ts_ms >> 16) & 0xFF) as u8,
        ((ts_ms >> 8) & 0xFF) as u8,
        (ts_ms & 0xFF) as u8,
        ((ts_ms >> 24) & 0xFF) as u8,
    ]
}

#[inline]
pub fn unpack_flv_ts(tag_header: &[u8]) -> u32 {
    ((tag_header[7] as u32) << 24)
        | ((tag_header[4] as u32) << 16)
        | ((tag_header[5] as u32) << 8)
        | (tag_header[6] as u32)
}

pub fn sei_size_bytes(mut value: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(value / 255 + 1);
    while value >= 255 {
        out.push(255);
        value -= 255;
    }
    out.push(value as u8);
    out
}

pub fn escape_rbsp(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    let mut zeros = 0usize;
    for &byte in data {
        if zeros >= 2 && byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        out.push(byte);
        if byte == 0 {
            zeros += 1;
        } else {
            zeros = 0;
        }
    }
    out
}

pub fn build_h264_sei100(payload: &[u8]) -> Vec<u8> {
    let mut rbsp = Vec::with_capacity(payload.len() + 8);
    rbsp.extend_from_slice(&sei_size_bytes(100));
    rbsp.extend_from_slice(&sei_size_bytes(payload.len()));
    rbsp.extend_from_slice(payload);
    rbsp.push(0x80);
    let escaped = escape_rbsp(&rbsp);
    let mut out = Vec::with_capacity(1 + escaped.len());
    out.push(0x06);
    out.extend_from_slice(&escaped);
    out
}

pub fn build_hevc_sei100(payload: &[u8]) -> Vec<u8> {
    let mut rbsp = Vec::with_capacity(payload.len() + 8);
    rbsp.extend_from_slice(&sei_size_bytes(100));
    rbsp.extend_from_slice(&sei_size_bytes(payload.len()));
    rbsp.extend_from_slice(payload);
    rbsp.push(0x80);
    let escaped = escape_rbsp(&rbsp);
    let mut out = Vec::with_capacity(2 + escaped.len());
    out.extend_from_slice(&[0x4E, 0x01]);
    out.extend_from_slice(&escaped);
    out
}

pub fn video_tag_accepts_sei(tag_data: &[u8]) -> bool {
    if tag_data.len() < 5 {
        return false;
    }
    let b0 = tag_data[0];
    if (b0 & 0x80) != 0 {
        let packet_type = b0 & 0x0F;
        let fourcc = &tag_data[1..5];
        return (fourcc == b"hvc1" || fourcc == b"hev1") && (packet_type == 1 || packet_type == 3);
    }
    (b0 & 0x0F) == 7 && tag_data[1] == 1
}

pub fn is_video_seq_header(tag_data: &[u8]) -> bool {
    if tag_data.len() < 2 {
        return false;
    }
    let b0 = tag_data[0];
    if (b0 & 0x80) != 0 {
        return tag_data.len() >= 5
            && (&tag_data[1..5] == b"hvc1" || &tag_data[1..5] == b"hev1")
            && (b0 & 0x0F) == 0;
    }
    (b0 & 0x0F) == 7 && tag_data[1] == 0
}

pub fn is_audio_seq_header(tag_data: &[u8]) -> bool {
    tag_data.len() >= 2 && ((tag_data[0] >> 4) & 0x0F) == 10 && tag_data[1] == 0
}

pub fn is_video_keyframe(tag_data: &[u8]) -> bool {
    if tag_data.len() < 2 {
        return false;
    }
    let b0 = tag_data[0];
    if (b0 & 0x80) != 0 {
        let frame_type = (b0 >> 4) & 0x07;
        let packet_type = b0 & 0x0F;
        return frame_type == 1 && (packet_type == 1 || packet_type == 3);
    }
    ((b0 >> 4) & 0x0F) == 1 && (b0 & 0x0F) == 7 && tag_data[1] == 1
}

pub fn inject_sei_into_tag(tag_data: &[u8], sei_nals: &[Vec<u8>]) -> (Vec<u8>, bool) {
    if tag_data.len() < 5 || sei_nals.is_empty() {
        return (tag_data.to_vec(), false);
    }
    let offset = {
        let b0 = tag_data[0];
        if (b0 & 0x80) != 0 {
            let packet_type = b0 & 0x0F;
            let fourcc = &tag_data[1..5];
            if (fourcc == b"hvc1" || fourcc == b"hev1") && (packet_type == 1 || packet_type == 3) {
                let off = if packet_type == 1 { 8 } else { 5 };
                if tag_data.len() >= off {
                    Some(off)
                } else {
                    None
                }
            } else {
                None
            }
        } else if (b0 & 0x0F) == 7 && tag_data[1] == 1 {
            Some(5)
        } else {
            None
        }
    };

    let Some(off) = offset else {
        return (tag_data.to_vec(), false);
    };

    let sei_total: usize = sei_nals.iter().map(|n| 4 + n.len()).sum();
    let mut out = Vec::with_capacity(tag_data.len() + sei_total);
    out.extend_from_slice(&tag_data[..off]);
    for nal in sei_nals {
        out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        out.extend_from_slice(nal);
    }
    out.extend_from_slice(&tag_data[off..]);
    (out, true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeiKind {
    Startup,
    Small,
    SignedReuse,
    SignedNew,
}

impl SeiKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Startup => "startup",
            Self::Small => "small",
            Self::SignedReuse => "signed_reuse",
            Self::SignedNew => "signed_new",
        }
    }
}

/// Repeating 2-second SEI cadence matching TikTok LIVE Studio (`StudioSeiPacer`).
#[derive(Debug, Default)]
pub struct StudioSeiPacer {
    base_timestamp: Option<u32>,
    next_slot: usize,
    startup_done: bool,
}

impl StudioSeiPacer {
    pub const OFFSETS_MS: [u32; 5] = [0, 0, 16, 700, 1000];
    pub const KINDS: [SeiKind; 5] = [
        SeiKind::SignedReuse,
        SeiKind::Small,
        SeiKind::SignedNew,
        SeiKind::SignedReuse,
        SeiKind::SignedNew,
    ];

    pub fn new() -> Self {
        Self::default()
    }

    pub fn due(&mut self, flv_timestamp: u32) -> Vec<SeiKind> {
        let base = *self.base_timestamp.get_or_insert(flv_timestamp);
        let elapsed = flv_timestamp.saturating_sub(base);
        let mut out = Vec::new();
        loop {
            let cycle = (self.next_slot / Self::OFFSETS_MS.len()) as u32;
            let offset = Self::OFFSETS_MS[self.next_slot % Self::OFFSETS_MS.len()];
            let target = cycle * 2000 + offset;
            if elapsed < target {
                break;
            }
            let mut kind = Self::KINDS[self.next_slot % Self::KINDS.len()];
            if matches!(kind, SeiKind::SignedReuse | SeiKind::SignedNew) && !self.startup_done {
                kind = SeiKind::Startup;
                self.startup_done = true;
            }
            out.push(kind);
            self.next_slot += 1;
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeiSignerParams {
    pub uid: String,
    pub device_id: String,
    pub room_id: String,
    pub aid: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
struct SeiSignerState {
    index: i64,
    last_sign_result: Option<FrameSignResult>,
    last_signed_ms: i64,
    next_refresh_flv_ts: Option<u32>,
    refreshing: bool,
    sign_failure_ms: i64,
}

#[derive(Clone)]
pub struct LocalSeiSigner {
    params: SeiSignerParams,
    xframe: Option<XFrameSign>,
    state: Arc<Mutex<SeiSignerState>>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl LocalSeiSigner {
    pub fn new(params: SeiSignerParams, xframe: Option<XFrameSign>) -> Self {
        Self {
            params,
            xframe,
            state: Arc::new(Mutex::new(SeiSignerState {
                index: -1,
                ..Default::default()
            })),
        }
    }

    /// Inject a precomputed signature (useful for deterministic testing).
    pub async fn set_mock_signature(&self, res: FrameSignResult, ts_ms: i64) {
        let mut st = self.state.lock().await;
        st.last_sign_result = Some(res);
        st.last_signed_ms = ts_ms;
        st.refreshing = false;
        st.sign_failure_ms = 0;
    }

    fn build_sign_input(&self, ts_ms: i64) -> serde_json::Value {
        serde_json::json!({
            "aid": self.params.aid,
            "uid": self.params.uid,
            "did": self.params.device_id,
            "roomid": self.params.room_id,
            "frametype": "2",
            "timestamp": (ts_ms / 1000).to_string(),
        })
    }

    async fn fetch_signature(&self, ts_ms: i64) -> Result<FrameSignResult, String> {
        let Some(ref xf) = self.xframe else {
            return Err("XFrameSign client not configured".to_string());
        };
        let input = self.build_sign_input(ts_ms);
        xf.frame_sign(&input).await
    }

    fn spawn_background_refresh(&self, ts_ms: i64) {
        let this = self.clone();
        tokio::spawn(async move {
            {
                let mut st = this.state.lock().await;
                if st.refreshing {
                    return;
                }
                st.refreshing = true;
            }
            match this.fetch_signature(ts_ms).await {
                Ok(res) => {
                    let mut st = this.state.lock().await;
                    st.last_sign_result = Some(res);
                    st.last_signed_ms = ts_ms;
                    st.refreshing = false;
                    st.sign_failure_ms = 0;
                }
                Err(err) => {
                    tracing::warn!(error = %err, "SEI background frame_sign refresh failed");
                    let mut st = this.state.lock().await;
                    st.refreshing = false;
                    st.sign_failure_ms = now_ms();
                }
            }
        });
    }

    pub async fn begin_session(&self) {
        {
            let mut st = self.state.lock().await;
            st.sign_failure_ms = 0;
            st.next_refresh_flv_ts = Some(0);
        }
        if self.xframe.is_some() {
            self.spawn_background_refresh(now_ms());
        }
    }

    pub async fn should_refresh_signature(&self, flv_ts: u32, interval_ms: u32) -> bool {
        let mut st = self.state.lock().await;
        if st.last_sign_result.is_none() {
            st.next_refresh_flv_ts = Some(flv_ts.saturating_add(interval_ms));
            return true;
        }
        match st.next_refresh_flv_ts {
            None => {
                st.next_refresh_flv_ts = Some(flv_ts.saturating_add(interval_ms));
                false
            }
            Some(mut next) if flv_ts >= next => {
                while flv_ts >= next {
                    next = next.saturating_add(interval_ms);
                }
                st.next_refresh_flv_ts = Some(next);
                true
            }
            Some(_) => false,
        }
    }

    pub async fn signed_payload(
        &self,
        ts_ms_opt: Option<i64>,
        refresh_signature: bool,
    ) -> Result<Vec<u8>, String> {
        let ts_ms = ts_ms_opt.unwrap_or_else(now_ms);
        let (sign_result, signed_ms, sign_failure_ms) = {
            let st = self.state.lock().await;
            (st.last_sign_result.clone(), st.last_signed_ms, st.sign_failure_ms)
        };

        if sign_result.is_some() && sign_failure_ms > 0 {
            let age_ms = if signed_ms > 0 {
                ts_ms - signed_ms
            } else {
                999_999
            };
            if refresh_signature && (now_ms() - sign_failure_ms) >= 10_000 && self.xframe.is_some() {
                self.spawn_background_refresh(ts_ms);
            }
            if age_ms > 90_000 {
                return Err(
                    "Frame-sign API unavailable; skipping stale SEI signature while retrying in background."
                        .to_string(),
                );
            }
        }

        if sign_result.is_none() {
            // Never block the FLV relay loop on HTTP XFrameSign I/O; refresh asynchronously in background.
            if self.xframe.is_some() && (sign_failure_ms == 0 || (now_ms() - sign_failure_ms) >= 5_000) {
                self.spawn_background_refresh(ts_ms);
            }
            return Err("XFrameSign signature pending/unavailable (background refresh scheduled)".to_string());
        } else if refresh_signature && sign_failure_ms == 0 && self.xframe.is_some() {
            self.spawn_background_refresh(ts_ms);
        }

        let idx = {
            let mut st = self.state.lock().await;
            st.index += 1;
            st.index
        };

        let val = serde_json::json!({
            "live_sei_game_moment": { "timestamp": ts_ms },
            "live_sei_mute_mic": { "is_mute_mic": 0 },
            "push_video_height": self.params.height,
            "push_video_width": self.params.width,
            "sei_index": idx,
            "signResult": sign_result,
            "ts": ts_ms.to_string(),
            "ttls_live_scene": "live_studio",
        });
        let mut out = b"JSON".to_vec();
        out.extend_from_slice(serde_json::to_string(&val).unwrap_or_default().as_bytes());
        Ok(out)
    }

    pub async fn startup_signed_payload(&self, ts_ms_opt: Option<i64>) -> Result<Vec<u8>, String> {
        let ts_ms = ts_ms_opt.unwrap_or_else(now_ms);
        let (sign_result, sign_failure_ms) = {
            let st = self.state.lock().await;
            (st.last_sign_result.clone(), st.sign_failure_ms)
        };
        let sign_result = match sign_result {
            Some(r) => r,
            None => {
                // Non-blocking: schedule background fetch instead of stalling or aborting FLV stream.
                if self.xframe.is_some()
                    && (sign_failure_ms == 0 || (now_ms() - sign_failure_ms) >= 5_000)
                {
                    self.spawn_background_refresh(ts_ms);
                }
                return Err(
                    "XFrameSign startup signature pending/unavailable (background refresh scheduled)"
                        .to_string(),
                );
            }
        };
        let idx = {
            let mut st = self.state.lock().await;
            st.index += 1;
            st.index
        };
        let val = serde_json::json!({
            "live_sei_mute_mic": { "is_mute_mic": 0 },
            "push_video_height": self.params.height,
            "push_video_width": self.params.width,
            "sei_index": idx,
            "signResult": sign_result,
            "ttls_live_scene": "live_studio",
        });
        let mut out = b"JSON".to_vec();
        out.extend_from_slice(serde_json::to_string(&val).unwrap_or_default().as_bytes());
        Ok(out)
    }

    pub async fn reused_signed_payload(&self) -> Result<Vec<u8>, String> {
        let signed_ms = { self.state.lock().await.last_signed_ms };
        let cur = now_ms();
        let ts = if signed_ms == 0 || (cur - signed_ms) > 10_000 {
            cur
        } else {
            signed_ms
        };
        self.signed_payload(Some(ts), false).await
    }

    pub async fn small_payload(&self, ts_ms_opt: Option<i64>) -> Vec<u8> {
        let ts_ms = ts_ms_opt.unwrap_or_else(now_ms);
        let idx = {
            let mut st = self.state.lock().await;
            st.index += 1;
            st.index
        };
        let val = serde_json::json!({
            "sei_index": idx,
            "video_e2e_delay": {
                "capture_window": ts_ms,
                "encode": ts_ms + 110,
            }
        });
        let mut out = b"JSON".to_vec();
        out.extend_from_slice(serde_json::to_string(&val).unwrap_or_default().as_bytes());
        out
    }
}

/// Zero-copy FLV tag representation backed by `Bytes`.
#[derive(Debug, Clone)]
pub struct FlvTag {
    pub tag_type: u8,
    pub timestamp_ms: u32,
    pub data: Bytes,
}

impl FlvTag {
    pub fn encode_into(&self, dst: &mut BytesMut) {
        let len = self.data.len() as u32;
        dst.reserve(11 + self.data.len() + 4);
        dst.put_u8(self.tag_type);
        dst.put_slice(&write_u24_be(len));
        dst.put_slice(&pack_flv_ts(self.timestamp_ms));
        dst.put_slice(&[0u8, 0, 0]); // StreamID = 0
        dst.put_slice(&self.data);
        dst.put_u32(len + 11);
    }
}

/// Incremental zero-copy FLV demuxer using `BytesMut`.
#[derive(Default)]
pub struct FlvDemuxer {
    buf: BytesMut,
    header_parsed: bool,
    header_bytes: [u8; 13],
}

impl FlvDemuxer {
    pub fn new() -> Self {
        Self {
            buf: BytesMut::with_capacity(64 * 1024),
            header_parsed: false,
            header_bytes: [0u8; 13],
        }
    }

    pub fn push_bytes(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    pub fn header(&self) -> Option<&[u8; 13]> {
        if self.header_parsed {
            Some(&self.header_bytes)
        } else {
            None
        }
    }

    pub fn try_read_header(&mut self) -> Result<Option<[u8; 13]>, String> {
        if self.header_parsed {
            return Ok(Some(self.header_bytes));
        }
        if self.buf.len() < 13 {
            return Ok(None);
        }
        if &self.buf[0..3] != b"FLV" {
            return Err("Invalid FLV signature".to_string());
        }
        self.header_bytes.copy_from_slice(&self.buf[..13]);
        self.buf.advance(13);
        self.header_parsed = true;
        Ok(Some(self.header_bytes))
    }

    pub fn next_tag(&mut self) -> Option<FlvTag> {
        if !self.header_parsed || self.buf.len() < 11 {
            return None;
        }
        let data_size = read_u24_be(&self.buf[1..4]) as usize;
        let total = 11 + data_size + 4;
        if self.buf.len() < total {
            return None;
        }
        let tag_type = self.buf[0];
        let timestamp_ms = unpack_flv_ts(&self.buf[..11]);
        self.buf.advance(11);
        let data = self.buf.split_to(data_size).freeze();
        self.buf.advance(4); // PreviousTagSize
        Some(FlvTag {
            tag_type,
            timestamp_ms,
            data,
        })
    }
}

/// Statistics for an FLV SEI injection pass.
#[derive(Debug, Default, Clone, Copy)]
pub struct SeiStreamStats {
    pub video_tags: u64,
    pub injected_nals: u64,
    pub signed_nals: u64,
    pub small_nals: u64,
    pub sign_skips: u64,
}

/// Pure-Rust async FLV stream injector: reads FLV from `src`, injects H.264/HEVC SEI NALU 100
/// according to `StudioSeiPacer`, and writes muxed FLV tags to `dst` via `BytesMut`.
pub async fn inject_flv_stream<R, W>(
    mut src: R,
    mut dst: W,
    signer: &LocalSeiSigner,
) -> Result<SeiStreamStats, String>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut demux = FlvDemuxer::new();
    let mut read_buf = vec![0u8; 32 * 1024];
    let mut out_buf = BytesMut::with_capacity(64 * 1024);
    let mut pacer = StudioSeiPacer::new();
    let mut stats = SeiStreamStats::default();
    let mut header_written = false;
    let mut last_sign_warn: Option<Instant> = None;

    loop {
        let n = src
            .read(&mut read_buf)
            .await
            .map_err(|e| format!("FLV read error: {e}"))?;
        if n == 0 {
            break;
        }
        demux.push_bytes(&read_buf[..n]);

        if !header_written {
            if let Some(hdr) = demux.try_read_header()? {
                signer.begin_session().await;
                dst.write_all(&hdr)
                    .await
                    .map_err(|e| format!("FLV header write error: {e}"))?;
                header_written = true;
            } else {
                continue;
            }
        }

        while let Some(mut tag) = demux.next_tag() {
            if tag.tag_type == 9 {
                stats.video_tags += 1;
                if video_tag_accepts_sei(&tag.data) {
                    let due = pacer.due(tag.timestamp_ms);
                    if !due.is_empty() {
                        let hevc = (tag.data[0] & 0x80) != 0;
                        let mut nals = Vec::with_capacity(due.len());
                        for kind in due {
                            let maybe_payload: Option<Vec<u8>> = match kind {
                                SeiKind::Startup => match signer.startup_signed_payload(None).await {
                                    Ok(p) => {
                                        stats.signed_nals += 1;
                                        Some(p)
                                    }
                                    Err(err) => {
                                        stats.sign_skips += 1;
                                        if last_sign_warn
                                            .is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
                                        {
                                            tracing::warn!(
                                                target: "sei_proxy",
                                                error = %err,
                                                "SEI startup signature skipped; continuing FLV relay"
                                            );
                                            last_sign_warn = Some(Instant::now());
                                        }
                                        None
                                    }
                                },
                                SeiKind::Small => {
                                    stats.small_nals += 1;
                                    Some(signer.small_payload(None).await)
                                }
                                SeiKind::SignedReuse => {
                                    match signer.reused_signed_payload().await {
                                        Ok(p) => {
                                            stats.signed_nals += 1;
                                            Some(p)
                                        }
                                        Err(err) => {
                                            stats.sign_skips += 1;
                                            if last_sign_warn.is_none_or(|t| {
                                                t.elapsed() >= Duration::from_secs(10)
                                            }) {
                                                tracing::warn!(
                                                    target: "sei_proxy",
                                                    error = %err,
                                                    "SEI reused signature skipped; continuing FLV relay"
                                                );
                                                last_sign_warn = Some(Instant::now());
                                            }
                                            None
                                        }
                                    }
                                }
                                SeiKind::SignedNew => {
                                    let refresh = signer
                                        .should_refresh_signature(tag.timestamp_ms, 30_000)
                                        .await;
                                    match signer.signed_payload(None, refresh).await {
                                        Ok(p) => {
                                            stats.signed_nals += 1;
                                            Some(p)
                                        }
                                        Err(err) => {
                                            stats.sign_skips += 1;
                                            if last_sign_warn.is_none_or(|t| {
                                                t.elapsed() >= Duration::from_secs(10)
                                            }) {
                                                tracing::warn!(
                                                    target: "sei_proxy",
                                                    error = %err,
                                                    "SEI signed payload skipped; continuing FLV relay"
                                                );
                                                last_sign_warn = Some(Instant::now());
                                            }
                                            None
                                        }
                                    }
                                }
                            };
                            if let Some(payload) = maybe_payload {
                                nals.push(if hevc {
                                    build_hevc_sei100(&payload)
                                } else {
                                    build_h264_sei100(&payload)
                                });
                            }
                        }
                        if !nals.is_empty() {
                            let (injected_data, ok) = inject_sei_into_tag(&tag.data, &nals);
                            if ok {
                                stats.injected_nals += nals.len() as u64;
                                tag.data = Bytes::from(injected_data);
                            }
                        }
                    }
                }
            }
            out_buf.clear();
            tag.encode_into(&mut out_buf);
            dst.write_all(&out_buf)
                .await
                .map_err(|e| format!("FLV tag write error: {e}"))?;
        }
        dst.flush()
            .await
            .map_err(|e| format!("FLV flush error: {e}"))?;
    }

    Ok(stats)
}

#[derive(Debug, Clone)]
pub struct SeiProxyConfig {
    pub ffmpeg_bin: String,
    pub listen_host: String,
    pub listen_port: u16,
    pub output_url: String,
    pub signer_params: SeiSignerParams,
    pub listen_timeout_secs: u32,
}

impl SeiProxyConfig {
    pub fn listen_url(&self) -> String {
        format!("rtmp://{}:{}/live/obs", self.listen_host, self.listen_port)
    }
}

/// Handle to a running in-process SEI proxy task.
pub struct SeiProxyHandle {
    stop_tx: watch::Sender<bool>,
    alive: Arc<AtomicBool>,
    pub listen_url: String,
    pub listen_port: u16,
}

impl SeiProxyHandle {
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        let _ = self.stop_tx.send(true);
    }
}

/// Builds FFmpeg CLI arguments for a single-process transparent RTMP/RTMPS relay
/// (zero SEI injection, zero `XFrameSign`, `-c copy`) used for `--proxy-only` and Streamlabs.
pub fn build_transparent_relay_args(
    listen_url: &str,
    output_url: &str,
    listen_timeout_secs: u32,
) -> Vec<String> {
    vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-listen".to_string(),
        "1".to_string(),
        "-timeout".to_string(),
        listen_timeout_secs.max(1).to_string(),
        "-i".to_string(),
        listen_url.to_string(),
        "-map".to_string(),
        "0:v:0?".to_string(),
        "-map".to_string(),
        "0:a:0?".to_string(),
        "-c".to_string(),
        "copy".to_string(),
        "-f".to_string(),
        "flv".to_string(),
        output_url.to_string(),
    ]
}

/// Redacts RTMP/RTMPS stream keys & query parameters before writing FFmpeg stderr to `daemon.log`.
pub fn sanitize_ffmpeg_stderr_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(pos) = rest.find("rtmp://").or_else(|| rest.find("rtmps://")) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let end = after
            .find(|c: char| c.is_whitespace() || c == '\'' || c == '"' || c == ')')
            .unwrap_or(after.len());
        let url = &after[..end];
        // Keep scheme://host[:port]/app and redact stream key / query string
        let mut slash_count = 0usize;
        let mut cut = url.len();
        for (idx, ch) in url.char_indices() {
            if ch == '?' {
                cut = cut.min(idx);
                break;
            }
            if ch == '/' {
                slash_count += 1;
                if slash_count == 4 {
                    cut = idx + 1;
                    break;
                }
            }
        }
        if cut < url.len() {
            out.push_str(&url[..cut]);
            out.push_str("***");
        } else {
            out.push_str(url);
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn spawn_stderr_logger(
    role: &'static str,
    stderr: tokio::process::ChildStderr,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                tracing::warn!(
                    target: "sei_proxy",
                    role = role,
                    "ffmpeg: {}",
                    sanitize_ffmpeg_stderr_line(trimmed)
                );
            }
        }
    })
}

/// Start an in-process transparent RTMP/RTMPS relay (`-c copy`, no SEI/XFrameSign) that listens
/// on `rtmp://{listen_host}:{listen_port}/live/obs` and forwards directly to `output_url`.
pub fn spawn_transparent_rtmp_relay(
    ffmpeg_bin: String,
    listen_host: String,
    listen_port: u16,
    output_url: String,
    listen_timeout_secs: u32,
) -> SeiProxyHandle {
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let alive = Arc::new(AtomicBool::new(true));
    let alive_clone = Arc::clone(&alive);
    let listen_url = format!("rtmp://{listen_host}:{listen_port}/live/obs");
    let listen_url_task = listen_url.clone();

    tokio::spawn(async move {
        let mut recover_count = 0usize;
        let mut last_recover = Instant::now();

        while !*stop_rx.borrow() {
            let args = build_transparent_relay_args(
                &listen_url_task,
                &output_url,
                listen_timeout_secs,
            );
            let mut cmd = Command::new(&ffmpeg_bin);
            cmd.args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let Ok(mut child) = cmd.spawn() else {
                tracing::error!("Failed to spawn transparent FFmpeg RTMP relay");
                break;
            };
            let stderr_task = child
                .stderr
                .take()
                .map(|s| spawn_stderr_logger("transparent_relay", s));

            tokio::select! {
                res = child.wait() => {
                    if let Some(t) = stderr_task {
                        let _ = tokio::time::timeout(Duration::from_millis(200), t).await;
                    }
                    if *stop_rx.borrow() {
                        break;
                    }
                    if last_recover.elapsed().as_secs_f64() > PUSH_RECOVERY_COOLDOWN_SECS {
                        recover_count = 0;
                    }
                    recover_count += 1;
                    last_recover = Instant::now();
                    tracing::warn!(status = ?res, attempt = recover_count, "Transparent RTMP relay cycle ended");
                    if recover_count > MAX_PUSH_RECOVERIES {
                        break;
                    }
                    let delay = PUSH_RECOVERY_BACKOFF_SECS[(recover_count - 1).min(PUSH_RECOVERY_BACKOFF_SECS.len() - 1)];
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
                        _ = stop_rx.changed() => break,
                    }
                }
                _ = stop_rx.changed() => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    if let Some(t) = stderr_task {
                        t.abort();
                    }
                    break;
                }
            }
        }

        alive_clone.store(false, Ordering::Relaxed);
    });

    SeiProxyHandle {
        stop_tx,
        alive,
        listen_url,
        listen_port,
    }
}

/// Start an in-process SEI proxy that listens via FFmpeg RTMP listener, pipes FLV through
/// the pure-Rust `inject_flv_stream` engine, and pushes to TikTok RTMP with keyframe recovery.
pub fn spawn_sei_proxy(config: SeiProxyConfig, xframe: XFrameSign) -> SeiProxyHandle {
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let alive = Arc::new(AtomicBool::new(true));
    let alive_clone = Arc::clone(&alive);
    let listen_url = config.listen_url();
    let listen_port = config.listen_port;
    let signer = LocalSeiSigner::new(config.signer_params.clone(), Some(xframe));

    tokio::spawn(async move {
        let mut recover_count = 0usize;
        let mut last_recover = Instant::now();

        while !*stop_rx.borrow() {
            let mut listen_cmd = Command::new(&config.ffmpeg_bin);
            listen_cmd
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "warning",
                    "-listen",
                    "1",
                    "-timeout",
                    &config.listen_timeout_secs.max(1).to_string(),
                    "-i",
                    &config.listen_url(),
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0?",
                    "-c",
                    "copy",
                    "-bsf:v",
                    "filter_units=remove_types=6",
                    "-map_metadata",
                    "-1",
                    "-f",
                    "flv",
                    "pipe:1",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let Ok(mut listen_child) = listen_cmd.spawn() else {
                tracing::error!("Failed to spawn FFmpeg RTMP listener");
                break;
            };
            let listen_stderr_task = listen_child
                .stderr
                .take()
                .map(|s| spawn_stderr_logger("listen", s));
            let Some(listen_stdout) = listen_child.stdout.take() else {
                let _ = listen_child.kill().await;
                let _ = listen_child.wait().await;
                break;
            };

            let mut push_cmd = Command::new(&config.ffmpeg_bin);
            push_cmd
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "warning",
                    "-rw_timeout",
                    "15000000",
                    "-f",
                    "flv",
                    "-i",
                    "pipe:0",
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0?",
                    "-c",
                    "copy",
                    "-f",
                    "flv",
                    &config.output_url,
                ])
                .stdin(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let Ok(mut push_child) = push_cmd.spawn() else {
                let _ = listen_child.kill().await;
                let _ = listen_child.wait().await;
                break;
            };
            let push_stderr_task = push_child
                .stderr
                .take()
                .map(|s| spawn_stderr_logger("push", s));
            let Some(push_stdin) = push_child.stdin.take() else {
                let _ = listen_child.kill().await;
                let _ = listen_child.wait().await;
                let _ = push_child.kill().await;
                let _ = push_child.wait().await;
                break;
            };

            tokio::select! {
                res = inject_flv_stream(listen_stdout, push_stdin, &signer) => {
                    let _ = listen_child.kill().await;
                    let _ = listen_child.wait().await;
                    let _ = push_child.kill().await;
                    let _ = push_child.wait().await;
                    if let Some(t) = listen_stderr_task {
                        let _ = tokio::time::timeout(Duration::from_millis(200), t).await;
                    }
                    if let Some(t) = push_stderr_task {
                        let _ = tokio::time::timeout(Duration::from_millis(200), t).await;
                    }
                    if let Err(err) = res {
                        if last_recover.elapsed().as_secs_f64() > PUSH_RECOVERY_COOLDOWN_SECS {
                            recover_count = 0;
                        }
                        recover_count += 1;
                        last_recover = Instant::now();
                        tracing::warn!(error = %err, attempt = recover_count, "SEI proxy relay cycle ended with error");
                        if recover_count > MAX_PUSH_RECOVERIES {
                            break;
                        }
                        let delay = PUSH_RECOVERY_BACKOFF_SECS[(recover_count - 1).min(PUSH_RECOVERY_BACKOFF_SECS.len() - 1)];
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
                            _ = stop_rx.changed() => break,
                        }
                    }
                }
                _ = stop_rx.changed() => {
                    let _ = listen_child.kill().await;
                    let _ = listen_child.wait().await;
                    let _ = push_child.kill().await;
                    let _ = push_child.wait().await;
                    if let Some(t) = listen_stderr_task {
                        t.abort();
                    }
                    if let Some(t) = push_stderr_task {
                        t.abort();
                    }
                    break;
                }
            }
        }

        alive_clone.store(false, Ordering::Relaxed);
    });

    SeiProxyHandle {
        stop_tx,
        alive,
        listen_url,
        listen_port,
    }
}

/// Pure-Rust TCP FLV-over-TCP SEI proxy (no FFmpeg subprocess) for direct FLV TCP connections
/// on configurable ports (`:19350-19449`).
pub async fn bind_tcp_flv_sei_proxy(
    listen_addr: &str,
    upstream_addr: String,
    signer: LocalSeiSigner,
) -> Result<SeiProxyHandle, String> {
    let listener = TcpListener::bind(listen_addr)
        .await
        .map_err(|e| format!("TCP bind {listen_addr} failed: {e}"))?;
    let local_addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let alive = Arc::new(AtomicBool::new(true));
    let alive_clone = Arc::clone(&alive);

    tokio::spawn(async move {
        loop {
            tokio::select! {
                accept_res = listener.accept() => {
                    let Ok((inbound, _peer)) = accept_res else {
                        break;
                    };
                    let upstream = upstream_addr.clone();
                    let s = signer.clone();
                    tokio::spawn(async move {
                        if let Ok(outbound) = tokio::net::TcpStream::connect(&upstream).await {
                            let _ = inject_flv_stream(inbound, outbound, &s).await;
                        }
                    });
                }
                _ = stop_rx.changed() => {
                    break;
                }
            }
        }
        alive_clone.store(false, Ordering::Relaxed);
    });

    Ok(SeiProxyHandle {
        stop_tx,
        alive,
        listen_url: format!("tcp://{local_addr}"),
        listen_port: local_addr.port(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rbsp_escape_and_sei_nalu_builders() {
        assert_eq!(sei_size_bytes(100), vec![100]);
        assert_eq!(sei_size_bytes(300), vec![255, 45]);
        assert_eq!(escape_rbsp(&[0x00, 0x00, 0x01]), vec![0x00, 0x00, 0x03, 0x01]);
        assert_eq!(escape_rbsp(&[0x00, 0x00, 0x03]), vec![0x00, 0x00, 0x03, 0x03]);
        assert_eq!(escape_rbsp(&[0x00, 0x00, 0x04]), vec![0x00, 0x00, 0x04]);

        let h264 = build_h264_sei100(b"JSON{}");
        assert_eq!(h264[0], 0x06);
        assert_eq!(h264[1], 100);
        assert_eq!(h264[2], 6);
        assert_eq!(*h264.last().unwrap(), 0x80);

        let hevc = build_hevc_sei100(b"JSON{}");
        assert_eq!(&hevc[0..2], &[0x4E, 0x01]);
        assert_eq!(hevc[2], 100);
    }

    #[test]
    fn test_flv_tag_injection_h264_and_hevc() {
        // AVC NALU video tag: keyframe (1<<4)|7 = 0x17, packet_type=1, cts=0,0,0, body=0xAA,0xBB
        let avc_tag = vec![0x17, 0x01, 0x00, 0x00, 0x00, 0xAA, 0xBB];
        assert!(video_tag_accepts_sei(&avc_tag));
        assert!(is_video_keyframe(&avc_tag));
        assert!(!is_video_seq_header(&avc_tag));

        let sei = build_h264_sei100(b"JSON{\"ok\":1}");
        let (out, ok) = inject_sei_into_tag(&avc_tag, std::slice::from_ref(&sei));
        assert!(ok);
        assert_eq!(&out[0..5], &avc_tag[0..5]);
        let nal_len = u32::from_be_bytes([out[5], out[6], out[7], out[8]]) as usize;
        assert_eq!(nal_len, sei.len());
        assert_eq!(&out[9..9 + nal_len], &sei[..]);
        assert_eq!(&out[9 + nal_len..], &[0xAA, 0xBB]);

        // Enhanced FLV HEVC packet_type=3 (CodedFramesX): byte0 = 0x80 | (1<<4) | 3 = 0x93, fourcc = hvc1
        let hevc_tag = vec![0x93, b'h', b'v', b'c', b'1', 0xCC, 0xDD];
        assert!(video_tag_accepts_sei(&hevc_tag));
        assert!(is_video_keyframe(&hevc_tag));
        let hevc_sei = build_hevc_sei100(b"JSON{}");
        let (out_hevc, ok_hevc) = inject_sei_into_tag(&hevc_tag, &[hevc_sei]);
        assert!(ok_hevc);
        assert_eq!(&out_hevc[0..5], &hevc_tag[0..5]);
    }

    #[test]
    fn test_studio_sei_pacer_cadence() {
        let mut pacer = StudioSeiPacer::new();
        assert_eq!(pacer.due(1000), vec![SeiKind::Startup, SeiKind::Small]);
        assert_eq!(pacer.due(1016), vec![SeiKind::SignedNew]);
        assert_eq!(pacer.due(1700), vec![SeiKind::SignedReuse]);
        assert_eq!(pacer.due(2000), vec![SeiKind::SignedNew]);
        assert_eq!(pacer.due(3000), vec![SeiKind::SignedReuse, SeiKind::Small]);
    }

    #[tokio::test]
    async fn test_inject_flv_stream_end_to_end() {
        let mut input = BytesMut::new();
        // FLV header (9 bytes) + PrevTagSize0 (4 bytes)
        input.put_slice(b"FLV\x01\x05\x00\x00\x00\x09\x00\x00\x00\x00");
        // Video keyframe AVC tag at ts=0
        let tag = FlvTag {
            tag_type: 9,
            timestamp_ms: 0,
            data: Bytes::from_static(&[0x17, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x65]),
        };
        tag.encode_into(&mut input);

        let signer = LocalSeiSigner::new(
            SeiSignerParams {
                uid: "100".into(),
                device_id: "200".into(),
                room_id: "300".into(),
                aid: "8311".into(),
                width: 1080,
                height: 1920,
            },
            None,
        );
        signer
            .set_mock_signature(
                FrameSignResult {
                    frametype: "2".into(),
                    lid: "1877999593".into(),
                    signinfo: "test_info".into(),
                    signvalue: "test_val".into(),
                    signversion: "1.0".into(),
                },
                1_700_000_000_000,
            )
            .await;

        let mut output = Vec::new();
        let stats = inject_flv_stream(&input[..], &mut output, &signer)
            .await
            .expect("inject_flv_stream");
        assert_eq!(stats.video_tags, 1);
        assert_eq!(stats.injected_nals, 2); // Startup + Small at ts=0
        assert_eq!(stats.signed_nals, 1);
        assert_eq!(stats.small_nals, 1);
        assert!(output.len() > input.len());

        // Verify output parses cleanly as valid FLV
        let mut out_demux = FlvDemuxer::new();
        out_demux.push_bytes(&output);
        assert!(out_demux.try_read_header().unwrap().is_some());
        let out_tag = out_demux.next_tag().expect("decoded output tag");
        assert_eq!(out_tag.tag_type, 9);
        assert!(out_tag.data.len() > tag.data.len());
    }

    #[test]
    fn test_build_transparent_relay_args_copy_without_sei() {
        let args = build_transparent_relay_args(
            "rtmp://10.200.9.2:19355/live",
            "rtmps://live.example.com:443/app/key",
            300,
        );
        assert!(args.windows(2).any(|w| w == ["-listen", "1"]));
        assert!(args.windows(2).any(|w| w == ["-i", "rtmp://10.200.9.2:19355/live"]));
        assert!(args.windows(2).any(|w| w == ["-c", "copy"]));
        assert!(args.windows(2).any(|w| w == ["-f", "flv"]));
        assert_eq!(
            args.last().map(String::as_str),
            Some("rtmps://live.example.com:443/app/key")
        );
        assert!(!args.iter().any(|a| a.contains("filter_units") || a.contains("sei_user_data")));
    }

    #[test]
    fn test_sanitize_ffmpeg_stderr_redacts_stream_keys() {
        let raw = "Error writing to 'rtmps://push-rtmp.tiktokcdn.com/stage/secret_stream_key_123?expire=999': Broken pipe";
        let safe = sanitize_ffmpeg_stderr_line(raw);
        assert!(safe.contains("rtmps://push-rtmp.tiktokcdn.com/stage/***"));
        assert!(!safe.contains("secret_stream_key_123"));
        assert!(!safe.contains("expire=999"));
        assert!(safe.contains("Broken pipe"));
    }

    #[tokio::test]
    async fn test_inject_flv_stream_survives_xframesign_outage_without_abort() {
        let mut input = BytesMut::new();
        input.put_slice(b"FLV\x01\x05\x00\x00\x00\x09\x00\x00\x00\x00");
        let tag = FlvTag {
            tag_type: 9,
            timestamp_ms: 0,
            data: Bytes::from_static(&[0x17, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x65]),
        };
        tag.encode_into(&mut input);

        // No XFrameSign client and no cached signature -> must NOT abort the FLV relay
        let signer = LocalSeiSigner::new(
            SeiSignerParams {
                uid: "100".into(),
                device_id: "200".into(),
                room_id: "300".into(),
                aid: "8311".into(),
                width: 1080,
                height: 1920,
            },
            None,
        );

        let mut output = Vec::new();
        let stats = inject_flv_stream(&input[..], &mut output, &signer)
            .await
            .expect("FLV stream must survive XFrameSign outage");
        assert_eq!(stats.video_tags, 1);
        assert_eq!(stats.signed_nals, 0);
        assert_eq!(stats.small_nals, 1);
        assert_eq!(stats.sign_skips, 1);
        assert_eq!(stats.injected_nals, 1);

        let mut out_demux = FlvDemuxer::new();
        out_demux.push_bytes(&output);
        assert!(out_demux.try_read_header().unwrap().is_some());
        assert!(out_demux.next_tag().is_some());
    }
}
