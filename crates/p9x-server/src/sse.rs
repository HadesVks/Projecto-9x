use crate::state::AppState;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use p9x_core::is_within_schedule_window;
use std::convert::Infallible;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio_stream::wrappers::BroadcastStream;

static PREV_IDLE: AtomicU64 = AtomicU64::new(0);
static PREV_TOTAL: AtomicU64 = AtomicU64::new(0);

/// Reads real Linux CPU %, RAM MB, Swap MB, temperature °C, and uptime from `/proc` & `/sys`.
pub fn read_system_telemetry() -> serde_json::Value {
    let cpu_pct = read_cpu_percent();
    let (mem_total_mb, mem_used_mb, swap_used_mb) = read_mem_info();
    let temp_c = read_thermal_c();
    let uptime_sec = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0) as u64;

    serde_json::json!({
        "cpuPct": (cpu_pct * 10.0).round() / 10.0,
        "memTotalMb": mem_total_mb,
        "memUsedMb": mem_used_mb,
        "memPct": if mem_total_mb > 0 { ((mem_used_mb as f64 / mem_total_mb as f64) * 1000.0).round() / 10.0 } else { 0.0 },
        "swapUsedMb": swap_used_mb,
        "tempC": temp_c,
        "uptimeSec": uptime_sec,
        "runtime": "rust",
    })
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
    let init_payload = state.build_bootstrap_payload();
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
    let init_payload = serde_json::json!({
        "ok": true,
        "overlayConfig": state.alerts.get_overlay_public_config(),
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
    // 1. System telemetry tick every 3s
    let st_sys = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3));
        loop {
            tick.tick().await;
            st_sys.bus.emit("system", read_system_telemetry());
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
        loop {
            let interval_sec = st_vpn
                .store
                .snapshot()
                .vpn_watchdog
                .check_interval_sec
                .clamp(20, 300);
            tokio::time::sleep(Duration::from_secs(interval_sec)).await;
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
