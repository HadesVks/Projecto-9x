use crate::error::P9xResult;
use crate::util::{atomic_write_json, short_id};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;

pub const MAX_SESSIONS: usize = 200;

#[derive(Debug, Clone, Default)]
pub struct MonetizationUpdate {
    pub coins: u64,
    pub gifts: u64,
    pub likes: u64,
    pub follows: u64,
    pub peak_viewers: u64,
    pub top_gifters: Option<Vec<TopGifter>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopGifter {
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub coins: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSession {
    pub id: String,
    #[serde(default)]
    pub stream_id: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub account_name: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub simulcast_count: u32,
    #[serde(default)]
    pub started_at: String,
    #[serde(default)]
    pub ended_at: Option<String>,
    #[serde(default)]
    pub duration_sec: u64,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub final_status: String,
    #[serde(default)]
    pub total_coins: u64,
    #[serde(default)]
    pub estimated_usd: f64,
    #[serde(default)]
    pub total_gifts: u64,
    #[serde(default)]
    pub total_likes: u64,
    #[serde(default)]
    pub total_follows: u64,
    #[serde(default)]
    pub peak_viewers: u64,
    #[serde(default)]
    pub top_gifters: Vec<TopGifter>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveAnalyticsFile {
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub sessions: Vec<LiveSession>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

pub struct LiveAnalyticsStore {
    file_path: PathBuf,
    sessions: RwLock<Vec<LiveSession>>,
}

impl LiveAnalyticsStore {
    pub fn load(file_path: PathBuf) -> P9xResult<Self> {
        let mut sessions = if file_path.exists() {
            let text = fs::read_to_string(&file_path)?;
            if let Ok(file) = serde_json::from_str::<LiveAnalyticsFile>(&text) {
                file.sessions
            } else {
                serde_json::from_str::<Vec<LiveSession>>(&text).unwrap_or_default()
            }
        } else {
            Vec::new()
        };

        let mut reconciled = false;
        sessions.truncate(MAX_SESSIONS);
        for s in &mut sessions {
            if s.active {
                reconciled = true;
                s.active = false;
                if s.final_status.is_empty() || s.final_status == "running" {
                    s.final_status = "interrupted".to_string();
                }
                if s.ended_at.is_none() {
                    s.ended_at = Some(Utc::now().to_rfc3339());
                }
            }
        }

        let store = Self {
            file_path,
            sessions: RwLock::new(sessions),
        };
        if reconciled {
            let _ = store.save();
        }
        Ok(store)
    }

    pub fn save(&self) -> P9xResult<()> {
        let list = self
            .sessions
            .read()
            .map(|g| g.iter().take(MAX_SESSIONS).cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        let payload = LiveAnalyticsFile {
            updated_at: Utc::now().to_rfc3339(),
            sessions: list,
            extra: HashMap::new(),
        };
        atomic_write_json(&self.file_path, &payload, Some(0o600))
    }

    pub fn start_session(&self, mut session: LiveSession) -> P9xResult<LiveSession> {
        if session.id.is_empty() {
            session.id = short_id("sess");
        }
        if session.started_at.is_empty() {
            session.started_at = Utc::now().to_rfc3339();
        }
        session.active = true;
        if let Ok(mut guard) = self.sessions.write() {
            guard.insert(0, session.clone());
            guard.truncate(MAX_SESSIONS);
        }
        self.save()?;
        Ok(session)
    }

    pub fn update_monetization(&self, stream_id: &str, update: MonetizationUpdate) {
        if let Ok(mut guard) = self.sessions.write()
            && let Some(sess) = guard.iter_mut().find(|s| s.stream_id == stream_id && s.active)
        {
            sess.total_coins = sess.total_coins.max(update.coins);
            sess.estimated_usd = ((sess.total_coins as f64 * 0.005) * 100.0).round() / 100.0;
            sess.total_gifts = sess.total_gifts.max(update.gifts);
            sess.total_likes = sess.total_likes.max(update.likes);
            sess.total_follows = sess.total_follows.max(update.follows);
            sess.peak_viewers = sess.peak_viewers.max(update.peak_viewers);
            if let Some(tg) = update.top_gifters
                && !tg.is_empty()
            {
                sess.top_gifters = tg.into_iter().take(8).collect();
            }
        }
    }

    pub fn finish_session(&self, stream_id: &str, final_status: &str, duration_sec: u64) -> P9xResult<()> {
        if let Ok(mut guard) = self.sessions.write()
            && let Some(sess) = guard.iter_mut().find(|s| s.stream_id == stream_id && s.active)
        {
            sess.active = false;
            sess.ended_at = Some(Utc::now().to_rfc3339());
            sess.final_status = final_status.to_string();
            sess.duration_sec = sess.duration_sec.max(duration_sec);
        }
        self.save()
    }

    pub fn clear(&self) -> P9xResult<()> {
        if let Ok(mut guard) = self.sessions.write() {
            guard.clear();
        }
        self.save()
    }

    pub fn list_sessions(&self) -> Vec<LiveSession> {
        self.sessions
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn summary_json(&self) -> serde_json::Value {
        let sessions = self.list_sessions();
        let total_coins: u64 = sessions.iter().map(|s| s.total_coins).sum();
        let total_usd = ((total_coins as f64 * 0.005) * 100.0).round() / 100.0;
        let total_gifts: u64 = sessions.iter().map(|s| s.total_gifts).sum();
        let total_likes: u64 = sessions.iter().map(|s| s.total_likes).sum();
        let total_follows: u64 = sessions.iter().map(|s| s.total_follows).sum();
        let peak_viewers: u64 = sessions.iter().map(|s| s.peak_viewers).max().unwrap_or(0);
        serde_json::json!({
            "updatedAt": Utc::now().to_rfc3339(),
            "totals": {
                "sessions": sessions.len(),
                "totalCoins": total_coins,
                "estimatedUsd": total_usd,
                "totalGifts": total_gifts,
                "totalLikes": total_likes,
                "totalFollows": total_follows,
                "peakViewers": peak_viewers,
            },
            "sessions": sessions,
        })
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from(
            "id,streamId,accountName,platform,handle,mode,startedAt,endedAt,durationSec,finalStatus,totalCoins,estimatedUsd,totalGifts,totalLikes,totalFollows,peakViewers\n",
        );
        for s in self.list_sessions() {
            let esc = |v: &str| format!("\"{}\"", v.replace('"', "\"\""));
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{:.2},{},{},{},{}\n",
                esc(&s.id),
                esc(&s.stream_id),
                esc(&s.account_name),
                esc(&s.platform),
                esc(&s.handle),
                esc(&s.mode),
                esc(&s.started_at),
                esc(s.ended_at.as_deref().unwrap_or("")),
                s.duration_sec,
                esc(&s.final_status),
                s.total_coins,
                s.estimated_usd,
                s.total_gifts,
                s.total_likes,
                s.total_follows,
                s.peak_viewers
            ));
        }
        out
    }
}
