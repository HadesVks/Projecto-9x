//! Byte-accurate Rust port of `tiktok/Libs/log_encrypt_codec.py`.
//!
//! Encrypts TikTok LIVE Studio desktop `device_register` payloads using the
//! custom S-box + 32-bit word rotation + XOR block cipher over pako-style gzip.

use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub const BLOCK_SIZE: usize = 16;
pub const DEFAULT_LOG_ENCRYPT_KEY: &str = "I+D&*76:j27kVH<us9&d";

pub const SBOX0: [u8; 256] = [
    99, 124, 119, 123, 242, 107, 111, 197, 48, 1, 103, 43, 254, 215, 171, 118,
    202, 130, 201, 125, 250, 89, 71, 240, 173, 212, 162, 175, 156, 164, 114, 192,
    183, 253, 147, 38, 54, 63, 247, 204, 52, 165, 229, 241, 113, 216, 49, 21,
    4, 199, 35, 195, 24, 150, 5, 154, 7, 18, 128, 226, 235, 39, 178, 117,
    9, 131, 44, 26, 27, 110, 90, 160, 82, 59, 214, 179, 41, 227, 47, 132,
    83, 209, 0, 237, 32, 252, 177, 91, 106, 203, 190, 57, 74, 76, 88, 207,
    208, 239, 170, 251, 67, 77, 51, 133, 69, 249, 2, 127, 80, 60, 159, 168,
    81, 163, 64, 143, 146, 157, 56, 245, 188, 182, 218, 33, 16, 255, 243, 210,
    205, 12, 19, 236, 95, 151, 68, 23, 196, 167, 126, 61, 100, 93, 25, 115,
    96, 129, 79, 220, 34, 42, 144, 136, 70, 238, 184, 20, 222, 94, 11, 219,
    224, 50, 58, 10, 73, 6, 36, 92, 194, 211, 172, 98, 145, 149, 228, 121,
    231, 200, 55, 109, 141, 213, 78, 169, 108, 86, 244, 234, 101, 122, 174, 8,
    186, 120, 37, 46, 28, 166, 180, 198, 232, 221, 116, 31, 75, 189, 139, 138,
    112, 62, 181, 102, 72, 3, 246, 14, 97, 53, 87, 185, 134, 193, 29, 158,
    225, 248, 152, 17, 105, 217, 142, 148, 155, 30, 135, 233, 206, 85, 40, 223,
    140, 161, 137, 13, 191, 230, 66, 104, 65, 153, 45, 15, 176, 84, 187, 22,
];

pub const SBOX1: [u8; 256] = [
    82, 9, 106, 213, 48, 54, 165, 56, 191, 64, 163, 158, 129, 243, 215, 251,
    124, 227, 57, 130, 155, 47, 255, 135, 52, 142, 67, 68, 196, 222, 233, 203,
    84, 123, 148, 50, 166, 194, 35, 61, 238, 76, 149, 11, 66, 250, 195, 78,
    8, 46, 161, 102, 40, 217, 36, 178, 118, 91, 162, 73, 109, 139, 209, 37,
    114, 248, 246, 100, 134, 104, 152, 22, 212, 164, 92, 204, 93, 101, 182, 146,
    108, 112, 72, 80, 253, 237, 185, 218, 94, 21, 70, 87, 167, 141, 157, 132,
    144, 216, 171, 0, 140, 188, 211, 10, 247, 228, 88, 5, 184, 179, 69, 6,
    208, 44, 30, 143, 202, 63, 15, 2, 193, 175, 189, 3, 1, 19, 138, 107,
    58, 145, 17, 65, 79, 103, 220, 234, 151, 242, 207, 206, 240, 180, 230, 115,
    150, 172, 116, 34, 231, 173, 53, 133, 226, 249, 55, 232, 28, 117, 223, 110,
    71, 241, 26, 113, 29, 41, 197, 137, 111, 183, 98, 14, 170, 24, 190, 27,
    252, 86, 62, 75, 198, 210, 121, 32, 154, 219, 192, 254, 120, 205, 90, 244,
    31, 221, 168, 51, 136, 7, 199, 49, 177, 18, 16, 89, 39, 128, 236, 95,
    96, 81, 127, 169, 25, 181, 74, 13, 45, 229, 122, 159, 147, 201, 156, 239,
    160, 224, 59, 77, 174, 42, 245, 176, 200, 235, 187, 60, 131, 83, 153, 97,
    23, 43, 4, 126, 186, 119, 214, 38, 225, 105, 20, 99, 85, 33, 12, 125,
];

