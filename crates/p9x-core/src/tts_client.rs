use crate::error::{P9xError, P9xResult};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const DEFAULT_TTS_BASE_URL: &str = "http://127.0.0.1:5002";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TtsSynthesizeRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruct: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsSynthesizeResult {
    pub bytes: usize,
    pub duration: f64,
    pub engine: String,
    pub voice: String,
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

    pub async fn health_json(&self) -> Option<serde_json::Value> {
        let url = format!("{}/health", self.base_url);
        let resp = self
            .http
            .get(&url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json::<serde_json::Value>().await.ok()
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
        let req_clone = req.clone();
        crate::resource_budget::global_resource_budget()
            .measure_external_stage(
                crate::resource_budget::WorkerStage::Tts,
                "tts.synthesize",
                async move {
                    let resp = self.http.post(&url).json(&req_clone).send().await?;
                    if !resp.status().is_success() {
                        let status = resp.status();
                        let err_txt = resp.text().await.unwrap_or_default();
                        return Err(P9xError::ServiceUnavailable(format!(
                            "TTS /synthesize HTTP {status}: {err_txt}"
                        )));
                    }
                    Ok(resp.bytes().await?)
                },
            )
            .await
    }

    /// Synthesizes audio into `out_path`, supporting both `voice_server.py`'s JSON response
    /// (`{ status: "ok", duration, engine, voice, output_path }`) and raw `audio/wav` responses.
    pub async fn synthesize_to_file(
        &self,
        req: &TtsSynthesizeRequest,
        out_path: &std::path::Path,
    ) -> P9xResult<TtsSynthesizeResult> {
        crate::resource_budget::global_resource_budget()
            .measure_external_stage(
                crate::resource_budget::WorkerStage::Tts,
                "tts.synthesize_to_file",
                self.synthesize_to_file_inner(req, out_path),
            )
            .await
    }

    async fn synthesize_to_file_inner(
        &self,
        req: &TtsSynthesizeRequest,
        out_path: &std::path::Path,
    ) -> P9xResult<TtsSynthesizeResult> {
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut payload = req.clone();
        payload.output_path = Some(out_path.to_string_lossy().to_string());
        if payload.language.is_none()
            && let Some(ref l) = payload.lang
        {
            payload.language = Some(l.clone());
        }
        let url = format!("{}/synthesize", self.base_url);
        let resp = self.http.post(&url).json(&payload).send().await?;
        let status = resp.status();
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        if !status.is_success() {
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(P9xError::ServiceUnavailable(format!(
                "TTS /synthesize HTTP {status}: {err_txt}"
            )));
        }

        if ct.contains("audio/") || ct.contains("octet-stream") {
            let wav = resp.bytes().await?;
            if wav.is_empty() {
                return Err(P9xError::ServiceUnavailable(
                    "El motor TTS devolvió un audio vacío.".into(),
                ));
            }
            crate::util::atomic_write_bytes(out_path, &wav, None)?;
            let dur = estimate_wav_duration_secs(&wav);
            return Ok(TtsSynthesizeResult {
                bytes: wav.len(),
                duration: dur,
                engine: payload.engine.unwrap_or_else(|| "Qwen3-TTS".into()),
                voice: payload.voice.unwrap_or_default(),
            });
        }

        let json: serde_json::Value = resp.json().await.map_err(|e| {
            P9xError::ServiceUnavailable(format!("Respuesta inválida de TTS /synthesize: {e}"))
        })?;
        if json.get("status").and_then(|v| v.as_str()) != Some("ok") {
            let msg = json
                .get("message")
                .or_else(|| json.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("El motor TTS rechazó la síntesis.");
            return Err(P9xError::ServiceUnavailable(msg.to_string()));
        }
        let meta = std::fs::metadata(out_path).map_err(|_| {
            P9xError::ServiceUnavailable(
                "El motor TTS confirmó la síntesis pero no escribió el archivo de salida.".into(),
            )
        })?;
        let bytes = meta.len() as usize;
        if bytes == 0 {
            return Err(P9xError::ServiceUnavailable(
                "El archivo de audio generado está vacío.".into(),
            ));
        }
        let duration = json
            .get("duration")
            .and_then(|v| v.as_f64())
            .unwrap_or_else(|| {
                std::fs::read(out_path)
                    .map(|b| estimate_wav_duration_secs(&b))
                    .unwrap_or(0.0)
            });
        let engine = json
            .get("engine")
            .and_then(|v| v.as_str())
            .map(String::from)
            .or(payload.engine)
            .unwrap_or_else(|| "Qwen3-TTS".into());
        let voice = json
            .get("voice")
            .and_then(|v| v.as_str())
            .map(String::from)
            .or(payload.voice)
            .unwrap_or_default();
        Ok(TtsSynthesizeResult {
            bytes,
            duration,
            engine,
            voice,
        })
    }

    pub async fn clone_voice(
        &self,
        name: &str,
        audio_path: &std::path::Path,
        ref_text: &str,
    ) -> P9xResult<serde_json::Value> {
        let resp = self.http.post(format!("{}/clone", self.base_url))
            .timeout(Duration::from_secs(280))
            .json(&serde_json::json!({ "name": name, "audio_path": audio_path, "ref_text": ref_text }))
            .send().await
            .map_err(|_| P9xError::ServiceUnavailable("El motor de clonación de voz no responde.".into()))?;
        let status = resp.status();
        let body: serde_json::Value = resp.json().await
            .map_err(|_| P9xError::ServiceUnavailable("Respuesta inválida del motor de voz.".into()))?;
        if status.is_client_error() {
            return Err(P9xError::BadRequest(body["message"].as_str()
                .unwrap_or("El motor rechazó la referencia de voz.").to_owned()));
        }
        if !status.is_success() || body["status"] != "ok" || !body["voice"].is_object() {
            return Err(P9xError::ServiceUnavailable("El motor de voz no confirmó la clonación.".into()));
        }
        Ok(body)
    }

    pub async fn delete_voice(&self, slug: &str) -> P9xResult<serde_json::Value> {
        let safe_slug = crate::util::validate_safe_slug(slug, "voz")?;
        let url = format!("{}/voices/{safe_slug}", self.base_url);
        let resp = self.http.delete(&url).send().await?;
        if !resp.status().is_success() {
            return Err(P9xError::ServiceUnavailable(format!(
                "TTS DELETE /voices/{safe_slug} HTTP {}",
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

fn estimate_wav_duration_secs(wav: &[u8]) -> f64 {
    if wav.len() >= 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE" {
        let byte_rate = u32::from_le_bytes([wav[28], wav[29], wav[30], wav[31]]);
        if byte_rate > 0 {
            let data_bytes = wav.len().saturating_sub(44) as f64;
            return ((data_bytes / byte_rate as f64) * 100.0).round() / 100.0;
        }
    }
    0.0
}

#[cfg(test)]
mod security_tests {
    use super::TtsClient;

    #[tokio::test]
    async fn delete_voice_rejects_traversal_and_query_injection() {
        let client = TtsClient::new(Some("http://127.0.0.1:9".into()));
        for bad in ["../sleep", "a/b", "foo?bar=1", "foo#bar", "..", ""] {
            let err = client.delete_voice(bad).await.unwrap_err();
            assert!(
                matches!(err, crate::error::P9xError::BadRequest(_)),
                "slug '{bad}' should fail with BadRequest, got {err:?}"
            );
        }
    }
}
