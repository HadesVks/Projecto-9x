//! TikTok LIVE Studio desktop device fingerprint generator & `/service/2/desktop/device_register/` client.
//! Faithful port of `tiktok/Libs/device_gen.py`.

use crate::domain_routing::{
    attach_webcast_ntp_t0, build_common_headers, build_endpoint, update_ntp_from_headers,
};
use crate::log_encrypt::{DEFAULT_LOG_ENCRYPT_KEY, log_encrypt};
use md5::{Digest, Md5};
use rand::Rng;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

pub const MIN_LIVE_STUDIO_VERSION: &str = "1.27.0";
pub const DEVICE_REGISTER_PATH: &str = "/service/2/desktop/device_register/";
pub const DEFAULT_LIVE_STUDIO_UPDATE_ENDPOINT: &str =
    "https://tron-sg.bytelemon.com/api/sdk/check_update";

pub const DESKTOP_DEVICE_MODELS: &[&str] = &[
    "z790 taichi lite",
    "rog strix b760-f",
    "b550 aorus elite",
    "prime z690-p",
    "tomahawk x670e",
];

pub const WINDOWS_OS_VERSIONS: &[&str] = &[
    "10.0.19045",
    "10.0.22621",
    "10.0.22631",
    "10.0.26100",
    "10.0.26200",
];

pub const COMMON_RESOLUTIONS: &[&str] = &["1920x1080", "2560x1440", "1600x900", "1366x768"];

#[derive(Debug, Clone, Copy)]
pub struct TimezoneProfile {
    pub timezone_name: &'static str,
    pub time_zone: &'static str,
    pub tz_name: &'static str,
    pub tz_offset: i32,
}

pub const TIMEZONE_PROFILES: &[TimezoneProfile] = &[
    TimezoneProfile {
        timezone_name: "Africa/Tunis",
        time_zone: "GMT+0100",
        tz_name: "Central European Standard Time",
        tz_offset: 3600,
    },
    TimezoneProfile {
        timezone_name: "Europe/Berlin",
        time_zone: "GMT+0100",
        tz_name: "W. Europe Standard Time",
        tz_offset: 3600,
    },
    TimezoneProfile {
        timezone_name: "Europe/London",
        time_zone: "GMT+0000",
        tz_name: "GMT Standard Time",
        tz_offset: 0,
    },
    TimezoneProfile {
        timezone_name: "America/New_York",
        time_zone: "GMT-0500",
        tz_name: "Eastern Standard Time",
        tz_offset: -18000,
    },
    TimezoneProfile {
        timezone_name: "Asia/Kolkata",
        time_zone: "GMT+0530",
        tz_name: "India Standard Time",
        tz_offset: 19800,
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopFingerprint {
    pub mac: String,
    pub os_version: String,
    pub device_model: String,
    pub timezone_name: String,
    pub time_zone: String,
    pub tz_name: String,
    pub tz_offset: i32,
    pub resolution: String,
    pub screen_width: String,
    pub screen_height: String,
}

pub fn version_tuple(value: &str) -> (u32, u32, u32) {
    let mut parts = [0u32; 3];
    for (idx, item) in value.split('.').take(3).enumerate() {
        parts[idx] = item.trim().parse::<u32>().unwrap_or(0);
    }
    (parts[0], parts[1], parts[2])
}

pub fn build_live_studio_browser_version(version: &str) -> String {
    format!(
        "5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
         (KHTML, like Gecko) TikTokLIVEStudio/{version} Chrome/136.0.7103.59 \
         Electron/36.4.0-alpha.17 \
         TTElectron/36.4.0-alpha.17 Safari/537.36"
    )
}

pub fn generate_private_pc_identifiers() -> (String, String) {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::thread_rng();
    let mut rand_str = |len: usize| -> String {
        (0..len)
            .map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char)
            .collect()
    };
    let pc_serial = rand_str(20);
    let pc_uuid = format!("{}-{}", Uuid::new_v4(), rand_str(16));
    (pc_uuid, pc_serial)
}

pub fn generate_random_mac() -> String {
    let mut rng = rand::thread_rng();
    let mut octets = [0u8; 6];
    rng.fill(&mut octets);
    octets[0] = (octets[0] | 0x02) & 0xFE;
    format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        octets[0], octets[1], octets[2], octets[3], octets[4], octets[5]
    )
}