fn write_utf_js(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for code in text.encode_utf16() {
        if code <= 127 {
            out.push(code as u8);
        } else if code <= 2047 {
            out.push((192 | ((31 & code) >> 6)) as u8);
            out.push((128 | (63 & code)) as u8);
        } else if (2048..=55295).contains(&code) || code >= 57344 {
            out.push((224 | ((15 & code) >> 12)) as u8);
            out.push((128 | ((63 & code) >> 6)) as u8);
            out.push((128 | (63 & code)) as u8);
        }
    }
    out
}

fn js_strlen(text: &str) -> usize {
    text.encode_utf16().count()
}

pub fn derive_std_key(key: &str) -> [u32; 4] {
    let mut key_bytes = [0u8; 16];
    let utf_bytes = write_utf_js(key);
    let key_len = js_strlen(key);
    let copy_size = key_len.min(16);

    for (idx, slot) in key_bytes.iter_mut().enumerate().take(copy_size) {
        *slot = utf_bytes.get(idx).copied().unwrap_or(0);
    }
    for idx in copy_size..16 {
        key_bytes[idx] = SBOX1[key_bytes[idx - copy_size] as usize];
    }
    for byte in &mut key_bytes {
        *byte = SBOX0[*byte as usize];
    }

    bytes_to_words(&key_bytes)
}

#[inline]
fn bytes_to_words(block: &[u8; 16]) -> [u32; 4] {
    [
        u32::from_be_bytes([block[0], block[1], block[2], block[3]]),
        u32::from_be_bytes([block[4], block[5], block[6], block[7]]),
        u32::from_be_bytes([block[8], block[9], block[10], block[11]]),
        u32::from_be_bytes([block[12], block[13], block[14], block[15]]),
    ]
}

#[inline]
fn words_to_bytes(words: [u32; 4]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, w) in words.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
    }
    out
}

#[inline]
fn xor_mix(std_key: &[u32; 4], block: &[u8; 16]) -> [u8; 16] {
    let w = bytes_to_words(block);
    words_to_bytes([
        w[0] ^ std_key[0],
        w[1] ^ std_key[1],
        w[2] ^ std_key[2],
        w[3] ^ std_key[3],
    ])
}

#[inline]
fn rot_transform_encrypt(block: &[u8; 16]) -> [u8; 16] {
    let w = bytes_to_words(block);
    words_to_bytes([
        w[0],
        w[1].rotate_left(8),
        w[2].rotate_left(16),
        w[3].rotate_left(24),
    ])
}

#[inline]
fn rot_transform_decrypt(block: &[u8; 16]) -> [u8; 16] {
    let w = bytes_to_words(block);
    words_to_bytes([
        w[0],
        w[1].rotate_right(8),
        w[2].rotate_right(16),
        w[3].rotate_right(24),
    ])
}

pub fn gzip_like_pako(payload_bytes: &[u8], mtime: Option<u32>) -> Vec<u8> {
    let mtime_val = mtime.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(0)
    });

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(6));
    let _ = encoder.write_all(payload_bytes);
    let deflated = encoder.finish().unwrap_or_default();

    let mut crc = Crc::new();
    crc.update(payload_bytes);
    let crc_sum = crc.sum();
    let size = payload_bytes.len() as u32;

    let mut out = Vec::with_capacity(10 + deflated.len() + 8);
    out.extend_from_slice(&[0x1F, 0x8B, 0x08, 0x00]);
    out.extend_from_slice(&mtime_val.to_le_bytes());
    out.extend_from_slice(&[0x00, 0x03]);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&crc_sum.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out
}

/// Encrypt `payload_text` with default parameters (`magic=29795, version=3, sub_version=3`).
pub fn log_encrypt_default(payload_text: &str) -> Vec<u8> {
    log_encrypt(payload_text, 29795, 3, 3, DEFAULT_LOG_ENCRYPT_KEY, None)
}

