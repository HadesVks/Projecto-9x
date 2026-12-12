use crate::error::P9xResult;
use crate::util::atomic_write_json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSafetyEntry {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub checked_at: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(default)]
    pub score_max: Option<f64>,
    #[serde(default)]
    pub score_available: bool,
    #[serde(default)]
    pub score_tier: String,
    #[serde(default)]
    pub alarm_type: i64,
    #[serde(default)]
    pub alarm_end_time: i64,
    #[serde(default)]
    pub latest_updated_time: i64,
    #[serde(default)]
    pub revoked_permissions: Vec<serde_json::Value>,
    #[serde(default)]
    pub active_count: usize,
    #[serde(default)]
    pub history_count: usize,
    #[serde(default)]
    pub active_violations: Vec<serde_json::Value>,
    #[serde(default)]
    pub history_violations: Vec<serde_json::Value>,
    #[serde(default)]
    pub transactions_total: usize,
    #[serde(default)]
    pub score_transactions: Vec<serde_json::Value>,
    #[serde(default)]
    pub room_flags: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub last_error_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyStateFile {
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub by_account: HashMap<String, AccountSafetyEntry>,
    #[serde(default)]
    pub alerts_log: Vec<serde_json::Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

pub struct SafetyMonitor {
    state_file: PathBuf,
    state: RwLock<SafetyStateFile>,
}

impl SafetyMonitor {
    pub fn load(state_file: PathBuf) -> P9xResult<Self> {
        let initial = if state_file.exists() {
            let text = fs::read_to_string(&state_file)?;
            serde_json::from_str::<SafetyStateFile>(&text).unwrap_or_default()
        } else {
            SafetyStateFile::default()
        };
        Ok(Self {
            state_file,
            state: RwLock::new(initial),
        })
    }

    pub fn snapshot(&self) -> SafetyStateFile {
        self.state.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn save(&self) -> P9xResult<()> {
        let mut snap = self.snapshot();
        snap.updated_at = Utc::now().to_rfc3339();
        if snap.alerts_log.len() > 30 {
            snap.alerts_log.truncate(30);
        }
        atomic_write_json(&self.state_file, &snap, None)
    }

    pub fn record_account_result(
        &self,
        account_id: &str,
        entry: AccountSafetyEntry,
    ) -> P9xResult<()> {
        if let Ok(mut guard) = self.state.write() {
            guard.by_account.insert(account_id.to_string(), entry);
            guard.updated_at = Utc::now().to_rfc3339();
        }
        self.save()
    }

    pub fn push_alert(&self, alert: serde_json::Value) -> P9xResult<()> {
        if let Ok(mut guard) = self.state.write() {
            guard.alerts_log.insert(0, alert);
            guard.alerts_log.truncate(30);
        }
        self.save()
    }
}