pub fn generate_desktop_fingerprint() -> DesktopFingerprint {
    let mut rng = rand::thread_rng();
    let tz = TIMEZONE_PROFILES[rng.gen_range(0..TIMEZONE_PROFILES.len())];
    let resolution = COMMON_RESOLUTIONS[rng.gen_range(0..COMMON_RESOLUTIONS.len())];
    let (w, h) = resolution.split_once('x').unwrap_or(("1920", "1080"));
    DesktopFingerprint {
        mac: generate_random_mac(),
        os_version: WINDOWS_OS_VERSIONS[rng.gen_range(0..WINDOWS_OS_VERSIONS.len())].to_string(),
        device_model: DESKTOP_DEVICE_MODELS[rng.gen_range(0..DESKTOP_DEVICE_MODELS.len())]
            .to_string(),
        timezone_name: tz.timezone_name.to_string(),
        time_zone: tz.time_zone.to_string(),
        tz_name: tz.tz_name.to_string(),
        tz_offset: tz.tz_offset,
        resolution: resolution.to_string(),
        screen_width: w.to_string(),
        screen_height: h.to_string(),
    }
}

pub fn build_device_register_query_params(
    version: &str,
    pc_uuid: &str,
    pc_serial: &str,
    browser_version: &str,
    fp: &DesktopFingerprint,
) -> Vec<(String, String)> {
    vec![
        ("aid".into(), "8311".into()),
        ("channel".into(), "studio".into()),
        ("os".into(), "Windows".into()),
        ("os_version".into(), fp.os_version.clone()),
        ("device_type".into(), "PC".into()),
        ("device_platform".into(), "PC".into()),
        ("version_code".into(), version.to_string()),
        ("pc_uuid".into(), pc_uuid.to_string()),
        ("pc_serial".into(), pc_serial.to_string()),
        ("aid".into(), "8311".into()),
        ("app_name".into(), "tiktok_live_studio".into()),
        ("device_id".into(), "0".into()),
        ("install_id".into(), "0".into()),
        ("channel".into(), "studio".into()),
        ("version_code".into(), version.to_string()),
        ("device_platform".into(), "windows".into()),
        ("timezone_name".into(), fp.timezone_name.clone()),
        ("screen_width".into(), fp.screen_width.clone()),
        ("screen_height".into(), fp.screen_height.clone()),
        ("browser_language".into(), "en-US".into()),
        ("browser_platform".into(), "Win32".into()),
        ("browser_name".into(), "Mozilla".into()),
        ("browser_version".into(), browser_version.to_string()),
        ("language".into(), "en".into()),
        ("app_language".into(), "en".into()),
        ("webcast_language".into(), "en".into()),
        ("webcast_sdk_version".into(), version.replace('.', "")),
        ("live_mode".into(), "6".into()),
    ]
}

pub fn build_device_register_payload(
    version: &str,
    pc_uuid: &str,
    pc_serial: &str,
    fp: &DesktopFingerprint,
) -> serde_json::Value {
    serde_json::json!({
        "header": {
            "device_id": 0,
            "install_id": 0,
            "os": "Windows",
            "device_platform": "PC",
            "sdk_version": "1.0.2",
            "aid": "8311",
            "mc": fp.mac,
            "channel": "studio",
            "package": "tiktok_live_studio",
            "language": "en-US",
            "app_version": version,
            "os_version": fp.os_version,
            "device_model": fp.device_model,
            "time_zone": fp.time_zone,
            "tz_name": fp.tz_name,
            "tz_offset": fp.tz_offset,
            "resolution": fp.resolution,
            "app_region": "",
            "app_language": "",
            "display_name": "tiktok_live_studio",
            "pc_uuid": pc_uuid,
            "pc_serial": pc_serial,
        },
        "_gen_time": 0,
        "magic_tag": "ss_app_log",
    })
}

