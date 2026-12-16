//! Durable, idempotent publication state machine per `(platform, account_id, idempotency_key)`.
//!
//! States:
//! - `rendered`: MP4 verified on disk (path + SHA-256 + size).
//! - `sent`: Provider upload session created / bytes sent (`upload_uri` or `upload_session_id` saved).
//! - `processing`: Provider received the media and is processing/publishing; awaiting explicit confirmation.
//! - `confirmed`: Provider returned an explicit remote ID / published confirmation; queue/part may advance once.
//! - `uncertain`: Network timeout, worker crash, or lost response after send started; blocks blind re-upload
//!   and drives resume/poll/reconcile on retry.

use crate::error::{P9xError, P9xResult};
use crate::util::atomic_write_json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PublicationState {
    #[default]
    Rendered,
    Sent,
    Processing,
    Confirmed,
    Uncertain,
}

impl PublicationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rendered => "rendered",
            Self::Sent => "sent",
            Self::Processing => "processing",
            Self::Confirmed => "confirmed",
            Self::Uncertain => "uncertain",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PublicationRecord {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub idempotency_key: String,
    #[serde(default)]
    pub state: PublicationState,
    #[serde(default)]
    pub media_path: String,
    #[serde(default)]
    pub media_sha256: String,
    #[serde(default)]
    pub media_size: u64,
    #[serde(default)]
    pub upload_uri: Option<String>,
    #[serde(default)]
    pub upload_session_id: Option<String>,
    #[serde(default)]
    pub bytes_sent: u64,
    #[serde(default)]
    pub transfer_complete: bool,
    #[serde(default)]
    pub remote_id: Option<String>,
    #[serde(default)]
    pub series_id: Option<String>,
    #[serde(default)]
    pub part: Option<usize>,
    #[serde(default)]
    pub queue_advanced: bool,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub provider_status: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub confirmed_at: Option<String>,
}

fn default_ledger_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PublicationLedgerFile {
    #[serde(default = "default_ledger_version")]
    pub version: u32,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub records: HashMap<String, PublicationRecord>,
}

#[derive(Debug, Clone)]
pub struct PublicationLedger {
    path: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl PublicationLedger {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn composite_key(platform: &str, account_id: &str, idempotency_key: &str) -> String {
        format!(
            "{}:{}:{}",
            platform.trim().to_ascii_lowercase(),
            account_id.trim().to_ascii_lowercase(),
            idempotency_key.trim()
        )
    }

    pub fn sha256_file(path: &Path) -> P9xResult<(String, u64)> {
        let mut file = std::fs::File::open(path)
            .map_err(|_| P9xError::NotFound(format!("Archivo MP4 no encontrado: {}", path.display())))?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(P9xError::BadRequest("El archivo MP4 está vacío.".into()));
        }
        let mut hasher = Sha256::new();
        let mut buf = [0_u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok((hex::encode(hasher.finalize()), meta.len()))
    }

    fn load_locked(&self) -> PublicationLedgerFile {
        if !self.path.is_file() {
            return PublicationLedgerFile {
                version: 1,
                updated_at: String::new(),
                records: HashMap::new(),
            };
        }
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<PublicationLedgerFile>(&bytes).ok())
            .unwrap_or_else(|| PublicationLedgerFile {
                version: 1,
                updated_at: String::new(),
                records: HashMap::new(),
            })
    }

    fn save_locked(&self, file: &mut PublicationLedgerFile) -> P9xResult<()> {
        file.version = 1;
        file.updated_at = Utc::now().to_rfc3339();
        atomic_write_json(&self.path, file, Some(0o600))
    }

    pub fn get(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
    ) -> Option<PublicationRecord> {
        let _g = self.lock.lock().unwrap();
        let key = Self::composite_key(platform, account_id, idempotency_key);
        self.load_locked().records.get(&key).cloned()
    }