/// Byte-accurate port of Python `log_encrypt(...)`.
pub fn log_encrypt(
    payload_text: &str,
    magic_number: u16,
    version: u8,
    sub_version: u16,
    key: &str,
    mtime: Option<u32>,
) -> Vec<u8> {
    let std_key = derive_std_key(key);
    let mut header = [
        (magic_number >> 8) as u8,
        (magic_number & 0xFF) as u8,
        version,
        0u8,
        (sub_version >> 8) as u8,
        (sub_version & 0xFF) as u8,
    ];

    let utf_payload = write_utf_js(payload_text);
    let gz = gzip_like_pako(&utf_payload, mtime);

    let mut padded = gz.clone();
    let pad_count = BLOCK_SIZE - (padded.len() % BLOCK_SIZE);
    if pad_count == BLOCK_SIZE {
        header[3] = 0;
    } else {
        header[3] = pad_count as u8;
        padded.resize(padded.len() + pad_count, pad_count as u8);
    }

    let substituted: Vec<u8> = padded.iter().map(|&b| SBOX0[b as usize]).collect();
    let block_count = gz.len().div_ceil(BLOCK_SIZE);

    let mut out = Vec::with_capacity(6 + block_count * BLOCK_SIZE);
    out.extend_from_slice(&header);

    for idx in 0..block_count {
        let mut block = [0u8; 16];
        block.copy_from_slice(&substituted[idx * BLOCK_SIZE..(idx + 1) * BLOCK_SIZE]);
        let rotated = rot_transform_encrypt(&block);
        let mixed = xor_mix(&std_key, &rotated);
        out.extend_from_slice(&mixed);
    }

    out
}

/// Decrypt a `log_encrypt` blob back into its UTF-8 payload string (for verification/tests).
pub fn log_decrypt(encrypted: &[u8], key: &str) -> Result<String, String> {
    use flate2::read::GzDecoder;
    use std::io::Read;

    if encrypted.len() < 6 {
        return Err("encrypted payload too short".to_string());
    }
    let pad_count = encrypted[3] as usize;
    let body = &encrypted[6..];
    if !body.len().is_multiple_of(BLOCK_SIZE) {
        return Err("encrypted body not a multiple of 16 bytes".to_string());
    }
    let std_key = derive_std_key(key);
    let mut plain = Vec::with_capacity(body.len());
    for chunk in body.as_chunks::<BLOCK_SIZE>().0 {
        let unxored = xor_mix(&std_key, chunk);
        let unrot = rot_transform_decrypt(&unxored);
        for b in unrot {
            plain.push(SBOX1[b as usize]);
        }
    }
    if pad_count > 0 && pad_count < BLOCK_SIZE && plain.len() >= pad_count {
        plain.truncate(plain.len() - pad_count);
    }
    let mut decoder = GzDecoder::new(&plain[..]);
    let mut text = String::new();
    decoder
        .read_to_string(&mut text)
        .map_err(|e| format!("gunzip failed: {e}"))?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sbox_inverse_property() {
        for i in 0..=255u8 {
            assert_eq!(SBOX1[SBOX0[i as usize] as usize], i);
            assert_eq!(SBOX0[SBOX1[i as usize] as usize], i);
        }
    }

    #[test]
    fn test_derive_std_key_matches_python_default_key() {
        let key = derive_std_key(DEFAULT_LOG_ENCRYPT_KEY);
        // Deterministic verification against Python `_derive_std_key("I+D&*76:j27kVH<us9&d")`
        assert_eq!(key[0], 0x3BF11BF7);
        assert_eq!(key[1], 0xE59A0580);
        assert_eq!(key[2], 0x02239A7F);
        assert_eq!(key[3], 0xB152EB9D);
    }

    #[test]
    fn test_log_encrypt_roundtrip_and_header() {
        let sample = r#"{"header":{"aid":"8311","os":"Windows"},"_gen_time":0,"magic_tag":"ss_app_log"}"#;
        let enc = log_encrypt(sample, 29795, 3, 3, DEFAULT_LOG_ENCRYPT_KEY, Some(1700000000));
        assert_eq!(enc[0], (29795u16 >> 8) as u8);
        assert_eq!(enc[1], (29795u16 & 0xFF) as u8);
        assert_eq!(enc[2], 3);
        assert_eq!(enc[4], 0);
        assert_eq!(enc[5], 3);
        assert_eq!((enc.len() - 6) % BLOCK_SIZE, 0);

        let dec = log_decrypt(&enc, DEFAULT_LOG_ENCRYPT_KEY).expect("decrypt");
        assert_eq!(dec, sample);
    }
}
