use crate::error::{P9xError, P9xResult};
use bytes::Bytes;
use chrono::Utc;
use http::{Method, Request};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::Duration;
use tokio::net::UnixStream;

pub const DEFAULT_CTL_SOCKET: &str = "/run/p9x-vpnd/ctl.sock";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchdogEvent {
    pub ts: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnWatchdogState {
    pub consecutive_failures: u32,
    pub failover_count: u32,
    pub last_check_at: Option<String>,
    pub last_failover_at: Option<String>,
    pub last_result: String,
    pub events: Vec<WatchdogEvent>,
}

impl Default for VpnWatchdogState {
    fn default() -> Self {
        Self {
            consecutive_failures: 0,
            failover_count: 0,
            last_check_at: None,
            last_failover_at: None,
            last_result: "idle".to_string(),
            events: Vec::new(),
        }
    }
}

#[derive(Default)]
struct TrafficSample {
    previous: Option<(u64, u64, std::time::Instant)>,
    rx: u64,
    tx: u64,
    peak_rx: f64,
    peak_tx: f64,
    started_at: Option<String>,
}

/// Client for the privileged `p9x-vpnd` daemon over Unix domain socket `/run/p9x-vpnd/ctl.sock`.
pub struct VpnManager {
    socket_path: PathBuf,
    watchdog_state: RwLock<VpnWatchdogState>,
    manual_off: RwLock<bool>,
    failover_lock: tokio::sync::Mutex<()>,
    traffic: tokio::sync::Mutex<TrafficSample>,
}

impl VpnManager {
    pub fn new(socket_path: Option<PathBuf>) -> Self {
        Self {
            socket_path: socket_path.unwrap_or_else(|| PathBuf::from(DEFAULT_CTL_SOCKET)),
            watchdog_state: RwLock::new(VpnWatchdogState::default()),
            manual_off: RwLock::new(false),
            failover_lock: tokio::sync::Mutex::new(()),
            traffic: tokio::sync::Mutex::new(TrafficSample::default()),
        }
    }

    pub fn is_manual_off(&self) -> bool {
        self.manual_off.read().map(|g| *g).unwrap_or(false)
    }

    pub fn set_manual_off(&self, off: bool) {
        if let Ok(mut g) = self.manual_off.write() {
            *g = off;
        }
    }

    pub fn watchdog_state(&self) -> VpnWatchdogState {
        self.watchdog_state
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn record_watchdog_event(&self, level: &str, message: &str) {
        if let Ok(mut g) = self.watchdog_state.write() {
            g.events.insert(
                0,
                WatchdogEvent {
                    ts: Utc::now().to_rfc3339(),
                    level: level.to_string(),
                    message: message.chars().take(220).collect(),
                },
            );
            g.events.truncate(20);
        }
    }

    /// Sends an HTTP/1.1 JSON request over the Unix domain socket to `p9x-vpnd`.
    pub async fn request_daemon(
        &self,
        method: Method,
        endpoint: &str,
        body: Option<serde_json::Value>,
        timeout_sec: u64,
    ) -> P9xResult<serde_json::Value> {
        let sock_path = self.socket_path.clone();
        let fut = async move {
            let stream = UnixStream::connect(&sock_path).await.map_err(|e| {
                P9xError::ServiceUnavailable(format!(
                    "Servicio p9x-vpnd no disponible ({}): {e}",
                    sock_path.display()
                ))
            })?;
            let io = TokioIo::new(stream);
            let (mut sender, conn) = http1::handshake(io).await.map_err(|e| {
                P9xError::ServiceUnavailable(format!("Handshake p9x-vpnd falló: {e}"))
            })?;
            tokio::spawn(async move {
                let _ = conn.await;
            });

            let payload_bytes = match body {
                Some(v) => Bytes::from(serde_json::to_vec(&v)?),
                None => Bytes::new(),
            };
            let mut req_builder = Request::builder()
                .method(method)
                .uri(endpoint)
                .header("Host", "localhost")
                .header("Accept", "application/json");
            if !payload_bytes.is_empty() {
                req_builder = req_builder
                    .header("Content-Type", "application/json")
                    .header("Content-Length", payload_bytes.len().to_string());
            }
            let req = req_builder
                .body(Full::new(payload_bytes))
                .map_err(|e| P9xError::Internal(format!("build vpn request: {e}")))?;

            let resp = sender.send_request(req).await.map_err(|e| {
                P9xError::ServiceUnavailable(format!("Error enviando a p9x-vpnd: {e}"))
            })?;
            let status = resp.status().as_u16();
            let collected = resp.into_body().collect().await.map_err(|e| {
                P9xError::ServiceUnavailable(format!("Error leyendo respuesta de p9x-vpnd: {e}"))
            })?;
            let raw = collected.to_bytes();
            let parsed: serde_json::Value = if raw.is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_slice(&raw)?
            };
            if status >= 400 || parsed.get("success") == Some(&serde_json::Value::Bool(false)) {
                let msg = parsed
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Error en p9x-vpnd")
                    .to_string();
                return Err(if status == 503 {
                    P9xError::ServiceUnavailable(msg)
                } else {
                    P9xError::Internal(msg)
                });
            }
            Ok(parsed)
        };

        tokio::time::timeout(Duration::from_secs(timeout_sec.max(1)), fut)
            .await
            .map_err(|_| {
                P9xError::ServiceUnavailable("Timeout esperando respuesta de p9x-vpnd".into())
            })?
    }

    pub async fn get_status(&self) -> P9xResult<serde_json::Value> {
        let mut status = self.request_daemon(Method::GET, "/status", None, 15).await?;
        status["canFailover"] = serde_json::json!(next_profile(&status).is_some());
        Ok(status)
    }

    pub async fn get_status_with_exit_ip(&self, check: bool) -> P9xResult<serde_json::Value> {
        let mut status = self.get_status().await?;
        if status["netdev"].is_object() {
            let mut traffic = self.traffic.lock().await;
            status["network"] = Self::update_traffic(&mut traffic, &status["netdev"], false)?;
        }
        if check {
            status["exitIp"] = self.get_exit_ip().await?;
        }
        Ok(status)
    }

    pub async fn failover(&self) -> P9xResult<serde_json::Value> {
        let _guard = self.failover_lock.try_lock()
            .map_err(|_| P9xError::Conflict("Ya hay una rotación VPN en curso.".into()))?;
        let current = self.get_status().await?;
        let next = next_profile(&current)
            .ok_or_else(|| P9xError::Conflict("No hay otro perfil VPN disponible.".into()))?;
        let switched = self.activate_profile(next).await?;
        if switched["activeProfileId"].as_str() != Some(next) || switched["tunUp"].as_bool() != Some(true) {
            return Err(P9xError::ServiceUnavailable("El perfil alternativo no confirmó un túnel activo.".into()));
        }
        Ok(switched)
    }

    pub async fn get_netdev(&self) -> P9xResult<serde_json::Value> {
        self.request_daemon(Method::GET, "/netdev", None, 10).await
    }

    pub async fn sample_traffic(&self, reset: bool) -> P9xResult<serde_json::Value> {
        let mut traffic = self.traffic.lock().await;
        let counters = self.get_netdev().await?;
        Self::update_traffic(&mut traffic, &counters, reset)
    }

    fn update_traffic(traffic: &mut TrafficSample, counters: &serde_json::Value, reset: bool) -> P9xResult<serde_json::Value> {
        let present = counters["ifacePresent"].as_bool()
            .ok_or_else(|| P9xError::BadGateway("Respuesta de contadores VPN inválida.".into()))?;
        let bytes = |key: &str| counters[key].as_u64()
            .ok_or_else(|| P9xError::BadGateway("Contador VPN inválido.".into()));
        let (rx, tx) = if present { (bytes("rxBytes")?, bytes("txBytes")?) } else { (0, 0) };
        if reset && !present {
            return Err(P9xError::ServiceUnavailable("El túnel VPN no tiene contadores disponibles.".into()));
        }
        if reset {
            *traffic = TrafficSample::default();
        }
        let now = std::time::Instant::now();
        let (mut rx_bps, mut tx_bps) = (0.0, 0.0);
        if present && let Some((last_rx, last_tx, last_seen)) = traffic.previous {
            let drx = rx.checked_sub(last_rx).unwrap_or(rx);
            let dtx = tx.checked_sub(last_tx).unwrap_or(tx);
            traffic.rx = traffic.rx.saturating_add(drx);
            traffic.tx = traffic.tx.saturating_add(dtx);
            if rx >= last_rx && tx >= last_tx {
                let elapsed = now.duration_since(last_seen).as_secs_f64().max(0.25);
                rx_bps = drx as f64 / elapsed;
                tx_bps = dtx as f64 / elapsed;
            }
            traffic.peak_rx = traffic.peak_rx.max(rx_bps);
            traffic.peak_tx = traffic.peak_tx.max(tx_bps);
        }
        traffic.previous = present.then_some((rx, tx, now));
        let started = traffic.started_at.get_or_insert_with(|| Utc::now().to_rfc3339()).clone();
        Ok(serde_json::json!({
            "iface": "tun-p9x", "ifacePresent": present, "rxBps": rx_bps, "txBps": tx_bps,
            "totalBps": rx_bps + tx_bps, "peakRxBps": traffic.peak_rx, "peakTxBps": traffic.peak_tx,
            "rxBytes": traffic.rx, "txBytes": traffic.tx, "totalBytes": traffic.rx.saturating_add(traffic.tx),
            "ifaceTotalBytes": rx.saturating_add(tx), "sessionStartedAt": started
        }))
    }

    pub async fn get_exit_ip(&self) -> P9xResult<serde_json::Value> {
        self.request_daemon(Method::GET, "/exit-ip", None, 15).await
    }

    pub async fn toggle(&self, enable: bool) -> P9xResult<serde_json::Value> {
        self.set_manual_off(!enable);
        let endpoint = if enable { "/start" } else { "/stop" };
        self.request_daemon(Method::POST, endpoint, None, 30).await
    }

    pub async fn restart(&self) -> P9xResult<serde_json::Value> {
        self.request_daemon(Method::POST, "/restart", None, 30).await
    }

    pub async fn upload_profile(&self, body: serde_json::Value) -> P9xResult<serde_json::Value> {
        self.request_daemon(Method::POST, "/import", Some(body), 20)
            .await
    }

    pub async fn activate_profile(&self, id: &str) -> P9xResult<serde_json::Value> {
        self.request_daemon(
            Method::POST,
            "/activate",
            Some(serde_json::json!({ "id": id })),
            55,
        )
        .await
    }

    pub async fn delete_profile(&self, id: &str) -> P9xResult<serde_json::Value> {
        self.request_daemon(
            Method::POST,
            "/delete",
            Some(serde_json::json!({ "id": id })),
            15,
        )
        .await
    }

    pub async fn set_credentials(&self, body: serde_json::Value) -> P9xResult<serde_json::Value> {
        self.request_daemon(Method::POST, "/credentials", Some(body), 15)
            .await
    }

    pub async fn run_tiktok(&self, args: Vec<String>, timeout_sec: u64) -> P9xResult<serde_json::Value> {
        self.request_daemon(
            Method::POST,
            "/tiktok",
            Some(serde_json::json!({ "args": args, "timeoutMs": timeout_sec.saturating_mul(1000) })),
            timeout_sec.saturating_add(5),
        )
        .await
    }

    pub async fn run_warmup(&self, args: Vec<String>, timeout_sec: u64) -> P9xResult<serde_json::Value> {
        self.request_daemon(
            Method::POST,
            "/warmup",
            Some(serde_json::json!({ "args": args, "timeoutMs": timeout_sec.saturating_mul(1000) })),
            timeout_sec.saturating_add(5),
        )
        .await
    }

    pub async fn get_logs(&self) -> P9xResult<serde_json::Value> {
        self.request_daemon(Method::GET, "/logs", None, 10).await
    }
}


fn next_profile(status: &serde_json::Value) -> Option<&str> {
    let active = status["activeProfileId"].as_str()?;
    let ids: Vec<_> = status["profiles"].as_array()?.iter()
        .filter_map(|p| p["id"].as_str()).filter(|id| !id.is_empty()).collect();
    let start = ids.iter().position(|id| *id == active)?;
    ids.iter().cycle().skip(start + 1).take(ids.len().saturating_sub(1))
        .copied().find(|id| *id != active)
}
