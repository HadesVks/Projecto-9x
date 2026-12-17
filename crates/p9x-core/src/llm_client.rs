use crate::error::{P9xError, P9xResult};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const DEFAULT_LLM_BASE_URL: &str = "http://127.0.0.1:11434";
pub const DEFAULT_LLM_MODEL: &str = "qwen3.5-4b-abliterated";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LlmClient {
    base_url: String,
    default_model: String,
    http: reqwest::Client,
}

impl LlmClient {
    pub fn new(base_url: Option<String>, default_model: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(180))
            .build()
            .unwrap_or_default();
        Self {
            base_url: base_url
                .unwrap_or_else(|| {
                    std::env::var("P9X_LLM_URL")
                        .unwrap_or_else(|_| DEFAULT_LLM_BASE_URL.to_string())
                })
                .trim_end_matches('/')
                .to_string(),
            default_model: default_model.unwrap_or_else(|| DEFAULT_LLM_MODEL.to_string()),
            http,
        }
    }

    pub async fn health(&self) -> bool {
        let url = format!("{}/v1/models", self.base_url);
        matches!(
            self.http.get(&url).timeout(Duration::from_secs(5)).send().await,
            Ok(resp) if resp.status().is_success()
        )
    }

    pub async fn chat(
        &self,
        messages: Vec<ChatMessage>,
        model: Option<&str>,
        temperature: f32,
        max_tokens: u32,
    ) -> P9xResult<String> {
        let model_name = model.unwrap_or(&self.default_model).to_string();
        let url = format!("{}/v1/chat/completions", self.base_url);
        let payload = serde_json::json!({
            "model": model_name,
            "messages": messages,
            "temperature": temperature,
            "max_tokens": max_tokens,
            "stream": false
        });
        crate::resource_budget::global_resource_budget()
            .measure_external_stage(
                crate::resource_budget::WorkerStage::Llm,
                format!("llm.chat:{model_name}"),
                async move {
                    let resp = self.http.post(&url).json(&payload).send().await?;
                    if !resp.status().is_success() {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        return Err(P9xError::ServiceUnavailable(format!(
                            "LLM HTTP {status}: {text}"
                        )));
                    }
                    let body: serde_json::Value = resp.json().await?;
                    let content = body
                        .pointer("/choices/0/message/content")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    Ok(content)
                },
            )
            .await
    }
}

impl Default for LlmClient {
    fn default() -> Self {
        Self::new(None, None)
    }
}
