use crate::engine::{StreamConfig, StreamManager};
use crate::youtube_scraper::YouTubeDiscoveryService;
use chrono::Utc;
use p9x_core::{AccountStore, AutoMonitor, EventBus, P9xError, P9xResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorRuntime {
    pub state: String,
    pub last_checked_at: Option<String>,
    pub last_message: String,
    pub active_stream_id: Option<String>,
    pub last_title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub discovery_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
}

impl MonitorRuntime {
    fn missing_target(&mut self) {
        self.state = "missing_target_account".into();
        self.last_message = "Cuenta destino inexistente. Edita el monitor y reasigna su cuenta.".into();
        self.active_stream_id = None;
    }
}

impl Default for MonitorRuntime {
    fn default() -> Self {
        Self {
            state: "idle".to_string(),
            last_checked_at: None,
            last_message: "En espera de comprobación".to_string(),
            active_stream_id: None,
            last_title: String::new(),
            discovery_source: String::new(),
            channel_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorWithRuntime {
    #[serde(flatten)]
    pub monitor: AutoMonitor,
    pub runtime: MonitorRuntime,
}

/// 24/7 YouTube `/live` channel monitor & auto-restreamer.
/// Mirrors `channel_monitor.js::ChannelMonitor`.
pub struct ChannelMonitor {
    store: Arc<AccountStore>,
    manager: Arc<StreamManager>,
    discovery: Arc<YouTubeDiscoveryService>,
    bus: EventBus,
    runtime: RwLock<HashMap<String, MonitorRuntime>>,
}

impl ChannelMonitor {
    pub fn new(
        store: Arc<AccountStore>,
        manager: Arc<StreamManager>,
        discovery: Arc<YouTubeDiscoveryService>,
        bus: EventBus,
    ) -> Self {
        Self {
            store,
            manager,
            discovery,
            bus,
            runtime: RwLock::new(HashMap::new()),
        }
    }

    pub fn list_with_status(&self) -> Vec<MonitorWithRuntime> {
        let monitors = self.store.list_monitors();
        let rt_map = self.runtime.read().ok();
        monitors
            .into_iter()
            .map(|m| {
                let mut rt = rt_map
                    .as_ref()
                    .and_then(|g| g.get(&m.id).cloned())
                    .unwrap_or_default();
                if self.store.get_account_raw(&m.account_id).is_none() {
                    rt.missing_target();
                } else if !m.enabled {
                    rt.state = "paused".to_string();
                } else if rt.state == "missing_target_account" {
                    rt = MonitorRuntime::default();
                }
                MonitorWithRuntime {
                    monitor: m,
                    runtime: rt,
                }
            })
            .collect()
    }

    pub fn emit_update(&self) {
        let list = self.list_with_status();
        if let Ok(val) = serde_json::to_value(&list) {
            self.bus.emit("monitors", val);
        }
    }

    pub async fn check_monitor(&self, id: &str) -> P9xResult<MonitorRuntime> {
        let mon = self
            .store
            .list_monitors()
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| P9xError::NotFound(format!("Monitor '{id}' no encontrado")))?;

        let mut rt = self
            .runtime
            .read()
            .ok()
            .and_then(|g| g.get(id).cloned())
            .unwrap_or_default();
        rt.last_checked_at = Some(Utc::now().to_rfc3339());

        if self.store.get_account_raw(&mon.account_id).is_none() {
            rt.missing_target();
            self.set_runtime(id, rt.clone());
            self.emit_update();
            return Ok(rt);
        }

        if !mon.enabled {
            rt.state = "paused".to_string();
            rt.last_message = "Monitor pausado".to_string();
            self.set_runtime(id, rt.clone());
            return Ok(rt);
        }

        match self.discovery.check_channel_lightweight(&mon.channel_url, false).await {
            Ok(outcome) => {
                rt.discovery_source = outcome.source;
                if outcome.channel_id.is_some() {
                    rt.channel_id = outcome.channel_id;
                }
                if outcome.skipped_backoff {
                    rt.state = "idle".to_string();
                    rt.last_message = "Canal estable offline (backoff adaptativo)".to_string();
                } else if let Some(item) = outcome.item
                    && item.is_live
                {
                    rt.last_title = item.title.clone();
                    if self.manager.is_account_in_use(&mon.account_id) {
                        rt.state = "live".to_string();
                        rt.last_message = "Directo detectado; cuenta ya en emisión".to_string();
                    } else if let Some(account) = self.store.get_account_raw(&mon.account_id) {
                        let cfg = monitor_stream_config(&mon, &item, &account, self.store.snapshot().donation_defaults);
                        match self.manager.create_and_start_stream(cfg, account).await {
                            Ok(summary) => {
                                rt.state = "streaming".to_string();
                                rt.active_stream_id = Some(summary.id);
                                rt.last_message = format!("Auto-restream iniciado: {}", item.title);
                            }
                            Err(e) => {
                                rt.state = "error".to_string();
                                rt.last_message = format!("Error iniciando stream: {e}");
                            }
                        }
                    } else {
                        rt.missing_target();
                    }
                } else {
                    rt.state = "idle".to_string();
                    rt.last_message = "Canal fuera de línea".to_string();
                }
            }
            Err(e) => {
                rt.state = "error".to_string();
                rt.last_message = format!("Error consultando canal: {e}");
            }
        }

        self.set_runtime(id, rt.clone());
        self.emit_update();
        Ok(rt)
    }

    fn set_runtime(&self, id: &str, rt: MonitorRuntime) {
        if let Ok(mut g) = self.runtime.write() {
            g.insert(id.to_string(), rt);
        }
    }
}

fn monitor_stream_config(
    mon: &AutoMonitor,
    item: &crate::youtube_scraper::YouTubeLiveItem,
    account: &p9x_core::Account,
    donation: p9x_core::DonationDefaults,
) -> StreamConfig {
    let title = if mon.title_template.trim().is_empty() {
        item.title.clone()
    } else {
        mon.title_template.replace("{title}", &item.title)
    };
    StreamConfig {
        account_id: account.id.clone(),
        source_url: item.url.clone(),
        tiktok_title: title,
        mode: if mon.mode.is_empty() {
            "vertical_blur".into()
        } else {
            mon.mode.clone()
        },
        quality: if mon.quality.is_empty() {
            "1080p30".into()
        } else {
            mon.quality.clone()
        },
        use_vpn: mon.use_vpn,
        auto_reconnect: true,
        anti_restriction: account.platform == "tiktok",
        donation,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_preserves_the_three_vpn_choices() {
        for use_vpn in [Some(true), Some(false), None] {
            let mon = AutoMonitor { use_vpn, ..Default::default() };
            let cfg = monitor_stream_config(&mon, &Default::default(), &Default::default(), Default::default());
            assert_eq!(cfg.use_vpn, use_vpn);
        }
    }
}
