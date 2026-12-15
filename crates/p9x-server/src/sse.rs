use crate::state::AppState;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use p9x_core::is_within_schedule_window;
use std::convert::Infallible;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio_stream::wrappers::BroadcastStream;

static PREV_IDLE: AtomicU64 = AtomicU64::new(0);
static PREV_TOTAL: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct NetSampleState {
    started_at: String,
    session_base_rx: Option<u64>,
    session_base_tx: Option<u64>,
    prev_rx: u64,
    prev_tx: u64,
    prev_ts_ms: u64,
    peak_rx_bps: f64,
    peak_tx_bps: f64,
}

fn net_state() -> &'static Mutex<NetSampleState> {
    static NET: OnceLock<Mutex<NetSampleState>> = OnceLock::new();
    NET.get_or_init(|| {
        Mutex::new(NetSampleState {
            started_at: chrono::Utc::now().to_rfc3339(),
            ..Default::default()
        })
    })
}

fn detect_vaapi_supported() -> bool {
    static VAAPI: OnceLock<bool> = OnceLock::new();
    *VAAPI.get_or_init(|| {
        Path::new("/dev/dri/renderD128").exists()
            && fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/dri/renderD128")
                .is_ok()
    })
}

fn read_proc_net_bytes() -> (u64, u64) {
    let Ok(raw) = fs::read_to_string("/proc/net/dev") else {
        return (0, 0);
    };
    let mut tun_pair: Option<(u64, u64)> = None;
    let mut sum_rx = 0u64;
    let mut sum_tx = 0u64;
    for line in raw.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface.trim();
        if iface == "lo" {
            continue;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|v| v.parse::<u64>().ok())
            .collect();
        if cols.len() >= 9 {
            if iface == "tun-p9x" {
                tun_pair = Some((cols[0], cols[8]));
            }
            sum_rx = sum_rx.saturating_add(cols[0]);
            sum_tx = sum_tx.saturating_add(cols[8]);
        }
    }
    tun_pair.unwrap_or((sum_rx, sum_tx))
}

fn read_network_metrics(active_streams_kbps: f64) -> serde_json::Value {
    let (raw_rx, raw_tx) = read_proc_net_bytes();
    let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
    let Ok(mut st) = net_state().lock() else {
        return serde_json::json!({
            "rxBps": 0, "txBps": 0, "peakRxBps": 0, "peakTxBps": 0,
            "rxBytes": 0, "txBytes": 0, "totalBytes": 0,
            "ifaceTotalBytes": raw_rx.saturating_add(raw_tx),
            "activeStreamsKbps": active_streams_kbps,
        });
    };
    let base_rx = *st.session_base_rx.get_or_insert(raw_rx);
    let base_tx = *st.session_base_tx.get_or_insert(raw_tx);
    let dt_ms = now_ms.saturating_sub(st.prev_ts_ms);
    let (rx_bps, tx_bps) = if st.prev_ts_ms > 0 && dt_ms >= 250 {
        let dt_sec = dt_ms as f64 / 1000.0;
        let drx = raw_rx.saturating_sub(st.prev_rx) as f64 / dt_sec;
        let dtx = raw_tx.saturating_sub(st.prev_tx) as f64 / dt_sec;
        (drx, dtx)
    } else {
        (0.0, 0.0)
    };
    if rx_bps > st.peak_rx_bps {
        st.peak_rx_bps = rx_bps;
    }
    if tx_bps > st.peak_tx_bps {
        st.peak_tx_bps = tx_bps;
    }
    st.prev_rx = raw_rx;
    st.prev_tx = raw_tx;
    st.prev_ts_ms = now_ms;

    let rx_bytes = raw_rx.saturating_sub(base_rx);
    let tx_bytes = raw_tx.saturating_sub(base_tx);
    serde_json::json!({
        "rxBps": rx_bps.round(),
        "txBps": tx_bps.round(),
        "peakRxBps": st.peak_rx_bps.round(),
        "peakTxBps": st.peak_tx_bps.round(),
        "rxBytes": rx_bytes,
        "txBytes": tx_bytes,
        "totalBytes": rx_bytes.saturating_add(tx_bytes),
        "ifaceTotalBytes": raw_rx.saturating_add(raw_tx),
        "activeStreamsKbps": active_streams_kbps.round(),
        "sessionStartedAt": st.started_at,
    })
}