    /// Ensures a durable `rendered` record exists with verified MP4 hash and size.
    /// Never downgrades an existing `sent`, `processing`, `confirmed`, or `uncertain` record.
    pub fn ensure_rendered(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
        media_path: &Path,
        series_id: Option<&str>,
        part: Option<usize>,
    ) -> P9xResult<PublicationRecord> {
        let _g = self.lock.lock().unwrap();
        let key = Self::composite_key(platform, account_id, idempotency_key);
        let mut file = self.load_locked();
        if let Some(existing) = file.records.get(&key).cloned() {
            return Ok(existing);
        }

        let (sha, size) = Self::sha256_file(media_path)?;
        let now = Utc::now().to_rfc3339();
        let rec = PublicationRecord {
            key: key.clone(),
            platform: platform.trim().to_ascii_lowercase(),
            account_id: account_id.trim().to_ascii_lowercase(),
            idempotency_key: idempotency_key.trim().to_string(),
            state: PublicationState::Rendered,
            media_path: media_path.to_string_lossy().into_owned(),
            media_sha256: sha,
            media_size: size,
            series_id: series_id.filter(|s| !s.is_empty()).map(ToString::to_string),
            part,
            created_at: now.clone(),
            updated_at: now,
            ..PublicationRecord::default()
        };
        file.records.insert(key, rec.clone());
        self.save_locked(&mut file)?;
        Ok(rec)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mark_sent(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
        upload_uri: Option<String>,
        upload_session_id: Option<String>,
        bytes_sent: u64,
        transfer_complete: bool,
    ) -> P9xResult<PublicationRecord> {
        self.mutate(platform, account_id, idempotency_key, |rec| {
            if rec.state == PublicationState::Confirmed {
                return Ok(());
            }
            rec.state = PublicationState::Sent;
            rec.attempts = rec.attempts.saturating_add(1);
            if let Some(uri) = upload_uri.filter(|s| !s.trim().is_empty()) {
                rec.upload_uri = Some(uri);
            }
            if let Some(sid) = upload_session_id.filter(|s| !s.trim().is_empty()) {
                rec.upload_session_id = Some(sid);
            }
            rec.bytes_sent = rec.bytes_sent.max(bytes_sent);
            rec.transfer_complete = rec.transfer_complete || transfer_complete;
            rec.last_error = None;
            Ok(())
        })
    }

    pub fn mark_processing(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
        remote_id: Option<String>,
        provider_status: Option<String>,
    ) -> P9xResult<PublicationRecord> {
        self.mutate(platform, account_id, idempotency_key, |rec| {
            if rec.state == PublicationState::Confirmed {
                return Ok(());
            }
            rec.state = PublicationState::Processing;
            rec.transfer_complete = true;
            if let Some(id) = remote_id.filter(|s| !s.trim().is_empty()) {
                rec.remote_id = Some(id);
            }
            if let Some(st) = provider_status {
                rec.provider_status = Some(st);
            }
            rec.last_error = None;
            Ok(())
        })
    }

    pub fn mark_confirmed(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
        remote_id: String,
        provider_status: Option<String>,
    ) -> P9xResult<PublicationRecord> {
        let clean_id = remote_id.trim().to_string();
        if clean_id.is_empty() {
            return Err(P9xError::BadGateway(
                "No se puede confirmar publicación sin ID remoto explícito del proveedor.".into(),
            ));
        }
        self.mutate(platform, account_id, idempotency_key, |rec| {
            rec.state = PublicationState::Confirmed;
            rec.transfer_complete = true;
            rec.remote_id = Some(clean_id);
            if let Some(st) = provider_status {
                rec.provider_status = Some(st);
            }
            rec.last_error = None;
            if rec.confirmed_at.is_none() {
                rec.confirmed_at = Some(Utc::now().to_rfc3339());
            }
            Ok(())
        })
    }

    pub fn mark_uncertain(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
        reason: impl Into<String>,
        upload_uri: Option<String>,
        upload_session_id: Option<String>,
    ) -> P9xResult<PublicationRecord> {
        let reason_str = reason.into();
        self.mutate(platform, account_id, idempotency_key, |rec| {
            if rec.state == PublicationState::Confirmed {
                return Ok(());
            }
            rec.state = PublicationState::Uncertain;
            if let Some(uri) = upload_uri.filter(|s| !s.trim().is_empty()) {
                rec.upload_uri = Some(uri);
            }
            if let Some(sid) = upload_session_id.filter(|s| !s.trim().is_empty()) {
                rec.upload_session_id = Some(sid);
            }
            rec.last_error = Some(reason_str);
            Ok(())
        })
    }

    /// Marks an explicit provider rejection while preserving the MP4 on disk and resetting
    /// the session handles so a clean retry is possible without advancing the queue.
    pub fn mark_rejected(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
        reason: impl Into<String>,
    ) -> P9xResult<PublicationRecord> {
        let reason_str = reason.into();
        self.mutate(platform, account_id, idempotency_key, |rec| {
            if rec.state == PublicationState::Confirmed {
                return Ok(());
            }
            rec.state = PublicationState::Rendered;
            rec.upload_uri = None;
            rec.upload_session_id = None;
            rec.bytes_sent = 0;
            rec.transfer_complete = false;
            rec.provider_status = Some("rejected".into());
            rec.last_error = Some(reason_str);
            Ok(())
        })
    }

    pub fn mark_queue_advanced(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
    ) -> P9xResult<PublicationRecord> {
        self.mutate(platform, account_id, idempotency_key, |rec| {
            if rec.state != PublicationState::Confirmed {
                return Err(P9xError::Conflict(
                    "No se puede avanzar la cola antes de confirmar la publicación.".into(),
                ));
            }
            rec.queue_advanced = true;
            Ok(())
        })
    }

    fn mutate<F>(
        &self,
        platform: &str,
        account_id: &str,
        idempotency_key: &str,
        f: F,
    ) -> P9xResult<PublicationRecord>
    where
        F: FnOnce(&mut PublicationRecord) -> P9xResult<()>,
    {
        let _g = self.lock.lock().unwrap();
        let key = Self::composite_key(platform, account_id, idempotency_key);
        let mut file = self.load_locked();
        let now = Utc::now().to_rfc3339();
        let rec = file
            .records
            .entry(key.clone())
            .or_insert_with(|| PublicationRecord {
                key,
                platform: platform.trim().to_ascii_lowercase(),
                account_id: account_id.trim().to_ascii_lowercase(),
                idempotency_key: idempotency_key.trim().to_string(),
                created_at: now.clone(),
                updated_at: now.clone(),
                ..PublicationRecord::default()
            });
        f(rec)?;
        rec.updated_at = now;
        let updated = rec.clone();
        self.save_locked(&mut file)?;
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn ledger_transitions_persist_atomically_0600_and_block_empty_confirmation() {
        let dir = std::env::temp_dir().join(format!("p9x-pub-ledger-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mp4 = dir.join("clip.mp4");
        std::fs::write(&mp4, b"fake-mp4-bytes-1234").unwrap();

        let ledger_path = dir.join("publication_ledger.json");
        let ledger = PublicationLedger::new(&ledger_path);

        let rec = ledger
            .ensure_rendered("facebook", "acc_1", "clip_1", &mp4, None, None)
            .unwrap();
        assert_eq!(rec.state, PublicationState::Rendered);
        assert_eq!(rec.media_size, 19);
        assert_eq!(rec.media_sha256.len(), 64);

        let mode = std::fs::metadata(&ledger_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Cannot confirm without an explicit remote ID
        assert!(ledger
            .mark_confirmed("facebook", "acc_1", "clip_1", "   ".into(), None)
            .is_err());
        // Cannot advance queue before confirmation
        assert!(ledger.mark_queue_advanced("facebook", "acc_1", "clip_1").is_err());

        let sent = ledger
            .mark_sent(
                "facebook",
                "acc_1",
                "clip_1",
                Some("https://rupload.local/v1".into()),
                Some("vid_99".into()),
                19,
                true,
            )
            .unwrap();
        assert_eq!(sent.state, PublicationState::Sent);
        assert_eq!(sent.upload_session_id.as_deref(), Some("vid_99"));

        let unc = ledger
            .mark_uncertain("facebook", "acc_1", "clip_1", "timeout", None, None)
            .unwrap();
        assert_eq!(unc.state, PublicationState::Uncertain);
        assert_eq!(unc.upload_session_id.as_deref(), Some("vid_99"));

        let proc_rec = ledger
            .mark_processing(
                "facebook",
                "acc_1",
                "clip_1",
                Some("vid_99".into()),
                Some("processing".into()),
            )
            .unwrap();
        assert_eq!(proc_rec.state, PublicationState::Processing);

        let conf = ledger
            .mark_confirmed(
                "facebook",
                "acc_1",
                "clip_1",
                "post_99".into(),
                Some("ready".into()),
            )
            .unwrap();
        assert_eq!(conf.state, PublicationState::Confirmed);
        assert!(conf.confirmed_at.is_some());

        // Simulated restart: reload from disk and verify confirmed is never downgraded
        let reloaded = PublicationLedger::new(&ledger_path);
        let again = reloaded
            .ensure_rendered("facebook", "acc_1", "clip_1", &mp4, None, None)
            .unwrap();
        assert_eq!(again.state, PublicationState::Confirmed);
        assert_eq!(again.remote_id.as_deref(), Some("post_99"));

        let adv = reloaded
            .mark_queue_advanced("facebook", "acc_1", "clip_1")
            .unwrap();
        assert!(adv.queue_advanced);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