pub async fn fetch_live_studio_latest_version(client: &reqwest::Client) -> String {
    let endpoint = std::env::var("TIKTOK_TRON_UPDATE_ENDPOINT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_LIVE_STUDIO_UPDATE_ENDPOINT.to_string());

    let params = [
        ("pid", "7393277106664249610"),
        ("uid", "0"),
        ("branch", "studio/release/stable"),
        ("buildId", "0"),
    ];

    let resp = client
        .get(&endpoint)
        .query(&params)
        .headers(build_common_headers(None))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;

    if let Ok(r) = resp
        && let Ok(val) = r.json::<serde_json::Value>().await
        && let Some(discovered) = val
            .pointer("/data/manifest/win32/version")
            .and_then(|v| v.as_str())
    {
        if version_tuple(discovered) < version_tuple(MIN_LIVE_STUDIO_VERSION) {
            return MIN_LIVE_STUDIO_VERSION.to_string();
        }
        return discovered.to_string();
    }

    MIN_LIVE_STUDIO_VERSION.to_string()
}

pub async fn register_desktop_device_identifiers(
    timeout_secs: u64,
) -> Result<(String, String), String> {
    let client = reqwest::Client::builder()
        .build()
        .map_err(|e| format!("http client init failed: {e}"))?;
    let empty_cookies = HashMap::new();

    let version = fetch_live_studio_latest_version(&client).await;
    let (pc_uuid, pc_serial) = generate_private_pc_identifiers();
    let fp = generate_desktop_fingerprint();
    let browser_version = build_live_studio_browser_version(&version);

    let params = build_device_register_query_params(
        &version,
        &pc_uuid,
        &pc_serial,
        &browser_version,
        &fp,
    );
    let payload = build_device_register_payload(&version, &pc_uuid, &pc_serial, &fp);
    let payload_text =
        serde_json::to_string(&payload).map_err(|e| format!("payload serialize: {e}"))?;

    let encrypted = log_encrypt(
        &payload_text,
        29795,
        3,
        3,
        DEFAULT_LOG_ENCRYPT_KEY,
        None,
    );

    let mut hasher = Md5::new();
    hasher.update(&encrypted);
    let stub_hex = hex::encode(hasher.finalize());

    let mut headers = HeaderMap::new();
    for (k, v) in [
        ("accept", "application/json, text/plain, */*"),
        ("content-type", "application/json"),
        ("user-agent", "TTNetwork PC"),
        ("x-ss-dp", ""),
        ("sdk_aid", "8311"),
        ("x-ss-stub", stub_hex.as_str()),
    ] {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            headers.insert(name, val);
        }
    }
    let t0_ms = attach_webcast_ntp_t0(&mut headers);

    let endpoint = build_endpoint(
        "log.tiktokv.com",
        DEVICE_REGISTER_PATH,
        &client,
        &empty_cookies,
        None,
        12,
    )
    .await;

    let resp = client
        .post(&endpoint)
        .query(&params)
        .headers(headers)
        .body(encrypted)
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .send()
        .await
        .map_err(|e| format!("device_register request failed: {e}"))?;

    update_ntp_from_headers(t0_ms, resp.headers(), &endpoint);
    if !resp.status().is_success() {
        return Err(format!("device_register HTTP {}", resp.status().as_u16()));
    }

    let data: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("device_register invalid JSON: {e}"))?;
    let source = data.get("data").unwrap_or(&data);

    let extract_id = |k: &str| -> String {
        match source.get(k) {
            Some(serde_json::Value::String(s)) => s.trim().to_string(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => String::new(),
        }
    };
    let device_id = extract_id("device_id");
    let install_id = extract_id("install_id");

    if device_id.is_empty() || device_id == "0" || install_id.is_empty() || install_id == "0" {
        return Err(format!("Device registration failed: {data}"));
    }

    Ok((device_id, install_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_tuple_and_mac_format() {
        assert_eq!(version_tuple("1.27.0"), (1, 27, 0));
        assert_eq!(version_tuple("0.9"), (0, 9, 0));
        assert!(version_tuple("1.26.9") < version_tuple(MIN_LIVE_STUDIO_VERSION));

        for _ in 0..10 {
            let mac = generate_random_mac();
            let parts: Vec<&str> = mac.split(':').collect();
            assert_eq!(parts.len(), 6);
            let first = u8::from_str_radix(parts[0], 16).unwrap();
            assert_eq!(first & 0x03, 0x02); // locally administered unicast
        }
    }

    #[test]
    fn test_desktop_fingerprint_and_identifiers() {
        let (pc_uuid, pc_serial) = generate_private_pc_identifiers();
        assert_eq!(pc_serial.len(), 20);
        assert!(pc_uuid.len() > 36);

        let fp = generate_desktop_fingerprint();
        assert!(DESKTOP_DEVICE_MODELS.contains(&fp.device_model.as_str()));
        assert!(WINDOWS_OS_VERSIONS.contains(&fp.os_version.as_str()));
        assert!(COMMON_RESOLUTIONS.contains(&fp.resolution.as_str()));

        let bv = build_live_studio_browser_version("1.27.0");
        assert!(bv.contains("TikTokLIVEStudio/1.27.0"));

        let params = build_device_register_query_params("1.27.0", &pc_uuid, &pc_serial, &bv, &fp);
        assert_eq!(params.len(), 28);
        let payload = build_device_register_payload("1.27.0", &pc_uuid, &pc_serial, &fp);
        assert_eq!(payload["magic_tag"], "ss_app_log");
        assert_eq!(payload["header"]["aid"], "8311");
    }
}