fn read_rapidapi_quota_json(quota_path: &Path) -> Option<serde_json::Value> {
    let snap = p9x_core::RapidApiQuotaStore::new(quota_path.to_path_buf()).snapshot();
    let (Some(limit), Some(remaining)) = (snap.limit, snap.remaining) else {
        return None;
    };
    let used = limit.saturating_sub(remaining);
    let pct_left = if limit > 0 {
        ((remaining as f64 / limit as f64) * 100.0).round()
    } else {
        0.0
    };
    let eco_mode = remaining < 1500;
    let updated = snap.updated_at.and_then(|ts| {
        chrono::DateTime::<chrono::Utc>::from_timestamp(ts as i64, 0).map(|dt| dt.to_rfc3339())
    });
    Some(serde_json::json!({
        "limit": limit,
        "remaining": remaining,
        "used": used,
        "pctLeft": pct_left,
        "resetEpoch": snap.reset,
        "updated": updated,
        "source": snap.source,
        "ecoMode": eco_mode,
    }))
}

/// Reads real Linux CPU %, RAM MB, Swap MB, temperature °C, VAAPI, network, and uptime from `/proc` & `/sys`.
pub fn read_system_telemetry() -> serde_json::Value {
    let cpu_pct = (read_cpu_percent() * 10.0).round() / 10.0;
    let (mem_total_mb, mem_used_mb, swap_used_mb) = read_mem_info();
    let temp_c = read_thermal_c();
    let uptime_sec = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0) as u64;
    let ram_used_gb = ((mem_used_mb as f64 / 1024.0) * 10.0).round() / 10.0;
    let ram_total_gb = ((mem_total_mb as f64 / 1024.0) * 10.0).round() / 10.0;

    serde_json::json!({
        "cpuPct": cpu_pct,
        "cpuApproxPct": cpu_pct,
        "memTotalMb": mem_total_mb,
        "memUsedMb": mem_used_mb,
        "ramUsedGb": ram_used_gb,
        "ramTotalGb": ram_total_gb,
        "memPct": if mem_total_mb > 0 { ((mem_used_mb as f64 / mem_total_mb as f64) * 1000.0).round() / 10.0 } else { 0.0 },
        "swapUsedMb": swap_used_mb,
        "tempC": temp_c,
        "uptimeSec": uptime_sec,
        "vaapiSupported": detect_vaapi_supported(),
        "rapidApiQuota": serde_json::Value::Null,
        "network": read_network_metrics(0.0),
        "runtime": "rust",
    })
}

/// Enriched telemetry payload including `vaapiSupported`, `rapidApiQuota`, `network`,
/// `activeStreams`, and cached `vpn` status for SSE `system` and `/api/bootstrap`.
pub fn read_system_telemetry_for_state(state: &AppState) -> serde_json::Value {
    let streams = state.streams.list_streams();
    let active_streams: Vec<_> = streams
        .iter()
        .filter(|s| matches!(s.status.as_str(), "running" | "starting" | "checking" | "reconnecting"))
        .collect();
    let active_kbps: f64 = active_streams
        .iter()
        .map(|s| s.stats.bitrate_kbps as f64)
        .sum();
    let mut payload = read_system_telemetry();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("activeStreams".into(), serde_json::json!(active_streams.len()));
        obj.insert(
            "rapidApiQuota".into(),
            read_rapidapi_quota_json(&state.paths.rapidapi_quota_json)
                .unwrap_or(serde_json::Value::Null),
        );
        obj.insert("network".into(), read_network_metrics(active_kbps));
        if let Ok(vpn_snap) = state.vpn_status_cache.read() {
            obj.insert("vpn".into(), vpn_snap.clone());
        }
    }
    payload
}

fn read_cpu_percent() -> f64 {
    let Ok(stat) = fs::read_to_string("/proc/stat") else {
        return 0.0;
    };
    let Some(line) = stat.lines().next() else {
        return 0.0;
    };
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return 0.0;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    let prev_i = PREV_IDLE.swap(idle, Ordering::Relaxed);
    let prev_t = PREV_TOTAL.swap(total, Ordering::Relaxed);
    let dt = total.saturating_sub(prev_t);
    let di = idle.saturating_sub(prev_i);
    if dt == 0 {
        0.0
    } else {
        ((dt.saturating_sub(di)) as f64 / dt as f64) * 100.0
    }
}

