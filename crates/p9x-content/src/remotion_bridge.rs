//! Remotion Studio Bridge — manages active Remotion AI Studio production jobs,
//! cancellation, 45-min safety timeout, live log ring buffer, and SSE `remotion_studio_state` emission.
//!
//! Port of `remotion_studio_bridge.js`.

use crate::remotion_ai_engine::{
    RemotionAiEngine, RemotionProductionRequest, RemotionProductionResult, RemotionQaAudit,
};
use chrono::Utc;
use p9x_core::{AppPaths, EventBus, LlmClient, P9xError, P9xResult, TtsClient};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

const VALID_STYLES: &[&str] = &["tech_proxmox", "imperial_gold", "cyber_neon", "clean_science"];
const VALID_ACCOUNTS: &[&str] = &["hades", "angel", "itskacks"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotionJobState {
    pub topic: String,
    pub account: String,
    pub voice: String,
    pub duration_sec: u32,
    pub style_preset: String,
    pub status: String,
    pub stage: String,
    pub pct: u32,
    pub message: String,
    pub qa: Option<RemotionQaAudit>,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotionSkillInfo {
    pub path: String,
    pub name: String,
    pub ready: bool,
    pub chars: usize,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotionSkillBrief {
    pub name: String,
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotionBridgeState {
    pub running: bool,
    pub job: Option<RemotionJobState>,
    pub last_result: Option<RemotionProductionResult>,
    pub logs: Vec<String>,
    pub skill: RemotionSkillBrief,
}

#[derive(Debug, Default)]
struct InnerState {
    running: bool,
    job: Option<RemotionJobState>,
    last_result: Option<RemotionProductionResult>,
    logs: Vec<String>,
    handle: Option<JoinHandle<()>>,
}

#[derive(Clone)]
pub struct RemotionStudioBridge {
    paths: AppPaths,
    bus: EventBus,
    engine: RemotionAiEngine,
    inner: Arc<Mutex<InnerState>>,
}

impl RemotionStudioBridge {
    pub fn new(paths: AppPaths, bus: EventBus, llm: LlmClient, tts: TtsClient) -> Self {
        let engine = RemotionAiEngine::new(paths.clone(), llm, tts);
        Self {
            paths,
            bus,
            engine,
            inner: Arc::new(Mutex::new(InnerState::default())),
        }
    }

    fn skill_md_path(&self) -> std::path::PathBuf {
        self.paths
            .remotion_studio_dir
            .join("skills")
            .join("remotion-local-4b.md")
    }

    pub fn get_skill_info(&self) -> RemotionSkillInfo {
        let p = self.skill_md_path();
        let content = std::fs::read_to_string(&p).unwrap_or_default();
        let preview: String = content.chars().take(1200).collect();
        RemotionSkillInfo {
            path: p.to_string_lossy().to_string(),
            name: "remotion-local-4b".to_string(),
            ready: !content.is_empty(),
            chars: content.len(),
            preview,
        }
    }

    pub fn get_state(&self) -> RemotionBridgeState {
        let g = self.inner.lock().unwrap();
        let logs = if g.logs.len() > 40 {
            g.logs[g.logs.len() - 40..].to_vec()
        } else {
            g.logs.clone()
        };
        RemotionBridgeState {
            running: g.running,
            job: g.job.clone(),
            last_result: g.last_result.clone(),
            logs,
            skill: RemotionSkillBrief {
                name: "remotion-local-4b".to_string(),
                ready: self.skill_md_path().exists(),
            },
        }
    }

    fn emit_state(&self) {
        if let Ok(val) = serde_json::to_value(self.get_state()) {
            self.bus.emit("remotion_studio_state", val);
        }
    }

    fn push_log(&self, msg: &str) {
        let ts = Utc::now().format("%H:%M:%S");
        let line = format!("[{ts}] {msg}");
        {
            let mut g = self.inner.lock().unwrap();
            g.logs.push(line);
            if g.logs.len() > 80 {
                g.logs.remove(0);
            }
        }
        self.emit_state();
    }

    pub fn start_production(
        &self,
        topic: &str,
        account: Option<&str>,
        voice: Option<&str>,
        duration_sec: Option<u32>,
        style_preset: Option<&str>,
    ) -> P9xResult<RemotionJobState> {
        let clean_topic = topic.trim();
        if clean_topic.len() < 4 {
            return Err(P9xError::BadRequest(
                "Escribe un tema de al menos 4 caracteres.".into(),
            ));
        }

        let acc = account
            .map(|s| s.trim().to_lowercase())
            .filter(|s| VALID_ACCOUNTS.contains(&s.as_str()))
            .unwrap_or_else(|| "hades".to_string());
        let style = style_preset
            .map(|s| s.trim().to_lowercase())
            .filter(|s| VALID_STYLES.contains(&s.as_str()))
            .unwrap_or_else(|| "tech_proxmox".to_string());
        let dur = duration_sec.unwrap_or(40).clamp(25, 55);
        let vox = voice
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("qwen3:ryan")
            .to_string();

        let job = RemotionJobState {
            topic: clean_topic.to_string(),
            account: acc.clone(),
            voice: vox.clone(),
            duration_sec: dur,
            style_preset: style.clone(),
            status: "running".to_string(),
            stage: "init".to_string(),
            pct: 2,
            message: "Iniciando Remotion AI Studio...".to_string(),
            qa: None,
            started_at: Utc::now().to_rfc3339(),
        };

        {
            let mut g = self.inner.lock().unwrap();
            if g.running {
                return Err(P9xError::Conflict(
                    "Ya hay un video de Remotion AI Studio renderizándose. Espera a que termine."
                        .into(),
                ));
            }
            g.running = true;
            g.logs.clear();
            g.job = Some(job.clone());
        }

        self.push_log(&format!(
            "Iniciando Short Remotion+Remocn | tema=\"{clean_topic}\" | canal={acc} | {dur}s | {style}"
        ));

        let req = RemotionProductionRequest {
            topic: clean_topic.to_string(),
            account: acc,
            voice: vox,
            duration_sec: dur,
            style_preset: style,
        };

        let this = self.clone();
        let handle = tokio::spawn(async move {
            let fut = this.engine.run_production(&req, |prog| {
                {
                    let mut g = this.inner.lock().unwrap();
                    if let Some(ref mut j) = g.job {
                        j.pct = prog.pct;
                        j.stage = prog.stage.clone();
                        j.message = prog.message.clone();
                        if prog.qa.is_some() {
                            j.qa = prog.qa.clone();
                        }
                        if prog.stage == "done" {
                            j.status = "done".to_string();
                        }
                    }
                    if let Some(res) = prog.result.clone() {
                        g.last_result = Some(res);
                    }
                }
                this.push_log(&format!("[{}%] {}", prog.pct, prog.message));
            });

            // 45-minute safety timeout
            match tokio::time::timeout(Duration::from_secs(45 * 60), fut).await {
                Ok(Ok(res)) => {
                    {
                        let mut g = this.inner.lock().unwrap();
                        g.running = false;
                        g.handle = None;
                        g.last_result = Some(res);
                        if let Some(ref mut j) = g.job {
                            j.status = "done".to_string();
                            j.pct = 100;
                        }
                    }
                    this.push_log("Render Remotion AI Studio finalizado correctamente.");
                }
                Ok(Err(err)) => {
                    {
                        let mut g = this.inner.lock().unwrap();
                        g.running = false;
                        g.handle = None;
                        if let Some(ref mut j) = g.job
                            && j.status != "cancelled"
                        {
                            j.status = "error".to_string();
                            j.message = err.to_string();
                        }
                    }
                    this.push_log(&format!("Error en render: {err}"));
                }
                Err(_) => {
                    {
                        let mut g = this.inner.lock().unwrap();
                        g.running = false;
                        g.handle = None;
                        if let Some(ref mut j) = g.job {
                            j.status = "cancelled".to_string();
                            j.message = "Timeout de seguridad (45 min) alcanzado.".to_string();
                        }
                    }
                    this.push_log("🛑 Render detenido: Timeout de seguridad (45 min) alcanzado.");
                }
            }
        });

        self.inner.lock().unwrap().handle = Some(handle);
        Ok(job)
    }

    pub fn cancel_production(&self, reason: &str) -> (bool, String) {
        let mut g = self.inner.lock().unwrap();
        if !g.running {
            return (false, "No hay ningún render activo.".to_string());
        }
        if let Some(h) = g.handle.take() {
            h.abort();
        }
        g.running = false;
        if let Some(ref mut j) = g.job {
            j.status = "cancelled".to_string();
            j.message = reason.to_string();
        }
        drop(g);
        self.push_log(&format!("🛑 Render detenido: {reason}"));
        (true, reason.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bridge_initial_state_and_validation() {
        let paths = AppPaths::new("/home/hades/Proyectos/Projecto-9x");
        let bridge = RemotionStudioBridge::new(
            paths,
            EventBus::default(),
            LlmClient::default(),
            TtsClient::default(),
        );
        let st = bridge.get_state();
        assert!(!st.running);
        assert!(st.job.is_none());

        let err = bridge.start_production("ab", None, None, None, None);
        assert!(err.is_err());

        let (cancelled, _) = bridge.cancel_production("test");
        assert!(!cancelled);
    }
}
