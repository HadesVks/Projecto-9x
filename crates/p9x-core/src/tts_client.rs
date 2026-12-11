use crate::error::{P9xError, P9xResult};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const DEFAULT_TTS_BASE_URL: &str = "http://127.0.0.1:5002";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsSynthesizeRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruct: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TtsClient {
    base_url: String,
    http: reqwest::Client,
}

impl TtsClient {
    pub fn new(base_url: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .unwrap_or_default();
        Self {
            base_url: base_url
                .unwrap_or_else(|| {
                    std::env::var("P9X_TTS_URL")
                        .unwrap_or_else(|_| DEFAULT_TTS_BASE_URL.to_string())
                })
                .trim_end_matches('/')
                .to_string(),
            http,
        }
    }

    pub async fn health(&self) -> bool {
        let url = format!("{}/health", self.base_url);
        matches!(
            self.http.get(&url).timeout(Duration::from_secs(5)).send().await,
            Ok(resp) if resp.status().is_success()
        )
    }

    pub async fn list_voices(&self) -> P9xResult<serde_json::Value> {
        let url = format!("{}/voices", self.base_url);
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(P9xError::ServiceUnavailable(format!(
                "TTS /voices HTTP {}",
                resp.status()
            )));
        }
        Ok(resp.json().await?)
    }

    pub async fn synthesize(&self, req: &TtsSynthesizeRequest) -> P9xResult<Bytes> {
        let url = format!("{}/synthesize", self.base_url);
        let resp = self.http.post(&url).json(req).send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(P9xError::ServiceUnavailable(format!(
                "TTS /synthesize HTTP {status}: {err_txt}"
            )));
        }
        Ok(resp.bytes().await?)
    }

    pub async fn delete_voice(&self, slug: &str) -> P9xResult<serde_json::Value> {
        let url = format!("{}/voices/{slug}", self.base_url);
        let resp = self.http.delete(&url).send().await?;
        if !resp.status().is_success() {
            return Err(P9xError::ServiceUnavailable(format!(
                "TTS DELETE /voices/{slug} HTTP {}",
                resp.status()
            )));
        }
        Ok(resp.json().await.unwrap_or_else(|_| serde_json::json!({"ok": true})))
    }
}

impl Default for TtsClient {
    fn default() -> Self {
        Self::new(None)
    }
}