fn read_mem_info() -> (u64, u64, u64) {
    let Ok(raw) = fs::read_to_string("/proc/meminfo") else {
        return (0, 0, 0);
    };
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    let mut swap_total_kb = 0u64;
    let mut swap_free_kb = 0u64;
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(k) = parts.next() else { continue };
        let val = parts.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        match k {
            "MemTotal:" => total_kb = val,
            "MemAvailable:" => avail_kb = val,
            "SwapTotal:" => swap_total_kb = val,
            "SwapFree:" => swap_free_kb = val,
            _ => {}
        }
    }
    let used_kb = total_kb.saturating_sub(avail_kb);
    let swap_used_kb = swap_total_kb.saturating_sub(swap_free_kb);
    (total_kb / 1024, used_kb / 1024, swap_used_kb / 1024)
}

fn read_thermal_c() -> Option<f64> {
    for idx in 0..8 {
        let p = format!("/sys/class/thermal/thermal_zone{idx}/temp");
        if let Ok(raw) = fs::read_to_string(&p)
            && let Ok(milli) = raw.trim().parse::<f64>()
            && milli > 1000.0
        {
            return Some((milli / 100.0).round() / 10.0);
        }
    }
    None
}

/// `GET /api/stream/events` — emits `event: init` then forwards all main bus events.
pub async fn sse_main(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let init_payload = state.build_bootstrap_payload_async().await;
    let init_ev = Event::default()
        .event("init")
        .data(serde_json::to_string(&init_payload).unwrap_or_else(|_| "{}".into()));

    let rx = state.bus.subscribe_main();
    let mut shutdown_rx = state.shutdown_tx.subscribe();
    let shutdown_fut = async move {
        let _ = shutdown_rx.wait_for(|v| *v).await;
    };
    let live_stream = BroadcastStream::new(rx)
        .filter_map(|msg| async move {
            match msg {
                Ok(ev) => {
                    let data = serde_json::to_string(&ev.data).unwrap_or_else(|_| "{}".into());
                    Some(Ok(Event::default().event(ev.event).data(data)))
                }
                Err(_) => None,
            }
        })
        .take_until(shutdown_fut);

    let combined = stream::once(async move { Ok(init_ev) }).chain(live_stream);
    Sse::new(combined).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
}

/// `GET /api/overlay/events` — emits `event: overlay_init` then forwards overlay events.
pub async fn sse_overlay(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let overlay_config = state.alerts.get_overlay_public_config();
    let status = state.alerts.get_status_snapshot();
    let init_payload = serde_json::json!({
        "ok": true,
        "config": overlay_config,
        "overlayConfig": overlay_config,
        "active": status.active,
    });
    let init_ev = Event::default()
        .event("overlay_init")
        .data(serde_json::to_string(&init_payload).unwrap_or_else(|_| "{}".into()));

    let rx = state.bus.subscribe_overlay();
    let mut shutdown_rx = state.shutdown_tx.subscribe();
    let shutdown_fut = async move {
        let _ = shutdown_rx.wait_for(|v| *v).await;
    };
    let live_stream = BroadcastStream::new(rx)
        .filter_map(|msg| async move {
            match msg {
                Ok(ev) => {
                    let data = serde_json::to_string(&ev.data).unwrap_or_else(|_| "{}".into());
                    Some(Ok(Event::default().event(ev.event).data(data)))
                }
                Err(_) => None,
            }
        })
        .take_until(shutdown_fut);

    let combined = stream::once(async move { Ok(init_ev) }).chain(live_stream);
    Sse::new(combined).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
}

pub async fn tick_live_schedules(state: &AppState) -> p9x_core::P9xResult<Vec<String>> {
    tick_live_schedules_at(state, chrono::Utc::now()).await
}

