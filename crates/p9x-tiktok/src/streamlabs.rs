//! Headless Streamlabs TikTok PKCE OAuth & Go-Live REST client.
//! Faithful port of `tiktok/Libs/streamlabs_client.py`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rand::Rng;
use reqwest::header::{AUTHORIZATION, ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;
use thiserror::Error;
use url::Url;

pub const SLOBS_BASE_URL: &str = "https://streamlabs.com";
pub const SLOBS_LOGIN_URL: &str = "https://streamlabs.com/slobs/login";
pub const SLOBS_AUTH_DATA_URL: &str = "https://streamlabs.com/api/v5/slobs/auth/data";
pub const SLOBS_TIKTOK_INFO_URL: &str = "https://streamlabs.com/api/v5/slobs/tiktok/info";
pub const SLOBS_TIKTOK_START_URL: &str = "https://streamlabs.com/api/v5/slobs/tiktok/stream/start";

const AUTH_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) StreamlabsDesktop/1.20.4 Chrome/122.0.6261.156 \
    Electron/29.3.1 Safari/537.36";

const API_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) StreamlabsDesktop/1.17.0 Chrome/122.0.6261.156 \
    Electron/29.3.1 Safari/537.36";

#[derive(Debug, Error)]
pub enum StreamlabsError {
    #[error("{0}")]
    Auth(String),
    #[error("{0}")]
    RateLimit(String),
    #[error("{0}")]
    Api(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkcePair {
    pub code_verifier: String,
    pub code_challenge: String,
    pub port: u16,
    pub auth_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamlabsCategory {
    pub full_name: String,
    pub game_mask_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamlabsVerifyResult {
    pub valid: bool,
    pub username: Option<String>,
    pub can_be_live: bool,
    pub can_stream: bool,
    pub application_status: String,
    pub status_text: String,
    pub categories: Vec<StreamlabsCategory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamlabsStartResult {
    pub stream_id: String,
    pub rtmp: String,
    pub key: String,
    pub stream_url: String,
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamlabsEndResult {
    pub success: bool,
    pub raw: serde_json::Value,
}

pub fn generate_pkce_pair(port: Option<u16>) -> PkcePair {
    let mut rng = rand::thread_rng();
    let mut raw = [0u8; 64];
    rng.fill(&mut raw);
    let verifier = hex::encode(raw);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    let chosen_port = port.unwrap_or_else(|| rng.gen_range(49152..=65535));
    let auth_url = build_auth_url(&challenge, chosen_port);
    PkcePair {
        code_verifier: verifier,
        code_challenge: challenge,
        port: chosen_port,
        auth_url,
    }
}

pub fn build_auth_url(code_challenge: &str, port: u16) -> String {
    let enc = utf8_percent_encode(code_challenge, NON_ALPHANUMERIC).to_string();
    format!(
        "{SLOBS_LOGIN_URL}?skip_splash=true&external=electron&tiktok\
         &force_verify&origin=slobs&port={port}&code_challenge={enc}&code_flow=true"
    )
}

pub fn extract_code_from_input(raw_input: &str) -> Result<String, StreamlabsError> {
    let text = raw_input.trim();
    if text.is_empty() {
        return Err(StreamlabsError::Api(
            "Pega la URL de redirección (?code=...) o el código OAuth de Streamlabs.".into(),
        ));
    }

    if text.starts_with("http://")
        || text.starts_with("https://")
        || text.contains('?')
        || text.contains("code=")
    {
        let dummy = if text.starts_with("http://") || text.starts_with("https://") {
            text.to_string()
        } else {
            format!("http://localhost/?{}", text.trim_start_matches('?'))
        };
        let parsed = Url::parse(&dummy).map_err(|_| {
            StreamlabsError::Api("La URL pegada no tiene un formato válido.".into())
        })?;
        let mut code = String::new();
        for (k, v) in parsed.query_pairs() {
            match k.as_ref() {
                "error" if !v.trim().is_empty() => {
                    return Err(StreamlabsError::Api(format!(
                        "Streamlabs devolvió error OAuth: {}",
                        v.trim()
                    )));
                }
                "success" if v.trim().eq_ignore_ascii_case("false") => {
                    return Err(StreamlabsError::Api(
                        "El inicio de sesión en Streamlabs no se completó (success=false).".into(),
                    ));
                }
                "code" if code.is_empty() => {
                    code = v.trim().to_string();
                }
                _ => {}
            }
        }
        if code.is_empty() {
            return Err(StreamlabsError::Api(
                "La URL pegada no contiene el parámetro 'code='.".into(),
            ));
        }
        return Ok(code);
    }

    Ok(text.to_string())
}

pub async fn exchange_code_for_token(
    code_or_url: &str,
    code_verifier: &str,
    timeout_secs: u64,
) -> Result<String, StreamlabsError> {
    let code = extract_code_from_input(code_or_url)?;
    let verifier = code_verifier.trim();
    if verifier.is_empty() {
        return Err(StreamlabsError::Api(
            "Falta code_verifier para canjear el código OAuth.".into(),
        ));
    }

    let client = reqwest::Client::new();
    let resp = client
        .get(SLOBS_AUTH_DATA_URL)
        .header(USER_AGENT, AUTH_USER_AGENT)
        .header(ACCEPT, "*/*")
        .header("Accept-Language", "en-US")
        .header("Sec-Fetch-Site", "cross-site")
        .header("Sec-Fetch-Mode", "cors")
        .header("Sec-Fetch-Dest", "empty")
        .query(&[("code_verifier", verifier), ("code", code.as_str())])
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .send()
        .await
        .map_err(|e| {
            StreamlabsError::Api(format!("Error de red al canjear código en Streamlabs: {e}"))
        })?;

    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    if status.as_u16() >= 400 {
        let preview: String = body_text.chars().take(200).collect();
        return Err(StreamlabsError::Api(format!(
            "Error al canjear código en Streamlabs (HTTP {}): {preview}",
            status.as_u16()
        )));
    }

    let payload: serde_json::Value = serde_json::from_str(&body_text).map_err(|_| {
        StreamlabsError::Api(
            "Streamlabs devolvió una respuesta no JSON al canjear el código.".into(),
        )
    })?;

    if !payload
        .get("success")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let preview: String = payload.to_string().chars().take(200).collect();
        return Err(StreamlabsError::Api(format!(
            "Canje OAuth rechazado por Streamlabs: {preview}"
        )));
    }

    let token = payload
        .pointer("/data/oauth_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if token.is_empty() {
        return Err(StreamlabsError::Api(
            "Streamlabs no devolvió oauth_token en la respuesta.".into(),
        ));
    }
    Ok(token.to_string())
}

pub fn load_token_from_file(path: impl AsRef<Path>) -> Result<String, StreamlabsError> {
    let p = path.as_ref();
    if !p.exists() {
        return Err(StreamlabsError::Auth(format!(
            "No existe el archivo de token Streamlabs: {}",
            p.display()
        )));
    }
    let text = std::fs::read_to_string(p)
        .map_err(|e| StreamlabsError::Auth(format!("Error leyendo token Streamlabs: {e}")))?;
    let val: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| StreamlabsError::Auth(format!("JSON inválido en token Streamlabs: {e}")))?;
    let token = match &val {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Object(map) => map
            .get("oauth_token")
            .or_else(|| map.get("token"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    };
    if token.is_empty() {
        return Err(StreamlabsError::Auth(
            "El archivo de Streamlabs no contiene un oauth_token válido.".into(),
        ));
    }
    Ok(token)
}

fn extract_stream_id(payload: &serde_json::Value, stream_key: &str) -> String {
    if let Some(id) = payload.get("id") {
        let s = match id {
            serde_json::Value::String(v) => v.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        if !s.is_empty() {
            return s;
        }
    }
    if let Some(idx) = stream_key.find("stream-") {
        let digits: String = stream_key[idx + "stream-".len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if !digits.is_empty() {
            return digits;
        }
    }
    stream_key
        .split('?')
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn build_rtmp_target(rtmp_base: &str, stream_key: &str) -> String {
    let base = rtmp_base.trim();
    let key = stream_key.trim();
    if base.is_empty() {
        return key.to_string();
    }
    if key.is_empty() {
        return base.to_string();
    }
    format!("{}/{}", base.trim_end_matches('/'), key.trim_start_matches('/'))
}

fn format_status_text(can_be_live: bool, app_status: &str) -> String {
    let st = app_status.trim();
    if can_be_live {
        if st.is_empty() {
            "Ready (Streamlabs)".to_string()
        } else {
            format!("Ready (Streamlabs • {st})")
        }
    } else if st.is_empty() {
        "Sin permiso Streamlabs LIVE".to_string()
    } else {
        format!("Sin permiso Streamlabs LIVE ({st})")
    }
}

pub struct StreamlabsClient {
    token: String,
    timeout_secs: u64,
    client: reqwest::Client,
}

impl StreamlabsClient {
    pub fn new(token: &str, timeout_secs: u64) -> Result<Self, StreamlabsError> {
        let mut clean = token.trim();
        if clean.len() >= 7 && clean[..7].eq_ignore_ascii_case("bearer ") {
            clean = clean[7..].trim();
        }
        if clean.is_empty() {
            return Err(StreamlabsError::Auth("Falta el token de Streamlabs.".into()));
        }
        Ok(Self {
            token: clean.to_string(),
            timeout_secs,
            client: reqwest::Client::new(),
        })
    }

    fn headers(&self) -> HeaderMap {
        let mut map = HeaderMap::new();
        if let Ok(v) = HeaderValue::from_str(&format!("Bearer {}", self.token)) {
            map.insert(AUTHORIZATION, v);
        }
        map.insert(USER_AGENT, HeaderValue::from_static(API_USER_AGENT));
        map.insert(ACCEPT, HeaderValue::from_static("application/json"));
        map
    }

    async fn decode_response(
        &self,
        resp: reqwest::Response,
        action: &str,
    ) -> Result<serde_json::Value, StreamlabsError> {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status == 401 || status == 403 {
            return Err(StreamlabsError::Auth(format!(
                "Token de Streamlabs inválido o expirado ({action}, HTTP {status})."
            )));
        }
        if status == 429 {
            return Err(StreamlabsError::RateLimit(format!(
                "Streamlabs limitó peticiones temporalmente ({action}, HTTP 429)."
            )));
        }
        let parsed: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => {
                if status >= 400 {
                    let preview: String = text.chars().take(200).collect();
                    return Err(StreamlabsError::Api(format!(
                        "{action}: HTTP {status} ({preview})"
                    )));
                }
                return Err(StreamlabsError::Api(format!(
                    "{action}: respuesta no JSON de Streamlabs"
                )));
            }
        };
        if status >= 400 {
            let msg = parsed
                .get("message")
                .or_else(|| parsed.get("error"))
                .or_else(|| parsed.get("msg"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            return Err(StreamlabsError::Api(
                format!("{action}: HTTP {status} {msg}").trim().to_string(),
            ));
        }
        if !parsed.is_object() {
            return Err(StreamlabsError::Api(format!(
                "{action}: formato inesperado de Streamlabs"
            )));
        }
        Ok(parsed)
    }

    pub async fn get_info(&self, category: Option<&str>) -> Result<serde_json::Value, StreamlabsError> {
        let mut req = self
            .client
            .get(SLOBS_TIKTOK_INFO_URL)
            .headers(self.headers())
            .timeout(std::time::Duration::from_secs(self.timeout_secs));
        if let Some(cat) = category {
            let trimmed: String = cat.trim().chars().take(25).collect();
            if !trimmed.is_empty() {
                req = req.query(&[("category", trimmed)]);
            }
        }
        let resp = req.send().await.map_err(|e| {
            StreamlabsError::Api(format!("Error de red consultando info de Streamlabs: {e}"))
        })?;
        self.decode_response(resp, "tiktok/info").await
    }

    pub async fn search_categories(
        &self,
        query: &str,
    ) -> Result<Vec<StreamlabsCategory>, StreamlabsError> {
        let info = self.get_info(Some(query)).await?;
        let mut results = Vec::new();
        let mut seen = HashSet::new();
        if let Some(arr) = info.get("categories").and_then(|v| v.as_array()) {
            for item in arr {
                let full_name = item
                    .get("full_name")
                    .or_else(|| item.get("name"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or("");
                if full_name.is_empty() {
                    continue;
                }
                let mask_id = item
                    .get("game_mask_id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                seen.insert(mask_id.clone());
                results.push(StreamlabsCategory {
                    full_name: full_name.to_string(),
                    game_mask_id: mask_id,
                });
            }
        }
        if !seen.contains("") {
            results.push(StreamlabsCategory {
                full_name: "Other".to_string(),
                game_mask_id: String::new(),
            });
        }
        Ok(results)
    }

    pub async fn verify_account(&self) -> Result<StreamlabsVerifyResult, StreamlabsError> {
        let info = self.get_info(None).await?;
        let username = info
            .pointer("/user/username")
            .or_else(|| info.pointer("/user/display_name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let app_status = info
            .pointer("/application_status/status")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown")
            .to_string();
        let can_be_live = info
            .get("can_be_live")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let mut categories = Vec::new();
        if let Some(arr) = info.get("categories").and_then(|v| v.as_array()) {
            for item in arr.iter().take(25) {
                if let Some(full_name) = item.get("full_name").and_then(|v| v.as_str()) {
                    let trimmed = full_name.trim();
                    if !trimmed.is_empty() {
                        categories.push(StreamlabsCategory {
                            full_name: trimmed.to_string(),
                            game_mask_id: item
                                .get("game_mask_id")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .unwrap_or("")
                                .to_string(),
                        });
                    }
                }
            }
        }
        if !categories.iter().any(|c| c.game_mask_id.is_empty()) {
            categories.push(StreamlabsCategory {
                full_name: "Other".to_string(),
                game_mask_id: String::new(),
            });
        }
        Ok(StreamlabsVerifyResult {
            valid: true,
            username,
            can_be_live,
            can_stream: can_be_live,
            status_text: format_status_text(can_be_live, &app_status),
            application_status: app_status,
            categories,
        })
    }

    pub async fn start_stream(
        &self,
        title: &str,
        category: &str,
        audience_type: &str,
    ) -> Result<StreamlabsStartResult, StreamlabsError> {
        let clean_title = if title.trim().is_empty() {
            "Live Stream".to_string()
        } else {
            title.trim().to_string()
        };
        let clean_audience = if matches!(audience_type.trim(), "1" | "true" | "True") {
            "1"
        } else {
            "0"
        };
        let form = multipart::Form::new()
            .text("title", clean_title)
            .text("device_platform", "win32")
            .text("category", category.trim().to_string())
            .text("audience_type", clean_audience.to_string());

        let resp = self
            .client
            .post(SLOBS_TIKTOK_START_URL)
            .headers(self.headers())
            .multipart(form)
            .timeout(std::time::Duration::from_secs(self.timeout_secs))
            .send()
            .await
            .map_err(|e| {
                StreamlabsError::Api(format!("Error de red iniciando directo en Streamlabs: {e}"))
            })?;

        let payload = self.decode_response(resp, "stream/start").await?;
        let rtmp = payload
            .get("rtmp")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let key = payload
            .get("key")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if rtmp.is_empty() || key.is_empty() {
            let msg = payload
                .get("message")
                .or_else(|| payload.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("Streamlabs no devolvió rtmp/key.");
            return Err(StreamlabsError::Api(msg.to_string()));
        }
        let stream_id = extract_stream_id(&payload, &key);
        let stream_url = build_rtmp_target(&rtmp, &key);
        Ok(StreamlabsStartResult {
            stream_id,
            rtmp,
            key,
            stream_url,
            raw: payload,
        })
    }

    pub async fn end_stream(&self, stream_id: &str) -> Result<StreamlabsEndResult, StreamlabsError> {
        let sid = stream_id.trim();
        if sid.is_empty() {
            return Ok(StreamlabsEndResult {
                success: false,
                raw: serde_json::json!({ "error": "stream_id vacío" }),
            });
        }
        let enc_sid = utf8_percent_encode(sid, NON_ALPHANUMERIC).to_string();
        let url = format!("{SLOBS_BASE_URL}/api/v5/slobs/tiktok/stream/{enc_sid}/end");
        let resp = self
            .client
            .post(&url)
            .headers(self.headers())
            .timeout(std::time::Duration::from_secs(self.timeout_secs))
            .send()
            .await
            .map_err(|e| {
                StreamlabsError::Api(format!("Error de red cerrando directo en Streamlabs: {e}"))
            })?;

        let payload = self.decode_response(resp, "stream/end").await?;
        let success = payload
            .get("success")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Ok(StreamlabsEndResult {
            success,
            raw: payload,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkce_and_code_extraction() {
        let pair = generate_pkce_pair(Some(54321));
        assert_eq!(pair.code_verifier.len(), 128);
        assert!(!pair.code_challenge.contains('='));
        assert_eq!(pair.port, 54321);
        assert!(pair.auth_url.contains("port=54321"));
        assert!(pair.auth_url.contains("code_flow=true"));

        assert_eq!(
            extract_code_from_input("http://127.0.0.1:54321/?code=abc123&success=true").unwrap(),
            "abc123"
        );
        assert_eq!(extract_code_from_input("raw_code_xyz").unwrap(), "raw_code_xyz");
        assert!(extract_code_from_input("?error=access_denied").is_err());
        assert!(extract_code_from_input("?success=false&code=123").is_err());
    }

    #[test]
    fn test_stream_id_and_rtmp_target() {
        let payload = serde_json::json!({});
        assert_eq!(
            extract_stream_id(&payload, "stream-1234567890?expire=999"),
            "1234567890"
        );
        assert_eq!(
            build_rtmp_target("rtmp://push.tiktok.com/stage/", "/stream-123"),
            "rtmp://push.tiktok.com/stage/stream-123"
        );
    }
}