pub async fn tick_live_schedules_at(
    state: &AppState,
    now: chrono::DateTime<chrono::Utc>,
) -> p9x_core::P9xResult<Vec<String>> {
    let _guard = state.schedule_tick.try_lock()
        .map_err(|_| p9x_core::P9xError::Conflict("Ya se está evaluando la programación.".into()))?;
    let mut started = Vec::new();
    for mut sched in state.store.list_live_schedules() {
        let in_win = sched.enabled
            && is_within_schedule_window(
                &sched.start_time,
                &sched.end_time,
                &sched.days_of_week,
                now,
            );

        if !in_win {
            if let Some(active_id) = sched.active_stream_id.clone() {
                if state.streams.is_stream_active(&active_id) {
                    let _ = state.streams.stop_stream(&active_id).await;
                }
                sched.active_stream_id = None;
                sched.last_stopped_at = Some(now.to_rfc3339());
                let _ = state.store.upsert_live_schedule(sched);
            }
            continue;
        }

        if let Some(ref active_id) = sched.active_stream_id {
            if state.streams.is_stream_active(active_id) {
                continue;
            }
            sched.active_stream_id = None;
        }

        if !state.streams.is_account_in_use(&sched.account_id)
            && let Some(acc) = state.store.get_account_raw(&sched.account_id)
        {
            let mode = if sched.mode.is_empty() {
                "dance_party".to_string()
            } else {
                sched.mode.clone()
            };
            let dance_party = if mode == "dance_party" {
                let style = if sched.dance_style.trim().is_empty() {
                    "faction_war".to_string()
                } else {
                    sched.dance_style.trim().to_string()
                };
                Some(serde_json::json!({ "style": style }))
            } else {
                None
            };
            let cfg = p9x_stream::StreamConfig {
                account_id: acc.id.clone(),
                extra_account_ids: sched.extra_account_ids.clone(),
                source_url: sched.source_url.clone(),
                tiktok_title: if sched.tiktok_title.is_empty() {
                    "Directo Interactivo | Projecto 9x".into()
                } else {
                    sched.tiktok_title.clone()
                },
                topic_id: sched.topic_id.clone(),
                mode,
                quality: if sched.quality.is_empty() {
                    "1080p30".into()
                } else {
                    sched.quality.clone()
                },
                use_vpn: sched.use_vpn,
                dance_party,
                ..Default::default()
            };
            match state.streams.create_and_start_stream(cfg, acc).await {
                Ok(stream) => {
                    sched.active_stream_id = Some(stream.id.clone());
                    sched.last_started_at = Some(now.to_rfc3339());
                    sched.last_error.clear();
                    let _ = state.store.upsert_live_schedule(sched);
                    started.push(stream.id);
                }
                Err(err) => {
                    let sched_name = sched.name.clone();
                    sched.last_error = err.to_string();
                    let _ = state.store.upsert_live_schedule(sched);
                    tracing::warn!("Horario '{}' no pudo iniciar directo: {err}", sched_name);
                }
            }
        }
    }
    state.bus.emit("schedules_updated", serde_json::json!(state.store.list_live_schedules()));
    Ok(started)
}

/// Evaluates VPN tunnel health once and triggers `failover()` when `vpn_watchdog` is enabled,
/// consecutive failures reach `fail_threshold`, and cooldown has elapsed.
pub async fn evaluate_vpn_watchdog_once(state: &AppState) -> serde_json::Value {
    let status_res = state.vpn.get_status_with_exit_ip(false).await;
    if let Ok(ref status) = status_res {
        state.bus.emit("vpn_status", status.clone());
    }

    let cfg = state.store.snapshot().vpn_watchdog;
    if !cfg.enabled || state.vpn.is_manual_off() {
        return state.vpn_watchdog_snapshot();
    }

    let now_iso = chrono::Utc::now().to_rfc3339();
    let tun_up = status_res
        .as_ref()
        .ok()
        .and_then(|s| s.get("tunUp").and_then(|v| v.as_bool()))
        .unwrap_or(false);

    if tun_up {
        if let Ok(mut rt) = state.vpn_watchdog_runtime.lock() {
            rt.consecutive_failures = 0;
            rt.last_check_at = Some(now_iso);
            rt.last_result = "ok".into();
        }
        let wd = state.vpn_watchdog_snapshot();
        state.bus.emit("vpn_watchdog", wd.clone());
        return wd;
    }

    let threshold = cfg.fail_threshold.max(1);
    let cooldown = Duration::from_secs(cfg.cooldown_sec);
    let (failures, should_failover) = {
        let mut rt = state
            .vpn_watchdog_runtime
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        rt.consecutive_failures = rt.consecutive_failures.saturating_add(1);
        rt.last_check_at = Some(now_iso);
        rt.last_result = "tun_down".into();
        let cooldown_ok = rt
            .last_failover_instant
            .is_none_or(|last| last.elapsed() >= cooldown);
        (rt.consecutive_failures, rt.consecutive_failures >= threshold && cooldown_ok)
    };

    state.vpn.record_watchdog_event(
        "warn",
        &format!("Túnel tun-p9x caído ({failures}/{threshold})"),
    );

    if should_failover {
        match state.vpn.failover().await {
            Ok(switched) => {
                let profile = switched
                    .get("activeProfileId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("desconocido");
                state.vpn.record_watchdog_event(
                    "info",
                    &format!("Auto-failover completado hacia perfil '{profile}'"),
                );
                if let Ok(mut rt) = state.vpn_watchdog_runtime.lock() {
                    rt.consecutive_failures = 0;
                    rt.failover_count = rt.failover_count.saturating_add(1);
                    rt.last_failover_at = Some(chrono::Utc::now().to_rfc3339());
                    rt.last_failover_instant = Some(std::time::Instant::now());
                    rt.last_result = format!("failover_ok:{profile}");
                }
                state.bus.emit("vpn_status", switched);
            }
            Err(err) => {
                state
                    .vpn
                    .record_watchdog_event("error", &format!("Auto-failover falló: {err}"));
                if let Ok(mut rt) = state.vpn_watchdog_runtime.lock() {
                    rt.last_failover_instant = Some(std::time::Instant::now());
                    rt.last_result = format!("failover_error:{err}");
                }
            }
        }
    }

    let wd = state.vpn_watchdog_snapshot();
    state.bus.emit("vpn_watchdog", wd.clone());
    wd
}

/// Spawns all background Tokio schedulers (system telemetry, schedules, analytics flush, warmup/growth/facebook/kids-shorts).
pub fn spawn_background_tasks(state: AppState) {
    // 1. System telemetry & active stream_stats tick every 3s
    let st_sys = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3));
        loop {
            tick.tick().await;
            st_sys
                .bus
                .emit("system", read_system_telemetry_for_state(&st_sys));
            for stream in st_sys.streams.list_streams() {
                if matches!(stream.status.as_str(), "starting" | "running" | "reconnecting") {
                    st_sys.bus.emit(
                        "stream_stats",
                        serde_json::json!({
                            "id": stream.id,
                            "stats": stream.stats,
                            "monetization": stream.monetization,
                        }),
                    );
                }
            }
        }
    });

    // 2. Live analytics periodic flush every 45s
    let st_ana = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(45));
        loop {
            tick.tick().await;
            let _ = st_ana.analytics.save();
        }
    });

    // 3. Live schedules tick every 30s
    let st_sched = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        loop {
            tick.tick().await;
            if let Err(err) = tick_live_schedules(&st_sched).await {
                tracing::warn!("Tick de programación: {err}");
            }
        }
    });

    // 4. Channel monitors tick every 60s
    let st_mon = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            for mon in st_mon.store.list_monitors() {
                if mon.enabled {
                    let _ = st_mon.monitors.check_monitor(&mon.id).await;
                }
            }
        }
    });

    // 5. VPN status & watchdog tick (honoring configured check_interval_sec)
    let st_vpn = state.clone();
    tokio::spawn(async move {
        let _ = st_vpn.refresh_vpn_status_cache().await;
        loop {
            let interval_sec = st_vpn
                .store
                .snapshot()
                .vpn_watchdog
                .check_interval_sec
                .clamp(20, 300);
            tokio::time::sleep(Duration::from_secs(interval_sec)).await;
            let _ = st_vpn.refresh_vpn_status_cache().await;
            let _ = evaluate_vpn_watchdog_once(&st_vpn).await;
        }
    });

    let publishing = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(20));
        tick.tick().await;
        loop {
            tick.tick().await;
            if let Some(slot) = publishing.kids_shorts.check_due_schedule_slot() {
                let _ = publishing.kids_shorts.start_production(serde_json::json!({
                    "account": slot.account, "template": slot.template
                }));
            }
            if let Some(id) = publishing.facebook.find_due_campaign_id() {
                let _ = publishing.facebook.start_campaign(
                    &id, publishing.growth.clone(), publishing.paths.root.clone(),
                );
            }
        }
    });

    // 6. Automatic TikTok Warm-Up scheduler
    state.warmup.start_scheduler();
}
